use crate::notifier::dispatcher::{NotificationEvent, NotificationSource, Severity};
use chrono::Local;
use dn_core::{NotificationDisplayStyles, NotificationProject, TodoEvent};
use serde_json::Value;
use uuid::Uuid;

fn extract_by_path(payload: &Value, path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let mut current = payload;
    for key in path.split('.') {
        current = current.get(key)?;
    }
    match current {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Null => None,
        _ => Some(current.to_string()),
    }
}

/// If the body string is JSON, extract human-readable fields.
/// Otherwise return the original string unchanged.
fn clean_json_body(raw: &str) -> String {
    let v: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return raw.to_string(),
    };
    match v {
        serde_json::Value::Object(ref map) => {
            // Try common human-readable keys in priority order
            for key in &["message", "text", "content", "title", "name"] {
                if let Some(val) = map.get(*key) {
                    if let Some(s) = val.as_str() {
                        if !s.is_empty() {
                            return s.to_string();
                        }
                    }
                }
            }
            // If no standard key found, show a summary instead of raw JSON
            let keys: Vec<&str> = map.keys().map(|k| k.as_str()).collect();
            if keys.len() == 1 {
                // Single-key object: show its value
                if let Some(val) = map.values().next() {
                    return clean_json_body(&val.to_string());
                }
            }
            format!("({} fields: {})", keys.len(), keys.join(", "))
        }
        serde_json::Value::String(s) => s,
        serde_json::Value::Array(ref arr) => {
            if arr.is_empty() {
                return "(empty)".to_string();
            }
            if arr.len() == 1 {
                return clean_json_body(&arr[0].to_string());
            }
            format!("[{} items]", arr.len())
        }
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Null => "(no data)".to_string(),
    }
}

fn optional_string(payload: &Value, field: &str) -> Option<String> {
    payload
        .get(field)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(String::from)
}

fn optional_string_array(payload: &Value, field: &str) -> Option<Vec<String>> {
    payload.get(field).and_then(|value| {
        value.as_array().map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(String::from)
                .collect()
        })
    })
}

fn parse_project(payload: &Value) -> Option<NotificationProject> {
    let nested = payload.get("project").filter(|value| value.is_object());
    let path = optional_string(payload, "cwd").or_else(|| {
        nested
            .and_then(|project| project.get("path"))
            .and_then(|value| value.as_str())
            .map(String::from)
    });
    let name = optional_string(payload, "project_name")
        .or_else(|| optional_string(payload, "project"))
        .or_else(|| {
            nested
                .and_then(|project| project.get("name"))
                .and_then(|value| value.as_str())
                .map(String::from)
        })
        .or_else(|| {
            path.as_deref().and_then(|path| {
                path.trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next()
                    .filter(|name| !name.is_empty())
                    .map(String::from)
            })
        });
    let source_id = optional_string(payload, "source_project_id").or_else(|| {
        nested
            .and_then(|project| project.get("source_id"))
            .and_then(|value| value.as_str())
            .map(String::from)
    });
    if name.is_none() && source_id.is_none() && path.is_none() {
        return None;
    }
    Some(NotificationProject {
        name,
        source_id,
        path,
    })
}

