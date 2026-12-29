#[cfg(all(test, windows))]
#[link(name = "resource", kind = "static")]
extern "C" {}

use std::sync::Arc;
use tauri::Manager;
use tokio::sync::RwLock;

mod commands;
mod config;
mod dnd;
mod error;
mod history;
#[cfg(desktop)]
mod hook;
mod mobile;
#[cfg(desktop)]
mod notification_handling;
pub mod notifier;
mod poller;
mod state;
mod timer;
mod todo;
#[cfg(desktop)]
mod tray;
mod webhook;

use state::AppState;

#[cfg(desktop)]
#[derive(Clone)]
struct LogMakeWriter {
    file: Arc<std::sync::Mutex<std::fs::File>>,
}

#[cfg(desktop)]
struct LogWriter {
    file: Arc<std::sync::Mutex<std::fs::File>>,
}

#[cfg(desktop)]
impl std::io::Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut file = self.file.lock().unwrap_or_else(|error| error.into_inner());
        std::io::Write::write_all(&mut *file, buf)?;
        drop(file);
        std::io::Write::write_all(&mut std::io::stdout(), buf).ok();
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut file = self.file.lock().unwrap_or_else(|error| error.into_inner());
        std::io::Write::flush(&mut *file)?;
        drop(file);
        std::io::Write::flush(&mut std::io::stdout()).ok();
        Ok(())
    }
}

#[cfg(desktop)]
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogMakeWriter {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogWriter {
            file: self.file.clone(),
        }
    }
}

#[cfg(desktop)]
fn init_logging(identifier: &str) {
    let Some(data_dir) = dirs::data_local_dir() else {
        eprintln!("Cannot resolve the local application data directory; logging to stdout only");
        tracing_subscriber::fmt::init();
        return;
    };
    let log_dir = data_dir.join(identifier).join("logs");
    if let Err(error) = std::fs::create_dir_all(&log_dir) {
        eprintln!(
            "Cannot create log directory '{}': {error}; logging to stdout only",
            log_dir.display()
        );
        tracing_subscriber::fmt::init();
        return;
    }

    let current = log_dir.join("deep-notifier.log");
    let previous = log_dir.join("deep-notifier.previous.log");
    if current.exists() {
        match std::fs::remove_file(&previous) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => eprintln!(
                "Cannot remove previous log '{}': {error}",
                previous.display()
            ),
        }
        if let Err(error) = std::fs::rename(&current, &previous) {
            eprintln!(
                "Cannot rotate log '{}' to '{}': {error}; appending to the current log",
                current.display(),
                previous.display()
            );
        }
    }

    let file = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&current)
    {
        Ok(file) => file,
        Err(error) => {
            eprintln!(
                "Cannot open log file '{}': {error}; logging to stdout only",
                current.display()
            );
            tracing_subscriber::fmt::init();
            return;
        }
    };
    let writer = LogMakeWriter {
        file: Arc::new(std::sync::Mutex::new(file)),
    };
    tracing_subscriber::fmt().with_writer(writer).init();
    tracing::info!(path = %current.display(), "File logging initialized");
}

#[cfg(not(desktop))]
fn init_logging() {
    tracing_subscriber::fmt::init();
}

#[cfg(desktop)]
pub use hook::uninstall::run_cli as uninstall_hooks_cli;
#[cfg(desktop)]
pub use mobile::cli::prepare_args as prepare_server_cli;

