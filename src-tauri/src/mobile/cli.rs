use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{Emitter, Manager, Runtime};

use super::{
    disconnect, discover_auth_method, get_conn, normalize_server_url, read_ca_certificate,
    refresh_status, save_discovered_auth, set_status, validate_ca_certificate, ConnState,
    MobileConn, ServerAuthChallenge,
};
use crate::config::persistence;
use crate::config::schema::{AppConfig, ServerEndpoint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCliRequest {
    pub server_url: String,
    pub ca_certificate: Option<String>,
    pub ca_pem_base64: Option<String>,
    pub assume_yes: bool,
}

#[derive(Serialize, Deserialize)]
struct CliIpcTicket {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct CliIpcRequest {
    token: String,
    args: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct CliIpcResponse {
    success: bool,
    message: String,
}

pub fn parse_args(args: &[String]) -> Result<Option<ServerCliRequest>, String> {
    if args.get(1).map(String::as_str) != Some("--add-server") {
        return Ok(None);
    }
    let server_url = args
        .get(2)
        .filter(|value| !value.starts_with("--"))
        .ok_or_else(|| "--add-server requires an HTTPS/WSS URL".to_string())?;
    let mut ca_certificate = None;
    let mut ca_pem_base64 = None;
    let mut assume_yes = false;
    let mut index = 3;
    while index < args.len() {
        match args[index].as_str() {
            "--ca-cert" => {
                index += 1;
                ca_certificate = Some(
                    args.get(index)
                        .filter(|value| !value.starts_with("--"))
                        .ok_or_else(|| "--ca-cert requires a PEM file path".to_string())?,
                );
            }
            "--ca-pem-base64" => {
                index += 1;
                ca_pem_base64 = Some(
                    args.get(index)
                        .filter(|value| !value.starts_with("--"))
                        .ok_or_else(|| {
                            "--ca-pem-base64 requires encoded PEM content".to_string()
                        })?,
                );
            }
            "--yes" => assume_yes = true,
            option => return Err(format!("unknown option: {option}")),
        }
        index += 1;
    }
    if ca_certificate.is_some() && ca_pem_base64.is_some() {
        return Err("--ca-cert and --ca-pem-base64 are mutually exclusive".into());
    }
    if ca_certificate.is_none() && ca_pem_base64.is_none() {
        return Err("either --ca-cert or --ca-pem-base64 is required".into());
    }
    Ok(Some(ServerCliRequest {
        server_url: server_url.clone(),
        ca_certificate: ca_certificate.cloned(),
        ca_pem_base64: ca_pem_base64.cloned(),
        assume_yes,
    }))
}

#[cfg(target_os = "windows")]
fn attach_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_console() {}

fn read_cli_ca(request: &ServerCliRequest) -> Result<(String, String), String> {
    if let Some(path) = &request.ca_certificate {
        return read_ca_certificate(path);
    }
    if let Some(encoded) = &request.ca_pem_base64 {
        let bytes = BASE64_STANDARD
            .decode(encoded.trim())
            .map_err(|error| format!("invalid Base64 CA certificate: {error}"))?;
        let pem = String::from_utf8(bytes)
            .map_err(|error| format!("decoded CA certificate is not UTF-8: {error}"))?;
        return validate_ca_certificate(pem, "inline-ca.pem".into());
    }
    Err("either --ca-cert or --ca-pem-base64 is required".into())
}

fn cli_ipc_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("com.deepnotifier.app").join("cli-ipc.json"))
}

fn forward_to_running(args: &[String]) -> Result<bool, String> {
    let Some(path) = cli_ipc_path() else {
        return Ok(false);
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    let ticket: CliIpcTicket = match serde_json::from_str(&content) {
        Ok(ticket) => ticket,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return Ok(false);
        }
    };
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], ticket.port));
    let mut stream = match TcpStream::connect_timeout(&address, Duration::from_millis(500)) {
        Ok(stream) => stream,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return Ok(false);
        }
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|error| format!("无法设置命令响应超时：{error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .map_err(|error| format!("无法设置命令发送超时：{error}"))?;
    let mut request = serde_json::to_string(&CliIpcRequest {
        token: ticket.token,
        args: args.to_vec(),
    })
    .map_err(|error| format!("无法编码命令参数：{error}"))?;
    request.push('\n');
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("无法向正在运行的 deepNotifier 发送命令：{error}"))?;
    let mut response = String::new();
    std::io::Read::read_to_string(&mut stream, &mut response)
        .map_err(|error| format!("等待服务端配置结果失败：{error}"))?;
    let response: CliIpcResponse = serde_json::from_str(&response)
        .map_err(|error| format!("无法读取命令执行结果：{error}"))?;
    if response.success {
        println!("{}", response.message);
        Ok(true)
    } else {
        Err(response.message)
    }
}

