use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use base64::Engine as _;
use dn_core::{
    NotificationSource, RegisterDeviceResponse, ServerAuthMethod, ServerMessage, Severity, UserInfo,
};
use tokio::sync::RwLock;

use super::*;
use crate::config::schema::AppConfig;
use crate::history::store::NotificationHistory;
use crate::timer::engine::TimerState;
use crate::todo::store::TodoStore;

#[test]
fn platform_matches_the_host_operating_system() {
    #[cfg(target_os = "android")]
    assert_eq!(PLATFORM, Platform::Android);
    #[cfg(target_os = "ios")]
    assert_eq!(PLATFORM, Platform::Ios);
    #[cfg(target_os = "windows")]
    assert_eq!(PLATFORM, Platform::Windows);
    #[cfg(target_os = "macos")]
    assert_eq!(PLATFORM, Platform::Macos);
    #[cfg(target_os = "linux")]
    assert_eq!(PLATFORM, Platform::Linux);
}

#[test]
fn server_urls_normalize_without_changing_credentials() {
    assert_eq!(
        normalize_server_url(" https://alert.example.com/ ").unwrap(),
        "wss://alert.example.com"
    );
    assert_eq!(
        ws_url("wss://alert.example.com", "a token").unwrap(),
        "wss://alert.example.com/api/v1/ws?token=a+token"
    );
    assert!(normalize_server_url("http://alert.example.com").is_err());
    assert!(normalize_server_url("ws://alert.example.com").is_err());
    assert!(normalize_server_url("ftp://alert.example.com").is_err());
}

struct TestServer {
    url: String,
    ca_pem: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn test_ws(
    State(auth_method): State<ServerAuthMethod>,
    Query(query): Query<HashMap<String, String>>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let registered = query.contains_key("token");
    upgrade.on_upgrade(move |mut socket| async move {
        let message = if registered {
            ServerMessage::Hello {
                v: 1,
                server_time: chrono::Utc::now().to_rfc3339(),
                missed_events: 0,
                capabilities: Vec::new(),
            }
        } else {
            ServerMessage::AuthRequired {
                v: 1,
                method: auth_method,
                reason: None,
            }
        };
        if socket
            .send(Message::Text(
                serde_json::to_string(&message).unwrap().into(),
            ))
            .await
            .is_err()
        {
            return;
        }
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let Ok(message) = serde_json::from_str::<ClientMessage>(&text) else {
                continue;
            };
            let responses = match message {
                ClientMessage::Authenticate { request_id, .. } => {
                    vec![ServerMessage::Authenticated { v: 1, request_id }]
                }
                ClientMessage::RegisterDevice { request_id, .. } => {
                    let name = "basic";
                    vec![
                        ServerMessage::DeviceRegistered {
                            v: 1,
                            request_id,
                            registration: RegisterDeviceResponse {
                                device_id: format!("{name}-device"),
                                ws_token: format!("{name}-ws-token"),
                                ws_token_expires_at: (chrono::Utc::now()
                                    + chrono::Duration::hours(1))
                                .to_rfc3339(),
                                user: Some(UserInfo {
                                    username: format!("{name}-user"),
                                    display_name: Some(format!("{name} display")),
                                }),
                            },
                        },
                        ServerMessage::Hello {
                            v: 1,
                            server_time: chrono::Utc::now().to_rfc3339(),
                            missed_events: 0,
                            capabilities: Vec::new(),
                        },
                    ]
                }
                ClientMessage::CatchUp { request_id, .. } => vec![ServerMessage::Events {
                    v: 1,
                    request_id,
                    events: Vec::new(),
                }],
                ClientMessage::UpdatePushToken { request_id, .. }
                | ClientMessage::UnregisterDevice { request_id, .. } => {
                    vec![ServerMessage::OperationSucceeded { v: 1, request_id }]
                }
                _ => Vec::new(),
            };
            for response in responses {
                if socket
                    .send(Message::Text(
                        serde_json::to_string(&response).unwrap().into(),
                    ))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    })
}

fn test_router(auth_method: ServerAuthMethod) -> Router {
    Router::new()
        .route("/api/v1/ws", get(test_ws))
        .with_state(auth_method)
}

fn spawn_tls_router_at(
    app: Router,
    address: std::net::SocketAddr,
    certificate_pem: &str,
    key_pem: &str,
    ca_pem: String,
) -> TestServer {
    let certificates =
        rustls_pemfile::certs(&mut std::io::BufReader::new(certificate_pem.as_bytes()))
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
    let key = rustls_pemfile::private_key(&mut std::io::BufReader::new(key_pem.as_bytes()))
        .unwrap()
        .unwrap();
    let tls_config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certificates, key)
        .unwrap();
    let tls_config = axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(tls_config));
    let task = tokio::spawn(async move {
        axum_server::bind_rustls(address, tls_config)
            .serve(app.into_make_service())
            .await
            .unwrap();
    });
    TestServer {
        url: format!("wss://localhost:{}", address.port()),
        ca_pem,
        task,
    }
}

fn spawn_tls_router(app: Router) -> TestServer {
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    spawn_tls_router_at(
        app,
        std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        &certified.cert.pem(),
        &certified.key_pair.serialize_pem(),
        certified.cert.pem(),
    )
}

async fn spawn_server(auth_method: ServerAuthMethod) -> TestServer {
    spawn_tls_router(test_router(auth_method))
}

#[derive(Clone, Default)]
struct FeedbackServerState {
    received: Arc<Mutex<Vec<ClientMessage>>>,
}

