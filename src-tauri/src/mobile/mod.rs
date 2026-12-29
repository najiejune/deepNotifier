//! Alert-server connection manager (client side of docs/protocol-v1.md).
//!
//! Every configured server has its own credentials, connection task, status,
//! deduplication set and back-fill watermark.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use chrono::{DateTime, Local};
use dn_core::{
    AuthCredentials, AuthRequiredReason, ClientMessage, NotificationEvent,
    NotificationFeedbackAction, Platform, PushProvider, RegisterDeviceRequest,
    RegisterDeviceResponse, ServerAuthMethod, ServerMessage, UpdatePushTokenRequest,
    CAP_NOTIFICATION_FEEDBACK, CLIENT_CAPABILITIES,
};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tauri::{Emitter, Manager};
#[cfg(not(desktop))]
use tauri_plugin_notification::NotificationExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, RwLock};
use tokio_tungstenite::{client_async_tls_with_config, Connector};

use crate::config::persistence;
use crate::config::schema::ServerEndpoint;
use crate::state::AppState;

pub mod certificates;
pub mod cli;

#[cfg(target_os = "android")]
const PLATFORM: Platform = Platform::Android;
#[cfg(target_os = "ios")]
const PLATFORM: Platform = Platform::Ios;
#[cfg(target_os = "windows")]
const PLATFORM: Platform = Platform::Windows;
#[cfg(target_os = "macos")]
const PLATFORM: Platform = Platform::Macos;
#[cfg(target_os = "linux")]
const PLATFORM: Platform = Platform::Linux;
#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "windows",
    target_os = "macos",
    target_os = "linux"
)))]
const PLATFORM: Platform = Platform::Unknown;

const WS_PATH: &str = "/api/v1/ws";
/// Reconnect backoff: 1s, 2s, 4s, ... capped at 30s.
const MAX_BACKOFF_SECS: u64 = 30;
/// The server pings every 25s; assume the connection is dead after 3 misses.
const READ_TIMEOUT_SECS: u64 = 75;
/// Bound every outbound network call so a dead server can never park a task.
const CONNECT_TIMEOUT_SECS: u64 = 15;

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnState {
    Offline,
    Connecting,
    Online,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatus {
    pub server_id: String,
    pub state: ConnState,
    pub server_url: String,
    pub device_id: String,
    pub username: String,
    pub display_name: String,
    pub last_error: Option<String>,
    pub auth_challenge: Option<ServerAuthChallenge>,
}

impl ServerStatus {
    fn from_endpoint(endpoint: &ServerEndpoint) -> Self {
        Self {
            server_id: endpoint.id.clone(),
            state: ConnState::Offline,
            server_url: endpoint.server_url.clone(),
            device_id: endpoint.device_id.clone(),
            username: endpoint.username.clone(),
            display_name: endpoint.display_name.clone(),
            last_error: None,
            auth_challenge: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerAuthChallenge {
    pub server_id: String,
    pub auth_method: ServerAuthMethod,
    pub reason: Option<AuthRequiredReason>,
}

#[derive(Debug)]
enum ConnectionError {
    WsTokenExpired(Option<AuthRequiredReason>),
    Unauthorized,
    DeviceRevoked(String),
    CredentialsRevoked(String),
    Other(String),
}

impl From<String> for ConnectionError {
    fn from(error: String) -> Self {
        Self::Other(error)
    }
}

impl From<&str> for ConnectionError {
    fn from(error: &str) -> Self {
        Self::Other(error.to_string())
    }
}

impl ConnectionError {
    fn message(self) -> String {
        match self {
            Self::WsTokenExpired(_) => {
                "device credentials expired; reauthentication required".into()
            }
            Self::Unauthorized => {
                "device credentials unauthorized; reauthentication required".into()
            }
            Self::DeviceRevoked(reason) => format!("device revoked: {reason}"),
            Self::CredentialsRevoked(reason) => format!("credentials revoked: {reason}"),
            Self::Other(error) => error,
        }
    }
}

fn parse_ca_certificates(
    pem: &str,
) -> Result<Vec<rustls::pki_types::CertificateDer<'static>>, String> {
    let mut reader = std::io::BufReader::new(pem.as_bytes());
    let certificates = rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("invalid CA certificate PEM: {error}"))?;
    if certificates.is_empty() {
        return Err("the certificate file does not contain a PEM certificate".into());
    }
    Ok(certificates)
}

fn http_client(endpoint: &ServerEndpoint) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS));
    if !endpoint.tls_ca_pem.trim().is_empty() {
        let certificates = reqwest::Certificate::from_pem_bundle(endpoint.tls_ca_pem.as_bytes())
            .map_err(|error| format!("invalid CA certificate: {error}"))?;
        for certificate in certificates {
            builder = builder.add_root_certificate(certificate);
        }
    }
    builder
        .build()
        .map_err(|error| format!("failed to create HTTP client: {error}"))
}

fn websocket_connector(endpoint: &ServerEndpoint) -> Result<Option<Connector>, String> {
    if endpoint.tls_ca_pem.trim().is_empty() {
        return Ok(None);
    }
    let native = rustls_native_certs::load_native_certs();
    if !native.errors.is_empty() {
        tracing::warn!(
            "native root CA certificate loading errors: {:?}",
            native.errors
        );
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(native.certs);
    for certificate in parse_ca_certificates(&endpoint.tls_ca_pem)? {
        roots
            .add(certificate)
            .map_err(|error| format!("invalid CA certificate: {error}"))?;
    }
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Some(Connector::Rustls(Arc::new(config))))
}

pub struct MobileConn<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
    state: AppState,
    statuses: Arc<RwLock<HashMap<String, ServerStatus>>>,
    stop_txs: Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>>,
    seen_ids: Arc<Mutex<HashMap<String, HashSet<String>>>>,
    event_servers: Arc<RwLock<HashMap<String, String>>>,
    feedback_queues: Arc<Mutex<HashMap<String, VecDeque<ClientMessage>>>>,
    feedback_wake: Arc<Mutex<HashMap<String, tokio::sync::mpsc::UnboundedSender<()>>>>,
    /// Back-fill watermarks are kept per server and separate from shared
    /// history, which also contains local timer/pomodoro events.
    last_server_ts: Arc<RwLock<HashMap<String, DateTime<Local>>>>,
}

impl<R: tauri::Runtime> Clone for MobileConn<R> {
    fn clone(&self) -> Self {
        Self {
            app: self.app.clone(),
            state: self.state.clone(),
            statuses: self.statuses.clone(),
            stop_txs: self.stop_txs.clone(),
            seen_ids: self.seen_ids.clone(),
            event_servers: self.event_servers.clone(),
            feedback_queues: self.feedback_queues.clone(),
            feedback_wake: self.feedback_wake.clone(),
            last_server_ts: self.last_server_ts.clone(),
        }
    }
}

