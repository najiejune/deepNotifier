use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use dn_core::NotificationProject;
use serde_json::Value;
use std::sync::Arc;
#[cfg(desktop)]
use std::time::Instant;
use tracing::{info, warn};

use crate::notifier::dispatcher::NotificationEvent;
use crate::notifier::dispatcher::NotificationSource;
use crate::notifier::dispatcher::Severity;
use crate::state::AppState;
#[cfg(desktop)]
use crate::state::ApprovalSession;
use crate::webhook::bitbucket;
use crate::webhook::custom;
use crate::webhook::verify;

pub async fn github_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> &'static str {
    let config = state.config.read().await;
    let secret = config.webhook.secret.clone();
    let allowed_events = config.webhook.github_events.clone();
    drop(config);

    // Verify signature if secret is configured
    if !secret.is_empty() {
        let signature = headers
            .get("X-Hub-Signature-256")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !verify::verify_github_signature(&secret, &payload.to_string(), signature) {
            warn!("GitHub webhook signature verification failed");
            return "Invalid signature";
        }
    }

    let event_type = headers
        .get("X-GitHub-Event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown");

    if !allowed_events.contains(&event_type.to_string()) {
        info!(
            "GitHub event '{}' not in allowed list, ignoring",
            event_type
        );
        return "Event ignored";
    }

    let event = parse_github_event(event_type, &payload);
    info!("GitHub webhook: {} - {}", event_type, event.title);

    let _ = state.notification_tx.send(event).await;
    "OK"
}

pub async fn gitlab_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> &'static str {
    let config = state.config.read().await;
    let token = config.webhook.secret.clone();
    let allowed_events = config.webhook.gitlab_events.clone();
    drop(config);

    // Verify token if configured
    if !token.is_empty() {
        let received_token = headers
            .get("X-Gitlab-Token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if received_token != token {
            warn!("GitLab webhook token verification failed");
            return "Invalid token";
        }
    }

    let event_type = headers
        .get("X-Gitlab-Event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown");

    if !allowed_events.contains(&event_type.to_string()) {
        info!(
            "GitLab event '{}' not in allowed list, ignoring",
            event_type
        );
        return "Event ignored";
    }

    let event = parse_gitlab_event(event_type, &payload);
    info!("GitLab webhook: {} - {}", event_type, event.title);

    let _ = state.notification_tx.send(event).await;
    "OK"
}

fn parse_github_event(event_type: &str, payload: &Value) -> NotificationEvent {
    let repo = payload["repository"]["full_name"]
        .as_str()
        .unwrap_or("unknown");
    let sender = payload["sender"]["login"].as_str().unwrap_or("unknown");

    let (title, body, severity) = match event_type {
        "push" => {
            let count = payload["commits"].as_array().map(|a| a.len()).unwrap_or(0);
            let branch = payload["ref"]
                .as_str()
                .unwrap_or("")
                .strip_prefix("refs/heads/")
                .unwrap_or("unknown");
            (
                format!("Push to {} ({})", repo, branch),
                format!("{} pushed {} commit(s) to {}", sender, count, branch),
                Severity::Info,
            )
        }
        "pull_request" => {
            let action = payload["action"].as_str().unwrap_or("unknown");
            let pr_title = payload["pull_request"]["title"].as_str().unwrap_or("PR");
            let pr_number = payload["number"].as_u64().unwrap_or(0);
            (
                format!("PR #{} {} - {}", pr_number, action, repo),
                format!("{} {} PR #{}: {}", sender, action, pr_number, pr_title),
                if action == "opened" {
                    Severity::Info
                } else {
                    Severity::Info
                },
            )
        }
        "issues" => {
            let action = payload["action"].as_str().unwrap_or("unknown");
            let issue_title = payload["issue"]["title"].as_str().unwrap_or("Issue");
            let issue_number = payload["number"].as_u64().unwrap_or(0);
            (
                format!("Issue #{} {} - {}", issue_number, action, repo),
                format!(
                    "{} {} issue #{}: {}",
                    sender, action, issue_number, issue_title
                ),
                Severity::Info,
            )
        }
        "release" => {
            let tag = payload["release"]["tag_name"].as_str().unwrap_or("unknown");
            (
                format!("Release {} - {}", tag, repo),
                format!("{} released {} on {}", sender, tag, repo),
                Severity::Warning,
            )
        }
        _ => (
            format!("GitHub {} - {}", event_type, repo),
            format!("{} triggered {} on {}", sender, event_type, repo),
            Severity::Info,
        ),
    };

    let html_url = payload["repository"]["html_url"]
        .as_str()
        .unwrap_or("")
        .to_string();

    NotificationEvent {
        id: uuid::Uuid::new_v4().to_string(),
        source: NotificationSource::GitHub,
        event_type: format!("github.{}", event_type),
        notification_type: None,
        title,
        tag: None,
        tags: None,
        description: None,
        body,
        severity,
        timestamp: chrono::Local::now(),
        raw_payload: Some(payload.clone()),
        url: if html_url.is_empty() {
            None
        } else {
            Some(html_url)
        },
        pid: None,
        todo: None,
        expires_at: None,
        project: Some(NotificationProject {
            name: repo.rsplit('/').next().map(String::from),
            source_id: Some(repo.to_string()),
            path: None,
        }),
        handling_prompt: None,
        handling_state: None,
        device_state: None,
        styles: None,
    }
}

