use tauri::Emitter;
#[cfg(not(desktop))]
use tauri_plugin_notification::NotificationExt;

pub use dn_core::models::{NotificationEvent, NotificationSource, Severity};

/// Back-fill `popup_shown` for events that were persisted before dispatch
/// (the WebSocket ingest path writes history first, then forwards here).
/// Returns the merged state when history changed so the caller can notify
/// the frontend.
fn sync_popup_shown(
    history: &mut crate::history::store::NotificationHistory,
    event_id: &str,
) -> Option<dn_core::NotificationDeviceState> {
    let mut state = history.device_state(event_id).unwrap_or_default();
    if state.popup_shown {
        return None;
    }
    state.popup_shown = true;
    if history.update_device_state(event_id, state.clone()) {
        Some(state)
    } else {
        None
    }
}

#[cfg(desktop)]
struct NotificationChannels {
    popup: bool,
    sound: bool,
    sound_file: String,
    marquee: bool,
}

#[cfg(desktop)]
fn notification_channels(
    cfg: &crate::config::schema::AppConfig,
    source: &NotificationSource,
    event_type: &str,
) -> NotificationChannels {
    let global = &cfg.notification;
    if let NotificationSource::Hook { .. } = source {
        let (popup, sound, sound_file, marquee) = match event_type {
            "stop" => (
                cfg.hook.on_stop_popup,
                cfg.hook.on_stop_sound,
                cfg.hook.stop_sound_file.clone(),
                cfg.hook.on_stop_marquee,
            ),
            "notification" => (
                cfg.hook.on_notification_popup,
                cfg.hook.on_notification_sound,
                cfg.hook.notification_sound_file.clone(),
                cfg.hook.on_notification_marquee,
            ),
            "posttooluse" => (
                cfg.hook.approval_timeout_popup_enabled,
                cfg.hook.approval_timeout_sound_enabled,
                cfg.hook.approval_timeout_sound_file.clone(),
                cfg.hook.approval_timeout_marquee_enabled,
            ),
            _ => (false, false, String::new(), false),
        };
        return NotificationChannels {
            popup: global.tray_enabled && popup,
            sound: global.sound_enabled && sound,
            sound_file,
            marquee: global.marquee_enabled && marquee,
        };
    }

    NotificationChannels {
        popup: global.tray_enabled,
        sound: global.sound_enabled,
        sound_file: if matches!(source, NotificationSource::Pomodoro) {
            cfg.timer.pomodoro_sound_file.clone()
        } else {
            global.sound_file.clone()
        },
        marquee: global.marquee_enabled,
    }
}