/// Auxiliary webviews are created after the main interface has painted.
#[cfg(desktop)]
fn setup_notification_windows(app: &tauri::AppHandle) {
    // Configure the statically-defined marquee window (primary monitor).
    // Marquee windows are never hidden: they are parked off-screen and
    // kept visible so WebView2 never suspends their pages
    // (see notifier::marquee::PARK_POS).
    if let Some(marquee_win) = app.get_webview_window("marquee") {
        notifier::toast::strip_window_frame(&marquee_win);
        let _ = marquee_win.set_ignore_cursor_events(true);
        let _ = marquee_win.show();
    }

    // Create additional marquee windows for extra monitors
    if let Ok(monitors) = app.available_monitors() {
        let primary = app.primary_monitor().ok().flatten();
        for (i, monitor) in monitors.iter().enumerate() {
            tracing::info!(
                "Monitor {}: name={:?} pos={:?} size={:?} scale={}",
                i,
                monitor.name(),
                monitor.position(),
                monitor.size(),
                monitor.scale_factor()
            );
        }
        let mut extra_idx = 0;
        for monitor in monitors.iter() {
            // Only create dynamic windows for non-primary monitors;
            // enumeration order is not guaranteed to put primary first.
            let is_primary = primary
                .as_ref()
                .is_some_and(|p| p.position() == monitor.position() && p.size() == monitor.size());
            if is_primary {
                continue;
            }
            extra_idx += 1;
            let size = monitor.size();
            let pos = monitor.position();
            let sf = monitor.scale_factor();
            let label = format!("marquee-{}", extra_idx);
            let builder = tauri::WebviewWindowBuilder::new(
                app,
                &label,
                tauri::WebviewUrl::App("src/marquee/marquee.html".into()),
            )
            .title("")
            .inner_size(size.width as f64 / sf, 40.0)
            .position(pos.x as f64 / sf, pos.y as f64 / sf)
            .decorations(false)
            // Transparent on secondary monitors too. Previously opaque
            // out of concern that layered WebView2 windows fail to
            // composite on displays driven by a different GPU; verified
            // working on a hybrid-GPU laptop (iGPU primary + dGPU
            // external, 2026-08) — bar and text render, alpha applies.
            // If a machine ever shows only a bare frame here, revert
            // to `.transparent(false)`.
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .focusable(false)
            .resizable(false);

            match builder.build() {
                Ok(win) => {
                    tracing::info!("Created marquee window '{}' at {:?}", label, pos);
                    notifier::toast::strip_window_frame(&win);
                    let _ = win.set_ignore_cursor_events(true);
                    // Move it onto its own monitor first (physical
                    // coords) so it adopts that monitor's DPI context.
                    let _ = win.set_position(tauri::PhysicalPosition::new(pos.x, pos.y));
                    let _ = win.show();
                }
                Err(e) => {
                    tracing::error!("Failed to create marquee window for monitor: {}", e);
                }
            }
        }
    }

    // Park every marquee window below its ASSIGNED monitor (keeps each
    // window's DPI context pinned to its own screen).
    notifier::marquee::park_all(app);

    // Create the toast window (custom notification cards, primary
    // monitor bottom-right). Same lifecycle rules as the marquee
    // windows: never hidden, parked off-screen so WebView2 never
    // suspends the page. Unlike the marquee it must receive clicks
    // (card body opens an independent detail window, × dismisses), so
    // ignore_cursor_events stays OFF; focusable(false) keeps it from
    // stealing focus when clicked.
    match tauri::WebviewWindowBuilder::new(
        app,
        "toast",
        tauri::WebviewUrl::App("src/toast/toast.html".into()),
    )
    .title("")
    .inner_size(
        notifier::toast::WIDTH_LOGICAL + 2.0 * notifier::toast::PAD_LOGICAL,
        notifier::toast::CARD_H_LOGICAL + 2.0 * notifier::toast::PAD_LOGICAL,
    )
    .decorations(false)
    .transparent(true)
    // No DWM undecorated shadow: on old Windows builds (Win10 LTSC
    // 1809) it renders as a hard-edged rectangle around the card.
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .visible(false)
    .focusable(false)
    .resizable(false)
    .build()
    {
        Ok(win) => {
            notifier::toast::strip_window_frame(&win);
            if let Err(error) = win.show() {
                tracing::error!(%error, "Failed to show toast window during initialization");
            }
            notifier::marquee::park_marquee_window(&win);
            tracing::info!("Created toast window");
        }
        Err(e) => {
            tracing::error!("Failed to create toast window: {}", e);
        }
    }

    notifier::toast::prepare_notification_detail_window(app);
    tracing::info!(
        "Notification windows initialized: {:?}",
        app.webview_windows().keys().collect::<Vec<_>>()
    );
    notifier::marquee::restore(app);
    notifier::toast::restore(app);
}