fn parse_gitlab_event(event_type: &str, payload: &Value) -> NotificationEvent {
    let project = payload["project"]["path_with_namespace"]
        .as_str()
        .unwrap_or("unknown");
    let user = payload["user_name"].as_str().unwrap_or("unknown");

    let (title, body, severity) = match event_type {
        "Push Hook" => {
            let count = payload["total_commits_count"].as_u64().unwrap_or(0);
            let branch = payload["ref"]
                .as_str()
                .unwrap_or("unknown")
                .strip_prefix("refs/heads/")
                .unwrap_or("unknown");
            (
                format!("Push to {} ({})", project, branch),
                format!("{} pushed {} commit(s) to {}", user, count, branch),
                Severity::Info,
            )
        }
        "Merge Request Hook" => {
            let action = payload["object_attributes"]["action"]
                .as_str()
                .unwrap_or("unknown");
            let mr_title = payload["object_attributes"]["title"]
                .as_str()
                .unwrap_or("MR");
            let mr_iid = payload["object_attributes"]["iid"].as_u64().unwrap_or(0);
            (
                format!("MR !{} {} - {}", mr_iid, action, project),
                format!("{} {} MR !{}: {}", user, action, mr_iid, mr_title),
                Severity::Info,
            )
        }
        "Issue Hook" => {
            let action = payload["object_attributes"]["action"]
                .as_str()
                .unwrap_or("unknown");
            let issue_title = payload["object_attributes"]["title"]
                .as_str()
                .unwrap_or("Issue");
            let issue_iid = payload["object_attributes"]["iid"].as_u64().unwrap_or(0);
            (
                format!("Issue #{} {} - {}", issue_iid, action, project),
                format!("{} {} issue #{}: {}", user, action, issue_iid, issue_title),
                Severity::Info,
            )
        }
        _ => (
            format!("GitLab {} - {}", event_type, project),
            format!("{} triggered {} on {}", user, event_type, project),
            Severity::Info,
        ),
    };

    let web_url = payload["project"]["web_url"]
        .as_str()
        .unwrap_or("")
        .to_string();

    NotificationEvent {
        id: uuid::Uuid::new_v4().to_string(),
        source: NotificationSource::GitLab,
        event_type: format!("gitlab.{}", event_type.replace(' ', "_").to_lowercase()),
        notification_type: None,
        title,
        tag: None,
        tags: None,
        description: None,
        body,
        severity,
        timestamp: chrono::Local::now(),
        raw_payload: Some(payload.clone()),
        url: if web_url.is_empty() {
            None
        } else {
            Some(web_url)
        },
        pid: None,
        todo: None,
        expires_at: None,
        project: Some(NotificationProject {
            name: project.rsplit('/').next().map(String::from),
            source_id: Some(project.to_string()),
            path: None,
        }),
        handling_prompt: None,
        handling_state: None,
        device_state: None,
        styles: None,
    }
}

pub async fn bitbucket_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> &'static str {
    let config = state.config.read().await;
    let secret = config.webhook.secret.clone();
    let allowed_events = config.webhook.bitbucket_events.clone();
    drop(config);

    if !secret.is_empty() {
        let signature = headers
            .get("X-Hub-Signature-256")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !verify::verify_github_signature(&secret, &payload.to_string(), signature) {
            warn!("Bitbucket webhook signature verification failed");
            return "Invalid signature";
        }
    }

    let event_key = headers
        .get("X-Event-Key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown");

    if !allowed_events.contains(&event_key.to_string()) {
        info!(
            "Bitbucket event '{}' not in allowed list, ignoring",
            event_key
        );
        return "Event ignored";
    }

    match bitbucket::parse_bitbucket_event(event_key, &payload) {
        Some(event) => {
            info!("Bitbucket webhook: {} - {}", event_key, event.title);
            let _ = state.notification_tx.send(event).await;
            "OK"
        }
        None => {
            warn!("Failed to parse Bitbucket event: {}", event_key);
            "Parse error"
        }
    }
}