impl<R: tauri::Runtime> MobileConn<R> {
    pub fn new(app: tauri::AppHandle<R>, state: AppState) -> Self {
        let cfg = state.config.blocking_read().server.clone();
        let statuses = cfg
            .endpoints
            .iter()
            .map(|endpoint| (endpoint.id.clone(), ServerStatus::from_endpoint(endpoint)))
            .collect();
        Self {
            app,
            state,
            statuses: Arc::new(RwLock::new(statuses)),
            stop_txs: Arc::new(Mutex::new(HashMap::new())),
            seen_ids: Arc::new(Mutex::new(HashMap::new())),
            event_servers: Arc::new(RwLock::new(HashMap::new())),
            feedback_queues: Arc::new(Mutex::new(HashMap::new())),
            feedback_wake: Arc::new(Mutex::new(HashMap::new())),
            last_server_ts: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

pub fn managed<R: tauri::Runtime>(
    app: &tauri::App<R>,
    state: &AppState,
) -> Result<(), Box<dyn std::error::Error>> {
    let mgr = MobileConn::new(app.handle().clone(), state.clone());
    app.manage(mgr);
    if state.config.blocking_read().server.auto_connect {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            if let Ok(conn) = get_conn(&handle) {
                connect_all(&conn).await;
            }
        });
    }
    Ok(())
}

fn get_conn<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<MobileConn<R>, String> {
    app.try_state::<MobileConn<R>>()
        .map(|s| s.inner().clone())
        .ok_or_else(|| "server connection manager not initialized".to_string())
}

pub fn submit_notification_feedback<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    event_id: String,
    action: NotificationFeedbackAction,
) {
    submit_notification_feedback_with_server(app, event_id, action, None, None);
}

pub fn submit_notification_feedback_with_server<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    event_id: String,
    action: NotificationFeedbackAction,
    server_url: Option<String>,
    occurred_at: Option<String>,
) {
    let Ok(conn) = get_conn(app) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let occurred_at = occurred_at
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(&value).ok())
            .map(|value| value.with_timezone(&Local))
            .unwrap_or_else(Local::now);
        let server_id = match server_url {
            Some(server_url) => conn
                .state
                .config
                .read()
                .await
                .server
                .endpoints
                .iter()
                .find(|endpoint| endpoint.server_url == server_url.trim_end_matches('/'))
                .map(|endpoint| endpoint.id.clone()),
            None => conn.event_servers.read().await.get(&event_id).cloned(),
        };
        {
            let mut history = conn.state.history.write().await;
            let mut device_state = history.device_state(&event_id).unwrap_or_default();
            match action {
                NotificationFeedbackAction::Opened => {
                    if device_state.opened_at.is_none() {
                        device_state.opened_at = Some(occurred_at);
                    }
                }
                NotificationFeedbackAction::Closed => {
                    if device_state.closed_at.is_none() {
                        device_state.closed_at = Some(occurred_at);
                    }
                }
            }
            let updated = history.update_device_state(&event_id, device_state.clone());
            if updated {
                let _ = conn.app.emit(
                    "notification-device-state",
                    serde_json::json!({
                        "event_id": event_id,
                        "device_state": device_state,
                    }),
                );
            }
        }
        let Some(server_id) = server_id else {
            return;
        };
        let feedback = ClientMessage::NotificationFeedback {
            v: 1,
            event_id,
            action,
            occurred_at: occurred_at.to_rfc3339(),
        };
        {
            let mut queues = conn.feedback_queues.lock().await;
            let queue = queues.entry(server_id.clone()).or_default();
            let duplicate = queue.iter().any(|queued| {
                matches!(
                    (queued, &feedback),
                    (
                        ClientMessage::NotificationFeedback { event_id: left_id, action: left_action, .. },
                        ClientMessage::NotificationFeedback { event_id: right_id, action: right_action, .. }
                    ) if left_id == right_id && left_action == right_action
                )
            });
            if !duplicate {
                if queue.len() >= 1000 {
                    queue.pop_front();
                }
                queue.push_back(feedback);
            }
        }
        if let Some(wake) = conn.feedback_wake.lock().await.get(&server_id) {
            let _ = wake.send(());
        }
    });
}

#[tauri::command]
pub fn mobile_notification_feedback<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    event_id: String,
    action: NotificationFeedbackAction,
    server_url: Option<String>,
    occurred_at: Option<String>,
) {
    submit_notification_feedback_with_server(&app, event_id, action, server_url, occurred_at);
}

async fn endpoint<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
) -> Result<ServerEndpoint, String> {
    conn.state
        .config
        .read()
        .await
        .server
        .endpoints
        .iter()
        .find(|endpoint| endpoint.id == server_id)
        .cloned()
        .ok_or_else(|| "server configuration not found".to_string())
}

async fn apply_ws_token_rotation(
    state: &AppState,
    server_id: &str,
    ws_token: String,
    ws_token_expires_at: String,
) -> Result<(), String> {
    let expiry = chrono::DateTime::parse_from_rfc3339(&ws_token_expires_at)
        .map_err(|error| format!("invalid ws_token expiry: {error}"))?;
    if expiry <= chrono::Utc::now() {
        return Err("rotated ws_token is already expired".into());
    }
    let mut config = state.config.write().await;
    let endpoint = config
        .server
        .endpoints
        .iter_mut()
        .find(|endpoint| endpoint.id == server_id)
        .ok_or_else(|| "server configuration was removed".to_string())?;
    if endpoint.ws_token == ws_token {
        let current_expiry = chrono::DateTime::parse_from_rfc3339(&endpoint.ws_token_expires_at)
            .map_err(|_| "current ws_token expiry is invalid".to_string())?;
        if current_expiry != expiry {
            return Err("conflicting ws_token rotation".into());
        }
        return Ok(());
    }
    let previous_token = std::mem::replace(&mut endpoint.ws_token, ws_token);
    let previous_expiry = std::mem::replace(&mut endpoint.ws_token_expires_at, expiry.to_rfc3339());
    let snapshot = config.clone();
    if let Err(error) = persistence::try_save(&state.config_dir, &snapshot) {
        if let Some(endpoint) = config
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        {
            endpoint.ws_token = previous_token;
            endpoint.ws_token_expires_at = previous_expiry;
        }
        return Err(error);
    }
    Ok(())
}

async fn refresh_status<R: tauri::Runtime>(conn: &MobileConn<R>, endpoint: &ServerEndpoint) {
    let snapshot = {
        let mut statuses = conn.statuses.write().await;
        let status = statuses
            .entry(endpoint.id.clone())
            .or_insert_with(|| ServerStatus::from_endpoint(endpoint));
        status.server_url = endpoint.server_url.clone();
        status.device_id = endpoint.device_id.clone();
        status.username = endpoint.username.clone();
        status.display_name = endpoint.display_name.clone();
        status.clone()
    };
    let _ = conn.app.emit("server-status", &snapshot);
}

async fn set_status<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    state: ConnState,
    last_error: Option<String>,
) {
    let snapshot = {
        let mut statuses = conn.statuses.write().await;
        let Some(status) = statuses.get_mut(server_id) else {
            return;
        };
        status.state = state;
        status.last_error = last_error;
        if state != ConnState::Offline {
            status.auth_challenge = None;
        }
        status.clone()
    };
    let _ = conn.app.emit("server-status", &snapshot);
}

fn normalize_server_url(server_url: &str) -> Result<String, String> {
    let base = server_url.trim().trim_end_matches('/');
    if base.starts_with("wss://") {
        Ok(base.to_string())
    } else if base.starts_with("https://") {
        Ok(base.replacen("https://", "wss://", 1))
    } else {
        Err("TLS is required: use a wss:// or https:// server URL".into())
    }
}

fn ws_url(server_url: &str, ws_token: &str) -> Result<String, String> {
    let base = normalize_server_url(server_url)?;
    if ws_token.is_empty() {
        return Ok(format!("{base}{WS_PATH}"));
    }
    let token: String = url::form_urlencoded::byte_serialize(ws_token.as_bytes()).collect();
    Ok(format!("{base}{WS_PATH}?token={token}"))
}