fn parse_styles(payload: &Value) -> Option<NotificationDisplayStyles> {
    payload
        .get("styles")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

fn parse_severity(s: &str) -> Severity {
    match s.to_lowercase().as_str() {
        "warning" => Severity::Warning,
        "critical" => Severity::Critical,
        _ => Severity::Info,
    }
}

pub fn parse_custom_event(
    payload: &Value,
    title_path: &str,
    body_path: &str,
    severity_str: &str,
) -> NotificationEvent {
    // Detect CLI hook events by payload fields (cli_id + event_type)
    let cli_id = payload
        .get("cli_id")
        .and_then(|v| v.as_str())
        .map(String::from);
    let hook_event = payload
        .get("event_type")
        .and_then(|v| v.as_str())
        .map(String::from);
    let pid = payload
        .get("pid")
        .and_then(|v| v.as_u64())
        .map(|n| n as u32);

    let (source, event_type) = match (cli_id, hook_event) {
        (Some(name), Some(ev)) => (NotificationSource::Hook { cli_name: name }, ev),
        _ => (NotificationSource::Custom, "custom.webhook".into()),
    };

    let todo_text = payload
        .get("text")
        .and_then(|v| v.as_str())
        .map(String::from);
    let raw_title = extract_by_path(payload, title_path)
        .or_else(|| {
            payload
                .get("title")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
        .or_else(|| todo_text.clone())
        .unwrap_or_default();

    let raw_body = extract_by_path(payload, body_path)
        .or_else(|| {
            payload
                .get("body")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
        .or_else(|| todo_text.clone())
        .unwrap_or_default();

    let (title, body) = match &source {
        NotificationSource::Hook { .. } => {
            (clean_json_body(&raw_title), clean_json_body(&raw_body))
        }
        _ => (raw_title.clone(), raw_body),
    };

    let severity = parse_severity(severity_str);
    let is_todo = payload.get("type").and_then(|v| v.as_str()) == Some("todo")
        || payload.get("event_type").and_then(|v| v.as_str()) == Some("todo");
    let todo = is_todo.then(|| TodoEvent {
        id: payload
            .get("todo_id")
            .or_else(|| payload.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        text: todo_text.unwrap_or_else(|| raw_title.clone()),
        due_date: payload
            .get("due_date")
            .or_else(|| payload.get("due_at"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        completed: payload.get("completed").and_then(|v| v.as_bool()),
    });

    let raw_payload = match &source {
        NotificationSource::Hook { .. } => None,
        _ => Some(payload.clone()),
    };

    NotificationEvent {
        id: Uuid::new_v4().to_string(),
        source,
        event_type: if todo.is_some() {
            "todo".into()
        } else {
            event_type
        },
        notification_type: optional_string(payload, "type")
            .or_else(|| optional_string(payload, "notification_type")),
        title,
        tag: optional_string(payload, "tag"),
        tags: optional_string_array(payload, "tags"),
        description: optional_string(payload, "description"),
        body,
        severity,
        timestamp: Local::now(),
        raw_payload,
        url: optional_string(payload, "url").or_else(|| optional_string(payload, "link")),
        pid,
        todo,
        expires_at: None,
        project: parse_project(payload),
        handling_prompt: optional_string(payload, "handling_prompt").or_else(|| {
            payload
                .get("handling")
                .and_then(|handling| handling.get("prompt"))
                .and_then(|value| value.as_str())
                .map(String::from)
        }),
        handling_state: None,
        device_state: None,
        styles: parse_styles(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_todo_webhook_without_losing_notification_fields() {
        let event = parse_custom_event(
            &serde_json::json!({
                "type": "todo",
                "id": "todo-123",
                "title": "Release",
                "body": "Verify the installer",
                "due_date": "2026-08-01"
            }),
            "title",
            "body",
            "Info",
        );
        assert_eq!(event.event_type, "todo");
        assert_eq!(event.title, "Release");
        assert_eq!(event.body, "Verify the installer");
        let todo = event.todo.unwrap();
        assert_eq!(todo.id, "todo-123");
        assert_eq!(todo.text, "Release");
        assert_eq!(todo.due_date, "2026-08-01");
        assert_eq!(todo.completed, None);
    }

    #[test]
    fn cli_hook_does_not_retain_raw_payload() {
        let event = parse_custom_event(
            &serde_json::json!({
                "cli_id": "kimi",
                "event_type": "stop",
                "title": "Kimi Code",
                "body": "Done",
                "prompt": [{ "type": "image", "source": { "data": "a".repeat(2000) } }]
            }),
            "title",
            "body",
            "Info",
        );
        assert!(event.raw_payload.is_none());
    }

    #[test]
    fn ordinary_webhook_has_no_todo_payload() {
        let event = parse_custom_event(
            &serde_json::json!({"title":"Deploy","body":"Done"}),
            "title",
            "body",
            "Info",
        );
        assert!(event.todo.is_none());
        assert_eq!(event.event_type, "custom.webhook");
    }

    #[test]
    fn display_fields_are_mapped_and_all_are_optional() {
        let event = parse_custom_event(
            &serde_json::json!({
                "type": "agent_hook",
                "title": "Agent Hook completed",
                "tag": "Agent Hook",
                "tags": ["backend", "production", " production ", ""],
                "description": "Automation completed successfully.",
                "body": "Node analysis finished.",
                "url": "https://example.com/tasks/HK-0824",
                "styles": {
                    "title": { "color": "#172B4D", "background_color": "#EEF2FF" },
                    "url": { "color": "#FFFFFF", "background_color": "#0052CC" }
                }
            }),
            "title",
            "body",
            "Info",
        );
        assert_eq!(event.notification_type.as_deref(), Some("agent_hook"));
        assert_eq!(event.tag.as_deref(), Some("Agent Hook"));
        assert_eq!(
            event.tags,
            Some(vec![
                "backend".into(),
                "production".into(),
                "production".into()
            ])
        );
        assert_eq!(
            event.description.as_deref(),
            Some("Automation completed successfully.")
        );
        assert_eq!(
            event.url.as_deref(),
            Some("https://example.com/tasks/HK-0824")
        );
        let styles = event.styles.as_ref().unwrap();
        assert_eq!(
            styles.title.as_ref().unwrap().color.as_deref(),
            Some("#172B4D")
        );
        assert_eq!(
            styles.title.as_ref().unwrap().background_color.as_deref(),
            Some("#EEF2FF")
        );
        assert!(serde_json::to_value(styles).unwrap().get("url").is_none());

        let empty = parse_custom_event(&serde_json::json!({}), "title", "body", "Info");
        assert_eq!(empty.title, "");
        assert_eq!(empty.body, "");
        assert_eq!(empty.notification_type, None);
        assert_eq!(empty.tag, None);
        assert_eq!(empty.tags, None);
        assert_eq!(empty.description, None);
        assert_eq!(empty.url, None);
        assert_eq!(empty.styles, None);
    }
}
