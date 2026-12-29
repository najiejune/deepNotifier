use chrono::Local;
use dn_core::*;

fn sample_event() -> NotificationEvent {
    NotificationEvent {
        id: "550e8400-e29b-41d4-a716-446655440000".into(),
        source: NotificationSource::GitHub,
        event_type: "pull_request.opened".into(),
        notification_type: None,
        title: "PR #42 opened".into(),
        tag: None,
        tags: None,
        description: None,
        body: "feat: mobile".into(),
        severity: Severity::Warning,
        timestamp: Local::now(),
        raw_payload: None,
        url: Some("https://example.com/pr/42".into()),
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

#[test]
fn optional_display_fields_roundtrip_and_default_when_missing() {
    let mut event = sample_event();
    event.notification_type = Some("agent_hook".into());
    event.tag = Some("Agent Hook".into());
    event.tags = Some(vec!["backend".into(), "production".into()]);
    event.description = Some("Automation completed.".into());
    event.styles = Some(NotificationDisplayStyles {
        title: Some(NotificationFieldStyle {
            color: Some("#172B4D".into()),
            background_color: Some("#EEF2FF".into()),
        }),
        ..NotificationDisplayStyles::default()
    });
    let json = serde_json::to_string(&event).unwrap();
    assert!(json.contains("\"type\":\"agent_hook\""));
    let restored: NotificationEvent = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.notification_type.as_deref(), Some("agent_hook"));
    assert_eq!(restored.tag.as_deref(), Some("Agent Hook"));
    assert_eq!(
        restored.tags,
        Some(vec!["backend".into(), "production".into()])
    );
    assert_eq!(
        restored.description.as_deref(),
        Some("Automation completed.")
    );
    let title_style = restored.styles.as_ref().unwrap().title.as_ref().unwrap();
    assert_eq!(title_style.color.as_deref(), Some("#172B4D"));
    assert_eq!(title_style.background_color.as_deref(), Some("#EEF2FF"));

    let without_display_fields = serde_json::json!({
        "id": "event-1",
        "source": "Custom",
        "event_type": "custom.webhook",
        "severity": "Info",
        "timestamp": "2026-12-10T12:00:00+08:00",
        "raw_payload": null,
        "url": null
    });
    let restored: NotificationEvent = serde_json::from_value(without_display_fields).unwrap();
    assert_eq!(restored.title, "");
    assert_eq!(restored.body, "");
    assert_eq!(restored.notification_type, None);
    assert_eq!(restored.tag, None);
    assert_eq!(restored.tags, None);
    assert_eq!(restored.description, None);
    assert_eq!(restored.styles, None);

    let mut null_text_fields = serde_json::to_value(&restored).unwrap();
    null_text_fields["title"] = serde_json::Value::Null;
    null_text_fields["body"] = serde_json::Value::Null;
    let restored: NotificationEvent = serde_json::from_value(null_text_fields).unwrap();
    assert_eq!(restored.title, "");
    assert_eq!(restored.body, "");
}

#[test]
fn server_notification_roundtrip() {
    let msg = ServerMessage::Notification {
        v: 1,
        event: sample_event(),
    };
    let json = serde_json::to_string(&msg).unwrap();
    let parsed: ServerMessage = serde_json::from_str(&json).unwrap();
    match parsed {
        ServerMessage::Notification { v, event } => {
            assert_eq!(v, 1);
            assert_eq!(event.id, "550e8400-e29b-41d4-a716-446655440000");
            assert_eq!(event.severity, Severity::Warning);
        }
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn wire_format_matches_protocol_doc() {
    // Exact shapes from docs/protocol-v1.md must parse.
    let hello: ServerMessage = serde_json::from_str(
        r#"{"v":1,"type":"hello","server_time":"2025-01-01T12:00:00+08:00","missed_events":3}"#,
    )
    .unwrap();
    assert!(matches!(
        hello,
        ServerMessage::Hello {
            missed_events: 3,
            ..
        }
    ));

    let ping: ServerMessage =
        serde_json::from_str(r#"{"v":1,"type":"ping","ts":1700000000}"#).unwrap();
    assert!(matches!(ping, ServerMessage::Ping { ts: 1700000000, .. }));

    let pong: ClientMessage =
        serde_json::from_str(r#"{"v":1,"type":"pong","ts":1700000000}"#).unwrap();
    assert!(matches!(pong, ClientMessage::Pong { .. }));

    let ack: ClientMessage =
        serde_json::from_str(r#"{"v":1,"type":"ack","ids":["a","b"]}"#).unwrap();
    assert!(matches!(ack, ClientMessage::Ack { .. }));

    let auth: ServerMessage =
        serde_json::from_str(r#"{"v":1,"type":"auth_required","method":"basic"}"#).unwrap();
    assert!(matches!(
        auth,
        ServerMessage::AuthRequired {
            method: ServerAuthMethod::Basic,
            ..
        }
    ));

    let hello_c: ClientMessage =
        serde_json::from_str(r#"{"v":1,"type":"hello","platform":"ios","app_version":"0.2.0"}"#)
            .unwrap();
    assert!(matches!(
        hello_c,
        ClientMessage::Hello {
            platform: Platform::Ios,
            ..
        }
    ));
}

#[test]
fn desktop_platforms_are_explicit_and_unknown_platforms_are_tolerated() {
    for (platform, expected) in [
        (Platform::Windows, "\"windows\""),
        (Platform::Macos, "\"macos\""),
        (Platform::Linux, "\"linux\""),
    ] {
        assert_eq!(serde_json::to_string(&platform).unwrap(), expected);
    }

    let hello: ClientMessage = serde_json::from_str(
        r#"{"v":1,"type":"hello","platform":"windows","app_version":"0.1.0"}"#,
    )
    .unwrap();
    assert!(matches!(
        hello,
        ClientMessage::Hello {
            platform: Platform::Windows,
            ..
        }
    ));
    let future: Platform = serde_json::from_str("\"freebsd\"").unwrap();
    assert_eq!(future, Platform::Unknown);
}

#[test]
fn missing_v_field_defaults_to_one() {
    let ping: ServerMessage = serde_json::from_str(r#"{"type":"ping","ts":1}"#).unwrap();
    assert!(matches!(ping, ServerMessage::Ping { v: 1, .. }));
}

#[test]
fn auth_required_reason_is_optional_and_forward_compatible() {
    let legacy: ServerMessage =
        serde_json::from_str(r#"{"v":1,"type":"auth_required","method":"basic"}"#).unwrap();
    assert!(matches!(
        legacy,
        ServerMessage::AuthRequired { reason: None, .. }
    ));

    let expired: ServerMessage = serde_json::from_str(
        r#"{"v":1,"type":"auth_required","method":"basic","reason":"token_expired"}"#,
    )
    .unwrap();
    assert!(matches!(
        expired,
        ServerMessage::AuthRequired {
            reason: Some(AuthRequiredReason::TokenExpired),
            ..
        }
    ));
}

#[test]
fn authentication_and_registration_use_correlated_websocket_messages() {
    let authenticate = ClientMessage::Authenticate {
        v: 1,
        request_id: "req-auth".into(),
        credentials: AuthCredentials::Basic {
            username: "alice".into(),
            password: "secret".into(),
        },
    };
    assert_eq!(
        serde_json::to_value(authenticate).unwrap(),
        serde_json::json!({
            "v": 1,
            "type": "authenticate",
            "request_id": "req-auth",
            "method": "basic",
            "username": "alice",
            "password": "secret"
        })
    );
    assert!(serde_json::from_str::<ClientMessage>(
        r#"{"v":1,"type":"authenticate","request_id":"legacy","method":"token","api_token":"dnp_legacy"}"#
    )
    .is_err());
    let authenticated = ServerMessage::Authenticated {
        v: 1,
        request_id: "req-auth".into(),
    };
    assert_eq!(
        serde_json::to_value(authenticated).unwrap(),
        serde_json::json!({
            "v": 1,
            "type": "authenticated",
            "request_id": "req-auth"
        })
    );

    let registered: ServerMessage = serde_json::from_str(
        r#"{"v":1,"type":"device_registered","request_id":"req-register","device_id":"dev-1","ws_token":"ws-1","ws_token_expires_at":"2027-01-01T00:00:00Z","user":{"username":"alice","display_name":"Alice"}}"#,
    )
    .unwrap();
    match registered {
        ServerMessage::DeviceRegistered {
            request_id,
            registration,
            ..
        } => {
            assert_eq!(request_id, "req-register");
            assert_eq!(registration.device_id, "dev-1");
            assert_eq!(registration.ws_token_expires_at, "2027-01-01T00:00:00Z");
            let user = registration.user.unwrap();
            assert_eq!(user.username, "alice");
            assert_eq!(user.display_name.as_deref(), Some("Alice"));
        }
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn domestic_push_providers_and_revocations_roundtrip() {
    for provider in [
        PushProvider::Firebase,
        PushProvider::Huawei,
        PushProvider::Honor,
        PushProvider::Xiaomi,
        PushProvider::Oppo,
        PushProvider::Vivo,
        PushProvider::Meizu,
    ] {
        let encoded = serde_json::to_string(&provider).unwrap();
        assert_eq!(
            serde_json::from_str::<PushProvider>(&encoded).unwrap(),
            provider
        );
    }

    let revoked: ServerMessage =
        serde_json::from_str(r#"{"v":1,"type":"credentials_revoked","reason":"token_revoked"}"#)
            .unwrap();
    assert!(matches!(revoked, ServerMessage::CredentialsRevoked { .. }));
}

#[test]
fn todo_payload_is_optional_and_roundtrips() {
    let legacy = serde_json::to_value(sample_event()).unwrap();
    let decoded: NotificationEvent = serde_json::from_value(legacy).unwrap();
    assert!(decoded.todo.is_none());

    let mut event = sample_event();
    event.event_type = "todo".into();
    event.todo = Some(TodoEvent {
        id: "todo-123".into(),
        text: "Release".into(),
        due_date: "2026-08-01".into(),
        completed: None,
    });
    let json = serde_json::to_string(&event).unwrap();
    assert!(!json.contains("completed"));
    let decoded: NotificationEvent = serde_json::from_str(&json).unwrap();
    let todo = decoded.todo.unwrap();
    assert_eq!(todo.id, "todo-123");
    assert_eq!(todo.text, "Release");
    assert_eq!(todo.completed, None);
}

#[test]
fn interaction_feedback_and_capabilities_roundtrip() {
    let server_hello = ServerMessage::Hello {
        v: 1,
        server_time: "2025-01-01T12:00:00+08:00".into(),
        missed_events: 0,
        capabilities: CLIENT_CAPABILITIES
            .iter()
            .map(|value| value.to_string())
            .collect(),
    };
    let encoded = serde_json::to_string(&server_hello).unwrap();
    assert!(encoded.contains("notification_feedback"));
    assert!(encoded.contains("backfill_state"));
    assert!(encoded.contains("expiration"));

    let feedback = ClientMessage::NotificationFeedback {
        v: 1,
        event_id: "event-1".into(),
        action: NotificationFeedbackAction::Opened,
        occurred_at: "2025-01-01T12:01:00+08:00".into(),
    };
    assert_eq!(
        serde_json::to_value(feedback).unwrap(),
        serde_json::json!({
            "v": 1,
            "type": "notification_feedback",
            "event_id": "event-1",
            "action": "opened",
            "occurred_at": "2025-01-01T12:01:00+08:00"
        })
    );
}

#[test]
fn expiry_and_device_state_are_optional_and_control_reminders() {
    let mut event = sample_event();
    assert!(event.expires_at.is_none());
    assert!(event.device_state.is_none());
    assert!(!event.is_expired_at(Local::now()));
    assert!(!event.was_handled());

    event.expires_at = Some(Local::now() - chrono::Duration::seconds(1));
    assert!(event.is_expired_at(Local::now()));
    event.expires_at = None;
    event.device_state = Some(NotificationDeviceState {
        opened_at: Some(Local::now()),
        closed_at: None,
        popup_shown: true,
    });
    assert!(event.was_handled());

    let decoded: NotificationEvent =
        serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();
    let state = decoded.device_state.unwrap();
    assert!(state.opened_at.is_some());
    assert!(state.popup_shown);
}

#[test]
fn severity_serialization_is_pascal_case() {
    assert_eq!(
        serde_json::to_string(&Severity::Critical).unwrap(),
        "\"Critical\""
    );
    assert_eq!(
        serde_json::to_string(&NotificationSource::GitLab).unwrap(),
        "\"GitLab\""
    );
}

#[test]
fn ws_token_rotation_roundtrip_without_rotation_capability() {
    let rotated = ServerMessage::WsTokenRotated {
        v: 1,
        rotation_id: "rot-1".into(),
        ws_token: "wst_new".into(),
        expires_at: "2026-12-18T18:00:00+08:00".into(),
        old_token_grace_seconds: 30,
    };
    let encoded = serde_json::to_value(rotated).unwrap();
    assert_eq!(
        encoded,
        serde_json::json!({
            "v": 1,
            "type": "ws_token_rotated",
            "rotation_id": "rot-1",
            "ws_token": "wst_new",
            "expires_at": "2026-12-18T18:00:00+08:00",
            "old_token_grace_seconds": 30
        })
    );
    let decoded: ServerMessage = serde_json::from_value(encoded).unwrap();
    assert!(matches!(
        decoded,
        ServerMessage::WsTokenRotated { rotation_id, .. } if rotation_id == "rot-1"
    ));

    let ack = ClientMessage::WsTokenRotationAck {
        v: 1,
        rotation_id: "rot-1".into(),
    };
    assert_eq!(
        serde_json::to_value(ack).unwrap(),
        serde_json::json!({
            "v": 1,
            "type": "ws_token_rotation_ack",
            "rotation_id": "rot-1"
        })
    );
}