pub fn start(app_handle: tauri::AppHandle, state: crate::state::AppState) {
    let rx = state.notification_rx.clone();
    let history = state.history.clone();
    #[cfg(any(desktop, target_os = "android"))]
    let config = state.config.clone();
    #[cfg(desktop)]
    let pending_pid = state.pending_pid.clone();

    tauri::async_runtime::spawn(async move {
        // Take the receiver out
        let receiver = {
            let mut guard = rx.write().await;
            guard.take()
        };

        if let Some(mut rx) = receiver {
            while let Some(mut event) = rx.recv().await {
                #[cfg(any(desktop, target_os = "android"))]
                let cfg = config.read().await;
                let dnd = crate::dnd::manager::is_effective(&cfg.dnd);
                #[cfg(desktop)]
                let popup_shown = !dnd
                    && !event.was_handled()
                    && !event.is_expired_at(chrono::Local::now())
                    && notification_channels(&cfg, &event.source, &event.event_type).popup;
                #[cfg(not(desktop))]
                let popup_shown = false;
                if popup_shown {
                    event
                        .device_state
                        .get_or_insert_with(Default::default)
                        .popup_shown = true;
                }

                let transport = match &event.source {
                    NotificationSource::Poll { .. } => "poll",
                    NotificationSource::Hook { .. } => "cli",
                    _ => "webhook",
                };
                let (is_new, popup_sync) = {
                    let mut hist = history.write().await;
                    if hist.contains_id(&event.id) {
                        let sync = if popup_shown {
                            sync_popup_shown(&mut hist, &event.id)
                        } else {
                            None
                        };
                        (false, sync)
                    } else {
                        hist.push(event.clone());
                        (true, None)
                    }
                };
                if is_new {
                    crate::todo::ingest::ingest_notification(
                        &app_handle,
                        &state,
                        &event,
                        transport,
                    )
                    .await;
                    let _ = app_handle.emit("notification", &event);
                }
                if let Some(device_state) = popup_sync {
                    let _ = app_handle.emit(
                        "notification-device-state",
                        serde_json::json!({
                            "event_id": event.id,
                            "device_state": device_state,
                        }),
                    );
                }

                tracing::info!(
                    event_id = %event.id,
                    event_type = %event.event_type,
                    title = %event.title,
                    dnd,
                    "Dispatching notification"
                );

                if event.was_handled() || event.is_expired_at(chrono::Local::now()) {
                    tracing::info!(
                        event_id = %event.id,
                        was_handled = event.was_handled(),
                        expired = event.is_expired_at(chrono::Local::now()),
                        "Suppressing handled or expired notification"
                    );
                    continue;
                }

                if dnd {
                    tracing::info!(event_id = %event.id, "DND active, suppressing notification effects");
                    continue;
                }

                // On mobile the only notification surface is the OS
                // notification center (alert-server events use the same path
                // via mobile::ingest).
                #[cfg(not(desktop))]
                {
                    #[cfg(target_os = "android")]
                    if cfg.notification.tts_enabled {
                        crate::notifier::tts::speak(
                            &event.title,
                            &event.body,
                            cfg.notification.tts_engine.clone(),
                            &state.config_dir,
                            cfg.notification.sound_volume,
                        );
                    }

                    let mut builder = app_handle
                        .notification()
                        .builder()
                        .title(&event.title)
                        .body(&event.body);
                    if let Some(url) = &event.url {
                        builder = builder.extra("url", url.clone());
                    }
                    if let Err(e) = builder.show() {
                        tracing::warn!("failed to show OS notification: {e}");
                    }
                }

                #[cfg(desktop)]
                {
                    // pretooluse is a timer-starter only — no notification effects.
                    // Retain the terminal PID while the CLI process is alive so the
                    // optional source-focus behavior can be restored later.
                    if let NotificationSource::Hook { .. } = &event.source {
                        if event.event_type == "pretooluse" {
                            if let Some(pid) = event.pid {
                                let resolved =
                                    crate::notifier::window_focus::resolve_terminal_pid(pid);
                                let stored = if resolved != pid {
                                    resolved
                                } else {
                                    crate::notifier::window_focus::capture_foreground_pid()
                                        .unwrap_or(pid)
                                };
                                tracing::info!(
                                    pid,
                                    resolved = stored,
                                    "pretooluse: pre-resolved terminal PID while process alive"
                                );
                                *pending_pid.write().await = Some(stored);
                            }
                            continue;
                        }
                    }

                    let channels = notification_channels(&cfg, &event.source, &event.event_type);
                    if channels.sound {
                        crate::notifier::sound::play(
                            &channels.sound_file,
                            &state.config_dir.join("sounds"),
                            cfg.notification.sound_volume,
                        );
                    }

                    if cfg.notification.tts_enabled {
                        crate::notifier::tts::speak(
                            &event.title,
                            &event.body,
                            cfg.notification.tts_engine.clone(),
                            &state.config_dir,
                            cfg.notification.sound_volume,
                        );
                    }

                    if channels.marquee {
                        let text = format!("{} — {}", event.title, event.body);
                        crate::notifier::marquee::enqueue(
                            &app_handle,
                            &text,
                            event.severity.clone(),
                            &cfg.marquee,
                        );
                    }

                    // Resolve and retain the source terminal PID while click-to-focus is
                    // disabled. Walking the process tree preserves it for a future opt-in.
                    let source_pid = if let Some(pid) = event.pid {
                        let resolved = crate::notifier::window_focus::resolve_terminal_pid(pid);
                        if resolved != pid {
                            Some(resolved)
                        } else {
                            // Re-resolution failed (process likely exited).
                            // Keep the pretooluse-stored PID if available.
                            let stored = *pending_pid.read().await;
                            if stored.is_some() {
                                tracing::info!(
                                    pid,
                                    ?stored,
                                    "re-resolution failed, keeping pretooluse-stored PID"
                                );
                                stored
                            } else {
                                crate::notifier::window_focus::capture_foreground_pid()
                                    .or(Some(pid))
                            }
                        }
                    } else {
                        None
                    };
                    tracing::info!(original=?event.pid, resolved=?source_pid, "Stored source PID");
                    *pending_pid.write().await = source_pid;

                    crate::notifier::tray::update_tooltip(&app_handle, &event.title);

                    if channels.popup {
                        crate::notifier::toast::enqueue_event(
                            &app_handle,
                            &event,
                            source_pid,
                            cfg.marquee.opacity,
                            crate::notifier::toast::ToastDurations::from_secs(
                                cfg.notification.toast_info_secs,
                                cfg.notification.toast_warning_secs,
                                cfg.notification.toast_critical_secs,
                            ),
                        );
                    }
                }
            }
        }
    });
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use crate::config::schema::AppConfig;

    fn hook_source() -> NotificationSource {
        NotificationSource::Hook {
            cli_name: "Claude Code".into(),
        }
    }

    #[test]
    fn default_hook_channels_only_enable_popups() {
        let cfg = AppConfig::default();
        for event_type in ["stop", "notification", "posttooluse"] {
            let channels = notification_channels(&cfg, &hook_source(), event_type);
            assert!(channels.popup);
            assert!(!channels.sound);
            assert!(!channels.marquee);
        }
    }

    #[test]
    fn global_switches_suppress_all_hook_channels() {
        let mut cfg = AppConfig::default();
        cfg.hook.on_stop_sound = true;
        cfg.hook.on_stop_marquee = true;
        cfg.notification.tray_enabled = false;
        cfg.notification.sound_enabled = false;
        cfg.notification.marquee_enabled = false;

        let channels = notification_channels(&cfg, &hook_source(), "stop");
        assert!(!channels.popup);
        assert!(!channels.sound);
        assert!(!channels.marquee);
    }

    #[test]
    fn event_switches_control_each_hook_channel() {
        let mut cfg = AppConfig::default();
        cfg.notification.sound_enabled = true;
        cfg.notification.marquee_enabled = true;
        cfg.hook.on_stop_sound = true;
        cfg.hook.on_stop_marquee = true;
        cfg.hook.on_notification_sound = true;
        cfg.hook.on_notification_marquee = true;
        cfg.hook.on_stop_popup = false;
        cfg.hook.on_stop_sound = false;
        cfg.hook.on_stop_marquee = false;
        let channels = notification_channels(&cfg, &hook_source(), "stop");
        assert!(!channels.popup);
        assert!(!channels.sound);
        assert!(!channels.marquee);

        cfg.hook.on_notification_popup = false;
        cfg.hook.on_notification_sound = false;
        cfg.hook.on_notification_marquee = false;
        let channels = notification_channels(&cfg, &hook_source(), "notification");
        assert!(!channels.popup);
        assert!(!channels.sound);
        assert!(!channels.marquee);
    }

    #[test]
    fn approval_timeout_supports_popup_and_marquee_switches() {
        let mut cfg = AppConfig::default();
        cfg.notification.sound_enabled = true;
        cfg.notification.marquee_enabled = true;
        cfg.hook.approval_timeout_sound_enabled = true;
        cfg.hook.approval_timeout_marquee_enabled = true;
        let channels = notification_channels(&cfg, &hook_source(), "posttooluse");
        assert!(channels.popup);
        assert!(channels.marquee);

        cfg.hook.approval_timeout_popup_enabled = false;
        cfg.hook.approval_timeout_marquee_enabled = false;
        let channels = notification_channels(&cfg, &hook_source(), "posttooluse");
        assert!(!channels.popup);
        assert!(!channels.marquee);
        assert!(channels.sound);
    }

    #[test]
    fn non_hook_channels_ignore_hook_switches() {
        let mut cfg = AppConfig::default();
        cfg.notification.sound_enabled = true;
        cfg.notification.marquee_enabled = true;
        cfg.hook.on_stop_popup = false;
        cfg.hook.on_stop_sound = false;
        cfg.hook.on_stop_marquee = false;

        let channels = notification_channels(&cfg, &NotificationSource::System, "stop");
        assert!(channels.popup);
        assert!(channels.sound);
        assert!(channels.marquee);
    }

    #[test]
    fn missing_popup_settings_default_to_enabled() {
        let cfg: AppConfig = serde_json::from_str("{}").unwrap();
        assert!(cfg.hook.on_stop_popup);
        assert!(cfg.hook.on_notification_popup);
        assert!(cfg.hook.approval_timeout_popup_enabled);
    }

    fn history_with_event(
        test: &str,
    ) -> (
        std::path::PathBuf,
        crate::history::store::NotificationHistory,
    ) {
        let dir = std::env::current_dir()
            .unwrap()
            .join("target/test-temp")
            .join(format!(
                "deepnotifier-dispatcher-{test}-{}",
                uuid::Uuid::new_v4()
            ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut history = crate::history::store::NotificationHistory::load(&dir, 10);
        let event = NotificationEvent {
            id: "ws-1".into(),
            source: NotificationSource::Custom,
            event_type: "test".into(),
            notification_type: None,
            title: "title".into(),
            tag: None,
            tags: None,
            description: None,
            body: "body".into(),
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
        history.push(event);
        (dir, history)
    }

    #[test]
    fn sync_popup_shown_backfills_pre_persisted_event() {
        let (dir, mut history) = history_with_event("backfill");
        let state = sync_popup_shown(&mut history, "ws-1").expect("state synced");
        assert!(state.popup_shown);
        assert!(history.device_state("ws-1").unwrap().popup_shown);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn sync_popup_shown_is_idempotent() {
        let (dir, mut history) = history_with_event("idempotent");
        assert!(sync_popup_shown(&mut history, "ws-1").is_some());
        assert!(sync_popup_shown(&mut history, "ws-1").is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn sync_popup_shown_preserves_interaction_state() {
        let (dir, mut history) = history_with_event("preserve");
        let opened_at = chrono::Local::now();
        history.update_device_state(
            "ws-1",
            dn_core::NotificationDeviceState {
                opened_at: Some(opened_at),
                closed_at: None,
                popup_shown: false,
            },
        );
        let state = sync_popup_shown(&mut history, "ws-1").expect("state synced");
        assert!(state.popup_shown);
        assert_eq!(state.opened_at, Some(opened_at));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn sync_popup_shown_ignores_unknown_event() {
        let (dir, mut history) = history_with_event("unknown");
        assert!(sync_popup_shown(&mut history, "missing").is_none());
        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(all(test, desktop))]
mod pomodoro_tests {
    use super::*;

    #[test]
    fn pomodoro_uses_its_dedicated_sound_file() {
        let mut cfg = crate::config::schema::AppConfig::default();
        cfg.notification.sound_file = "global".into();
        cfg.timer.pomodoro_sound_file = "pomodoro".into();
        let channels =
            notification_channels(&cfg, &NotificationSource::Pomodoro, "timer.completed");
        assert_eq!(channels.sound_file, "pomodoro");
    }
}