pub async fn custom_handler(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> &'static str {
    let config = state.config.read().await;
    if !config.webhook.custom_enabled {
        drop(config);
        return "Custom webhook disabled";
    }
    let title_path = config.webhook.custom_title_path.clone();
    let body_path = config.webhook.custom_body_path.clone();
    let severity = config.webhook.custom_severity.clone();
    drop(config);

    let event = custom::parse_custom_event(&payload, &title_path, &body_path, &severity);
    info!("Custom webhook: {}", event.title);

    let _ = state.notification_tx.send(event).await;
    "OK"
}

#[cfg(desktop)]
fn merge_hook_header(payload: &mut Value, headers: &HeaderMap, header: &str, field: &str) {
    if payload.get(field).is_some() {
        return;
    }
    let Some(value) = headers.get(header).and_then(|v| v.to_str().ok()) else {
        return;
    };
    if field == "pid" {
        if let Ok(pid) = value.parse::<u64>() {
            payload[field] = Value::from(pid);
        }
    } else {
        payload[field] = Value::String(value.to_string());
    }
}

#[cfg(desktop)]
fn hook_string(payload: &Value, field: &str) -> Option<String> {
    if let Some(value) = payload.get(field).and_then(|v| v.as_str()) {
        let value = value.trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    // Compatibility with the previous injector, which wrapped the CLI's JSON
    // event in the notification body's string.
    let body = payload.get("body").and_then(|v| v.as_str())?;
    let nested = serde_json::from_str::<Value>(body).ok()?;
    nested
        .get(field)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
}

#[cfg(desktop)]
fn normalize_antigravity_payload(payload: &mut Value) {
    if hook_string(payload, "cli_id").as_deref() != Some("antigravity") {
        return;
    }
    for (source, target) in [
        ("conversationId", "session_id"),
        ("lastUserInput", "prompt"),
    ] {
        if payload.get(target).is_none() {
            if let Some(value) = payload.get(source).cloned() {
                payload[target] = value;
            }
        }
    }
    if payload.get("cwd").is_none() {
        if let Some(cwd) = payload
            .get("workspacePaths")
            .and_then(Value::as_array)
            .and_then(|paths| paths.first())
            .and_then(Value::as_str)
            .map(String::from)
        {
            payload["cwd"] = Value::String(cwd);
        }
    }
    if let Some(tool_call) = payload.get("toolCall").cloned() {
        if payload.get("tool_name").is_none() {
            if let Some(name) = tool_call.get("name").cloned() {
                payload["tool_name"] = name;
            }
        }
        if payload.get("tool_input").is_none() {
            if let Some(args) = tool_call.get("args").cloned() {
                payload["tool_input"] = args;
            }
        }
    }
}

#[cfg(desktop)]
fn cli_context_key(payload: &Value) -> Option<String> {
    let cli_id = hook_string(payload, "cli_id")?;
    if let Some(session_id) = hook_string(payload, "cli_session_id")
        .or_else(|| hook_string(payload, "session_id"))
        .or_else(|| hook_string(payload, "sessionID"))
    {
        return Some(format!("{}:{}", cli_id, session_id));
    }
    let pid = payload.get("pid").and_then(|v| v.as_u64())?;
    Some(format!("{}:pid:{}", cli_id, pid))
}

#[cfg(desktop)]
fn update_context_map(
    contexts: &mut std::collections::HashMap<String, crate::state::CliSessionContext>,
    payload: &Value,
) -> Option<String> {
    let key = cli_context_key(payload)?;
    let context = contexts.entry(key.clone()).or_default();
    if let Some(title) = hook_string(payload, "session_title") {
        context.title = Some(title);
    }
    if let Some(prompt) = hook_prompt(payload) {
        context.last_prompt = Some(prompt.clone());
        if let Some(turn_id) = hook_string(payload, "turn_id") {
            context.cache_turn_prompt(turn_id, prompt);
        }
    }
    if let Some(cwd) = hook_string(payload, "cwd") {
        context.cwd = Some(cwd);
    }
    Some(key)
}

#[cfg(desktop)]
const MAX_PROMPT_CHARS: usize = 300;
#[cfg(desktop)]
const MAX_BODY_CHARS: usize = 500;

#[cfg(desktop)]
fn replace_image_content(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if rest.starts_with("![") {
            if let Some(alt_end) = rest.find("](") {
                let target = &rest[alt_end + 2..];
                if let Some(target_end) = target.find(')') {
                    output.push_str("[图片]");
                    rest = &target[target_end + 1..];
                    continue;
                }
            }
        }

        let is_data_image = rest
            .get(..10)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:image"));
        let is_base64 = rest
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("base64,"));
        if is_data_image || is_base64 {
            let end = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ')' | ']' | '"' | '\'' | '<' | '>')
                })
                .unwrap_or(rest.len());
            output.push_str("[图片]");
            rest = &rest[end..];
            continue;
        }

        if rest
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("<img"))
        {
            if let Some(end) = rest.find('>') {
                output.push_str("[图片]");
                rest = &rest[end + 1..];
                continue;
            }
        }

        let ch = rest.chars().next().unwrap();
        output.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    output
}