fn parsed_host(url: &url::Url) -> Option<String> {
    match url.host()? {
        url::Host::Domain(domain) => Some(domain.to_string()),
        url::Host::Ipv4(ip) => Some(ip.to_string()),
        url::Host::Ipv6(ip) => Some(ip.to_string()),
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn select_env_value(keys: &[&str], lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    keys.iter()
        .filter_map(|key| lookup(key))
        .find(|value| !value.trim().is_empty())
}

fn no_proxy_matches(raw: &str, host: &str, port: u16) -> bool {
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    raw.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let entry = entry.to_ascii_lowercase();
            if entry == "*" {
                return true;
            }
            let (entry_host, entry_port) = if let Some(rest) = entry.strip_prefix('[') {
                let (host, after) = rest.split_once(']').unwrap_or((rest, ""));
                let port = after.strip_prefix(':').and_then(|value| value.parse().ok());
                (host, port)
            } else if entry.matches(':').count() == 1 {
                let (host, value) = entry.split_once(':').unwrap_or((&entry, ""));
                let port = if value.is_empty() {
                    None
                } else {
                    match value.parse::<u16>() {
                        Ok(port) => Some(port),
                        Err(_) => return false,
                    }
                };
                (host, port)
            } else {
                (entry.as_str(), None)
            };
            if entry_port.is_some_and(|configured| configured != port) {
                return false;
            }
            let entry_host = entry_host.trim_start_matches('.');
            host == entry_host || host.ends_with(&format!(".{entry_host}"))
        })
}

fn proxy_for_host(host: &str, port: u16) -> Result<Option<url::Url>, String> {
    let no_proxy = select_env_value(&["NO_PROXY", "no_proxy"], |key| std::env::var(key).ok())
        .unwrap_or_default();
    if is_loopback_host(host) || no_proxy_matches(&no_proxy, host, port) {
        return Ok(None);
    }
    let raw = select_env_value(
        &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"],
        |key| std::env::var(key).ok(),
    );
    let Some(raw) = raw else {
        return Ok(None);
    };
    let raw = raw.trim();
    let raw = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    let proxy = url::Url::parse(&raw).map_err(|error| format!("invalid proxy URL: {error}"))?;
    // Unsupported schemes fall back to a direct connection rather than failing every reconnect.
    let supported = matches!(proxy.scheme(), "http" | "socks" | "socks5" | "socks5h");
    Ok(supported.then_some(proxy))
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3]) {
                if let Ok(value) = u8::from_str_radix(hex, 16) {
                    out.push(value);
                    index += 3;
                    continue;
                }
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

fn proxy_credentials(proxy: &url::Url) -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
    let username = proxy.username();
    if username.is_empty() {
        return Ok(None);
    }
    let user = percent_decode(username);
    let pass = percent_decode(proxy.password().unwrap_or_default());
    if user.len() > 255 || pass.len() > 255 {
        return Err("proxy credentials are too long".into());
    }
    Ok(Some((user, pass)))
}

async fn connect_via_proxy(proxy: &url::Url, host: &str, port: u16) -> Result<TcpStream, String> {
    let proxy_host = parsed_host(proxy).ok_or_else(|| "proxy URL is missing host".to_string())?;
    let proxy_port = proxy.port().unwrap_or(match proxy.scheme() {
        "socks" | "socks5" | "socks5h" => 1080,
        _ => 8080,
    });
    let mut stream = TcpStream::connect((proxy_host.as_str(), proxy_port))
        .await
        .map_err(|error| format!("proxy connect failed: {error}"))?;
    let credentials = proxy_credentials(proxy)?;
    match proxy.scheme() {
        "socks" | "socks5" | "socks5h" => {
            socks5_connect(&mut stream, host, port, credentials).await?
        }
        "http" => {
            let authorization = credentials.map(|(user, pass)| {
                let mut raw = user;
                raw.push(b':');
                raw.extend(pass);
                base64::engine::general_purpose::STANDARD.encode(raw)
            });
            http_connect(&mut stream, host, port, authorization.as_deref()).await?
        }
        scheme => return Err(format!("unsupported proxy scheme: {scheme}")),
    }
    Ok(stream)
}

async fn socks5_connect(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    credentials: Option<(Vec<u8>, Vec<u8>)>,
) -> Result<(), String> {
    let io_err = |error: std::io::Error| format!("SOCKS5 handshake failed: {error}");
    let greeting: &[u8] = if credentials.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    };
    stream.write_all(greeting).await.map_err(io_err)?;
    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply).await.map_err(io_err)?;
    if reply[0] != 5 {
        return Err(format!("SOCKS5 proxy returned invalid version: {reply:?}"));
    }
    match reply[1] {
        0 => {}
        2 => {
            let (user, pass) = credentials.ok_or_else(|| {
                "SOCKS5 proxy requires username/password authentication".to_string()
            })?;
            let mut auth = vec![1, user.len() as u8];
            auth.extend_from_slice(&user);
            auth.push(pass.len() as u8);
            auth.extend_from_slice(&pass);
            stream.write_all(&auth).await.map_err(io_err)?;
            let mut auth_reply = [0u8; 2];
            stream.read_exact(&mut auth_reply).await.map_err(io_err)?;
            if auth_reply[0] != 1 || auth_reply[1] != 0 {
                return Err(format!(
                    "SOCKS5 proxy authentication failed: {:?}",
                    auth_reply
                ));
            }
        }
        method => {
            return Err(format!(
                "SOCKS5 proxy rejected offered authentication methods: {method}"
            ));
        }
    }
    let mut request = vec![5, 1, 0];
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            request.push(4);
            request.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            let bytes = host.as_bytes();
            if bytes.len() > 255 {
                return Err("SOCKS5 target host name is too long".into());
            }
            request.push(3);
            request.push(bytes.len() as u8);
            request.extend_from_slice(bytes);
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await.map_err(io_err)?;
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await.map_err(io_err)?;
    if header[0] != 5 || header[1] != 0 {
        return Err(format!("SOCKS5 proxy connect failed: code {}", header[1]));
    }
    let addr_len = match header[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await.map_err(io_err)?;
            len[0] as usize
        }
        other => {
            return Err(format!(
                "SOCKS5 proxy returned unknown address type: {other}"
            ))
        }
    };
    let mut discard = vec![0u8; addr_len + 2];
    stream.read_exact(&mut discard).await.map_err(io_err)?;
    Ok(())
}

async fn http_connect(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    authorization: Option<&str>,
) -> Result<(), String> {
    let io_err = |error: std::io::Error| format!("HTTP proxy handshake failed: {error}");
    let authority = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(auth) = authorization {
        request.push_str(&format!("Proxy-Authorization: Basic {auth}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await.map_err(io_err)?;
    let mut response = Vec::new();
    let mut byte = [0u8; 1];
    while !response.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.map_err(io_err)?;
        response.push(byte[0]);
        if response.len() > 8192 {
            return Err("HTTP proxy response headers are too large".into());
        }
    }
    let response = String::from_utf8_lossy(&response);
    let status = response.lines().next().unwrap_or_default();
    if status.split_whitespace().nth(1) != Some("200") {
        return Err(format!("HTTP proxy CONNECT failed: {status}"));
    }
    Ok(())
}

async fn open_ws(endpoint: &ServerEndpoint, ws_token: &str) -> Result<WsStream, ConnectionError> {
    let url = ws_url(&endpoint.server_url, ws_token)?;
    let parsed = url::Url::parse(&url)
        .map_err(|error| ConnectionError::Other(format!("invalid server URL: {error}")))?;
    let host =
        parsed_host(&parsed).ok_or_else(|| ConnectionError::from("server URL is missing host"))?;
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| ConnectionError::from("server URL is missing port"))?;
    let connector = websocket_connector(endpoint).map_err(ConnectionError::Other)?;
    let proxy = proxy_for_host(&host, port).map_err(ConnectionError::Other)?;
    let result = tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS), async {
        let tcp = match proxy {
            Some(proxy) => connect_via_proxy(&proxy, &host, port)
                .await
                .map_err(ConnectionError::Other)?,
            None => TcpStream::connect((host.as_str(), port))
                .await
                .map_err(|error| ConnectionError::Other(format!("ws connect failed: {error}")))?,
        };
        client_async_tls_with_config(&url, tcp, None, connector)
            .await
            .map_err(|error| {
                if matches!(
                    &error,
                    tokio_tungstenite::tungstenite::Error::Http(response)
                        if matches!(response.status().as_u16(), 401 | 403)
                ) {
                    ConnectionError::WsTokenExpired(None)
                } else {
                    ConnectionError::Other(format!("ws connect failed: {error}"))
                }
            })
    })
    .await
    .map_err(|_| ConnectionError::Other("ws connect timed out".into()))?;
    let (stream, _response) = result?;
    Ok(stream)
}

