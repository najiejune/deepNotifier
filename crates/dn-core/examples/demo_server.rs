//! Local-integration demo for the WSS-only deepNotifier protocol v1.
//!
//! Run: cargo run -p dn-core --example demo_server
//! Push: curl -X POST localhost:3930/push -H "Content-Type: application/json" -d '{"title":"Deploy finished","body":"Build #42 passed"}'

use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use chrono::{DateTime, Local, Utc};
use dn_core::{
    AuthCredentials, ClientMessage, NotificationDeviceState, NotificationEvent,
    NotificationFeedbackAction, RegisterDeviceResponse, ServerAuthMethod, ServerMessage, Severity,
    TodoEvent, UserInfo, CLIENT_CAPABILITIES,
};
use futures_util::{sink::SinkExt, stream::SplitSink, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

const DEFAULT_PORT: u16 = 3930;
const PING_INTERVAL_SECS: u64 = 25;
const DEFAULT_WS_TOKEN_ROTATION_SECS: u64 = 300;
const DEFAULT_WS_TOKEN_TTL_SECS: u64 = 600;
const DEFAULT_OLD_TOKEN_GRACE_SECS: u64 = 30;

#[derive(Clone)]
struct TokenLease {
    token: String,
    valid_until: DateTime<Utc>,
}

#[derive(Clone)]
struct PendingRotation {
    rotation_id: String,
    ws_token: String,
    expires_at: DateTime<Utc>,
    old_token_grace_seconds: u64,
}

impl PendingRotation {
    fn message(&self) -> ServerMessage {
        ServerMessage::WsTokenRotated {
            v: 1,
            rotation_id: self.rotation_id.clone(),
            ws_token: self.ws_token.clone(),
            expires_at: self.expires_at.to_rfc3339(),
            old_token_grace_seconds: self.old_token_grace_seconds,
        }
    }
}

#[derive(Clone, Default)]
struct DeviceRecord {
    ws_token: String,
    ws_token_expires_at: Option<DateTime<Utc>>,
    previous_ws_token: Option<TokenLease>,
    pending_rotation: Option<PendingRotation>,
    push_provider: Option<String>,
    push_token: Option<String>,
    feedback: HashMap<String, NotificationDeviceState>,
}

impl DeviceRecord {
    fn accepts_token(&self, token: &str, now: DateTime<Utc>) -> bool {
        (self.ws_token == token && self.ws_token_expires_at.is_none_or(|expiry| expiry > now))
            || self
                .previous_ws_token
                .as_ref()
                .is_some_and(|previous| previous.token == token && previous.valid_until > now)
    }
}

#[derive(Clone)]
struct AppState {
    events_tx: broadcast::Sender<String>,
    revocations_tx: broadcast::Sender<(String, bool)>,
    events: Arc<Mutex<Vec<NotificationEvent>>>,
    devices: Arc<Mutex<HashMap<String, DeviceRecord>>>,
    ws_token_rotation_secs: u64,
    ws_token_ttl_secs: u64,
    old_token_grace_seconds: u64,
}

#[tokio::main]
async fn main() {
    let (events_tx, _) = broadcast::channel(256);
    let (revocations_tx, _) = broadcast::channel(256);
    let state = AppState {
        events_tx,
        revocations_tx,
        events: Arc::new(Mutex::new(Vec::new())),
        devices: Arc::new(Mutex::new(HashMap::new())),
        ws_token_rotation_secs: env_secs(
            "DEMO_WS_TOKEN_ROTATE_SECS",
            DEFAULT_WS_TOKEN_ROTATION_SECS,
        ),
        ws_token_ttl_secs: env_secs("DEMO_WS_TOKEN_TTL_SECS", DEFAULT_WS_TOKEN_TTL_SECS),
        old_token_grace_seconds: env_secs(
            "DEMO_WS_TOKEN_OLD_GRACE_SECS",
            DEFAULT_OLD_TOKEN_GRACE_SECS,
        ),
    };
    let app = Router::new()
        .route("/api/v1/ws", get(ws_handler))
        .route("/devices/{device_id}", delete(revoke_device))
        .route("/credentials/revoke", post(revoke_all_devices))
        .route("/push", post(push))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(state.clone());
    let port = std::env::var("DEMO_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(DEFAULT_PORT);
    let addr = format!("0.0.0.0:{port}");
    println!("demo-server listening on {addr}");
    println!("demo: any non-empty basic credentials accepted");
    println!(
        "demo: ws_token rotation every {}s, token TTL {}s, old-token grace {}s",
        state.ws_token_rotation_secs, state.ws_token_ttl_secs, state.old_token_grace_seconds
    );
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

fn env_secs(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(default)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct PushInput {
    event_type: Option<String>,
    #[serde(rename = "type")]
    notification_type: Option<String>,
    title: Option<String>,
    tag: Option<String>,
    tags: Option<Vec<String>>,
    description: Option<String>,
    body: Option<String>,
    severity: Option<String>,
    url: Option<String>,
    todo: Option<String>,
    expires_at: Option<String>,
    styles: Option<String>,
}

async fn push(
    State(state): State<AppState>,
    Json(input): Json<PushInput>,
) -> Result<Json<NotificationEvent>, StatusCode> {
    let event = NotificationEvent {
        id: uuid::Uuid::new_v4().to_string(),
        source: dn_core::NotificationSource::Custom,
        event_type: input.event_type.unwrap_or_else(|| "demo".into()),
        notification_type: input.notification_type,
        title: input.title.unwrap_or_default(),
        tag: input.tag,
        tags: input.tags,
        description: input.description,
        body: input.body.unwrap_or_default(),
        severity: match input.severity.as_deref() {
            Some("Warning") => Severity::Warning,
            Some("Critical") => Severity::Critical,
            _ => Severity::Info,
        },
        timestamp: Local::now(),
        raw_payload: None,
        url: input.url,
        pid: None,
        todo: input.todo.map(|text| TodoEvent {
            id: text.clone(),
            text,
            due_date: String::new(),
            completed: None,
        }),
        expires_at: input
            .expires_at
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(&value).ok())
            .map(|value| value.with_timezone(&Local)),
        project: None,
        handling_prompt: None,
        handling_state: None,
        device_state: None,
        styles: input
            .styles
            .and_then(|value| serde_json::from_str(&value).ok()),
    };
    state.events.lock().await.push(event.clone());
    let message = ServerMessage::Notification {
        v: 1,
        event: event.clone(),
    };
    let text = serde_json::to_string(&message).unwrap();
    let _ = state.events_tx.send(text);
    Ok(Json(event))
}

async fn revoke_device(Path(device_id): Path<String>, State(state): State<AppState>) -> StatusCode {
    if state.devices.lock().await.remove(&device_id).is_none() {
        return StatusCode::NOT_FOUND;
    }
    let _ = state.revocations_tx.send((device_id, false));
    StatusCode::NO_CONTENT
}

async fn revoke_all_devices(State(state): State<AppState>) -> StatusCode {
    let device_ids = {
        let mut devices = state.devices.lock().await;
        let device_ids = devices.keys().cloned().collect::<Vec<_>>();
        devices.clear();
        device_ids
    };
    for device_id in device_ids {
        let _ = state.revocations_tx.send((device_id, true));
    }
    StatusCode::NO_CONTENT
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let token = query
        .get("token")
        .cloned()
        .filter(|token| !token.is_empty());
    let device_id = if let Some(token) = token {
        let device_id = state
            .devices
            .lock()
            .await
            .iter()
            .find_map(|(device_id, device)| {
                device
                    .accepts_token(&token, Utc::now())
                    .then_some(device_id.clone())
            });
        let Some(device_id) = device_id else {
            return StatusCode::UNAUTHORIZED.into_response();
        };
        Some(device_id)
    } else {
        None
    };
    ws.on_upgrade(move |socket| async move {
        handle_socket(socket, state, device_id).await;
    })
    .into_response()
}

struct Session {
    basic_authenticated: bool,
    device_id: Option<String>,
}

async fn send(
    writer: &mut SplitSink<WebSocket, Message>,
    message: ServerMessage,
) -> Result<(), ()> {
    let text = serde_json::to_string(&message).map_err(|_| ())?;
    writer
        .send(Message::Text(text.into()))
        .await
        .map_err(|_| ())
}

async fn send_error(
    writer: &mut SplitSink<WebSocket, Message>,
    request_id: Option<String>,
    code: &str,
    message: &str,
) -> Result<(), ()> {
    send(
        writer,
        ServerMessage::Error {
            v: 1,
            request_id,
            code: code.into(),
            message: message.into(),
            retryable: false,
        },
    )
    .await
}

async fn send_hello(
    writer: &mut SplitSink<WebSocket, Message>,
    state: &AppState,
) -> Result<(), ()> {
    send(
        writer,
        ServerMessage::Hello {
            v: 1,
            server_time: Local::now().to_rfc3339(),
            missed_events: state.events.lock().await.len() as u64,
            capabilities: CLIENT_CAPABILITIES
                .iter()
                .map(|capability| capability.to_string())
                .collect(),
        },
    )
    .await
}

async fn send_pending_rotation(
    writer: &mut SplitSink<WebSocket, Message>,
    state: &AppState,
    session: &Session,
) -> Result<(), ()> {
    let Some(device_id) = &session.device_id else {
        return Ok(());
    };
    let needs_rotation = state
        .devices
        .lock()
        .await
        .get(device_id)
        .is_some_and(|device| {
            device.pending_rotation.is_some() || device.ws_token_expires_at.is_none()
        });
    if needs_rotation {
        if let Some(message) = issue_rotation(state, device_id).await {
            send(writer, message).await?;
        }
    }
    Ok(())
}

async fn issue_rotation(state: &AppState, device_id: &str) -> Option<ServerMessage> {
    let mut devices = state.devices.lock().await;
    let device = devices.get_mut(device_id)?;
    if let Some(pending) = &device.pending_rotation {
        return Some(pending.message());
    }
    let now = Utc::now();
    let expires_at = now + chrono::Duration::seconds(state.ws_token_ttl_secs.max(1) as i64);
    let old_token_grace_seconds = state.old_token_grace_seconds;
    let old_token = std::mem::replace(
        &mut device.ws_token,
        format!("wst_{}", uuid::Uuid::new_v4()),
    );
    let old_expiry = device.ws_token_expires_at.replace(expires_at);
    let grace_expiry = now + chrono::Duration::seconds(old_token_grace_seconds as i64);
    device.previous_ws_token = Some(TokenLease {
        token: old_token,
        valid_until: old_expiry.map_or(grace_expiry, |expiry| grace_expiry.min(expiry)),
    });
    let pending = PendingRotation {
        rotation_id: format!("rot_{}", uuid::Uuid::new_v4()),
        ws_token: device.ws_token.clone(),
        expires_at,
        old_token_grace_seconds,
    };
    device.pending_rotation = Some(pending.clone());
    Some(pending.message())
}

async fn handle_socket(socket: WebSocket, state: AppState, device_id: Option<String>) {
    let (mut writer, mut reader) = socket.split();
    let mut session = Session {
        basic_authenticated: false,
        device_id,
    };
    if session.device_id.is_some() {
        if send_hello(&mut writer, &state).await.is_err()
            || send_pending_rotation(&mut writer, &state, &session)
                .await
                .is_err()
        {
            return;
        }
    } else {
        let required = ServerMessage::AuthRequired {
            v: 1,
            method: ServerAuthMethod::Basic,
            reason: None,
        };
        if send(&mut writer, required).await.is_err() {
            return;
        }
    }

    let mut events_rx = state.events_tx.subscribe();
    let mut revocations_rx = state.revocations_tx.subscribe();
    let mut ping_timer = tokio::time::interval(std::time::Duration::from_secs(PING_INTERVAL_SECS));
    ping_timer.tick().await;
    let mut rotation_timer = tokio::time::interval(std::time::Duration::from_secs(
        state.ws_token_rotation_secs.max(1),
    ));
    rotation_timer.tick().await;
    loop {
        tokio::select! {
            event = events_rx.recv() => {
                match event {
                    Ok(text) if session.device_id.is_some() => {
                        if writer.send(Message::Text(text.into())).await.is_err() { break; }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
            revocation = revocations_rx.recv() => {
                match revocation {
                    Ok((device_id, credentials)) if session.device_id.as_deref() == Some(device_id.as_str()) => {
                        let message = if credentials {
                            ServerMessage::CredentialsRevoked { v: 1, reason: "token_revoked".into() }
                        } else {
                            ServerMessage::DeviceRevoked { v: 1, reason: "deleted".into() }
                        };
                        let _ = send(&mut writer, message).await;
                        let _ = writer.send(Message::Close(Some(CloseFrame {
                            code: 1008,
                            reason: "credentials revoked".into(),
                        }))).await;
                        break;
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
            _ = ping_timer.tick() => {
                let message = ServerMessage::Ping { v: 1, ts: Local::now().timestamp() as u64 };
                if send(&mut writer, message).await.is_err() { break; }
            }
            _ = rotation_timer.tick(), if state.ws_token_rotation_secs > 0 => {
                if let Some(device_id) = &session.device_id {
                    if let Some(message) = issue_rotation(&state, device_id).await {
                        if send(&mut writer, message).await.is_err() { break; }
                    }
                }
            }
            item = reader.next() => {
                let text = match item {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => continue,
                    Some(Err(_)) => break,
                };
                let message = match serde_json::from_str::<ClientMessage>(&text) {
                    Ok(message) => message,
                    Err(error) => {
                        if send_error(&mut writer, None, "invalid_request", &error.to_string()).await.is_err() { break; }
                        continue;
                    }
                };
                let result = handle_client_message(&mut writer, &state, &mut session, message).await;
                if result.is_err() { break; }
            }
        }
    }
}

async fn handle_client_message(
    writer: &mut SplitSink<WebSocket, Message>,
    state: &AppState,
    session: &mut Session,
    message: ClientMessage,
) -> Result<(), ()> {
    match message {
        ClientMessage::Authenticate {
            request_id,
            credentials: AuthCredentials::Basic { username, password },
            ..
        } => {
            if username.trim().is_empty() || password.is_empty() {
                return send_error(
                    writer,
                    Some(request_id),
                    "unauthorized",
                    "invalid credentials",
                )
                .await;
            }
            session.basic_authenticated = true;
            send(writer, ServerMessage::Authenticated { v: 1, request_id }).await
        }
        ClientMessage::RegisterDevice {
            request_id,
            registration,
            ..
        } => {
            if !session.basic_authenticated {
                return send_error(
                    writer,
                    Some(request_id),
                    "unauthorized",
                    "basic authentication required",
                )
                .await;
            }
            let requested_device_id = registration
                .device_id
                .filter(|device_id| !device_id.trim().is_empty());
            let mut devices = state.devices.lock().await;
            let device_id = requested_device_id
                .filter(|device_id| devices.contains_key(device_id))
                .unwrap_or_else(|| format!("dev_{}", uuid::Uuid::new_v4()));
            let feedback = devices
                .get(&device_id)
                .map(|device| device.feedback.clone())
                .unwrap_or_default();
            let ws_token = format!("wst_{}", uuid::Uuid::new_v4());
            let ws_token_expires_at =
                Utc::now() + chrono::Duration::seconds(state.ws_token_ttl_secs.max(1) as i64);
            devices.insert(
                device_id.clone(),
                DeviceRecord {
                    ws_token: ws_token.clone(),
                    ws_token_expires_at: Some(ws_token_expires_at),
                    push_provider: registration
                        .push_provider
                        .map(|provider| format!("{provider:?}").to_lowercase()),
                    push_token: registration.push_token,
                    feedback,
                    ..DeviceRecord::default()
                },
            );
            drop(devices);
            session.device_id = Some(device_id.clone());
            let registered = ServerMessage::DeviceRegistered {
                v: 1,
                request_id,
                registration: RegisterDeviceResponse {
                    device_id,
                    ws_token,
                    ws_token_expires_at: ws_token_expires_at.to_rfc3339(),
                    user: Some(UserInfo {
                        username: "demo-user".into(),
                        display_name: Some("Demo User".into()),
                    }),
                },
            };
            send(writer, registered).await?;
            send_hello(writer, state).await
        }
        ClientMessage::CatchUp {
            request_id,
            device_id,
            since,
            ..
        } => {
            if session.device_id.as_deref() != Some(device_id.as_str()) {
                return send_error(writer, Some(request_id), "forbidden", "wrong device").await;
            }
            let since = since.and_then(|value| chrono::DateTime::parse_from_rfc3339(&value).ok());
            let feedback = state
                .devices
                .lock()
                .await
                .get(&device_id)
                .map(|device| device.feedback.clone())
                .unwrap_or_default();
            let events = state
                .events
                .lock()
                .await
                .iter()
                .filter(|event| since.is_none_or(|since| event.timestamp > since))
                .take(200)
                .cloned()
                .map(|mut event| {
                    if let Some(state) = feedback.get(&event.id) {
                        event.device_state = Some(state.clone());
                    }
                    event
                })
                .collect();
            send(
                writer,
                ServerMessage::Events {
                    v: 1,
                    request_id,
                    events,
                },
            )
            .await
        }
        ClientMessage::UpdatePushToken {
            request_id,
            device_id,
            push,
            ..
        } => {
            if session.device_id.as_deref() != Some(device_id.as_str()) {
                return send_error(writer, Some(request_id), "forbidden", "wrong device").await;
            }
            let mut devices = state.devices.lock().await;
            let Some(device) = devices.get_mut(&device_id) else {
                return send_error(writer, Some(request_id), "device_revoked", "unknown device")
                    .await;
            };
            device.push_provider = Some(format!("{:?}", push.push_provider).to_lowercase());
            device.push_token = Some(push.push_token);
            drop(devices);
            send(
                writer,
                ServerMessage::OperationSucceeded { v: 1, request_id },
            )
            .await
        }
        ClientMessage::UnregisterDevice {
            request_id,
            device_id,
            ..
        } => {
            if session.device_id.as_deref() != Some(device_id.as_str()) {
                return send_error(writer, Some(request_id), "forbidden", "wrong device").await;
            }
            state.devices.lock().await.remove(&device_id);
            session.device_id = None;
            send(
                writer,
                ServerMessage::OperationSucceeded { v: 1, request_id },
            )
            .await
        }
        ClientMessage::Hello {
            platform,
            app_version,
            ..
        } => {
            println!("client hello: {platform:?} v{app_version}");
            Ok(())
        }
        ClientMessage::WsTokenRotationAck { rotation_id, .. } => {
            let Some(device_id) = &session.device_id else {
                return Ok(());
            };
            let mut devices = state.devices.lock().await;
            if let Some(device) = devices.get_mut(device_id) {
                if device
                    .pending_rotation
                    .as_ref()
                    .is_some_and(|pending| pending.rotation_id == rotation_id)
                {
                    device.pending_rotation = None;
                }
            }
            Ok(())
        }
        ClientMessage::Pong { .. } => Ok(()),
        ClientMessage::Ack { ids, .. } => {
            println!("ack: {}", ids.join(","));
            Ok(())
        }
        ClientMessage::NotificationFeedback {
            event_id,
            action,
            occurred_at,
            ..
        } => {
            let Some(device_id) = &session.device_id else {
                return Ok(());
            };
            let mut devices = state.devices.lock().await;
            let Some(device) = devices.get_mut(device_id) else {
                return Ok(());
            };
            let timestamp = chrono::DateTime::parse_from_rfc3339(&occurred_at)
                .map(|value| value.with_timezone(&Local))
                .unwrap_or_else(|_| Local::now());
            let state = device.feedback.entry(event_id.clone()).or_default();
            match action {
                NotificationFeedbackAction::Opened => {
                    state.opened_at.get_or_insert(timestamp);
                }
                NotificationFeedbackAction::Closed => {
                    state.closed_at.get_or_insert(timestamp);
                }
            }
            println!("feedback: {device_id} {event_id} {action:?}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_ws_token_expires_after_grace_without_affecting_the_new_token() {
        let now = Utc::now();
        let device = DeviceRecord {
            ws_token: "new-token".into(),
            ws_token_expires_at: Some(now + chrono::Duration::seconds(60)),
            previous_ws_token: Some(TokenLease {
                token: "old-token".into(),
                valid_until: now + chrono::Duration::seconds(30),
            }),
            ..DeviceRecord::default()
        };
        assert!(device.accepts_token("old-token", now + chrono::Duration::seconds(29)));
        assert!(!device.accepts_token("old-token", now + chrono::Duration::seconds(30)));
        assert!(device.accepts_token("new-token", now + chrono::Duration::seconds(59)));
        assert!(!device.accepts_token("new-token", now + chrono::Duration::seconds(60)));
    }

    #[tokio::test]
    async fn legacy_ws_token_is_accepted_and_rotated_with_grace() {
        let (events_tx, _) = broadcast::channel(8);
        let (revocations_tx, _) = broadcast::channel(8);
        let now = Utc::now();
        let devices = Arc::new(Mutex::new(HashMap::from([(
            "device-1".into(),
            DeviceRecord {
                ws_token: "legacy-token".into(),
                ws_token_expires_at: None,
                ..DeviceRecord::default()
            },
        )])));
        let state = AppState {
            events_tx,
            revocations_tx,
            events: Arc::new(Mutex::new(Vec::new())),
            devices,
            ws_token_rotation_secs: 300,
            ws_token_ttl_secs: 60,
            old_token_grace_seconds: 30,
        };
        assert!(state
            .devices
            .lock()
            .await
            .get("device-1")
            .unwrap()
            .accepts_token("legacy-token", now));

        issue_rotation(&state, "device-1").await.unwrap();

        let devices = state.devices.lock().await;
        let device = devices.get("device-1").unwrap();
        assert!(device.ws_token_expires_at.is_some());
        assert!(device.pending_rotation.is_some());
        assert!(device.accepts_token("legacy-token", now + chrono::Duration::seconds(29)));
        assert!(!device.accepts_token("legacy-token", now + chrono::Duration::seconds(31)));
    }

    #[tokio::test]
    async fn unfinished_rotation_is_resent_until_acknowledged() {
        let (events_tx, _) = broadcast::channel(8);
        let (revocations_tx, _) = broadcast::channel(8);
        let now = Utc::now();
        let devices = Arc::new(Mutex::new(HashMap::from([(
            "device-1".into(),
            DeviceRecord {
                ws_token: "old-token".into(),
                ws_token_expires_at: Some(now + chrono::Duration::seconds(60)),
                ..DeviceRecord::default()
            },
        )])));
        let state = AppState {
            events_tx,
            revocations_tx,
            events: Arc::new(Mutex::new(Vec::new())),
            devices,
            ws_token_rotation_secs: 1,
            ws_token_ttl_secs: 60,
            old_token_grace_seconds: 30,
        };

        let first = issue_rotation(&state, "device-1").await.unwrap();
        let second = issue_rotation(&state, "device-1").await.unwrap();
        assert_eq!(
            serde_json::to_value(first).unwrap(),
            serde_json::to_value(second).unwrap()
        );
        let devices = state.devices.lock().await;
        let device = devices.get("device-1").unwrap();
        assert!(device.pending_rotation.is_some());
        assert!(device.accepts_token("old-token", now));
        assert!(!device.accepts_token("old-token", now + chrono::Duration::seconds(31)));
        assert!(device.accepts_token(&device.ws_token, now));
    }
}