#[cfg(desktop)]
fn is_bare_base64(token: &str) -> bool {
    const MIN_BASE64_BYTES: usize = 256;
    token.len() >= MIN_BASE64_BYTES
        && token.len() % 4 == 0
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_' | b'='))
}

#[cfg(desktop)]
fn compact_text(text: &str, max_chars: usize) -> String {
    let text = replace_image_content(text);
    let single_line = text
        .split_whitespace()
        .map(|token| {
            if is_bare_base64(token) {
                "[图片]"
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = single_line.chars();
    let shortened = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        format!("{}…", shortened)
    } else {
        shortened
    }
}

#[cfg(desktop)]
fn compact_prompt(prompt: &str) -> String {
    compact_text(prompt, MAX_PROMPT_CHARS)
}

#[cfg(desktop)]
fn extract_prompt_value(value: &Value, parts: &mut Vec<String>) {
    match value {
        Value::String(text) => parts.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                extract_prompt_value(item, parts);
            }
        }
        Value::Object(map) => {
            let kind = map.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if kind.to_ascii_lowercase().contains("image") {
                parts.push("[图片]".into());
                return;
            }
            for key in ["text", "prompt", "content"] {
                if let Some(value) = map.get(key) {
                    extract_prompt_value(value, parts);
                }
            }
        }
        _ => {}
    }
}

#[cfg(desktop)]
fn prompt_from_value(value: &Value) -> Option<String> {
    let mut parts = Vec::new();
    extract_prompt_value(value, &mut parts);
    let prompt = compact_prompt(&parts.join(" "));
    (!prompt.is_empty()).then_some(prompt)
}

#[cfg(desktop)]
fn hook_prompt(payload: &Value) -> Option<String> {
    if let Some(prompt) = payload.get("prompt").and_then(prompt_from_value) {
        return Some(prompt);
    }
    let body = payload.get("body").and_then(|v| v.as_str())?;
    let nested = serde_json::from_str::<Value>(body).ok()?;
    nested.get("prompt").and_then(prompt_from_value)
}

#[cfg(desktop)]
fn cli_project_name(payload: &Value, context: Option<&crate::state::CliSessionContext>) -> String {
    hook_string(payload, "project_name")
        .or_else(|| hook_string(payload, "project"))
        .or_else(|| {
            let cwd =
                hook_string(payload, "cwd").or_else(|| context.and_then(|ctx| ctx.cwd.clone()))?;
            cwd.trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .filter(|name| !name.is_empty())
                .map(String::from)
        })
        .unwrap_or_default()
}

#[cfg(desktop)]
fn apply_agent_hook_appearance(payload: &mut Value) {
    if payload.get("type").is_none() {
        payload["type"] = Value::String("agent_hook".into());
    }
    if payload.get("tag").is_none() {
        payload["tag"] = Value::String("Agent Hook".into());
    }

    let mut styles = payload
        .get("styles")
        .and_then(|value| value.as_object())
        .cloned()
        .unwrap_or_default();
    for (field, color, background_color) in [
        ("type", "#6D28D9", Some("#F3E8FF")),
        ("tag", "#6D28D9", Some("#F3E8FF")),
        ("title", "#312E81", None),
        ("description", "#475569", None),
        ("body", "#334155", Some("#F8FAFC")),
    ] {
        let value = styles
            .entry(field.to_string())
            .or_insert_with(|| Value::Object(Default::default()));
        if !value.is_object() {
            *value = Value::Object(Default::default());
        }
        let style = value.as_object_mut().unwrap();
        if !style.contains_key("color") {
            style.insert("color".into(), Value::String(color.into()));
        }
        if let Some(background_color) = background_color {
            if !style.contains_key("background_color") {
                style.insert(
                    "background_color".into(),
                    Value::String(background_color.into()),
                );
            }
        }
    }
    payload["styles"] = Value::Object(styles);
}