pub fn prepare_args(args: &[String]) -> Result<bool, String> {
    if args.get(1).map(String::as_str) == Some("--add-server") {
        attach_console();
    }
    let Some(request) = parse_args(args)? else {
        return Ok(true);
    };
    let server_url = normalize_server_url(&request.server_url)?;
    read_cli_ca(&request)?;
    if !request.assume_yes {
        let config_path =
            dirs::config_dir().map(|dir| dir.join("com.deepnotifier.app").join("config.toml"));
        if let Some(config_path) = config_path.filter(|path| path.exists()) {
            let content = std::fs::read_to_string(config_path)
                .map_err(|error| format!("failed to read existing configuration: {error}"))?;
            let config: AppConfig = toml::from_str(&content)
                .map_err(|error| format!("failed to parse existing configuration: {error}"))?;
            if config
                .server
                .endpoints
                .iter()
                .any(|endpoint| endpoint.server_url == server_url)
            {
                println!("服务端 {server_url} 已存在。是否覆盖 CA 和认证信息？[y/N]");
                std::io::Write::flush(&mut std::io::stdout())
                    .map_err(|error| format!("failed to display confirmation: {error}"))?;
                let mut answer = String::new();
                std::io::stdin()
                    .read_line(&mut answer)
                    .map_err(|error| format!("failed to read confirmation: {error}"))?;
                if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                    println!("已取消覆盖服务端 {server_url}。");
                    return Ok(false);
                }
            }
        }
    }
    if forward_to_running(args)? {
        return Ok(false);
    }
    Ok(true)
}

async fn publish_auth_challenge<R: Runtime>(
    conn: &MobileConn<R>,
    challenge: ServerAuthChallenge,
) -> Result<(), String> {
    let snapshot = {
        let mut statuses = conn.statuses.write().await;
        let Some(status) = statuses.get_mut(&challenge.server_id) else {
            return Err("server configuration not found".into());
        };
        status.state = ConnState::Offline;
        status.last_error = Some("authentication required".into());
        status.auth_challenge = Some(challenge.clone());
        status.clone()
    };
    if let Some(window) = conn.app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    let _ = conn.app.emit("server-status", &snapshot);
    let _ = conn.app.emit("server-auth-required", &challenge);
    Ok(())
}

pub(crate) async fn apply_request<R: Runtime>(
    app: &tauri::AppHandle<R>,
    request: &ServerCliRequest,
) -> Result<String, String> {
    let server_url = normalize_server_url(&request.server_url)?;
    let (tls_ca_pem, tls_ca_name) = read_cli_ca(request)?;
    let conn = get_conn(app)?;
    let existing_id = conn
        .state
        .config
        .read()
        .await
        .server
        .endpoints
        .iter()
        .find(|endpoint| endpoint.server_url == server_url)
        .map(|endpoint| endpoint.id.clone());
    if let Some(server_id) = &existing_id {
        disconnect(&conn, server_id).await;
    }

    let server_id = existing_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let endpoint = {
        let mut cfg = conn.state.config.write().await;
        let endpoint = if let Some(endpoint) = cfg
            .server
            .endpoints
            .iter_mut()
            .find(|endpoint| endpoint.id == server_id)
        {
            endpoint.server_url = server_url;
            endpoint.tls_ca_pem = tls_ca_pem;
            endpoint.tls_ca_name = tls_ca_name;
            endpoint.device_id.clear();
            endpoint.ws_token.clear();
            endpoint.ws_token_expires_at.clear();
            endpoint.username.clear();
            endpoint.display_name.clear();
            endpoint.clone()
        } else {
            let endpoint = ServerEndpoint {
                id: server_id.clone(),
                server_url,
                tls_ca_pem,
                tls_ca_name,
                ..ServerEndpoint::default()
            };
            cfg.server.endpoints.push(endpoint.clone());
            endpoint
        };
        persistence::save(&conn.state.config_dir, &cfg);
        endpoint
    };
    let _ = conn.app.emit("server-config-changed", ());
    refresh_status(&conn, &endpoint).await;
    set_status(&conn, &server_id, ConnState::Connecting, None).await;

    match discover_auth_method(&endpoint).await {
        Ok(auth_method) => {
            save_discovered_auth(&conn, &server_id, auth_method).await?;
            let challenge = ServerAuthChallenge {
                server_id: server_id.clone(),
                auth_method,
                reason: None,
            };
            publish_auth_challenge(&conn, challenge).await?;
            Ok(server_id)
        }
        Err(error) => {
            set_status(&conn, &server_id, ConnState::Offline, Some(error.clone())).await;
            Err(error)
        }
    }
}