async fn send_ws(stream: &mut WsStream, message: &ClientMessage) -> Result<(), ConnectionError> {
    let text = serde_json::to_string(message).map_err(|error| error.to_string())?;
    stream
        .send(tokio_tungstenite::tungstenite::Message::Text(text.into()))
        .await
        .map_err(|error| ConnectionError::Other(format!("ws send failed: {error}")))
}

async fn next_ws(stream: &mut WsStream) -> Result<ServerMessage, ConnectionError> {
    loop {
        let message =
            tokio::time::timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS), stream.next())
                .await
                .map_err(|_| ConnectionError::Other("ws request timed out".into()))?
                .ok_or_else(|| ConnectionError::Other("ws closed by server".into()))?
                .map_err(|error| ConnectionError::Other(format!("ws receive failed: {error}")))?;
        match message {
            tokio_tungstenite::tungstenite::Message::Text(text) => {
                return serde_json::from_str(&text).map_err(|error| {
                    ConnectionError::Other(format!("bad server message: {error}"))
                });
            }
            tokio_tungstenite::tungstenite::Message::Close(_) => {
                return Err(ConnectionError::Other("ws close frame received".into()));
            }
            _ => {}
        }
    }
}

fn response_error(code: &str, message: String) -> ConnectionError {
    match code {
        "unauthorized" => ConnectionError::Unauthorized,
        "device_revoked" => ConnectionError::DeviceRevoked(message),
        "credentials_revoked" => ConnectionError::CredentialsRevoked(message),
        _ => ConnectionError::Other(message),
    }
}

async fn request_ws(
    stream: &mut WsStream,
    request_id: &str,
    message: &ClientMessage,
) -> Result<ServerMessage, ConnectionError> {
    send_ws(stream, message).await?;
    loop {
        let response = next_ws(stream).await?;
        match &response {
            ServerMessage::Error { code, message, .. } => {
                return Err(response_error(code, message.clone()))
            }
            ServerMessage::DeviceRevoked { reason, .. } => {
                return Err(ConnectionError::DeviceRevoked(reason.clone()));
            }
            ServerMessage::CredentialsRevoked { reason, .. } => {
                return Err(ConnectionError::CredentialsRevoked(reason.clone()));
            }
            ServerMessage::Authenticated { request_id: id, .. }
            | ServerMessage::DeviceRegistered { request_id: id, .. }
            | ServerMessage::Events { request_id: id, .. }
            | ServerMessage::OperationSucceeded { request_id: id, .. }
                if id == request_id =>
            {
                return Ok(response);
            }
            _ => {}
        }
    }
}

async fn register_device<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    credentials: AuthCredentials,
) -> Result<WsStream, ConnectionError> {
    let current = endpoint(conn, server_id).await?;
    let (push_provider, push_token) = {
        let cfg = conn.state.config.read().await;
        (
            cfg.server.push_provider.clone(),
            cfg.server.push_token.clone(),
        )
    };
    let mut stream = open_ws(&current, "").await?;
    match next_ws(&mut stream).await? {
        ServerMessage::AuthRequired {
            method: ServerAuthMethod::Basic,
            ..
        } => {}
        _ => {
            return Err(ConnectionError::Other(
                "server did not require basic authentication".into(),
            ))
        }
    }
    let auth_request_id = uuid::Uuid::new_v4().to_string();
    let authenticated = request_ws(
        &mut stream,
        &auth_request_id,
        &ClientMessage::Authenticate {
            v: 1,
            request_id: auth_request_id.clone(),
            credentials,
        },
    )
    .await?;
    if !matches!(authenticated, ServerMessage::Authenticated { .. }) {
        return Err(ConnectionError::Other(
            "expected authenticated response".into(),
        ));
    }

    let register_request_id = uuid::Uuid::new_v4().to_string();
    let registered = request_ws(
        &mut stream,
        &register_request_id,
        &ClientMessage::RegisterDevice {
            v: 1,
            request_id: register_request_id.clone(),
            registration: RegisterDeviceRequest {
                device_id: (!current.device_id.is_empty()).then_some(current.device_id),
                platform: PLATFORM,
                push_provider: if push_token.is_empty() {
                    None
                } else {
                    serde_json::from_str(&format!("\"{push_provider}\"")).ok()
                },
                push_token: if push_token.is_empty() {
                    None
                } else {
                    Some(push_token)
                },
                name: None,
            },
        },
    )
    .await?;
    let registration = match registered {
        ServerMessage::DeviceRegistered { registration, .. } => registration,
        _ => {
            return Err(ConnectionError::Other(
                "expected device_registered response".into(),
            ))
        }
    };
    let RegisterDeviceResponse {
        device_id,
        ws_token,
        ws_token_expires_at,
        user,
    } = registration;
    if device_id.trim().is_empty() || ws_token.trim().is_empty() {
        return Err(ConnectionError::Other(
            "server returned an empty device credential".into(),
        ));
    }
    let expiry = chrono::DateTime::parse_from_rfc3339(&ws_token_expires_at)
        .map_err(|error| ConnectionError::Other(format!("invalid ws_token expiry: {error}")))?;
    if expiry <= chrono::Utc::now() {
        return Err(ConnectionError::Other(
            "server returned an expired ws_token".into(),
        ));
    }
    let updated = {
        let mut cfg = conn.state.config.write().await;
        let endpoint = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
            .ok_or_else(|| ConnectionError::Other("server configuration was removed".into()))?;
        endpoint.device_id = device_id;
        endpoint.ws_token = ws_token;
        endpoint.ws_token_expires_at = expiry.to_rfc3339();
        endpoint.username = user
            .as_ref()
            .map(|user| user.username.clone())
            .unwrap_or_default();
        endpoint.display_name = user.and_then(|user| user.display_name).unwrap_or_default();
        let endpoint = endpoint.clone();
        persistence::try_save(&conn.state.config_dir, &cfg).map_err(ConnectionError::Other)?;
        endpoint
    };
    refresh_status(conn, &updated).await;
    tracing::info!("registered device with alert server {}", updated.server_url);
    Ok(stream)
}

/// Queue a fresh push token on every registered server's WSS connection.
pub async fn upload_push_token<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    provider: String,
    token: String,
) -> Result<(), String> {
    if token.trim().is_empty() {
        return Err("push token is empty".into());
    }
    let conn = get_conn(&app)?;
    let endpoints = {
        let mut cfg = conn.state.config.write().await;
        cfg.server.push_provider = provider.clone();
        cfg.server.push_token = token.clone();
        persistence::save(&conn.state.config_dir, &cfg);
        cfg.server.endpoints.clone()
    };
    for endpoint in endpoints {
        if endpoint.device_id.is_empty() {
            continue;
        }
        let update = ClientMessage::UpdatePushToken {
            v: 1,
            request_id: uuid::Uuid::new_v4().to_string(),
            device_id: endpoint.device_id,
            push: UpdatePushTokenRequest {
                push_provider: serde_json::from_str(&format!("\"{provider}\""))
                    .unwrap_or(PushProvider::Unknown),
                push_token: token.clone(),
            },
        };
        conn.feedback_queues
            .lock()
            .await
            .entry(endpoint.id.clone())
            .or_default()
            .push_back(update);
        if let Some(wake) = conn.feedback_wake.lock().await.get(&endpoint.id) {
            let _ = wake.send(());
        }
    }
    Ok(())
}

