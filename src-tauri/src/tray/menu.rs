use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    App, AppHandle, Emitter, Manager,
};
#[cfg(target_os = "windows")]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn create_tray(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let state = app.state::<crate::state::AppState>();
    let config = state.config.blocking_read();
    let language = config.general.language.clone();
    drop(config);

    let labels = tray_labels(&language);
    let show = MenuItem::with_id(app, "show", labels.show, true, None::<&str>)?;
    let dnd = MenuItem::with_id(app, "dnd", labels.dnd, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show, &dnd, &quit])?;

    let app_handle = app.handle().clone();

    let builder = TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().unwrap().clone())
        .menu(&menu)
        .tooltip("deepNotifier")
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "dnd" => {
                if let Some(state) = app.try_state::<crate::state::AppState>() {
                    let state = state.inner().clone();
                    let handle = app_handle.clone();
                    tauri::async_runtime::spawn(async move {
                        let effective = {
                            let mut config = state.config.write().await;
                            config.dnd.enabled = !config.dnd.enabled;
                            crate::config::persistence::save(&state.config_dir, &config);
                            crate::dnd::manager::is_effective(&config.dnd)
                        };
                        let _ = handle.emit("dnd-changed", effective);
                    });
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            #[cfg(target_os = "windows")]
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
            #[cfg(not(target_os = "windows"))]
            let _ = (tray, event);
        });
    // Windows 托盘惯例：左键打开主窗口，右键弹菜单；macOS 保持左键弹菜单
    #[cfg(target_os = "windows")]
    let builder = builder.show_menu_on_left_click(false);
    builder.build(app)?;

    Ok(())
}

struct TrayLabels {
    show: &'static str,
    dnd: &'static str,
    quit: &'static str,
}

fn tray_labels(language: &str) -> TrayLabels {
    if language == "zh" {
        TrayLabels {
            show: "显示 deepNotifier",
            dnd: "勿扰模式",
            quit: "退出",
        }
    } else {
        TrayLabels {
            show: "Show deepNotifier",
            dnd: "Do Not Disturb",
            quit: "Quit",
        }
    }
}

pub fn rebuild_tray(app: &AppHandle, language: &str) -> Result<(), Box<dyn std::error::Error>> {
    let labels = tray_labels(language);
    let show = MenuItem::with_id(app, "show", labels.show, true, None::<&str>)?;
    let dnd = MenuItem::with_id(app, "dnd", labels.dnd, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show, &dnd, &quit])?;

    if let Some(tray) = app.tray_by_id("main") {
        tray.set_menu(Some(menu))?;
    }

    Ok(())
}