#[cfg(desktop)]
fn apply_cli_display(
    payload: &mut Value,
    context: Option<crate::state::CliSessionContext>,
    show_project_name: bool,
    show_prompt: bool,
) {
    let cli_id = hook_string(payload, "cli_id").unwrap_or_else(|| "CLI".into());
    let cli_name = hook_string(payload, "cli_name").unwrap_or_else(|| {
        crate::hook::cli_configs::all_cli_metas()
            .into_iter()
            .find(|meta| meta.id == cli_id)
            .map(|meta| meta.name.to_string())
            .unwrap_or(cli_id)
    });
    let prompt = context
        .as_ref()
        .and_then(|ctx| ctx.last_prompt.as_deref())
        .map(compact_prompt)
        .unwrap_or_default();
    let project = cli_project_name(payload, context.as_ref());
    let event_type = hook_string(payload, "event_type").unwrap_or_default();
    let detail = hook_string(payload, "message");
    let body = match (event_type.as_str(), detail) {
        (_, Some(detail)) => compact_text(&detail, MAX_BODY_CHARS),
        ("notification", None) => format!("{} notification", cli_name),
        ("pretooluse", None) => "Waiting for approval...".into(),
        ("posttooluse", None) => "Approval took longer than expected.".into(),
        _ => "Turn completed.".into(),
    };

    let mut title_parts = vec![cli_name];
    if show_project_name && !project.is_empty() {
        title_parts.push(project);
    }
    if show_prompt && !prompt.is_empty() {
        title_parts.push(prompt);
    }
    payload["title"] = Value::String(title_parts.join(" · "));
    payload["body"] = Value::String(body);
    apply_agent_hook_appearance(payload);
}

#[cfg(desktop)]
fn context_for_event(
    context: &mut crate::state::CliSessionContext,
    event_type: &str,
    turn_id: Option<&str>,
) -> crate::state::CliSessionContext {
    let turn_prompt = turn_id.and_then(|turn_id| {
        if event_type == "stop" {
            context.take_prompt_for_turn(turn_id)
        } else {
            context.prompt_for_turn(turn_id).map(str::to_owned)
        }
    });
    let mut selected = context.clone();
    if turn_id.is_some() {
        selected.last_prompt = turn_prompt;
    }
    selected
}

#[cfg(desktop)]
async fn enrich_cli_payload(
    state: &AppState,
    payload: &mut Value,
    show_project_name: bool,
    show_prompt: bool,
) {
    let key = cli_context_key(payload);
    let event_type = hook_string(payload, "event_type").unwrap_or_default();
    let turn_id = hook_string(payload, "turn_id");
    let context = {
        let mut contexts = state.cli_session_contexts.write().await;
        update_context_map(&mut contexts, payload);
        key.and_then(|key| contexts.get_mut(&key))
            .map(|context| context_for_event(context, &event_type, turn_id.as_deref()))
    };
    apply_cli_display(payload, context, show_project_name, show_prompt);
}

#[cfg(desktop)]
fn should_store_prompt_context(payload: &Value) -> bool {
    if hook_string(payload, "cli_id").as_deref() != Some("kimi")
        || hook_string(payload, "hook_event_name").as_deref() != Some("TurnStarted")
    {
        return true;
    }
    hook_string(payload, "origin_kind").as_deref() == Some("user")
}

#[cfg(desktop)]
async fn dispatch_cli_event(state: &AppState, event: NotificationEvent) {
    let event_id = event.id.clone();
    if let Err(error) = state.notification_tx.send(event).await {
        tracing::error!(event_id = %event_id, %error, "Failed to queue CLI hook event");
    }
}

