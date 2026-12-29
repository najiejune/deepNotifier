//! Shared notification event model.
//!
//! `NotificationEvent` is the single contract between webhook sources, the
//! desktop dispatcher, the alert server, and the mobile client. The serde
//! shape must stay stable — the TS mirror lives in `src/types/index.ts`.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

pub const CAP_NOTIFICATION_FEEDBACK: &str = "notification_feedback";
pub const CAP_BACKFILL_STATE: &str = "backfill_state";
pub const CAP_EXPIRATION: &str = "expiration";
pub const CLIENT_CAPABILITIES: &[&str] = &[
    CAP_NOTIFICATION_FEEDBACK,
    CAP_BACKFILL_STATE,
    CAP_EXPIRATION,
];

fn deserialize_optional_text<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoEvent {
    #[serde(default)]
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub due_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationDeviceState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<DateTime<Local>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<DateTime<Local>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub popup_shown: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationFieldStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationDisplayStyles {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub notification_type: Option<NotificationFieldStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<NotificationFieldStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<NotificationFieldStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<NotificationFieldStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<NotificationFieldStyle>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationHandlingState {
    pub opened_at: DateTime<Local>,
    pub cli_id: String,
    pub project_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationEvent {
    pub id: String,
    pub source: NotificationSource,
    pub event_type: String,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub notification_type: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_text")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_text")]
    pub body: String,
    pub severity: Severity,
    pub timestamp: DateTime<Local>,
    pub raw_payload: Option<serde_json::Value>,
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub styles: Option<NotificationDisplayStyles>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub todo: Option<TodoEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Local>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<NotificationProject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handling_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handling_state: Option<NotificationHandlingState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_state: Option<NotificationDeviceState>,
}

impl NotificationEvent {
    pub fn is_expired_at(&self, now: DateTime<Local>) -> bool {
        self.expires_at.is_some_and(|expires_at| expires_at <= now)
    }

    pub fn was_handled(&self) -> bool {
        self.device_state
            .as_ref()
            .is_some_and(|state| state.opened_at.is_some() || state.closed_at.is_some())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum NotificationSource {
    GitHub,
    GitLab,
    Bitbucket,
    Custom,
    Poll { endpoint_name: String },
    Timer,
    Pomodoro,
    System,
    Hook { cli_name: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}
