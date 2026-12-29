use crate::config::schema::{HttpMethod, PollEndpoint};
use crate::notifier::dispatcher::{NotificationEvent, NotificationSource, Severity};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub struct PollResult {
    pub events: Vec<NotificationEvent>,
    pub content_hash: u64,
}

fn todo_event(endpoint: &PollEndpoint, payload: &serde_json::Value) -> NotificationEvent {
    let mut payload = payload.clone();
    payload["type"] = serde_json::Value::String("todo".into());
    let severity = payload
        .get("severity")
        .and_then(|value| value.as_str())
        .unwrap_or("Info");
    let mut event = crate::webhook::custom::parse_custom_event(&payload, "title", "body", severity);
    event.source = NotificationSource::Poll {
        endpoint_name: endpoint.name.clone(),
    };
    event
}

pub fn parse_response(endpoint: &PollEndpoint, status: u16, body: &str) -> PollResult {
    let content_hash = compute_hash(body);
    let payload = serde_json::from_str::<serde_json::Value>(body).ok();
    let todo_payloads = payload.as_ref().and_then(|value| {
        if let Some(todos) = value.get("todos").and_then(|value| value.as_array()) {
            Some(todos.clone())
        } else if value.get("type").and_then(|value| value.as_str()) == Some("todo") {
            Some(vec![value.clone()])
        } else {
            None
        }
    });

    if let Some(payloads) = todo_payloads {
        return PollResult {
            events: payloads
                .iter()
                .map(|payload| todo_event(endpoint, payload))
                .collect(),
            content_hash,
        };
    }

    PollResult {
        events: vec![NotificationEvent {
            id: uuid::Uuid::new_v4().to_string(),
            source: NotificationSource::Poll {
                endpoint_name: endpoint.name.clone(),
            },
            event_type: "poll.response".into(),
            notification_type: None,
            title: format!("Poll: {}", endpoint.name),
            tag: None,
            tags: None,
            description: None,
            body: format!("Status: {} | Hash: {:016x}", status, content_hash),
            severity: Severity::Info,
            timestamp: chrono::Local::now(),
            raw_payload: payload,
            url: Some(endpoint.url.clone()),
            pid: None,
            todo: None,
            expires_at: None,
            project: None,
            handling_prompt: None,
            handling_state: None,
            device_state: None,
            styles: None,
        }],
        content_hash,
    }
}

pub async fn poll_endpoint(endpoint: &PollEndpoint) -> Result<PollResult, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(endpoint.timeout_secs))
        .build()
        .map_err(|e| format!("Failed to build client: {}", e))?;
    let mut request = match endpoint.method {
        HttpMethod::GET => client.get(&endpoint.url),
        HttpMethod::POST => client.post(&endpoint.url),
    };

    for (key, value) in &endpoint.headers {
        request = request.header(key.as_str(), value.as_str());
    }

    if let Some(body) = &endpoint.body {
        request = request.body(body.clone());
    }

    let response = request
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {}", status));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response: {}", e))?;
    Ok(parse_response(endpoint, status.as_u16(), &body))
}

pub fn compute_hash(content: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn endpoint() -> PollEndpoint {
        PollEndpoint {
            id: "poll-1".into(),
            name: "Tasks".into(),
            url: "https://example.com/todos".into(),
            interval_secs: 60,
            timeout_secs: 30,
            method: HttpMethod::GET,
            headers: HashMap::new(),
            body: None,
            enabled: true,
        }
    }

    #[test]
    fn parses_legacy_todo_list() {
        let result = parse_response(
            &endpoint(),
            200,
            r#"{"todos":[{"id":"todo-1","text":"Release","due_date":"2026-08-01"}]}"#,
        );
        assert_eq!(result.events.len(), 1);
        let todo = result.events[0].todo.as_ref().unwrap();
        assert_eq!(todo.id, "todo-1");
        assert_eq!(todo.text, "Release");
        assert_eq!(todo.due_date, "2026-08-01");
        assert_eq!(result.events[0].event_type, "todo");
    }

    #[test]
    fn parses_single_todo_notification() {
        let result = parse_response(
            &endpoint(),
            200,
            r#"{"type":"todo","id":"todo-2","title":"Review","completed":true}"#,
        );
        let todo = result.events[0].todo.as_ref().unwrap();
        assert_eq!(todo.text, "Review");
        assert_eq!(todo.completed, Some(true));
    }

    #[test]
    fn keeps_generic_poll_notification_for_other_responses() {
        let result = parse_response(&endpoint(), 200, r#"{"status":"ok"}"#);
        assert!(result.events[0].todo.is_none());
        assert_eq!(result.events[0].event_type, "poll.response");
    }
}