#[cfg(desktop)]
pub async fn cli_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut payload): Json<Value>,
) -> &'static str {
    merge_hook_header(&mut payload, &headers, "x-deepnotifier-cli-id", "cli_id");
    merge_hook_header(
        &mut payload,
        &headers,
        "x-deepnotifier-cli-name",
        "cli_name",
    );
    merge_hook_header(
        &mut payload,
        &headers,
        "x-deepnotifier-event-type",
        "event_type",
    );
    merge_hook_header(
        &mut payload,
        &headers,
        "x-deepnotifier-approval-id",
        "approval_id",
    );
    merge_hook_header(&mut payload, &headers, "x-deepnotifier-pid", "pid");
    normalize_antigravity_payload(&mut payload);

    let config = state.config.read().await;
    if !config.hook.enabled {
        drop(config);
        warn!("CLI hook request rejected because hooks are disabled");
        return "CLI hook disabled";
    }
    let timeout_secs = config.hook.approval_timeout_secs;
    let show_project_name = config.hook.show_project_name;
    let show_prompt = config.hook.show_prompt;
    drop(config);

    let event_type = payload
        .get("event_type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // Prompt/session events only update display context; they never notify.
    if event_type == "session_context" {
        // Kimi TurnStarted also fires for tasks and system-triggered turns.
        // Only a real user turn may replace the last user prompt.
        if should_store_prompt_context(&payload) {
            let mut contexts = state.cli_session_contexts.write().await;
            update_context_map(&mut contexts, &payload);
        }
        return "OK";
    }

    enrich_cli_payload(&state, &mut payload, show_project_name, show_prompt).await;

    match event_type.as_str() {
        "pretooluse" => {
            // approval_id correlates the timeout pair; session_id remains the
            // CLI's real conversation ID for title/prompt lookup.
            let approval_id = payload
                .get("approval_id")
                .and_then(|v| v.as_str())
                .or_else(|| payload.get("session_id").and_then(|v| v.as_str()))
                .unwrap_or("");
            let pid = payload.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let cli_id = payload
                .get("cli_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let cli_name = payload
                .get("cli_name")
                .and_then(|v| v.as_str())
                .unwrap_or(&cli_id)
                .to_string();

            if !approval_id.is_empty() && pid > 0 {
                state.approval_sessions.write().await.insert(
                    approval_id.to_string(),
                    ApprovalSession {
                        start: Instant::now(),
                        pid,
                        cli_id,
                        cli_name,
                    },
                );
            }

            // Still dispatch for history / frontend panel (dispatcher suppresses sound etc.)
            let event = custom::parse_custom_event(&payload, "title", "body", "Info");
            info!("CLI hook pretooluse: approval={}", approval_id);
            dispatch_cli_event(&state, event).await;
        }
        "posttooluse" => {
            let approval_id = payload
                .get("approval_id")
                .and_then(|v| v.as_str())
                .or_else(|| payload.get("session_id").and_then(|v| v.as_str()))
                .unwrap_or("");

            let session = {
                let mut sessions = state.approval_sessions.write().await;
                sessions.remove(approval_id)
            };

            let Some(session) = session else {
                info!(
                    "CLI hook posttooluse: approval {} not found (already expired or cleaned up)",
                    approval_id
                );
                return "OK";
            };

            let elapsed = session.start.elapsed().as_secs();
            if elapsed <= timeout_secs as u64 {
                info!(
                    "CLI hook posttooluse: approval {} elapsed {}s <= {}s, suppressed",
                    approval_id, elapsed, timeout_secs
                );
                return "OK";
            }

            info!(
                "CLI hook posttooluse: approval {} elapsed {}s > {}s, notifying",
                approval_id, elapsed, timeout_secs
            );

            let event = custom::parse_custom_event(&payload, "title", "body", "Info");
            dispatch_cli_event(&state, event).await;
        }
        _ => {
            // stop / notification / etc. — dispatch normally
            let event = custom::parse_custom_event(&payload, "title", "body", "Info");
            info!("CLI hook {}: {}", event_type, event.title);
            dispatch_cli_event(&state, event).await;
        }
    }

    "OK"
}

#[cfg(all(test, desktop))]
mod cli_context_tests {
    use super::*;
    use crate::state::CliSessionContext;

    #[test]
    fn antigravity_camel_case_fields_feed_shared_context() {
        let mut payload = serde_json::json!({
            "cli_id": "antigravity",
            "conversationId": "conversation-1",
            "lastUserInput": "  修复\n构建  ",
            "workspacePaths": ["E:/workspace/demo"],
            "toolCall": { "name": "run_command", "args": { "CommandLine": "cargo test" } }
        });
        normalize_antigravity_payload(&mut payload);
        assert_eq!(payload["session_id"].as_str(), Some("conversation-1"));
        assert_eq!(payload["cwd"].as_str(), Some("E:/workspace/demo"));
        assert_eq!(payload["tool_name"].as_str(), Some("run_command"));

        let mut contexts = std::collections::HashMap::new();
        let key = update_context_map(&mut contexts, &payload).unwrap();
        assert_eq!(key, "antigravity:conversation-1");
        assert_eq!(contexts[&key].last_prompt.as_deref(), Some("修复 构建"));
        assert_eq!(contexts[&key].cwd.as_deref(), Some("E:/workspace/demo"));
    }

    #[test]
    fn prompt_context_is_cached_by_real_session_id() {
        let mut contexts = std::collections::HashMap::new();
        let prompt = serde_json::json!({
            "cli_id": "codex",
            "session_id": "thread-1",
            "turn_id": "turn-1",
            "prompt": "  构建\n安装包  "
        });
        let key = update_context_map(&mut contexts, &prompt).unwrap();
        assert_eq!(key, "codex:thread-1");
        assert_eq!(contexts[&key].last_prompt.as_deref(), Some("构建 安装包"));
        assert_eq!(
            contexts[&key].prompt_for_turn("turn-1"),
            Some("构建 安装包")
        );

        let title = serde_json::json!({
            "cli_id": "codex",
            "session_id": "thread-1",
            "session_title": "Release build"
        });
        update_context_map(&mut contexts, &title);
        let context = &contexts[&key];
        assert_eq!(context.title.as_deref(), Some("Release build"));
        assert_eq!(context.last_prompt.as_deref(), Some("构建 安装包"));
    }

    #[test]
    fn stop_shows_last_prompt_instead_of_session_title() {
        let mut payload = serde_json::json!({
            "cli_id": "kimi",
            "event_type": "stop",
            "last_assistant_message": "Done"
        });
        apply_cli_display(
            &mut payload,
            Some(CliSessionContext {
                title: Some("修复登录页".into()),
                last_prompt: Some("重新构建\nMSI".into()),
                cwd: None,
                ..Default::default()
            }),
            false,
            true,
        );
        assert_eq!(payload["title"].as_str(), Some("Kimi Code · 重新构建 MSI"));
        assert_eq!(payload["body"].as_str(), Some("Turn completed."));
    }

    fn queued_kimi_context() -> CliSessionContext {
        let mut context = CliSessionContext::default();
        context.last_prompt = Some("提示词 B".into());
        context.cache_turn_prompt("turn-1".into(), "提示词 A".into());
        context.cache_turn_prompt("turn-2".into(), "提示词 B".into());
        context
    }

    #[test]
    fn kimi_stop_uses_the_prompt_for_each_completed_turn() {
        let mut context = queued_kimi_context();
        let first = context_for_event(&mut context, "stop", Some("turn-1"));
        assert_eq!(first.last_prompt.as_deref(), Some("提示词 A"));
        let second = context_for_event(&mut context, "stop", Some("turn-2"));
        assert_eq!(second.last_prompt.as_deref(), Some("提示词 B"));
        assert!(context.turn_prompts.is_empty());
    }

    #[test]
    fn kimi_out_of_order_stops_keep_the_correct_prompts() {
        let mut context = queued_kimi_context();
        let second = context_for_event(&mut context, "stop", Some("turn-2"));
        assert_eq!(second.last_prompt.as_deref(), Some("提示词 B"));
        let first = context_for_event(&mut context, "stop", Some("turn-1"));
        assert_eq!(first.last_prompt.as_deref(), Some("提示词 A"));
    }

    #[test]
    fn kimi_unknown_turn_does_not_borrow_another_prompt() {
        let mut context = queued_kimi_context();
        let unknown = context_for_event(&mut context, "stop", Some("turn-unknown"));
        assert_eq!(unknown.last_prompt, None);
        let legacy = context_for_event(&mut context, "stop", None);
        assert_eq!(legacy.last_prompt.as_deref(), Some("提示词 B"));
    }

    #[test]
    fn turn_prompt_cache_is_bounded_and_updates_existing_turns() {
        let mut context = CliSessionContext::default();
        for index in 0..33 {
            context.cache_turn_prompt(format!("turn-{index}"), format!("提示词 {index}"));
        }
        assert_eq!(context.turn_prompts.len(), 32);
        assert_eq!(context.prompt_for_turn("turn-0"), None);
        assert_eq!(context.prompt_for_turn("turn-1"), Some("提示词 1"));

        context.cache_turn_prompt("turn-32".into(), "更新后的提示词".into());
        assert_eq!(context.turn_prompts.len(), 32);
        assert_eq!(context.prompt_for_turn("turn-32"), Some("更新后的提示词"));
    }

    #[test]
    fn missing_prompt_shows_only_cli_name() {
        let mut payload = serde_json::json!({
            "cli_id": "claude",
            "event_type": "stop"
        });
        apply_cli_display(&mut payload, None, false, true);
        assert_eq!(payload["title"].as_str(), Some("Claude Code"));
        assert_eq!(payload["body"].as_str(), Some("Turn completed."));
    }

    #[test]
    fn notification_shows_prompt_in_title_and_keeps_message() {
        let mut payload = serde_json::json!({
            "cli_id": "qoder",
            "event_type": "notification",
            "message": "Permission required"
        });
        apply_cli_display(
            &mut payload,
            Some(CliSessionContext {
                title: None,
                last_prompt: Some("run the tests".into()),
                cwd: None,
                ..Default::default()
            }),
            false,
            true,
        );
        assert_eq!(payload["title"].as_str(), Some("Qoder · run the tests"));
        assert_eq!(payload["body"].as_str(), Some("Permission required"));
    }

    #[test]
    fn project_and_prompt_switches_control_title_content() {
        let mut payload = serde_json::json!({
            "cli_id": "claude",
            "event_type": "stop",
            "last_assistant_message": "Done"
        });
        apply_cli_display(
            &mut payload,
            Some(CliSessionContext {
                title: None,
                last_prompt: Some("修复\n登录页".into()),
                cwd: Some("E:\\GoProject\\deepNotifier".into()),
                ..Default::default()
            }),
            true,
            true,
        );
        assert_eq!(
            payload["title"].as_str(),
            Some("Claude Code · deepNotifier · 修复 登录页")
        );
        assert_eq!(payload["body"].as_str(), Some("Turn completed."));

        apply_cli_display(
            &mut payload,
            Some(CliSessionContext {
                title: None,
                last_prompt: Some("修复\n登录页".into()),
                cwd: Some("E:\\GoProject\\deepNotifier".into()),
                ..Default::default()
            }),
            false,
            false,
        );
        assert_eq!(payload["title"].as_str(), Some("Claude Code"));
    }

    #[test]
    fn kimi_only_caches_user_turns() {
        let user_turn = serde_json::json!({
            "cli_id": "kimi",
            "hook_event_name": "TurnStarted",
            "origin_kind": "user"
        });
        let task_turn = serde_json::json!({
            "cli_id": "kimi",
            "hook_event_name": "TurnStarted",
            "origin_kind": "task"
        });
        let prompt_submit = serde_json::json!({
            "cli_id": "kimi",
            "hook_event_name": "UserPromptSubmit"
        });
        assert!(should_store_prompt_context(&user_turn));
        assert!(!should_store_prompt_context(&task_turn));
        assert!(should_store_prompt_context(&prompt_submit));
    }

    #[test]
    fn structured_prompt_keeps_text_and_replaces_images() {
        let mut contexts = std::collections::HashMap::new();
        let payload = serde_json::json!({
            "cli_id": "kimi",
            "session_id": "thread-images",
            "prompt": [
                {
                    "type": "text",
                    "text": "  分析\r\n\r\n截图 ![预览](data:image/png;base64,AAAA)  "
                },
                {
                    "type": "image",
                    "source": { "data": "a".repeat(2000) }
                }
            ]
        });
        update_context_map(&mut contexts, &payload);
        let prompt = contexts["kimi:thread-images"].last_prompt.as_deref();
        assert_eq!(prompt, Some("分析 截图 [图片] [图片]"));
        assert!(!prompt.unwrap().contains("base64"));
    }

    #[test]
    fn prompt_compaction_is_unicode_safe_and_collapses_whitespace() {
        assert_eq!(
            compact_prompt("  第一行\r\n\n第二行\t第三行  "),
            "第一行 第二行 第三行"
        );
        let prompt = compact_prompt(&"汉".repeat(MAX_PROMPT_CHARS + 1));
        assert_eq!(prompt.chars().count(), MAX_PROMPT_CHARS + 1);
        assert!(prompt.ends_with('…'));
        assert_eq!(
            compact_prompt(&format!("图片 {}", "a".repeat(256))),
            "图片 [图片]"
        );
    }

    #[test]
    fn notification_body_is_compacted_and_images_are_removed() {
        let mut payload = serde_json::json!({
            "cli_id": "claude",
            "event_type": "notification",
            "message": format!(
                "完成\r\n\r\n![截图](data:image/png;base64,AAAA)\n{}",
                "汉".repeat(MAX_BODY_CHARS)
            )
        });
        apply_cli_display(&mut payload, None, false, false);
        let body = payload["body"].as_str().unwrap();
        assert!(body.starts_with("完成 [图片] "));
        assert_eq!(body.chars().count(), MAX_BODY_CHARS + 1);
        assert!(body.ends_with('…'));
        assert!(!body.contains('\n'));
        assert!(!body.contains("base64"));
    }

    #[test]
    fn agent_hook_colors_default_without_overriding_source_styles() {
        let mut payload = serde_json::json!({
            "cli_id": "kimi",
            "event_type": "stop",
            "type": "custom_agent",
            "styles": {
                "title": { "background_color": "#EEF2FF" }
            }
        });
        apply_cli_display(&mut payload, None, false, false);

        assert_eq!(payload["type"], "custom_agent");
        assert_eq!(payload["tag"], "Agent Hook");
        assert_eq!(payload["styles"]["type"]["color"], "#6D28D9");
        assert_eq!(payload["styles"]["tag"]["background_color"], "#F3E8FF");
        assert_eq!(payload["styles"]["title"]["color"], "#312E81");
        assert_eq!(payload["styles"]["title"]["background_color"], "#EEF2FF");
        assert_eq!(payload["styles"]["body"]["background_color"], "#F8FAFC");
        assert!(payload["styles"].get("url").is_none());
    }

    #[test]
    fn legacy_wrapped_payload_is_still_understood() {
        let payload = serde_json::json!({
            "body": "{\"session_id\":\"abc\",\"prompt\":\"build it\"}"
        });
        assert_eq!(hook_string(&payload, "session_id").as_deref(), Some("abc"));
        assert_eq!(hook_string(&payload, "prompt").as_deref(), Some("build it"));
    }
}
