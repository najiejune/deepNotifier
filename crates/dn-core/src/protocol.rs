//! Client-server protocol v1 types for the deepNotifier alert server.
//!
//! Documented in `docs/protocol-v1.md`. The server implementation lives
//! outside this repository; these types are the contract both sides code
//! against.

use serde::{Deserialize, Serialize};

use crate::models::NotificationEvent;

pub const PROTOCOL_VERSION: u8 = 1;

fn default_v() -> u8 {
    PROTOCOL_VERSION
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationFeedbackAction {
    Opened,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthRequiredReason {
    TokenExpired,
    TokenRevoked,
    Unauthorized,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerAuthMethod {
    #[default]
    Basic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Android,
    Ios,
    Windows,
    Macos,
    Linux,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushProvider {
    #[default]
    Firebase,
    Huawei,
    Honor,
    Xiaomi,
    Oppo,
    Vivo,
    Meizu,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub enum AuthCredentials {
    Basic { username: String, password: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterDeviceRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub platform: Platform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_provider: Option<PushProvider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_token: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterDeviceResponse {
    pub device_id: String,
    pub ws_token: String,
    pub ws_token_expires_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<UserInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePushTokenRequest {
    pub push_provider: PushProvider,
    pub push_token: String,
}

/// Messages sent by the server over the WebSocket channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    AuthRequired {
        #[serde(default = "default_v")]
        v: u8,
        method: ServerAuthMethod,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<AuthRequiredReason>,
    },
    Authenticated {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
    },
    DeviceRegistered {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        #[serde(flatten)]
        registration: RegisterDeviceResponse,
    },
    Events {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        events: Vec<NotificationEvent>,
    },
    OperationSucceeded {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
    },
    Error {
        #[serde(default = "default_v")]
        v: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
        code: String,
        message: String,
        retryable: bool,
    },
    DeviceRevoked {
        #[serde(default = "default_v")]
        v: u8,
        reason: String,
    },
    CredentialsRevoked {
        #[serde(default = "default_v")]
        v: u8,
        reason: String,
    },
    Hello {
        #[serde(default = "default_v")]
        v: u8,
        server_time: String,
        missed_events: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        capabilities: Vec<String>,
    },
    Notification {
        #[serde(default = "default_v")]
        v: u8,
        event: NotificationEvent,
    },
    WsTokenRotated {
        #[serde(default = "default_v")]
        v: u8,
        rotation_id: String,
        ws_token: String,
        expires_at: String,
        old_token_grace_seconds: u64,
    },
    Ping {
        #[serde(default = "default_v")]
        v: u8,
        ts: u64,
    },
}

/// Messages sent by the client over the WebSocket channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Authenticate {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        #[serde(flatten)]
        credentials: AuthCredentials,
    },
    RegisterDevice {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        #[serde(flatten)]
        registration: RegisterDeviceRequest,
    },
    UpdatePushToken {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        device_id: String,
        #[serde(flatten)]
        push: UpdatePushTokenRequest,
    },
    CatchUp {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        device_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<String>,
    },
    UnregisterDevice {
        #[serde(default = "default_v")]
        v: u8,
        request_id: String,
        device_id: String,
    },
    Hello {
        #[serde(default = "default_v")]
        v: u8,
        platform: Platform,
        app_version: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        capabilities: Vec<String>,
    },
    Pong {
        #[serde(default = "default_v")]
        v: u8,
        ts: u64,
    },
    Ack {
        #[serde(default = "default_v")]
        v: u8,
        ids: Vec<String>,
    },
    NotificationFeedback {
        #[serde(default = "default_v")]
        v: u8,
        event_id: String,
        action: NotificationFeedbackAction,
        occurred_at: String,
    },
    WsTokenRotationAck {
        #[serde(default = "default_v")]
        v: u8,
        rotation_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub device_id: String,
    pub platform: Platform,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub push_provider: Option<PushProvider>,
    #[serde(default)]
    pub push_token: Option<String>,
    #[serde(default)]
    pub last_seen: Option<String>,
    #[serde(default)]
    pub online: bool,
}