/// Ingest an event arriving from any channel (WS live or back-fill).
async fn ingest<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    event: NotificationEvent,
) {
    {
        let mut event_servers = conn.event_servers.write().await;
        if event_servers.len() >= 2000 {
            event_servers.clear();
        }
        event_servers.insert(event.id.clone(), server_id.to_string());
    }
    {
        let mut all_seen = conn.seen_ids.lock().await;
        let seen = all_seen.entry(server_id.to_string()).or_default();
        if seen.contains(&event.id) {
            return;
        }
        if seen.len() > 1000 {
            seen.clear();
        }
        seen.insert(event.id.clone());
    }
    {
        let mut hist = conn.state.history.write().await;
        if hist.contains_id(&event.id) {
            return;
        }
        hist.push(event.clone());
    }
    {
        let mut watermarks = conn.last_server_ts.write().await;
        let ts = watermarks
            .entry(server_id.to_string())
            .or_insert(event.timestamp);
        if event.timestamp > *ts {
            *ts = event.timestamp;
        }
    }
    crate::todo::ingest::ingest_notification(&conn.app, &conn.state, &event, "websocket").await;
    let _ = conn.app.emit("notification", &event);

    if event.was_handled() {
        tracing::info!("Suppressing already handled notification: {}", event.id);
        return;
    }
    if event.is_expired_at(Local::now()) {
        tracing::info!("Suppressing expired notification: {}", event.id);
        return;
    }

    #[cfg(desktop)]
    {
        if let Err(error) = conn.state.notification_tx.send(event).await {
            tracing::warn!("failed to dispatch remote notification: {error}");
        }
    }

    #[cfg(not(desktop))]
    {
        let dnd = {
            let config = conn.state.config.read().await;
            crate::dnd::manager::is_effective(&config.dnd)
        };
        if dnd {
            tracing::info!("DND active, suppressing OS notification: {}", event.title);
            return;
        }
        #[cfg(target_os = "android")]
        {
            let (enabled, engine, volume) = {
                let cfg = conn.state.config.read().await;
                (
                    cfg.notification.tts_enabled,
                    cfg.notification.tts_engine.clone(),
                    cfg.notification.sound_volume,
                )
            };
            if enabled {
                crate::notifier::tts::speak(
                    &event.title,
                    &event.body,
                    engine,
                    &conn.state.config_dir,
                    volume,
                );
            }
        }

        let mut builder = conn
            .app
            .notification()
            .builder()
            .title(&event.title)
            .body(&event.body);
        if let Some(url) = &event.url {
            builder = builder.extra("url", url.clone());
        }
        if let Err(e) = builder.show() {
            tracing::warn!("failed to show OS notification: {e}");
        }
    }
}

async fn catch_up_message<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
) -> Result<ClientMessage, ConnectionError> {
    let endpoint = endpoint(conn, server_id).await?;
    let since = conn
        .last_server_ts
        .read()
        .await
        .get(server_id)
        .map(|timestamp| (*timestamp - chrono::Duration::seconds(1)).to_rfc3339());
    Ok(ClientMessage::CatchUp {
        v: 1,
        request_id: uuid::Uuid::new_v4().to_string(),
        device_id: endpoint.device_id,
        since,
    })
}

async fn discover_auth_method(endpoint: &ServerEndpoint) -> Result<ServerAuthMethod, String> {
    tracing::info!(
        "discovering alert server authentication: {}{WS_PATH}",
        endpoint.server_url
    );
    let mut stream = open_ws(endpoint, "")
        .await
        .map_err(ConnectionError::message)?;
    match next_ws(&mut stream)
        .await
        .map_err(ConnectionError::message)?
    {
        ServerMessage::AuthRequired { method, .. } => {
            let _ = stream.close(None).await;
            Ok(method)
        }
        _ => Err("server did not send auth_required before authentication".into()),
    }
}

async fn clear_device_credentials<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
) -> Result<(), String> {
    let mut config = conn.state.config.write().await;
    let endpoint = config
        .server
        .endpoints
        .iter_mut()
        .find(|endpoint| endpoint.id == server_id)
        .ok_or_else(|| "server configuration not found".to_string())?;
    endpoint.device_id.clear();
    endpoint.ws_token.clear();
    endpoint.ws_token_expires_at.clear();
    persistence::try_save(&conn.state.config_dir, &config)
}

async fn recover_authentication<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    reason: Option<AuthRequiredReason>,
) -> Result<(), String> {
    clear_device_credentials(conn, server_id).await?;
    let auth_method = ServerAuthMethod::Basic;
    save_discovered_auth(conn, server_id, auth_method).await?;
    let challenge = ServerAuthChallenge {
        server_id: server_id.to_string(),
        auth_method,
        reason,
    };
    let snapshot = {
        let mut statuses = conn.statuses.write().await;
        let Some(status) = statuses.get_mut(server_id) else {
            return Err("server configuration not found".into());
        };
        status.state = ConnState::Offline;
        status.last_error = Some("authentication required".into());
        status.auth_challenge = Some(challenge.clone());
        status.clone()
    };
    let _ = conn.app.emit("server-status", &snapshot);
    let _ = conn.app.emit("server-auth-required", &challenge);
    Ok(())
}

async fn apply_revocation<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    credentials: bool,
    reason: String,
) {
    let updated = {
        let mut cfg = conn.state.config.write().await;
        let Some(endpoint) = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        else {
            return;
        };
        endpoint.device_id.clear();
        endpoint.ws_token.clear();
        endpoint.ws_token_expires_at.clear();
        if credentials {
            endpoint.username.clear();
            endpoint.display_name.clear();
        }
        let endpoint = endpoint.clone();
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };
    refresh_status(conn, &updated).await;
    set_status(conn, server_id, ConnState::Offline, Some(reason)).await;
}

async fn run_connection<R: tauri::Runtime>(
    conn: MobileConn<R>,
    server_id: String,
    mut stop: tokio::sync::oneshot::Receiver<()>,
    mut registered_stream: Option<WsStream>,
) {
    let mut backoff = 1u64;
    loop {
        set_status(&conn, &server_id, ConnState::Connecting, None).await;
        let result = match registered_stream.take() {
            Some(stream) => run_session(&conn, &server_id, stream, &mut stop).await,
            None => connect_once(&conn, &server_id, &mut stop).await,
        };
        match result {
            Ok(()) => return,
            Err(ConnectionError::WsTokenExpired(reason)) => {
                let reason = reason.or(Some(AuthRequiredReason::TokenExpired));
                if let Err(error) = recover_authentication(&conn, &server_id, reason).await {
                    tracing::warn!("authentication discovery failed ({server_id}): {error}");
                    set_status(&conn, &server_id, ConnState::Offline, Some(error)).await;
                }
                return;
            }
            Err(ConnectionError::Unauthorized) => {
                if let Err(error) = recover_authentication(
                    &conn,
                    &server_id,
                    Some(AuthRequiredReason::Unauthorized),
                )
                .await
                {
                    tracing::warn!("authentication discovery failed ({server_id}): {error}");
                    set_status(&conn, &server_id, ConnState::Offline, Some(error)).await;
                }
                return;
            }
            Err(ConnectionError::DeviceRevoked(reason)) => {
                apply_revocation(&conn, &server_id, false, reason).await;
                return;
            }
            Err(ConnectionError::CredentialsRevoked(reason)) => {
                apply_revocation(&conn, &server_id, true, reason).await;
                return;
            }
            Err(ConnectionError::Other(error)) => {
                tracing::warn!("alert server connection ended ({server_id}): {error}");
                set_status(&conn, &server_id, ConnState::Offline, Some(error)).await;
            }
        }
        tokio::select! {
            _ = &mut stop => {
                return;
            }
            _ = tokio::time::sleep(Duration::from_secs(backoff)) => {}
        }
        backoff = (backoff * 2).min(MAX_BACKOFF_SECS);
    }
}

