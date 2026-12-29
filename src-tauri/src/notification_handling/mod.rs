use dn_core::{NotificationEvent, NotificationHandlingState, NotificationProject};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::config::schema::{NotificationHandlingRule, NotificationProjectMapping};
use crate::state::AppState;

pub mod discovery;
pub mod launcher;
pub mod rules;

#[derive(Debug, Clone, Serialize)]
pub struct CliHandlingOption {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotificationHandlingOptions {
    pub enabled: bool,
    pub cli_tools: Vec<CliHandlingOption>,
    pub default_cli_id: Option<String>,
    pub matched_rule: Option<NotificationHandlingRule>,
    pub project: Option<NotificationProject>,
    pub prompt: String,
    pub rule_error: Option<String>,
}

fn installed_clis(installed: &std::collections::HashMap<String, bool>) -> Vec<CliHandlingOption> {
    crate::hook::cli_configs::all_cli_metas()
        .iter()
        .filter(|meta| installed.get(meta.id).copied().unwrap_or(false))
        .map(|meta| CliHandlingOption {
            id: meta.id.into(),
            name: meta.name.into(),
        })
        .collect()
}

#[tauri::command]
pub async fn notification_handling_options(
    app: AppHandle,
    state: State<'_, AppState>,
    event: NotificationEvent,
) -> Result<NotificationHandlingOptions, String> {
    crate::hook::discovery::scan(&app, &state, false).await?;
    let config = state.config.read().await;
    let handling = &config.notification_handling;
    let matched_rule = rules::matched_rule(&handling.rules, &event).cloned();
    let installed = state.cli_installed_cache.read().await.clone();
    let cli_tools = installed_clis(&installed);
    let selected_id = matched_rule
        .as_ref()
        .map(|rule| rule.cli_id.clone())
        .filter(|id| !id.is_empty())
        .or_else(|| handling.default_cli_id.clone());
    let cli_available = selected_id
        .as_ref()
        .is_some_and(|id| cli_tools.iter().any(|tool| &tool.id == id));
    let rule_error = matched_rule.as_ref().and_then(|rule| {
        (!rule.cli_id.is_empty() && !cli_available)
            .then(|| format!("{} is not installed", rule.cli_id))
    });
    Ok(NotificationHandlingOptions {
        enabled: handling.enabled,
        default_cli_id: cli_available.then_some(selected_id).flatten(),
        matched_rule: matched_rule.clone(),
        project: rules::resolved_project(&handling.project_mappings, &event),
        prompt: rules::handling_prompt(&event, matched_rule.as_ref()),
        rule_error,
        cli_tools,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct NotificationTerminal {
    pub id: String,
    pub available: bool,
}

#[tauri::command]
pub fn notification_terminals() -> Vec<NotificationTerminal> {
    launcher::terminal_availability()
        .into_iter()
        .map(|(id, available)| NotificationTerminal {
            id: id.into(),
            available,
        })
        .collect()
}

#[tauri::command]
pub async fn notification_cli_project_candidates(
    app: AppHandle,
    state: State<'_, AppState>,
    cli_id: String,
) -> Result<Vec<discovery::CliProjectCandidate>, String> {
    crate::hook::discovery::scan(&app, &state, false).await?;
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let metas = crate::hook::cli_configs::all_cli_metas();
    let Some(meta) = metas.iter().find(|meta| meta.id == cli_id) else {
        return Err(format!("Unsupported CLI: {cli_id}"));
    };
    if !crate::hook::cli_configs::check_cli_installed(meta, &cwd) {
        return Ok(Vec::new());
    }
    tauri::async_runtime::spawn_blocking(move || discovery::discover_projects(&cli_id))
        .await
        .map_err(|error| error.to_string())
}

fn launch_and_record(
    state: &AppState,
    event: &mut NotificationEvent,
    cli_id: &str,
    project: &NotificationProject,
    terminal: Option<&str>,
) -> Result<(), String> {
    let path = project
        .path
        .as_deref()
        .ok_or("Select a project directory")?;
    let path = rules::validate_project_path(std::path::Path::new(path))?;
    let terminal = terminal.map(str::to_string).unwrap_or_else(|| {
        state
            .config
            .blocking_read()
            .notification_handling
            .terminal
            .clone()
    });
    let cli_id = cli_id.to_string();
    launcher::launch_cli(&cli_id, &path, &terminal)?;

    let identity = rules::mapping_identity(project);
    if let Some(identity) = identity {
        let mut config = state.config.blocking_write();
        let source = rules::source_key(&event.source);
        config
            .notification_handling
            .project_mappings
            .retain(|mapping| {
                !(rules::normalize(&mapping.source) == source
                    && rules::normalize(&mapping.project) == identity)
            });
        config
            .notification_handling
            .project_mappings
            .push(NotificationProjectMapping {
                source,
                project: identity,
                path: path.to_string_lossy().into_owned(),
                last_used_at: chrono::Utc::now().to_rfc3339(),
            });
        crate::config::persistence::save(&state.config_dir, &config);
    }

    event.handling_state = Some(NotificationHandlingState {
        opened_at: chrono::Local::now(),
        cli_id,
        project_path: path.to_string_lossy().into_owned(),
    });
    Ok(())
}

#[tauri::command]
pub async fn open_notification_cli(
    app: AppHandle,
    state: State<'_, AppState>,
    event: NotificationEvent,
    cli_id: String,
    project: NotificationProject,
    terminal: Option<String>,
) -> Result<NotificationEvent, String> {
    let handling = state.config.read().await.notification_handling.clone();
    if !handling.enabled {
        return Err("Notification handling is disabled".into());
    }
    if rules::matched_rule(&handling.rules, &event).is_none() {
        return Err("No notification handling rule matched".into());
    }
    crate::hook::discovery::scan(&app, &state, false).await?;
    let installed = state.cli_installed_cache.read().await.clone();
    if !installed_clis(&installed)
        .iter()
        .any(|tool| tool.id == cli_id)
    {
        return Err(format!("{cli_id} is not installed"));
    }
    let launch_state = state.inner().clone();
    let mut launch_event = event.clone();
    let launch_cli_id = cli_id.clone();
    let launch_project = project.clone();
    let updated = tauri::async_runtime::spawn_blocking(move || {
        launch_and_record(
            &launch_state,
            &mut launch_event,
            &launch_cli_id,
            &launch_project,
            terminal.as_deref(),
        )
        .map(|_| launch_event)
    })
    .await
    .map_err(|error| error.to_string())??;

    if let Some(handling_state) = updated.handling_state.clone() {
        if state
            .history
            .write()
            .await
            .update_handling_state(&updated.id, handling_state.clone())
        {
            let _ = app.emit(
                "notification-handling-state",
                serde_json::json!({
                    "event_id": updated.id,
                    "handling_state": handling_state,
                }),
            );
        }
    }
    Ok(updated)
}

#[tauri::command]
pub async fn clear_notification_project_mapping(
    state: State<'_, AppState>,
    source: String,
    project: String,
) -> Result<crate::config::schema::NotificationHandlingConfig, String> {
    let mut config = state.config.write().await;
    let source = rules::normalize(&source);
    let project = rules::normalize(&project);
    config
        .notification_handling
        .project_mappings
        .retain(|mapping| {
            !(rules::normalize(&mapping.source) == source
                && rules::normalize(&mapping.project) == project)
        });
    crate::config::persistence::save(&state.config_dir, &config);
    Ok(config.notification_handling.clone())
}
