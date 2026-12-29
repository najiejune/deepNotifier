use crate::notifier::dispatcher::NotificationEvent;
#[cfg(desktop)]
use crate::notifier::dispatcher::{NotificationSource, Severity};
#[cfg(desktop)]
use crate::notifier::window_focus::{self, FocusDiagnostic};
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn get_notifications(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<NotificationEvent>, String> {
    let history = state.history.read().await;
    let items: Vec<NotificationEvent> =
        history.iter().take(limit.unwrap_or(100)).cloned().collect();
    Ok(items)
}

#[tauri::command]
pub async fn clear_notifications(state: State<'_, AppState>) -> Result<usize, String> {
    let mut history = state.history.write().await;
    Ok(history.clear())
}

fn cleanup_cutoff(
    older_than_days: u32,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<chrono::DateTime<chrono::Utc>, String> {
    if !(1..=3650).contains(&older_than_days) {
        return Err("older_than_days must be between 1 and 3650".into());
    }
    Ok(now - chrono::Duration::days(i64::from(older_than_days)))
}

#[tauri::command]
pub async fn clear_notifications_before(
    state: State<'_, AppState>,
    older_than_days: u32,
) -> Result<usize, String> {
    let cutoff = cleanup_cutoff(older_than_days, chrono::Utc::now())?;
    let mut history = state.history.write().await;
    Ok(history.clear_before(cutoff))
}

#[cfg(desktop)]
#[tauri::command]
pub async fn cli_alert_preview(
    state: State<'_, AppState>,
    event_type: String,
    title: String,
    body: String,
) -> Result<(), String> {
    if !matches!(event_type.as_str(), "stop" | "notification" | "posttooluse") {
        return Err(format!("Unsupported CLI preview event: {event_type}"));
    }
    let event = NotificationEvent {
        id: uuid::Uuid::new_v4().to_string(),
        source: NotificationSource::Hook {
            cli_name: "Claude Code".into(),
        },
        event_type,
        notification_type: None,
        title,
        tag: None,
        tags: None,
        description: None,
        body,
        severity: Severity::Info,
        timestamp: chrono::Local::now(),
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
    };
    state
        .notification_tx
        .send(event)
        .await
        .map_err(|error| format!("Failed to dispatch CLI preview: {error}"))
}

/// Retained for protocol compatibility while notification-to-process focusing is disabled.
#[cfg(desktop)]
#[tauri::command]
pub async fn focus_pending_pid(_state: State<'_, AppState>) -> Result<(), String> {
    Ok(())
}

// ── Debug / test commands ──────────────────────────────────────────

/// Test command: try to focus a window for the given PID and return diagnostics.
#[cfg(desktop)]
#[tauri::command]
pub async fn debug_focus_pid(pid: u32) -> Result<FocusDiagnostic, String> {
    tracing::info!(pid, "debug_focus_pid called");
    let diag = window_focus::diagnose_focus(pid);
    Ok(diag)
}

/// Test command: read the current pending_pid without consuming it.
#[cfg(desktop)]
#[tauri::command]
pub async fn debug_get_pending_pid(state: State<'_, AppState>) -> Result<Option<u32>, String> {
    let guard = state.pending_pid.read().await;
    let pid = *guard;
    tracing::info!(?pid, "debug_get_pending_pid");
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-12-16T08:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    #[test]
    fn cleanup_cutoff_uses_rolling_days() {
        assert_eq!(
            cleanup_cutoff(30, now()).unwrap(),
            now() - chrono::Duration::days(30)
        );
        assert_eq!(
            cleanup_cutoff(3650, now()).unwrap(),
            now() - chrono::Duration::days(3650)
        );
    }

    #[test]
    fn cleanup_cutoff_rejects_out_of_range_days() {
        assert!(cleanup_cutoff(0, now()).is_err());
        assert!(cleanup_cutoff(3651, now()).is_err());
    }
}