async fn flush_feedback<S>(
    conn: &MobileConn<impl tauri::Runtime>,
    server_id: &str,
    write: &mut S,
    supported: bool,
) -> Result<(), String>
where
    S: futures_util::Sink<
            tokio_tungstenite::tungstenite::Message,
            Error = tokio_tungstenite::tungstenite::Error,
        > + Unpin,
{
    loop {
        let feedback = {
            let mut queues = conn.feedback_queues.lock().await;
            queues
                .entry(server_id.to_string())
                .or_default()
                .front()
                .cloned()
        };
        let Some(feedback) = feedback else {
            return Ok(());
        };
        if !supported && matches!(feedback, ClientMessage::NotificationFeedback { .. }) {
            return Ok(());
        }
        let text = serde_json::to_string(&feedback).map_err(|error| error.to_string())?;
        write
            .send(tokio_tungstenite::tungstenite::Message::Text(text.into()))
            .await
            .map_err(|error| format!("ws feedback send failed: {error}"))?;
        conn.feedback_queues
            .lock()
            .await
            .entry(server_id.to_string())
            .or_default()
            .pop_front();
    }
}

async fn connect_once<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    stop: &mut tokio::sync::oneshot::Receiver<()>,
) -> Result<(), ConnectionError> {
    let endpoint = endpoint(conn, server_id).await?;
    if endpoint.ws_token.is_empty() {
        return Err("device not registered (no ws_token)".into());
    }
    tracing::info!(
        "connecting to alert server: {}{WS_PATH}",
        endpoint.server_url
    );
    let stream = open_ws(&endpoint, &endpoint.ws_token).await?;
    run_session(conn, server_id, stream, stop).await
}

async fn run_session<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    stream: WsStream,
    stop: &mut tokio::sync::oneshot::Receiver<()>,
) -> Result<(), ConnectionError> {
    let (mut write, mut read) = stream.split();
    let (feedback_wake, mut feedback_rx) = tokio::sync::mpsc::unbounded_channel();
    conn.feedback_wake
        .lock()
        .await
        .insert(server_id.to_string(), feedback_wake);
    let mut server_supports_feedback = false;

    loop {
        let next = tokio::select! {
            biased;
            _ = &mut *stop => return Ok(()),
            Some(_) = feedback_rx.recv() => {
                flush_feedback(&conn, server_id, &mut write, server_supports_feedback).await?;
                continue;
            }
            msg = tokio::time::timeout(Duration::from_secs(READ_TIMEOUT_SECS), read.next()) => msg,
        };
        let msg = match next {
            Ok(Some(Ok(msg))) => msg,
            Ok(Some(Err(e))) => return Err(format!("ws error: {e}").into()),
            Ok(None) => return Err("ws closed by server".into()),
            Err(_) => return Err("ws read timeout (no pings)".into()),
        };

        match msg {
            tokio_tungstenite::tungstenite::Message::Text(text) => {
                let parsed: ServerMessage =
                    serde_json::from_str(&text).map_err(|e| format!("bad server message: {e}"))?;
                match parsed {
                    ServerMessage::AuthRequired { reason, .. } => {
                        return Err(ConnectionError::WsTokenExpired(reason));
                    }
                    ServerMessage::Hello {
                        missed_events,
                        server_time,
                        capabilities,
                        ..
                    } => {
                        server_supports_feedback = capabilities
                            .iter()
                            .any(|capability| capability == CAP_NOTIFICATION_FEEDBACK);
                        tracing::info!(
                            "server hello at {server_time}, missed={missed_events}, capabilities={capabilities:?}"
                        );
                        let hello = ClientMessage::Hello {
                            v: 1,
                            platform: PLATFORM,
                            app_version: env!("CARGO_PKG_VERSION").to_string(),
                            capabilities: CLIENT_CAPABILITIES
                                .iter()
                                .map(|capability| capability.to_string())
                                .collect(),
                        };
                        write
                            .send(tokio_tungstenite::tungstenite::Message::Text(
                                serde_json::to_string(&hello)
                                    .map_err(|error| error.to_string())?
                                    .into(),
                            ))
                            .await
                            .map_err(|error| {
                                ConnectionError::Other(format!("ws hello failed: {error}"))
                            })?;
                        set_status(conn, server_id, ConnState::Online, None).await;
                        flush_feedback(&conn, server_id, &mut write, server_supports_feedback)
                            .await?;
                        if missed_events > 0 {
                            let catch_up = catch_up_message(conn, server_id).await?;
                            write
                                .send(tokio_tungstenite::tungstenite::Message::Text(
                                    serde_json::to_string(&catch_up)
                                        .map_err(|error| error.to_string())?
                                        .into(),
                                ))
                                .await
                                .map_err(|error| {
                                    ConnectionError::Other(format!("ws catch-up failed: {error}"))
                                })?;
                        }
                    }
                    ServerMessage::Events { events, .. } => {
                        for event in events {
                            ingest(conn, server_id, event).await;
                        }
                    }
                    ServerMessage::Error { code, message, .. } => {
                        return Err(response_error(&code, message));
                    }
                    ServerMessage::DeviceRevoked { reason, .. } => {
                        return Err(ConnectionError::DeviceRevoked(reason));
                    }
                    ServerMessage::CredentialsRevoked { reason, .. } => {
                        return Err(ConnectionError::CredentialsRevoked(reason));
                    }
                    ServerMessage::Authenticated { .. }
                    | ServerMessage::DeviceRegistered { .. }
                    | ServerMessage::OperationSucceeded { .. } => {}
                    ServerMessage::Notification { event, .. } => {
                        let id = event.id.clone();
                        ingest(conn, server_id, event).await;
                        let ack = ClientMessage::Ack {
                            v: 1,
                            ids: vec![id],
                        };
                        let _ = write
                            .send(tokio_tungstenite::tungstenite::Message::Text(
                                serde_json::to_string(&ack).unwrap_or_default().into(),
                            ))
                            .await;
                    }
                    ServerMessage::WsTokenRotated {
                        rotation_id,
                        ws_token,
                        expires_at,
                        old_token_grace_seconds,
                        ..
                    } => {
                        if rotation_id.trim().is_empty() || ws_token.trim().is_empty() {
                            tracing::warn!(
                                "ignoring ws_token rotation with an empty rotation ID or token"
                            );
                            continue;
                        }
                        if let Err(error) =
                            apply_ws_token_rotation(&conn.state, &server_id, ws_token, expires_at)
                                .await
                        {
                            tracing::warn!(
                                "ws_token rotation was not persisted for {server_id}: {error}"
                            );
                            continue;
                        }
                        let ack = ClientMessage::WsTokenRotationAck {
                            v: 1,
                            rotation_id: rotation_id.clone(),
                        };
                        write
                            .send(tokio_tungstenite::tungstenite::Message::Text(
                                serde_json::to_string(&ack)
                                    .map_err(|error| error.to_string())?
                                    .into(),
                            ))
                            .await
                            .map_err(|error| format!("ws_token rotation ack failed: {error}"))?;
                        tracing::info!(
                            rotation_id,
                            old_token_grace_seconds,
                            "ws_token rotated and persisted"
                        );
                    }
                    ServerMessage::Ping { ts, .. } => {
                        let pong = ClientMessage::Pong { v: 1, ts };
                        write
                            .send(tokio_tungstenite::tungstenite::Message::Text(
                                serde_json::to_string(&pong).unwrap_or_default().into(),
                            ))
                            .await
                            .map_err(|e| format!("ws send failed: {e}"))?;
                    }
                }
            }
            tokio_tungstenite::tungstenite::Message::Close(_) => {
                return Err("ws close frame received".into());
            }
            _ => {}
        }
    }
}