async fn execute_args<R: Runtime>(
    app: &tauri::AppHandle<R>,
    args: Vec<String>,
) -> Option<Result<String, String>> {
    let request = match parse_args(&args) {
        Ok(Some(request)) => request,
        Ok(None) => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            return None;
        }
        Err(error) => {
            tracing::error!("invalid server CLI arguments: {error}");
            return Some(Err(error));
        }
    };
    Some(match apply_request(app, &request).await {
        Ok(_) => Ok(format!(
            "服务端 {} 配置成功。请在 deepNotifier 中完成认证。",
            request.server_url
        )),
        Err(error) => {
            tracing::error!("failed to apply server CLI configuration: {error}");
            let _ = app.emit("server-cli-error", error.clone());
            Err(format!(
                "服务端 {} 已保存，但认证方式发现失败：{error}",
                request.server_url
            ))
        }
    })
}

fn print_result(result: &Result<String, String>) {
    match result {
        Ok(message) => println!("{message}"),
        Err(message) => eprintln!("{message}"),
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

pub async fn apply_args<R: Runtime>(app: tauri::AppHandle<R>, args: Vec<String>) {
    if let Some(result) = execute_args(&app, args).await {
        print_result(&result);
    }
}

pub(crate) fn start_ipc_server<R: Runtime>(
    app: &tauri::AppHandle<R>,
    config_dir: &Path,
) -> Result<(), String> {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| format!("failed to start local CLI listener: {error}"))?;
    let ticket = CliIpcTicket {
        port: listener
            .local_addr()
            .map_err(|error| format!("failed to read local CLI address: {error}"))?
            .port(),
        token: uuid::Uuid::new_v4().to_string(),
    };
    let content = serde_json::to_string(&ticket)
        .map_err(|error| format!("failed to encode local CLI ticket: {error}"))?;
    std::fs::write(config_dir.join("cli-ipc.json"), content)
        .map_err(|error| format!("failed to save local CLI ticket: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("failed to configure local CLI listener: {error}"))?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let listener = match tokio::net::TcpListener::from_std(listener) {
            Ok(listener) => listener,
            Err(error) => {
                tracing::error!("failed to register local CLI listener: {error}");
                return;
            }
        };
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                continue;
            };
            let app = app.clone();
            let expected_token = ticket.token.clone();
            tauri::async_runtime::spawn(async move {
                let mut line = String::new();
                let read_result = {
                    let mut reader = tokio::io::BufReader::new(&mut socket);
                    reader.read_line(&mut line).await
                };
                if read_result.is_err() {
                    return;
                }
                let response = match serde_json::from_str::<CliIpcRequest>(&line) {
                    Ok(request) if request.token == expected_token => {
                        match execute_args(&app, request.args).await {
                            Some(Ok(message)) => CliIpcResponse {
                                success: true,
                                message,
                            },
                            Some(Err(message)) => CliIpcResponse {
                                success: false,
                                message,
                            },
                            None => CliIpcResponse {
                                success: true,
                                message: String::new(),
                            },
                        }
                    }
                    _ => CliIpcResponse {
                        success: false,
                        message: "本机命令鉴权失败".into(),
                    },
                };
                if let Ok(response) = serde_json::to_string(&response) {
                    let _ = socket.write_all(response.as_bytes()).await;
                }
            });
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn parses_server_url_ca_and_overwrite_flag() {
        let request = parse_args(&args(&[
            "deep-notifier.exe",
            "--add-server",
            "wss://alert.example.com",
            "--ca-cert",
            "ca.pem",
            "--yes",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(request.server_url, "wss://alert.example.com");
        assert_eq!(request.ca_certificate.as_deref(), Some("ca.pem"));
        assert!(request.assume_yes);
    }

    #[test]
    fn parses_inline_base64_ca_and_rejects_multiple_sources() {
        let request = parse_args(&args(&[
            "deep-notifier.exe",
            "--add-server",
            "wss://alert.example.com",
            "--ca-pem-base64",
            "QUJD",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(request.ca_pem_base64.as_deref(), Some("QUJD"));
        assert!(request.ca_certificate.is_none());

        assert!(parse_args(&args(&[
            "deep-notifier.exe",
            "--add-server",
            "wss://alert.example.com",
            "--ca-cert",
            "ca.pem",
            "--ca-pem-base64",
            "QUJD",
        ]))
        .is_err());
    }

    #[test]
    fn rejects_missing_ca_and_unknown_options() {
        assert!(parse_args(&args(&[
            "deep-notifier.exe",
            "--add-server",
            "wss://alert.example.com",
        ]))
        .is_err());
        assert!(parse_args(&args(&[
            "deep-notifier.exe",
            "--add-server",
            "wss://alert.example.com",
            "--unknown",
        ]))
        .is_err());
    }
}