async fn feedback_ws(
    State(state): State<FeedbackServerState>,
    Query(query): Query<HashMap<String, String>>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let registered = query.contains_key("token");
    upgrade.on_upgrade(move |mut socket| async move {
        let message = if registered {
            ServerMessage::Hello {
                v: 1,
                server_time: chrono::Utc::now().to_rfc3339(),
                missed_events: 0,
                capabilities: CLIENT_CAPABILITIES
                    .iter()
                    .map(|value| value.to_string())
                    .collect(),
            }
        } else {
            ServerMessage::AuthRequired {
                v: 1,
                method: ServerAuthMethod::Basic,
                reason: None,
            }
        };
        if socket
            .send(Message::Text(
                serde_json::to_string(&message).unwrap().into(),
            ))
            .await
            .is_err()
        {
            return;
        }
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let Ok(message) = serde_json::from_str::<ClientMessage>(&text) else {
                continue;
            };
            state.received.lock().await.push(message.clone());
            let responses = match message {
                ClientMessage::Authenticate { request_id, .. } => {
                    vec![ServerMessage::Authenticated { v: 1, request_id }]
                }
                ClientMessage::RegisterDevice { request_id, .. } => {
                    vec![
                        ServerMessage::DeviceRegistered {
                            v: 1,
                            request_id,
                            registration: RegisterDeviceResponse {
                                device_id: "token-device".into(),
                                ws_token: "token-ws-token".into(),
                                ws_token_expires_at: (chrono::Utc::now()
                                    + chrono::Duration::hours(1))
                                .to_rfc3339(),
                                user: None,
                            },
                        },
                        ServerMessage::Hello {
                            v: 1,
                            server_time: chrono::Utc::now().to_rfc3339(),
                            missed_events: 0,
                            capabilities: CLIENT_CAPABILITIES
                                .iter()
                                .map(|value| value.to_string())
                                .collect(),
                        },
                    ]
                }
                ClientMessage::CatchUp { request_id, .. } => vec![ServerMessage::Events {
                    v: 1,
                    request_id,
                    events: Vec::new(),
                }],
                ClientMessage::UpdatePushToken { request_id, .. }
                | ClientMessage::UnregisterDevice { request_id, .. } => {
                    vec![ServerMessage::OperationSucceeded { v: 1, request_id }]
                }
                _ => Vec::new(),
            };
            for response in responses {
                if socket
                    .send(Message::Text(
                        serde_json::to_string(&response).unwrap().into(),
                    ))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    })
}

async fn spawn_feedback_server() -> (TestServer, Arc<Mutex<Vec<ClientMessage>>>) {
    let state = FeedbackServerState::default();
    let received = state.received.clone();
    let app = Router::new()
        .route("/api/v1/ws", get(feedback_ws))
        .with_state(state);
    (spawn_tls_router(app), received)
}

#[derive(Clone)]
struct RotationServerState {
    outgoing: Arc<Vec<ServerMessage>>,
    received: Arc<Mutex<Vec<ClientMessage>>>,
}

async fn rotation_ws(
    State(state): State<RotationServerState>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |mut socket| async move {
        let hello = ServerMessage::Hello {
            v: 1,
            server_time: chrono::Utc::now().to_rfc3339(),
            missed_events: 0,
            capabilities: Vec::new(),
        };
        if socket
            .send(Message::Text(serde_json::to_string(&hello).unwrap().into()))
            .await
            .is_err()
        {
            return;
        }
        for message in state.outgoing.iter() {
            if socket
                .send(Message::Text(
                    serde_json::to_string(message).unwrap().into(),
                ))
                .await
                .is_err()
            {
                return;
            }
        }
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            if let Ok(message) = serde_json::from_str::<ClientMessage>(&text) {
                state.received.lock().await.push(message);
            }
        }
    })
}

async fn spawn_rotation_server(
    outgoing: Vec<ServerMessage>,
) -> (TestServer, Arc<Mutex<Vec<ClientMessage>>>) {
    let state = RotationServerState {
        outgoing: Arc::new(outgoing),
        received: Arc::new(Mutex::new(Vec::new())),
    };
    let received = state.received.clone();
    let app = Router::new()
        .route("/api/v1/ws", get(rotation_ws))
        .with_state(state);
    (spawn_tls_router(app), received)
}

fn rotated(rotation_id: &str, token: &str, expires_at: String) -> ServerMessage {
    ServerMessage::WsTokenRotated {
        v: 1,
        rotation_id: rotation_id.into(),
        ws_token: token.into(),
        expires_at,
        old_token_grace_seconds: 30,
    }
}