/// Start or restart one server connection without affecting other servers.
async fn connect<R: tauri::Runtime>(conn: &MobileConn<R>, server_id: &str) {
    let endpoint = match endpoint(conn, server_id).await {
        Ok(endpoint) => endpoint,
        Err(_) => return,
    };
    if endpoint.server_url.is_empty()
        || endpoint.device_id.is_empty()
        || endpoint.ws_token.is_empty()
    {
        set_status(conn, server_id, ConnState::Offline, None).await;
        return;
    }
    if let Err(error) = ws_url(&endpoint.server_url, &endpoint.ws_token) {
        set_status(conn, server_id, ConnState::Offline, Some(error)).await;
        return;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut guards = conn.stop_txs.lock().await;
        if let Some(old) = guards.remove(server_id) {
            let _ = old.send(());
        }
        guards.insert(server_id.to_string(), tx);
    }
    tauri::async_runtime::spawn(run_connection(
        conn.clone(),
        server_id.to_string(),
        rx,
        None,
    ));
}

async fn connect_all<R: tauri::Runtime>(conn: &MobileConn<R>) {
    let server_ids = conn
        .state
        .config
        .read()
        .await
        .server
        .endpoints
        .iter()
        .filter(|endpoint| !endpoint.device_id.is_empty() && !endpoint.ws_token.is_empty())
        .map(|endpoint| endpoint.id.clone())
        .collect::<Vec<_>>();
    for server_id in server_ids {
        connect(conn, &server_id).await;
    }
}

async fn disconnect<R: tauri::Runtime>(conn: &MobileConn<R>, server_id: &str) {
    if let Some(tx) = conn.stop_txs.lock().await.remove(server_id) {
        let _ = tx.send(());
    }
}

/// Called from `RunEvent::Resumed` on mobile: reconnect all registered servers.
#[cfg(mobile)]
pub fn on_resumed<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let auto = match get_conn(&handle) {
            Ok(conn) => conn.state.config.read().await.server.auto_connect,
            Err(_) => false,
        };
        if auto {
            if let Ok(conn) = get_conn(&handle) {
                connect_all(&conn).await;
            }
        }
    });
}

async fn save_discovered_auth<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    auth_method: ServerAuthMethod,
) -> Result<(), String> {
    let updated = {
        let mut cfg = conn.state.config.write().await;
        let Some(endpoint) = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        else {
            return Err("server configuration not found".into());
        };
        endpoint.auth_method = auth_method;
        let endpoint = endpoint.clone();
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };
    refresh_status(conn, &updated).await;
    Ok(())
}

async fn unregister_over_ws(endpoint: &ServerEndpoint) -> Result<(), ConnectionError> {
    if endpoint.device_id.is_empty() || endpoint.ws_token.is_empty() {
        return Ok(());
    }
    let mut stream = open_ws(endpoint, &endpoint.ws_token).await?;
    let request_id = uuid::Uuid::new_v4().to_string();
    let response = request_ws(
        &mut stream,
        &request_id,
        &ClientMessage::UnregisterDevice {
            v: 1,
            request_id: request_id.clone(),
            device_id: endpoint.device_id.clone(),
        },
    )
    .await?;
    if !matches!(response, ServerMessage::OperationSucceeded { .. }) {
        return Err(ConnectionError::Other(
            "expected operation_succeeded".into(),
        ));
    }
    let _ = stream.close(None).await;
    Ok(())
}

// --- Tauri commands ---

#[tauri::command]
pub async fn mobile_server_status<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<ServerStatus>, String> {
    let conn = get_conn(&app)?;
    let endpoints = conn.state.config.read().await.server.endpoints.clone();
    let statuses = conn.statuses.read().await;
    Ok(endpoints
        .iter()
        .map(|endpoint| {
            let mut status = statuses
                .get(&endpoint.id)
                .cloned()
                .unwrap_or_else(|| ServerStatus::from_endpoint(endpoint));
            status.server_url = endpoint.server_url.clone();
            status.device_id = endpoint.device_id.clone();
            status.username = endpoint.username.clone();
            status.display_name = endpoint.display_name.clone();
            status
        })
        .collect())
}