#[cfg(desktop)]
static NOTIFICATION_WINDOWS_INITIALIZED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(desktop)]
fn initialize_notification_windows(app: tauri::AppHandle) {
    let _ = app.clone().run_on_main_thread(move || {
        if NOTIFICATION_WINDOWS_INITIALIZED.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        setup_notification_windows(&app);
    });
}

#[cfg(desktop)]
#[tauri::command]
fn main_window_ready(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        initialize_notification_windows(app);
    });
}

/// Desktop-only startup: CLI discovery, approval-session cleanup, and system tray.
#[cfg(desktop)]
fn setup_desktop(app: &mut tauri::App, state: &AppState) -> Result<(), Box<dyn std::error::Error>> {
    hook::discovery::start(app.handle().clone(), state.clone());

    // Clean up stale marker files from previous runs
    if let Some(home) = dirs::home_dir() {
        let approval_dir = home.join(".deepnotifier").join("approval");
        let _ = std::fs::remove_dir_all(&approval_dir);
    }

    // Spawn a periodic cleanup for stale approval sessions
    {
        let sessions = state.approval_sessions.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(120)).await;
                sessions.write().await.retain(|_, s| {
                    s.start.elapsed().as_secs() < 600 // 10 min max
                });
            }
        });
    }

    // Setup system tray
    tray::menu::create_tray(app)?;

    let app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        initialize_notification_windows(app_handle);
    });

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    #[cfg(desktop)]
    init_logging(&context.config().identifier);
    #[cfg(not(desktop))]
    init_logging();

    #[cfg_attr(not(desktop), allow(unused_mut))]
    let mut builder = tauri::Builder::default();
    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    mobile::cli::apply_args(app, args).await;
                });
            }))
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                None,
            ))
            .plugin(tauri_plugin_process::init());
        let updater_configured = context
            .config()
            .plugins
            .0
            .get("updater")
            .is_some_and(|config| {
                config
                    .get("endpoints")
                    .and_then(|value| value.as_array())
                    .is_some_and(|endpoints| !endpoints.is_empty())
                    && config
                        .get("pubkey")
                        .and_then(|value| value.as_str())
                        .is_some_and(|pubkey| !pubkey.is_empty())
            });
        if updater_configured {
            builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
        }
    }
    let builder = builder
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init());

    builder
        .setup(|app| {
            // Initialize app state
            let config_dir = app
                .path()
                .app_config_dir()
                .expect("Failed to resolve app config dir");
            std::fs::create_dir_all(&config_dir).ok();

            #[cfg(desktop)]
            {
                let sounds_dir = config_dir.join("sounds");
                tauri::async_runtime::spawn_blocking(move || {
                    notifier::embedded_sounds::extract_to(&sounds_dir);
                });
            }

            let app_config = config::persistence::load_or_create(&config_dir);

            #[cfg(desktop)]
            {
                let app_handle = app.handle().clone();
                let want = app_config.general.run_on_startup;
                tauri::async_runtime::spawn_blocking(move || {
                    use tauri_plugin_autostart::ManagerExt;
                    let autostart = app_handle.autolaunch();
                    if autostart.is_enabled().unwrap_or(false) != want {
                        let result = if want {
                            autostart.enable()
                        } else {
                            autostart.disable()
                        };
                        if let Err(error) = result {
                            tracing::warn!("Failed to sync autostart registration: {}", error);
                        }
                    }
                });
            }
            let (tx, rx) =
                tokio::sync::mpsc::channel::<notifier::dispatcher::NotificationEvent>(256);

            let todo_store = todo::store::TodoStore::new(&config_dir);
            let notification_history = history::store::NotificationHistory::load(
                &config_dir,
                app_config.notification.max_history,
            );

            // Desktop-only fields: constructed here on desktop, empty on mobile.
            #[cfg(desktop)]
            let cli_installed_cache: state::CliStatusCache =
                Arc::new(RwLock::new(std::collections::HashMap::new()));
            #[cfg(not(desktop))]
            let cli_installed_cache: state::CliStatusCache = Default::default();

            #[cfg(desktop)]
            let approval_sessions: state::ApprovalSessions =
                Arc::new(RwLock::new(std::collections::HashMap::new()));
            #[cfg(not(desktop))]
            let approval_sessions: state::ApprovalSessions = Default::default();

            let state = AppState {
                config: Arc::new(RwLock::new(app_config)),
                config_dir: config_dir.clone(),
                notification_tx: tx,
                notification_rx: Arc::new(RwLock::new(Some(rx))),
                history: Arc::new(RwLock::new(notification_history)),
                timer_state: Arc::new(RwLock::new(timer::engine::TimerState::default())),
                timer_cancel: Arc::new(RwLock::new(None)),
                timer_operation: Arc::new(tokio::sync::Mutex::new(())),
                timer_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
                todo_store: Arc::new(RwLock::new(todo_store)),
                cli_installed_cache,
                pending_pid: Arc::new(RwLock::new(None)),
                approval_sessions,
                cli_session_contexts: Default::default(),
            };
            app.manage(state.clone());

            // Desktop-only setup: marquee/toast windows, sounds, CLI cache
            // pre-warm, approval-session cleanup, system tray.
            #[cfg(desktop)]
            setup_desktop(app, &state)?;

            // Remote alert-server connection manager.
            mobile::managed(app, &state)?;

            #[cfg(desktop)]
            {
                if let Err(error) = mobile::cli::start_ipc_server(&app.handle(), &config_dir) {
                    tracing::warn!("CLI IPC is unavailable: {}", error);
                }
                let args = std::env::args().collect::<Vec<_>>();
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    mobile::cli::apply_args(app_handle, args).await;
                });
            }

            // Start notification dispatcher
            notifier::dispatcher::start(app.handle().clone(), state.clone());

            // Mobile is a remote receiver: never expose local HTTP listeners or
            // run polling loops from migrated desktop configuration values.
            #[cfg(desktop)]
            {
                let (start_webhook, start_poll) = {
                    let config = state.config.blocking_read();
                    (
                        config.webhook.enabled || config.hook.enabled || config.todo.push_enabled,
                        config.poll.enabled,
                    )
                };

                if start_webhook {
                    webhook::server::start(app.handle().clone(), state.clone());
                }

                if start_poll {
                    poller::scheduler::start(state.clone());
                }

                // Hidden compatibility endpoint for configurations migrated from
                // the former standalone todo push server.
                let cfg = state.config.blocking_read();
                if cfg.todo.push_enabled {
                    let port = cfg.todo.push_port;
                    drop(cfg);
                    let handle = app.handle().clone();
                    let todo_state = state.clone();
                    tauri::async_runtime::spawn(async move {
                        todo::server::start(handle, todo_state, port).await;
                    });
                }
            }

            Ok(())
        })
        .invoke_handler({
            #[cfg(desktop)]
            {
                tauri::generate_handler![
                    commands::config_cmds::get_config,
                    commands::config_cmds::save_config,
                    commands::config_cmds::reset_config,
                    commands::config_cmds::get_app_info,
                    main_window_ready,
                    commands::config_cmds::open_user_guide,
                    commands::config_cmds::open_protocol_v1,
                    commands::config_cmds::get_host_ip,
                    commands::config_cmds::get_wan_ip,
                    commands::notification_cmds::get_notifications,
                    commands::notification_cmds::clear_notifications,
                    commands::notification_cmds::clear_notifications_before,
                    commands::notification_cmds::cli_alert_preview,
                    commands::notification_cmds::focus_pending_pid,
                    commands::notification_cmds::debug_focus_pid,
                    commands::notification_cmds::debug_get_pending_pid,
                    notification_handling::notification_handling_options,
                    notification_handling::notification_terminals,
                    notification_handling::notification_cli_project_candidates,
                    notification_handling::open_notification_cli,
                    notification_handling::clear_notification_project_mapping,
                    commands::timer_cmds::stop_timer,
                    commands::timer_cmds::pause_timer,
                    commands::timer_cmds::resume_timer,
                    commands::timer_cmds::get_timer_state,
                    commands::timer_cmds::start_pomodoro,
                    commands::dnd_cmds::toggle_dnd,
                    commands::dnd_cmds::get_dnd_status,
                    commands::marquee_cmds::show_marquee,
                    commands::marquee_cmds::preview_marquee,
                    commands::marquee_cmds::hide_marquee,
                    commands::marquee_cmds::refresh_marquee_config,
                    notifier::marquee::get_marquee_state,
                    notifier::toast::get_toast_state,
                    notifier::toast::get_notification_detail,
                    notifier::toast::notification_detail_close,
                    notifier::toast::notification_detail_resize,
                    notifier::toast::toast_dismiss,
                    notifier::toast::toast_activate,
                    notifier::toast::toast_keepalive,
                    notifier::toast::toast_preview,
                    commands::todo_cmds::get_todos,
                    commands::todo_cmds::add_todo,
                    commands::todo_cmds::update_todo,
                    commands::todo_cmds::toggle_todo,
                    commands::todo_cmds::delete_todo,
                    commands::todo_cmds::import_pomodoro_counts,
                    commands::sound_cmds::list_sounds,
                    commands::sound_cmds::import_sound,
                    commands::sound_cmds::preview_sound,
                    commands::tts_cmds::preview_tts,
                    commands::tts_cmds::get_kokoro_package_status,
                    commands::tts_cmds::download_kokoro_package,
                    commands::hook_cmds::install_hooks,
                    commands::hook_cmds::uninstall_hooks,
                    commands::hook_cmds::check_cli_status,
                    hook::discovery::cli_hook_reminder_action,
                    mobile::mobile_server_status,
                    mobile::mobile_server_add,
                    mobile::mobile_server_update_url,
                    mobile::certificates::certificate_generate,
                    mobile::certificates::certificate_export,
                    mobile::mobile_server_set_certificate,
                    mobile::mobile_server_clear_certificate,
                    mobile::mobile_server_register,
                    mobile::mobile_server_connect,
                    mobile::mobile_server_disconnect,
                    mobile::mobile_server_unregister,
                    mobile::mobile_push_token_update,
                    mobile::mobile_notification_feedback,
                ]
            }
            #[cfg(not(desktop))]
            {
                tauri::generate_handler![
                    commands::config_cmds::get_config,
                    commands::config_cmds::save_config,
                    commands::config_cmds::reset_config,
                    commands::config_cmds::get_app_info,
                    commands::config_cmds::open_user_guide,
                    commands::config_cmds::open_protocol_v1,
                    commands::config_cmds::get_host_ip,
                    commands::config_cmds::get_wan_ip,
                    commands::notification_cmds::get_notifications,
                    commands::notification_cmds::clear_notifications,
                    commands::notification_cmds::clear_notifications_before,
                    commands::timer_cmds::stop_timer,
                    commands::timer_cmds::pause_timer,
                    commands::timer_cmds::resume_timer,
                    commands::timer_cmds::get_timer_state,
                    commands::timer_cmds::start_pomodoro,
                    commands::dnd_cmds::toggle_dnd,
                    commands::dnd_cmds::get_dnd_status,
                    commands::todo_cmds::get_todos,
                    commands::todo_cmds::add_todo,
                    commands::todo_cmds::update_todo,
                    commands::todo_cmds::toggle_todo,
                    commands::todo_cmds::delete_todo,
                    commands::tts_cmds::preview_tts,
                    commands::tts_cmds::get_kokoro_package_status,
                    commands::tts_cmds::download_kokoro_package,
                    mobile::mobile_server_status,
                    mobile::mobile_server_add,
                    mobile::mobile_server_update_url,
                    mobile::certificates::certificate_generate,
                    mobile::certificates::certificate_export,
                    mobile::mobile_server_set_certificate,
                    mobile::mobile_server_clear_certificate,
                    mobile::mobile_server_register,
                    mobile::mobile_server_connect,
                    mobile::mobile_server_disconnect,
                    mobile::mobile_server_unregister,
                    mobile::mobile_push_token_update,
                    mobile::mobile_notification_feedback,
                ]
            }
        })
        .build(context)
        .expect("error while building deepNotifier")
        .run(|app, event| {
            #[cfg(not(mobile))]
            let _ = (&app, &event);
            // Clicking the Dock icon after the window was hidden via hide().
            // Don't gate on has_visible_windows: the parked marquee/toast
            // windows stay visible, so it can't tell the main window is hidden.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            // The OS suspends app sockets in the background; reconnect when
            // the app returns to the foreground.
            #[cfg(mobile)]
            if let tauri::RunEvent::Resumed = event {
                mobile::on_resumed(app);
            }
        });
}