fn rotation_endpoint(server: &TestServer) -> crate::config::schema::ServerEndpoint {
    crate::config::schema::ServerEndpoint {
        id: "server".into(),
        server_url: server.url.clone(),
        device_id: "device".into(),
        ws_token: "old-ws-token".into(),
        ws_token_expires_at: (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339(),
        tls_ca_pem: server.ca_pem.clone(),
        ..Default::default()
    }
}

#[derive(Clone, Default)]
struct LogCapture(Arc<std::sync::Mutex<Vec<u8>>>);

struct LogWriter(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogWriter(self.0.clone())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ws_token_rotation_persists_acknowledges_duplicates_and_rejects_invalid_messages() {
    let config_dir = std::env::current_dir()
        .unwrap()
        .join("target/test-temp")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&config_dir).unwrap();
    let future = || (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
    let expired = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
    let duplicate_expiry = future();
    let (server, received) = spawn_rotation_server(vec![
        rotated("rotation-1", "new-ws-token", duplicate_expiry.clone()),
        rotated("rotation-1", "new-ws-token", duplicate_expiry),
        rotated("empty-token", "", future()),
        rotated("", "ignored-ws-token", future()),
        rotated("expired", "expired-ws-token", expired),
        rotated("bad-time", "bad-time-ws-token", "not-a-time".into()),
        rotated("rotation-2", "final-ws-token", future()),
    ])
    .await;
    let state = test_state(&config_dir);
    state
        .config
        .write()
        .await
        .server
        .endpoints
        .push(rotation_endpoint(&server));
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let conn = get_conn(&app.handle()).unwrap();
    let current_endpoint = endpoint(&conn, "server").await.unwrap();
    let stream = open_ws(&current_endpoint, &current_endpoint.ws_token)
        .await
        .unwrap();
    let (_stop_tx, mut stop) = tokio::sync::oneshot::channel();
    let logs = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(logs.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, || async {
        let _ = tokio::time::timeout(
            Duration::from_millis(750),
            run_session(&conn, "server", stream, &mut stop),
        )
        .await;
    })
    .await;

    let endpoint = endpoint(&conn, "server").await.unwrap();
    assert_eq!(endpoint.ws_token, "final-ws-token");
    let persisted: AppConfig =
        toml::from_str(&std::fs::read_to_string(config_dir.join("config.toml")).unwrap()).unwrap();
    assert_eq!(persisted.server.endpoints[0].ws_token, "final-ws-token");
    let acknowledgements = received
        .lock()
        .await
        .iter()
        .filter_map(|message| match message {
            ClientMessage::WsTokenRotationAck { rotation_id, .. } => Some(rotation_id.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(acknowledgements, ["rotation-1", "rotation-1", "rotation-2"]);
    let logs = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    for token in [
        "old-ws-token",
        "new-ws-token",
        "final-ws-token",
        "ignored-ws-token",
        "expired-ws-token",
        "bad-time-ws-token",
    ] {
        assert!(!logs.contains(token));
    }

    drop(conn);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(config_dir).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_ws_token_persistence_does_not_ack_or_replace_credentials() {
    let config_dir = std::env::current_dir()
        .unwrap()
        .join("target/test-temp")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&config_dir).unwrap();
    let (server, received) = spawn_rotation_server(vec![rotated(
        "rotation-1",
        "new-ws-token",
        (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339(),
    )])
    .await;
    let mut state = test_state(&config_dir);
    state.config_dir = config_dir.join("missing");
    state
        .config
        .write()
        .await
        .server
        .endpoints
        .push(rotation_endpoint(&server));
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let conn = get_conn(&app.handle()).unwrap();
    let current_endpoint = endpoint(&conn, "server").await.unwrap();
    let stream = open_ws(&current_endpoint, &current_endpoint.ws_token)
        .await
        .unwrap();
    drop(current_endpoint);
    let (_stop_tx, mut stop) = tokio::sync::oneshot::channel();
    let _ = tokio::time::timeout(
        Duration::from_millis(500),
        run_session(&conn, "server", stream, &mut stop),
    )
    .await;

    let endpoint = endpoint(&conn, "server").await.unwrap();
    assert_eq!(endpoint.ws_token, "old-ws-token");
    assert!(received
        .lock()
        .await
        .iter()
        .all(|message| !matches!(message, ClientMessage::WsTokenRotationAck { .. })));

    drop(conn);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(config_dir).ok();
}

struct ExpiryServerState {
    reject_first_ws: bool,
    reject_registration: bool,
    reject_backfill: bool,
    ws_attempts: AtomicUsize,
    registration_attempts: AtomicUsize,
}

async fn expiry_ws(
    State(state): State<Arc<ExpiryServerState>>,
    Query(query): Query<HashMap<String, String>>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let authenticated = query.contains_key("token");
    if authenticated
        && state.reject_first_ws
        && state.ws_attempts.fetch_add(1, Ordering::SeqCst) == 0
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade
        .on_upgrade(move |mut socket| async move {
            let message = if authenticated {
                ServerMessage::Hello {
                    v: 1,
                    server_time: chrono::Utc::now().to_rfc3339(),
                    missed_events: u64::from(state.reject_backfill),
                    capabilities: Vec::new(),
                }
            } else {
                ServerMessage::AuthRequired {
                    v: 1,
                    method: ServerAuthMethod::Basic,
                    reason: Some(AuthRequiredReason::TokenExpired),
                }
            };
            if socket
                .send(Message::Text(
                    serde_json::to_string(&message).unwrap().into(),
                ))
                .await
                .is_err()
            {
                return;
            }
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let Ok(message) = serde_json::from_str::<ClientMessage>(&text) else {
                    continue;
                };
                let responses = match message {
                    ClientMessage::Authenticate { request_id, .. } => {
                        state.registration_attempts.fetch_add(1, Ordering::SeqCst);
                        vec![if state.reject_registration {
                            ServerMessage::Error {
                                v: 1,
                                request_id: Some(request_id),
                                code: "unauthorized".into(),
                                message: "api token expired".into(),
                                retryable: false,
                            }
                        } else {
                            ServerMessage::Authenticated { v: 1, request_id }
                        }]
                    }
                    ClientMessage::RegisterDevice { request_id, .. } => vec![
                        ServerMessage::DeviceRegistered {
                            v: 1,
                            request_id,
                            registration: RegisterDeviceResponse {
                                device_id: "renewed-device".into(),
                                ws_token: "renewed-ws-token".into(),
                                ws_token_expires_at: (chrono::Utc::now()
                                    + chrono::Duration::hours(1))
                                .to_rfc3339(),
                                user: None,
                            },
                        },
                        ServerMessage::Hello {
                            v: 1,
                            server_time: chrono::Utc::now().to_rfc3339(),
                            missed_events: 0,
                            capabilities: Vec::new(),
                        },
                    ],
                    ClientMessage::CatchUp { request_id, .. } => vec![if state.reject_backfill {
                        ServerMessage::Error {
                            v: 1,
                            request_id: Some(request_id),
                            code: "unauthorized".into(),
                            message: "api token expired".into(),
                            retryable: false,
                        }
                    } else {
                        ServerMessage::Events {
                            v: 1,
                            request_id,
                            events: Vec::new(),
                        }
                    }],
                    ClientMessage::UpdatePushToken { request_id, .. }
                    | ClientMessage::UnregisterDevice { request_id, .. } => {
                        vec![ServerMessage::OperationSucceeded { v: 1, request_id }]
                    }
                    _ => Vec::new(),
                };
                for response in responses {
                    if socket
                        .send(Message::Text(
                            serde_json::to_string(&response).unwrap().into(),
                        ))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
        })
        .into_response()
}

async fn spawn_expiry_server(
    reject_first_ws: bool,
    reject_registration: bool,
    reject_backfill: bool,
) -> (TestServer, Arc<ExpiryServerState>) {
    let state = Arc::new(ExpiryServerState {
        reject_first_ws,
        reject_registration,
        reject_backfill,
        ws_attempts: AtomicUsize::new(0),
        registration_attempts: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/api/v1/ws", get(expiry_ws))
        .with_state(state.clone());
    (spawn_tls_router(app), state)
}

fn test_state(config_dir: &std::path::PathBuf) -> AppState {
    let (notification_tx, notification_rx) = tokio::sync::mpsc::channel(16);
    AppState {
        config: Arc::new(RwLock::new(AppConfig {
            server: crate::config::schema::ServerConfig {
                auto_connect: false,
                ..Default::default()
            },
            ..Default::default()
        })),
        config_dir: config_dir.to_path_buf(),
        notification_tx,
        notification_rx: Arc::new(RwLock::new(Some(notification_rx))),
        history: Arc::new(RwLock::new(NotificationHistory::load(config_dir, 100))),
        timer_state: Arc::new(RwLock::new(TimerState::default())),
        timer_cancel: Arc::new(RwLock::new(None)),
        timer_operation: Arc::new(Mutex::new(())),
        timer_generation: Arc::new(AtomicU64::new(0)),
        todo_store: Arc::new(RwLock::new(TodoStore::new(config_dir))),
        cli_installed_cache: Default::default(),
        pending_pid: Arc::new(RwLock::new(None)),
        approval_sessions: Default::default(),
        cli_session_contexts: Default::default(),
    }
}

async fn expiry_test_app(
    config_dir: &std::path::PathBuf,
    server: &TestServer,
) -> (tauri::App<tauri::test::MockRuntime>, AppState) {
    let state = test_state(config_dir);
    state
        .config
        .write()
        .await
        .server
        .endpoints
        .push(crate::config::schema::ServerEndpoint {
            id: "server".into(),
            server_url: server.url.clone(),
            device_id: "old-device".into(),
            ws_token: "old-ws-token".into(),
            ws_token_expires_at: (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339(),
            tls_ca_pem: server.ca_pem.clone(),
            ..Default::default()
        });
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    (app, state)
}

async fn wait_for_auth_challenge(
    app: &tauri::AppHandle<tauri::test::MockRuntime>,
) -> ServerAuthChallenge {
    for _ in 0..200 {
        if let Some(challenge) = mobile_server_status(app.clone())
            .await
            .unwrap()
            .into_iter()
            .find_map(|status| status.auth_challenge)
        {
            return challenge;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("authentication challenge was not published");
}

fn remote_event(id: &str) -> NotificationEvent {
    NotificationEvent {
        id: id.into(),
        source: NotificationSource::Custom,
        event_type: "test".into(),
        notification_type: None,
        title: format!("Remote {id}"),
        tag: None,
        tags: None,
        description: None,
        body: "Body".into(),
        severity: Severity::Info,
        timestamp: Local::now(),
        raw_payload: None,
        url: None,
        pid: None,
        todo: None,
        expires_at: None,
        project: None,
        handling_prompt: None,
        handling_state: None,
        device_state: None,
        styles: None,
    }
}

async fn wait_until_online(app: &tauri::AppHandle<tauri::test::MockRuntime>, server_ids: &[&str]) {
    for _ in 0..100 {
        let statuses = mobile_server_status(app.clone()).await.unwrap();
        if server_ids.iter().all(|server_id| {
            statuses
                .iter()
                .any(|status| &status.server_id == server_id && status.state == ConnState::Online)
        }) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("servers did not connect in time");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn expired_ws_token_requires_basic_authentication_and_stops_retrying() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-ws-expiry-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let (server, server_state) = spawn_expiry_server(true, false, false).await;
    let (app, state) = expiry_test_app(&config_dir, &server).await;
    let conn = get_conn(&app.handle()).unwrap();

    connect(&conn, "server").await;
    let challenge = wait_for_auth_challenge(&app.handle()).await;
    assert_eq!(challenge.auth_method, ServerAuthMethod::Basic);
    assert_eq!(challenge.reason, Some(AuthRequiredReason::TokenExpired));
    assert_eq!(server_state.registration_attempts.load(Ordering::SeqCst), 0);
    let attempts = server_state.ws_attempts.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(server_state.ws_attempts.load(Ordering::SeqCst), attempts);
    let endpoint = &state.config.read().await.server.endpoints[0];
    assert!(endpoint.device_id.is_empty());
    assert!(endpoint.ws_token.is_empty());
    assert!(endpoint.ws_token_expires_at.is_empty());

    drop(conn);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stored_expiry_never_overrides_platform_authentication() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-stored-ws-expiry-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let (server, server_state) = spawn_expiry_server(false, false, false).await;
    let (app, state) = expiry_test_app(&config_dir, &server).await;
    let conn = get_conn(&app.handle()).unwrap();
    let expired = (chrono::Utc::now() - chrono::Duration::days(1)).to_rfc3339();

    for stored_expiry in [String::new(), "not-a-time".into(), expired] {
        state.config.write().await.server.endpoints[0].ws_token_expires_at = stored_expiry.clone();
        connect(&conn, "server").await;
        wait_until_online(&app.handle(), &["server"]).await;

        let endpoint = endpoint(&conn, "server").await.unwrap();
        assert_eq!(endpoint.device_id, "old-device");
        assert_eq!(endpoint.ws_token, "old-ws-token");
        assert_eq!(endpoint.ws_token_expires_at, stored_expiry);
        assert!(mobile_server_status(app.handle().clone()).await.unwrap()[0]
            .auth_challenge
            .is_none());
        mobile_server_disconnect(app.handle().clone(), "server".into())
            .await
            .unwrap();
    }
    assert_eq!(server_state.registration_attempts.load(Ordering::SeqCst), 0);

    drop(conn);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn backfill_unauthorized_also_requests_user_authentication() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-backfill-expiry-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let (server, server_state) = spawn_expiry_server(false, false, true).await;
    let (app, _state) = expiry_test_app(&config_dir, &server).await;
    let conn = get_conn(&app.handle()).unwrap();

    connect(&conn, "server").await;
    let challenge = wait_for_auth_challenge(&app.handle()).await;
    assert_eq!(challenge.auth_method, ServerAuthMethod::Basic);
    assert_eq!(server_state.registration_attempts.load(Ordering::SeqCst), 0);

    drop(conn);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_feedback_is_sent_after_capability_negotiation() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-feedback-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let (server, received) = spawn_feedback_server().await;
    let state = test_state(&config_dir);
    state
        .config
        .write()
        .await
        .server
        .endpoints
        .push(crate::config::schema::ServerEndpoint {
            id: "server".into(),
            server_url: server.url.clone(),
            device_id: "device".into(),
            ws_token: "ws-token".into(),
            ws_token_expires_at: (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339(),
            tls_ca_pem: server.ca_pem.clone(),
            ..Default::default()
        });
    state.history.write().await.push(remote_event("event-1"));
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let conn = get_conn(&app.handle()).unwrap();
    conn.event_servers
        .write()
        .await
        .insert("event-1".into(), "server".into());
    submit_notification_feedback(
        &app.handle(),
        "event-1".into(),
        NotificationFeedbackAction::Closed,
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        conn.feedback_queues
            .lock()
            .await
            .get("server")
            .map(VecDeque::len),
        Some(1)
    );

    connect(&conn, "server").await;
    wait_until_online(&app.handle(), &["server"]).await;
    for _ in 0..100 {
        if received.lock().await.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let messages = received.lock().await.clone();
    assert!(messages.iter().any(|message| matches!(
        message,
        ClientMessage::Hello { capabilities, .. }
            if capabilities.iter().any(|value| value == CAP_NOTIFICATION_FEEDBACK)
    )));
    assert!(messages.iter().any(|message| matches!(
        message,
        ClientMessage::NotificationFeedback { event_id, action: NotificationFeedbackAction::Closed, .. }
            if event_id == "event-1"
    )));
    assert!(state
        .history
        .read()
        .await
        .device_state("event-1")
        .unwrap()
        .closed_at
        .is_some());

    disconnect(&conn, "server").await;
    drop(conn);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn handled_and_expired_backfill_events_are_stored_without_reminders() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-backfill-state-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let state = test_state(&config_dir);
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let conn = get_conn(&app.handle()).unwrap();
    let mut receiver = state.notification_rx.write().await.take().unwrap();

    let mut opened = remote_event("opened");
    opened.device_state = Some(dn_core::NotificationDeviceState {
        opened_at: Some(Local::now()),
        closed_at: None,
        popup_shown: false,
    });
    ingest(&conn, "server", opened).await;
    let mut expired = remote_event("expired");
    expired.expires_at = Some(Local::now() - chrono::Duration::seconds(1));
    ingest(&conn, "server", expired).await;

    assert!(receiver.try_recv().is_err());
    let history = state.history.read().await;
    assert!(history.contains_id("opened"));
    assert!(history.contains_id("expired"));
    assert_eq!(history.len(), 2);
    drop(history);

    ingest(&conn, "server", remote_event("fresh")).await;
    let dispatched = tokio::time::timeout(Duration::from_secs(1), receiver.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatched.id, "fresh");

    drop(conn);
    drop(app);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_server_add_and_overwrite_take_effect_immediately() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-server-cli-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let server = spawn_server(ServerAuthMethod::Basic).await;
    let ca_path = config_dir.join("cli-ca.pem");
    std::fs::write(&ca_path, &server.ca_pem).unwrap();
    let state = test_state(&config_dir);
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let handle = app.handle().clone();
    let request = cli::parse_args(&[
        "deep-notifier.exe".into(),
        "--add-server".into(),
        server.url.clone(),
        "--ca-cert".into(),
        ca_path.to_string_lossy().into_owned(),
        "--yes".into(),
    ])
    .unwrap()
    .unwrap();

    let server_id = cli::apply_request(&handle, &request).await.unwrap();
    let endpoint = state.config.read().await.server.endpoints[0].clone();
    assert_eq!(endpoint.id, server_id);
    assert_eq!(endpoint.server_url, server.url);
    assert_eq!(endpoint.tls_ca_name, "cli-ca.pem");
    drop(endpoint);
    let statuses = mobile_server_status(handle.clone()).await.unwrap();
    assert_eq!(statuses[0].state, ConnState::Offline);
    assert_eq!(
        statuses[0]
            .auth_challenge
            .as_ref()
            .map(|challenge| challenge.auth_method),
        Some(ServerAuthMethod::Basic)
    );

    mobile_server_register(
        handle.clone(),
        server_id.clone(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    mobile_server_connect(handle.clone(), server_id.clone(), None)
        .await
        .unwrap();
    wait_until_online(&handle, &[&server_id]).await;

    let overwrite_request = cli::ServerCliRequest {
        ca_certificate: None,
        ca_pem_base64: Some(base64::engine::general_purpose::STANDARD.encode(&server.ca_pem)),
        ..request.clone()
    };
    let overwritten_id = cli::apply_request(&handle, &overwrite_request)
        .await
        .unwrap();
    assert_eq!(overwritten_id, server_id);
    let overwritten = state.config.read().await.server.endpoints[0].clone();
    assert_eq!(overwritten.tls_ca_name, "inline-ca.pem");
    assert!(overwritten.device_id.is_empty());
    assert!(overwritten.ws_token.is_empty());
    drop(overwritten);
    let statuses = mobile_server_status(handle.clone()).await.unwrap();
    assert!(statuses[0].auth_challenge.is_some());
    drop(handle);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generated_certificate_bundle_can_be_deployed_and_trusted() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-generated-ca-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let address = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let state = test_state(&config_dir);
    state
        .config
        .write()
        .await
        .server
        .endpoints
        .push(crate::config::schema::ServerEndpoint {
            id: "generated".into(),
            server_url: format!("https://localhost:{}", address.port()),
            ..Default::default()
        });
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let handle = app.handle().clone();
    let export_dir = config_dir.join("export");
    std::fs::create_dir(&export_dir).unwrap();

    let generated = certificates::certificate_generate("localhost".into(), 3650, 825).unwrap();
    let ca_certificate = export_dir.join("deepnotifier-ca.pem");
    let server_certificate = export_dir.join("deepnotifier-server.pem");
    let server_key = export_dir.join("deepnotifier-server-key.pem");
    assert!(!ca_certificate.exists());
    certificates::certificate_export(
        ca_certificate.to_string_lossy().into_owned(),
        generated.ca_certificate,
        false,
    )
    .unwrap();
    certificates::certificate_export(
        server_certificate.to_string_lossy().into_owned(),
        generated.server_certificate,
        false,
    )
    .unwrap();
    certificates::certificate_export(
        server_key.to_string_lossy().into_owned(),
        generated.server_key,
        true,
    )
    .unwrap();
    assert!(ca_certificate.is_file());
    assert!(server_certificate.is_file());
    assert!(server_key.is_file());
    assert!(certificates::certificate_export(
        ca_certificate.to_string_lossy().into_owned(),
        "must not overwrite".into(),
        false,
    )
    .is_err());
    assert!(state.config.read().await.server.endpoints[0]
        .tls_ca_name
        .is_empty());
    let server = spawn_tls_router_at(
        test_router(ServerAuthMethod::Basic),
        address,
        &std::fs::read_to_string(&server_certificate).unwrap(),
        &std::fs::read_to_string(&server_key).unwrap(),
        std::fs::read_to_string(&ca_certificate).unwrap(),
    );
    mobile_server_set_certificate(
        handle.clone(),
        "generated".into(),
        ca_certificate.to_string_lossy().into_owned(),
    )
    .await
    .unwrap();

    assert_eq!(
        mobile_server_connect(handle.clone(), "generated".into(), Some(true))
            .await
            .unwrap(),
        Some(ServerAuthMethod::Basic)
    );
    mobile_server_register(
        handle.clone(),
        "generated".into(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    mobile_server_connect(handle.clone(), "generated".into(), None)
        .await
        .unwrap();
    wait_until_online(&handle, &["generated"]).await;

    disconnect(&get_conn(&handle).unwrap(), "generated").await;
    drop(handle);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

async fn add_tls_server(
    handle: tauri::AppHandle<tauri::test::MockRuntime>,
    state: &AppState,
    config_dir: &std::path::Path,
    server: &TestServer,
) -> ServerAuthChallenge {
    assert!(
        mobile_server_add(handle.clone(), server.url.clone(), None, None, None)
            .await
            .is_err()
    );
    let server_id = state
        .config
        .read()
        .await
        .server
        .endpoints
        .iter()
        .find(|endpoint| endpoint.server_url == server.url)
        .unwrap()
        .id
        .clone();
    let certificate_path = config_dir.join(format!("{server_id}.pem"));
    std::fs::write(&certificate_path, &server.ca_pem).unwrap();
    mobile_server_set_certificate(
        handle.clone(),
        server_id.clone(),
        certificate_path.to_string_lossy().into_owned(),
    )
    .await
    .unwrap();
    let auth_method = mobile_server_connect(handle, server_id.clone(), Some(true))
        .await
        .unwrap()
        .unwrap();
    ServerAuthChallenge {
        server_id,
        auth_method,
        reason: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn imported_private_ca_enables_https_and_websocket_connections() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-private-ca-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let server = spawn_server(ServerAuthMethod::Basic).await;
    let state = test_state(&config_dir);
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let handle = app.handle().clone();

    let certificate_path = config_dir.join("private-ca.pem");
    std::fs::write(&certificate_path, &server.ca_pem).unwrap();
    let challenge = mobile_server_add(
        handle.clone(),
        server.url.clone(),
        None,
        None,
        Some(certificate_path.to_string_lossy().into_owned()),
    )
    .await
    .unwrap();
    let server_id = challenge.server_id;
    assert_eq!(challenge.auth_method, ServerAuthMethod::Basic);
    assert_eq!(
        state.config.read().await.server.endpoints[0].tls_ca_name,
        "private-ca.pem"
    );

    assert_eq!(
        mobile_server_connect(handle.clone(), server_id.clone(), Some(true))
            .await
            .unwrap(),
        Some(ServerAuthMethod::Basic)
    );
    mobile_server_register(
        handle.clone(),
        server_id.clone(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    assert_eq!(
        mobile_server_connect(handle.clone(), server_id.clone(), None)
            .await
            .unwrap(),
        None
    );
    wait_until_online(&handle, &[&server_id]).await;
    assert_eq!(
        state.config.read().await.server.endpoints[0].username,
        "basic-user"
    );

    disconnect(&get_conn(&handle).unwrap(), &server_id).await;
    drop(handle);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pasted_private_ca_is_used_when_adding_server() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-pasted-ca-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let server = spawn_server(ServerAuthMethod::Basic).await;
    let state = test_state(&config_dir);
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let handle = app.handle().clone();

    let challenge = mobile_server_add(
        handle.clone(),
        server.url.clone(),
        Some(server.ca_pem.clone()),
        Some("pasted-ca.pem".into()),
        None,
    )
    .await
    .unwrap();

    assert_eq!(challenge.auth_method, ServerAuthMethod::Basic);
    let endpoint = state.config.read().await.server.endpoints[0].clone();
    assert_eq!(endpoint.id, challenge.server_id);
    assert_eq!(endpoint.tls_ca_pem, server.ca_pem);
    assert_eq!(endpoint.tls_ca_name, "pasted-ca.pem");

    drop(handle);
    drop(app);
    drop(server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edited_server_url_supports_certificate_replacement_and_reauthentication() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-edit-server-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let state = test_state(&config_dir);
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let handle = app.handle().clone();
    let old_server = spawn_server(ServerAuthMethod::Basic).await;
    let new_server = spawn_server(ServerAuthMethod::Basic).await;

    let old = add_tls_server(handle.clone(), &state, &config_dir, &old_server).await;
    mobile_server_register(
        handle.clone(),
        old.server_id.clone(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    mobile_server_connect(handle.clone(), old.server_id.clone(), None)
        .await
        .unwrap();
    wait_until_online(&handle, &[&old.server_id]).await;

    assert!(mobile_server_update_url(
        handle.clone(),
        old.server_id.clone(),
        new_server.url.clone(),
    )
    .await
    .is_err());
    let edited = state.config.read().await.server.endpoints[0].clone();
    assert_eq!(edited.id, old.server_id);
    assert_eq!(edited.server_url, new_server.url);
    assert!(edited.device_id.is_empty());
    assert!(edited.ws_token.is_empty());
    assert!(edited.username.is_empty());
    assert_eq!(edited.tls_ca_pem, old_server.ca_pem);
    drop(edited);

    let certificate_path = config_dir.join("replacement-ca.pem");
    std::fs::write(&certificate_path, &new_server.ca_pem).unwrap();
    mobile_server_set_certificate(
        handle.clone(),
        old.server_id.clone(),
        certificate_path.to_string_lossy().into_owned(),
    )
    .await
    .unwrap();
    assert_eq!(
        state.config.read().await.server.endpoints[0].tls_ca_pem,
        new_server.ca_pem
    );
    assert_eq!(
        mobile_server_connect(handle.clone(), old.server_id.clone(), Some(true))
            .await
            .unwrap(),
        Some(ServerAuthMethod::Basic)
    );
    mobile_server_register(
        handle.clone(),
        old.server_id.clone(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    mobile_server_connect(handle.clone(), old.server_id.clone(), None)
        .await
        .unwrap();
    wait_until_online(&handle, &[&old.server_id]).await;

    let updated = state.config.read().await.server.endpoints[0].clone();
    assert_eq!(updated.device_id, "basic-device");
    assert_eq!(updated.username, "basic-user");
    drop(updated);
    drop(handle);
    drop(app);
    drop(old_server);
    drop(new_server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn basic_servers_connect_independently() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-multi-server-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let state = test_state(&config_dir);
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let handle = app.handle().clone();
    let token_server = spawn_server(ServerAuthMethod::Basic).await;
    let basic_server = spawn_server(ServerAuthMethod::Basic).await;

    let token = add_tls_server(handle.clone(), &state, &config_dir, &token_server).await;
    assert_eq!(token.auth_method, ServerAuthMethod::Basic);
    mobile_server_register(
        handle.clone(),
        token.server_id.clone(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    assert_eq!(
        mobile_server_connect(handle.clone(), token.server_id.clone(), None)
            .await
            .unwrap(),
        None
    );

    let basic = add_tls_server(handle.clone(), &state, &config_dir, &basic_server).await;
    assert_eq!(basic.auth_method, ServerAuthMethod::Basic);
    mobile_server_register(
        handle.clone(),
        basic.server_id.clone(),
        "alice".into(),
        "password".into(),
    )
    .await
    .unwrap();
    assert_eq!(
        mobile_server_connect(handle.clone(), basic.server_id.clone(), None)
            .await
            .unwrap(),
        None
    );
    wait_until_online(&handle, &[&token.server_id, &basic.server_id]).await;

    let config = state.config.read().await.server.clone();
    assert_eq!(config.endpoints.len(), 2);
    let token_config = config
        .endpoints
        .iter()
        .find(|endpoint| endpoint.id == token.server_id)
        .unwrap();
    assert_eq!(token_config.device_id, "basic-device");
    let basic_config = config
        .endpoints
        .iter()
        .find(|endpoint| endpoint.id == basic.server_id)
        .unwrap();
    assert_eq!(basic_config.device_id, "basic-device");
    assert_eq!(basic_config.username, "basic-user");
    drop(config);
    let persisted: AppConfig =
        toml::from_str(&std::fs::read_to_string(config_dir.join("config.toml")).unwrap()).unwrap();
    assert_eq!(persisted.server.endpoints.len(), 2);

    mobile_server_disconnect(handle.clone(), token.server_id.clone())
        .await
        .unwrap();
    let statuses = mobile_server_status(handle.clone()).await.unwrap();
    assert!(statuses.iter().any(|status| {
        status.server_id == token.server_id && status.state == ConnState::Offline
    }));
    assert!(statuses.iter().any(|status| {
        status.server_id == basic.server_id && status.state == ConnState::Online
    }));

    mobile_server_unregister(handle.clone(), token.server_id.clone())
        .await
        .unwrap();
    let statuses = mobile_server_status(handle.clone()).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].server_id, basic.server_id);
    assert_eq!(statuses[0].state, ConnState::Online);
    assert_eq!(state.config.read().await.server.endpoints.len(), 1);

    mobile_server_unregister(handle.clone(), basic.server_id.clone())
        .await
        .unwrap();
    drop(handle);
    drop(app);
    drop(token_server);
    drop(basic_server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

async fn revoked_ws(State(kind): State<&'static str>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |mut socket| async move {
        let messages = [
            ServerMessage::Hello {
                v: 1,
                server_time: chrono::Utc::now().to_rfc3339(),
                missed_events: 0,
                capabilities: Vec::new(),
            },
            if kind == "device" {
                ServerMessage::DeviceRevoked {
                    v: 1,
                    reason: "deleted".into(),
                }
            } else {
                ServerMessage::CredentialsRevoked {
                    v: 1,
                    reason: "token_revoked".into(),
                }
            },
        ];
        for message in messages {
            if socket
                .send(Message::Text(
                    serde_json::to_string(&message).unwrap().into(),
                ))
                .await
                .is_err()
            {
                return;
            }
        }
        let _ = socket.close().await;
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn platform_revocations_clear_the_correct_credentials_without_reconnecting() {
    let config_dir = std::env::temp_dir().join(format!(
        "deepnotifier-revocation-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&config_dir).unwrap();
    let device_server = spawn_tls_router(
        Router::new()
            .route("/api/v1/ws", get(revoked_ws))
            .with_state("device"),
    );
    let credentials_server = spawn_tls_router(
        Router::new()
            .route("/api/v1/ws", get(revoked_ws))
            .with_state("credentials"),
    );
    let state = test_state(&config_dir);
    {
        let mut cfg = state.config.write().await;
        for (id, server) in [
            ("device", &device_server),
            ("credentials", &credentials_server),
        ] {
            cfg.server
                .endpoints
                .push(crate::config::schema::ServerEndpoint {
                    id: id.into(),
                    server_url: server.url.clone(),
                    device_id: "old-device".into(),
                    ws_token: "old-ws-token".into(),
                    ws_token_expires_at: (chrono::Utc::now() + chrono::Duration::hours(1))
                        .to_rfc3339(),
                    tls_ca_pem: server.ca_pem.clone(),
                    ..Default::default()
                });
        }
    }
    let app = tauri::test::mock_app();
    tokio::task::block_in_place(|| managed(&app, &state).unwrap());
    let conn = get_conn(&app.handle()).unwrap();
    connect(&conn, "device").await;
    connect(&conn, "credentials").await;
    for _ in 0..200 {
        let cfg = state.config.read().await;
        if cfg
            .server
            .endpoints
            .iter()
            .all(|endpoint| endpoint.ws_token.is_empty())
        {
            break;
        }
        drop(cfg);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let cfg = state.config.read().await;
    let device = cfg
        .server
        .endpoints
        .iter()
        .find(|endpoint| endpoint.id == "device")
        .unwrap();
    assert!(device.device_id.is_empty());
    assert!(device.ws_token.is_empty());
    let credentials = cfg
        .server
        .endpoints
        .iter()
        .find(|endpoint| endpoint.id == "credentials")
        .unwrap();
    assert!(credentials.device_id.is_empty());
    assert!(credentials.ws_token.is_empty());
    drop(cfg);
    drop(conn);
    drop(app);
    drop(device_server);
    drop(credentials_server);
    std::fs::remove_dir_all(&config_dir).unwrap();
}

#[tokio::test]
async fn socks5_handshake_connects_to_ipv4_target() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut greeting = [0u8; 3];
        stream.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [5, 1, 0]);
        stream.write_all(&[5, 0]).await.unwrap();
        let mut head = [0u8; 8];
        stream.read_exact(&mut head).await.unwrap();
        assert_eq!(&head[..4], &[5, 1, 0, 1]);
        assert_eq!(&head[4..8], &[10, 8, 27, 189]);
        let mut port = [0u8; 2];
        stream.read_exact(&mut port).await.unwrap();
        assert_eq!(u16::from_be_bytes(port), 2444);
        stream
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
        let mut probe = [0u8; 4];
        stream.read_exact(&mut probe).await.unwrap();
        assert_eq!(&probe, b"ping");
        stream.write_all(b"ok").await.unwrap();
    });

    let mut client = TcpStream::connect(addr).await.unwrap();
    socks5_connect(&mut client, "10.8.27.189", 2444, None)
        .await
        .unwrap();
    client.write_all(b"ping").await.unwrap();
    let mut reply = [0u8; 2];
    client.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"ok");
    server.await.unwrap();
}

#[tokio::test]
async fn http_proxy_connect_tunnel_succeeds() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut byte = [0u8; 1];
        while !request.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).await.unwrap();
            request.push(byte[0]);
        }
        let request = String::from_utf8(request).unwrap();
        assert!(request.starts_with("CONNECT 10.8.27.189:2444 HTTP/1.1\r\n"));
        stream
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .unwrap();
    });

    let mut client = TcpStream::connect(addr).await.unwrap();
    http_connect(&mut client, "10.8.27.189", 2444, None)
        .await
        .unwrap();
    server.await.unwrap();
}

#[test]
fn proxy_helpers_handle_no_proxy_credentials_and_ipv6() {
    assert!(no_proxy_matches(
        "localhost,127.0.0.1,.internal",
        "localhost",
        443
    ));
    assert!(no_proxy_matches(
        "localhost,127.0.0.1,.internal",
        "api.internal",
        443
    ));
    assert!(no_proxy_matches("[::1],localhost", "::1", 443));
    assert!(!no_proxy_matches("localhost,.internal", "example.com", 443));
    assert!(no_proxy_matches("example.com:8443", "example.com", 8443));
    assert!(!no_proxy_matches("example.com:8443", "example.com", 443));
    assert!(no_proxy_matches("[::1]:8443", "::1", 8443));
    assert!(!no_proxy_matches("[::1]:8443", "::1", 443));

    let env = HashMap::from([("HTTPS_PROXY", ""), ("ALL_PROXY", "socks5://proxy:1080")]);
    assert_eq!(
        select_env_value(&["HTTPS_PROXY", "ALL_PROXY"], |key| {
            env.get(key).map(|value| value.to_string())
        })
        .as_deref(),
        Some("socks5://proxy:1080")
    );

    let proxy = url::Url::parse("http://alice:p%40ss@proxy.corp:8080").unwrap();
    assert_eq!(
        proxy_credentials(&proxy).unwrap(),
        Some((b"alice".to_vec(), b"p@ss".to_vec()))
    );

    let url = url::Url::parse("wss://[::1]:2444/ws").unwrap();
    assert_eq!(parsed_host(&url).as_deref(), Some("::1"));
}

#[tokio::test]
async fn socks5_username_password_auth_succeeds() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut greeting = [0u8; 4];
        stream.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [5, 2, 0, 2]);
        stream.write_all(&[5, 2]).await.unwrap();
        let mut auth = [0u8; 13];
        stream.read_exact(&mut auth).await.unwrap();
        assert_eq!(&auth, b"\x01\x05alice\x05p@ss!".as_ref());
        stream.write_all(&[1, 0]).await.unwrap();
        let mut head = [0u8; 10];
        stream.read_exact(&mut head).await.unwrap();
        assert_eq!(&head[..4], &[5, 1, 0, 1]);
        stream
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
    });

    let mut client = TcpStream::connect(addr).await.unwrap();
    socks5_connect(
        &mut client,
        "10.8.27.189",
        2444,
        Some((b"alice".to_vec(), b"p@ss!".to_vec())),
    )
    .await
    .unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn http_proxy_connect_sends_basic_auth_for_ipv6_host() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut byte = [0u8; 1];
        while !request.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).await.unwrap();
            request.push(byte[0]);
        }
        let request = String::from_utf8(request).unwrap();
        assert!(request.starts_with("CONNECT [::1]:2444 HTTP/1.1\r\n"));
        assert!(request.contains("Proxy-Authorization: Basic YWxpY2U6cA==\r\n"));
        stream
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .unwrap();
    });

    let mut client = TcpStream::connect(addr).await.unwrap();
    http_connect(&mut client, "::1", 2444, Some("YWxpY2U6cA=="))
        .await
        .unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn ws_token_rotation_updates_only_target_server_and_persists() {
    let config_dir = std::env::current_dir()
        .unwrap()
        .join("target/test-temp")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&config_dir).unwrap();
    let state = test_state(&config_dir);
    let initial_expiry = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let rotated_expiry = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
    state.config.write().await.server.endpoints = vec![
        crate::config::schema::ServerEndpoint {
            id: "one".into(),
            ws_token: "ws-one".into(),
            ws_token_expires_at: initial_expiry.clone(),
            ..Default::default()
        },
        crate::config::schema::ServerEndpoint {
            id: "two".into(),
            ws_token: "ws-two".into(),
            ws_token_expires_at: initial_expiry,
            ..Default::default()
        },
    ];

    apply_ws_token_rotation(&state, "one", "new-one".into(), rotated_expiry.clone())
        .await
        .unwrap();

    let config = state.config.read().await;
    assert_eq!(config.server.endpoints[0].ws_token, "new-one");
    assert_eq!(
        config.server.endpoints[0].ws_token_expires_at,
        rotated_expiry
    );
    assert_eq!(config.server.endpoints[1].ws_token, "ws-two");
    drop(config);

    let persisted: AppConfig =
        toml::from_str(&std::fs::read_to_string(config_dir.join("config.toml")).unwrap()).unwrap();
    assert_eq!(persisted.server.endpoints[0].ws_token, "new-one");
    assert_eq!(persisted.server.endpoints[1].ws_token, "ws-two");
    std::fs::remove_dir_all(config_dir).ok();
}