#[tauri::command]
pub async fn mobile_server_add<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_url: String,
    ca_pem: Option<String>,
    ca_name: Option<String>,
    certificate_path: Option<String>,
) -> Result<ServerAuthChallenge, String> {
    let conn = get_conn(&app)?;
    let server_url = normalize_server_url(&server_url)?;
    let ca_pem = ca_pem.filter(|pem| !pem.trim().is_empty());
    let certificate_path = certificate_path.filter(|path| !path.trim().is_empty());
    let (tls_ca_pem, tls_ca_name) = match (ca_pem, certificate_path) {
        (Some(_), Some(_)) => {
            return Err("provide either CA PEM text or a certificate file, not both".into());
        }
        (Some(pem), None) => validate_ca_certificate(
            pem,
            ca_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Pasted CA certificate".into()),
        )?,
        (None, Some(path)) => read_ca_certificate(&path)?,
        (None, None) => (String::new(), String::new()),
    };
    let server_id = uuid::Uuid::new_v4().to_string();
    let endpoint = {
        let mut cfg = conn.state.config.write().await;
        if cfg
            .server
            .endpoints
            .iter()
            .any(|endpoint| endpoint.server_url == server_url)
        {
            return Err("this server has already been added".into());
        }
        let endpoint = ServerEndpoint {
            id: server_id.clone(),
            server_url,
            tls_ca_pem,
            tls_ca_name,
            ..ServerEndpoint::default()
        };
        cfg.server.endpoints.push(endpoint.clone());
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };
    refresh_status(&conn, &endpoint).await;
    set_status(&conn, &server_id, ConnState::Connecting, None).await;
    match discover_auth_method(&endpoint).await {
        Ok(auth_method) => {
            save_discovered_auth(&conn, &server_id, auth_method).await?;
            set_status(&conn, &server_id, ConnState::Offline, None).await;
            Ok(ServerAuthChallenge {
                server_id,
                auth_method,
                reason: None,
            })
        }
        Err(error) => {
            set_status(&conn, &server_id, ConnState::Offline, Some(error.clone())).await;
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn mobile_server_update_url<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
    server_url: String,
) -> Result<ServerAuthChallenge, String> {
    let conn = get_conn(&app)?;
    let server_url = normalize_server_url(&server_url)?;
    {
        let cfg = conn.state.config.read().await;
        if !cfg
            .server
            .endpoints
            .iter()
            .any(|endpoint| endpoint.id == server_id)
        {
            return Err("server configuration not found".into());
        }
        if cfg
            .server
            .endpoints
            .iter()
            .any(|endpoint| endpoint.id != server_id && endpoint.server_url == server_url)
        {
            return Err("this server has already been added".into());
        }
    }

    disconnect(&conn, &server_id).await;
    let endpoint = {
        let mut cfg = conn.state.config.write().await;
        let Some(endpoint) = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        else {
            return Err("server configuration not found".into());
        };
        endpoint.server_url = server_url;
        endpoint.device_id.clear();
        endpoint.ws_token.clear();
        endpoint.ws_token_expires_at.clear();
        endpoint.username.clear();
        endpoint.display_name.clear();
        let endpoint = endpoint.clone();
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };

    refresh_status(&conn, &endpoint).await;
    set_status(&conn, &server_id, ConnState::Connecting, None).await;
    match discover_auth_method(&endpoint).await {
        Ok(auth_method) => {
            save_discovered_auth(&conn, &server_id, auth_method).await?;
            set_status(&conn, &server_id, ConnState::Offline, None).await;
            Ok(ServerAuthChallenge {
                server_id,
                auth_method,
                reason: None,
            })
        }
        Err(error) => {
            set_status(&conn, &server_id, ConnState::Offline, Some(error.clone())).await;
            Err(error)
        }
    }
}

async fn update_server_certificate<R: tauri::Runtime>(
    conn: &MobileConn<R>,
    server_id: &str,
    tls_ca_pem: String,
    tls_ca_name: String,
) -> Result<(), String> {
    disconnect(conn, server_id).await;
    let updated = {
        let mut cfg = conn.state.config.write().await;
        let Some(endpoint) = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        else {
            return Err("server configuration not found".into());
        };
        endpoint.tls_ca_pem = tls_ca_pem;
        endpoint.tls_ca_name = tls_ca_name;
        let endpoint = endpoint.clone();
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };
    refresh_status(conn, &updated).await;
    set_status(conn, server_id, ConnState::Offline, None).await;
    Ok(())
}

fn validate_ca_certificate(pem: String, name: String) -> Result<(String, String), String> {
    if pem.len() > 1024 * 1024 {
        return Err("certificate is too large (maximum 1 MiB)".into());
    }
    let probe = ServerEndpoint {
        tls_ca_pem: pem.clone(),
        ..ServerEndpoint::default()
    };
    http_client(&probe)?;
    websocket_connector(&probe)?;
    Ok((pem, name))
}

fn read_ca_certificate(certificate_path: &str) -> Result<(String, String), String> {
    let path = std::path::PathBuf::from(certificate_path);
    let metadata = std::fs::metadata(&path)
        .map_err(|error| format!("failed to read certificate file: {error}"))?;
    if metadata.len() > 1024 * 1024 {
        return Err("certificate file is too large (maximum 1 MiB)".into());
    }
    let pem = std::fs::read_to_string(&path)
        .map_err(|error| format!("certificate must be a UTF-8 PEM file: {error}"))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "CA certificate".into());
    validate_ca_certificate(pem, name)
}

#[tauri::command]
pub async fn mobile_server_set_certificate<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
    certificate_path: String,
) -> Result<(), String> {
    let conn = get_conn(&app)?;
    let (pem, name) = read_ca_certificate(&certificate_path)?;
    update_server_certificate(&conn, &server_id, pem, name).await
}

#[tauri::command]
pub async fn mobile_server_clear_certificate<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
) -> Result<(), String> {
    let conn = get_conn(&app)?;
    update_server_certificate(&conn, &server_id, String::new(), String::new()).await
}

#[tauri::command]
pub async fn mobile_server_register<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
    username: String,
    password: String,
) -> Result<(), String> {
    let conn = get_conn(&app)?;
    endpoint(&conn, &server_id).await?;
    disconnect(&conn, &server_id).await;
    if username.trim().is_empty() || password.is_empty() {
        return Err("username and password are required".into());
    }
    let credentials = AuthCredentials::Basic {
        username: username.trim().to_string(),
        password,
    };
    let updated = {
        let mut cfg = conn.state.config.write().await;
        let Some(endpoint) = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        else {
            return Err("server configuration not found".into());
        };
        endpoint.auth_method = ServerAuthMethod::Basic;
        let endpoint = endpoint.clone();
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };
    refresh_status(&conn, &updated).await;
    let stream = match register_device(&conn, &server_id, credentials).await {
        Ok(stream) => stream,
        Err(error @ (ConnectionError::Unauthorized | ConnectionError::WsTokenExpired(_))) => {
            let reason = match &error {
                ConnectionError::WsTokenExpired(reason) => {
                    reason.or(Some(AuthRequiredReason::TokenExpired))
                }
                _ => Some(AuthRequiredReason::Unauthorized),
            };
            let message = error.message();
            if let Err(recovery_error) = recover_authentication(&conn, &server_id, reason).await {
                return Err(recovery_error);
            }
            return Err(message);
        }
        Err(error) => return Err(error.message()),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    conn.stop_txs.lock().await.insert(server_id.clone(), tx);
    tauri::async_runtime::spawn(run_connection(conn, server_id, rx, Some(stream)));
    Ok(())
}

#[tauri::command]
pub async fn mobile_server_connect<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
    reauthenticate: Option<bool>,
) -> Result<Option<ServerAuthMethod>, String> {
    let conn = get_conn(&app)?;
    let endpoint = endpoint(&conn, &server_id).await?;
    if !reauthenticate.unwrap_or(false)
        && !endpoint.device_id.is_empty()
        && !endpoint.ws_token.is_empty()
    {
        connect(&conn, &server_id).await;
        return Ok(None);
    }
    if reauthenticate.unwrap_or(false) {
        disconnect(&conn, &server_id).await;
    }

    set_status(&conn, &server_id, ConnState::Connecting, None).await;
    match discover_auth_method(&endpoint).await {
        Ok(auth_method) => {
            save_discovered_auth(&conn, &server_id, auth_method).await?;
            set_status(&conn, &server_id, ConnState::Offline, None).await;
            Ok(Some(auth_method))
        }
        Err(error) => {
            set_status(&conn, &server_id, ConnState::Offline, Some(error.clone())).await;
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn mobile_server_disconnect<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
) -> Result<(), String> {
    let conn = get_conn(&app)?;
    disconnect(&conn, &server_id).await;
    set_status(&conn, &server_id, ConnState::Offline, None).await;
    Ok(())
}

/// Unregister the device remotely when possible, then remove this server and
/// all of its credentials locally. Other server connections remain untouched.
#[tauri::command]
pub async fn mobile_server_unregister<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    server_id: String,
) -> Result<(), String> {
    let conn = get_conn(&app)?;
    disconnect(&conn, &server_id).await;
    let endpoint = endpoint(&conn, &server_id).await?;
    {
        let mut cfg = conn.state.config.write().await;
        cfg.server
            .endpoints
            .retain(|endpoint| endpoint.id != server_id);
        persistence::save(&conn.state.config_dir, &cfg);
    }
    conn.statuses.write().await.remove(&server_id);
    conn.seen_ids.lock().await.remove(&server_id);
    conn.event_servers
        .write()
        .await
        .retain(|_, owner| owner != &server_id);
    conn.feedback_queues.lock().await.remove(&server_id);
    conn.feedback_wake.lock().await.remove(&server_id);
    conn.last_server_ts.write().await.remove(&server_id);
    let _ = conn.app.emit("server-removed", &server_id);
    if let Err(error) = unregister_over_ws(&endpoint).await {
        tracing::warn!("device unregister request failed: {}", error.message());
    }
    Ok(())
}

#[tauri::command]
pub async fn mobile_push_token_update<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    provider: Option<String>,
    token: String,
) -> Result<(), String> {
    upload_push_token(app, provider.unwrap_or_else(|| "firebase".into()), token).await
}

#[cfg(test)]
mod tests;
