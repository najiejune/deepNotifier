use std::path::Path;

use crate::config::schema::{
    default_cli_tools, AppConfig, NotificationMode, PollEndpoint, ServerEndpoint,
};

/// Compile-time embedded default config (DEEPNOTIFIER_DEFAULT_CONFIG at build
/// time; empty when unset). Written by build.rs into OUT_DIR.
const EMBEDDED_DEFAULT_CONFIG: &str =
    include_str!(concat!(env!("OUT_DIR"), "/embedded_default_config.toml"));

/// Parse embedded default TOML: partial documents are fine, missing fields
/// fall back to defaults via serde.
fn parse_embedded(content: &str) -> Result<AppConfig, toml::de::Error> {
    toml::from_str(content)
}

/// The first-run / reset baseline: the build-time embedded default config
/// when present, otherwise the hardcoded defaults.
pub fn embedded_default() -> AppConfig {
    let content = EMBEDDED_DEFAULT_CONFIG.trim();
    if content.is_empty() {
        return AppConfig::default();
    }
    match parse_embedded(content) {
        Ok(mut config) => {
            tracing::info!("Using build-time embedded default config");
            migrate_notification_mode(&mut config);
            migrate_legacy_todo(&mut config);
            migrate_legacy_server(&mut config);
            migrate_default_notification_handling_rule(&mut config);
            config
        }
        Err(e) => {
            // build.rs already rejects invalid TOML, so this is defense in depth
            tracing::warn!(
                "Embedded default config failed to parse: {}, using defaults",
                e
            );
            AppConfig::default()
        }
    }
}

/// Append CLI tools introduced after the user's config was persisted, so new
/// entries (e.g. "workbuddy") show up without resetting existing settings.
fn merge_new_cli_tools(config: &mut AppConfig) {
    for tool in default_cli_tools() {
        if !config.hook.cli_tools.iter().any(|t| t.id == tool.id) {
            config.hook.cli_tools.push(tool);
        }
    }
}

fn migrate_default_notification_handling_rule(config: &mut AppConfig) -> bool {
    let handling = &mut config.notification_handling;
    let mut changed = false;
    if !handling.default_rule_initialized {
        if handling.rules.is_empty() {
            handling.rules = crate::config::schema::NotificationHandlingConfig::default().rules;
        }
        handling.default_rule_initialized = true;
        changed = true;
    }
    if let Some(rule) = handling
        .rules
        .iter_mut()
        .find(|rule| rule.id == "default-deepreivew")
    {
        if rule.name == "deepReivew" {
            rule.name = "deepReview".into();
            changed = true;
        }
        if rule.tags.len() == 1 && rule.tags[0] == "deepReivew" {
            rule.tags[0] = "deepReview".into();
            changed = true;
        }
        if !rule
            .tags
            .iter()
            .any(|tag| tag.eq_ignore_ascii_case("cli_handle"))
        {
            rule.tags.push("cli_handle".into());
            changed = true;
        }
    }
    changed
}

fn migrate_notification_mode(config: &mut AppConfig) -> bool {
    let Some(mode) = config.general.mode.take() else {
        return false;
    };
    match mode {
        NotificationMode::Push => {
            config.webhook.enabled = true;
            config.poll.enabled = false;
        }
        NotificationMode::Pull => {
            config.webhook.enabled = false;
            config.poll.enabled = true;
        }
        NotificationMode::Both => {
            config.webhook.enabled = true;
            config.poll.enabled = true;
        }
    }
    true
}

fn migrate_legacy_todo(config: &mut AppConfig) -> bool {
    let pull_was_enabled = config.todo.pull_enabled;
    let legacy_endpoints = std::mem::take(&mut config.todo.pull_endpoints);
    let had_pull_config = pull_was_enabled || !legacy_endpoints.is_empty();
    if !had_pull_config && !config.todo.push_enabled {
        return false;
    }

    let mut changed = false;
    if had_pull_config {
        changed = true;
        config.todo.pull_enabled = false;
        config.poll.enabled |= pull_was_enabled;
        for endpoint in legacy_endpoints {
            if config
                .poll
                .endpoints
                .iter()
                .any(|existing| existing.url == endpoint.url && existing.method == endpoint.method)
            {
                continue;
            }
            let id = if config
                .poll
                .endpoints
                .iter()
                .any(|existing| existing.id == endpoint.id)
            {
                uuid::Uuid::new_v4().to_string()
            } else {
                endpoint.id
            };
            config.poll.endpoints.push(PollEndpoint {
                id,
                name: endpoint.name,
                url: endpoint.url,
                interval_secs: endpoint.interval_secs,
                timeout_secs: 30,
                method: endpoint.method,
                headers: endpoint.headers,
                body: endpoint.body,
                enabled: endpoint.enabled,
            });
        }
    }

    if config.todo.push_enabled {
        if !config.webhook.enabled {
            config.webhook.enabled = true;
            changed = true;
        }
    }
    changed
}

fn migrate_legacy_server(config: &mut AppConfig) -> bool {
    let server = &mut config.server;
    if server.server_url.trim().is_empty() {
        return false;
    }

    let server_url = std::mem::take(&mut server.server_url)
        .trim_end_matches('/')
        .to_string();
    if !server
        .endpoints
        .iter()
        .any(|endpoint| endpoint.server_url == server_url)
    {
        server.endpoints.push(ServerEndpoint {
            id: uuid::Uuid::new_v4().to_string(),
            server_url,
            auth_method: server.auth_method,
            device_id: std::mem::take(&mut server.device_id),
            ws_token: std::mem::take(&mut server.ws_token),
            username: std::mem::take(&mut server.username),
            display_name: std::mem::take(&mut server.display_name),
            ..ServerEndpoint::default()
        });
    } else {
        server.device_id.clear();
        server.ws_token.clear();
        server.username.clear();
        server.display_name.clear();
    }
    true
}

pub fn load_or_create(config_dir: &Path) -> AppConfig {
    let config_path = config_dir.join("config.toml");
    if config_path.exists() {
        match std::fs::read_to_string(&config_path) {
            Ok(content) => match toml::from_str(&content) {
                Ok(mut config) => {
                    tracing::info!("Loaded config from {}", config_path.display());
                    merge_new_cli_tools(&mut config);
                    let mode_migrated = migrate_notification_mode(&mut config);
                    let todo_migrated = migrate_legacy_todo(&mut config);
                    let server_migrated = migrate_legacy_server(&mut config);
                    let handling_migrated = migrate_default_notification_handling_rule(&mut config);
                    if todo_migrated || mode_migrated || server_migrated || handling_migrated {
                        save(config_dir, &config);
                    }
                    return config;
                }
                Err(e) => {
                    // Keep the user's file for inspection instead of silently
                    // destroying it: an unparseable config is backed up next to
                    // the original before defaults are written.
                    let backup = config_dir.join("config.toml.bak");
                    if let Err(be) = std::fs::copy(&config_path, &backup) {
                        tracing::warn!("Failed to back up unparseable config: {}", be);
                    }
                    tracing::warn!(
                        "Failed to parse config: {}, backed up to {} and using defaults",
                        e,
                        backup.display()
                    );
                }
            },
            Err(e) => {
                tracing::warn!("Failed to read config: {}, using defaults", e);
            }
        }
    }
    let config = embedded_default();
    save(&config_dir, &config);
    config
}

pub fn try_save(config_dir: &Path, config: &AppConfig) -> Result<(), String> {
    let content = toml::to_string_pretty(config)
        .map_err(|error| format!("failed to serialize config: {error}"))?;
    std::fs::write(config_dir.join("config.toml"), content)
        .map_err(|error| format!("failed to save config: {error}"))
}

pub fn save(config_dir: &Path, config: &AppConfig) {
    if let Err(error) = try_save(config_dir, config) {
        tracing::error!("{error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: configs written before newer sections/fields existed must
    /// still load — missing parts fall back to defaults instead of resetting
    /// the whole file (which used to silently wipe the language setting).
    #[test]
    fn old_config_missing_newer_fields_still_loads() {
        let toml = r#"
[general]
language = "zh"
mode = "push"
run_on_startup = true
minimize_to_tray = true
close_to_tray = true

[notification]
sound_enabled = false
sound_file = "bell"
sound_volume = 0.5
marquee_enabled = true
tray_enabled = true
max_history = 100
"#;
        let config: AppConfig = toml::from_str(toml).expect("old config must parse");
        assert_eq!(config.general.language, "zh");
        assert!(!config.notification.sound_enabled);
        assert_eq!(config.notification.max_history, 100);
        // Missing sections/fields fall back to defaults.
        assert_eq!(config.hook.approval_timeout_secs, 120);
        assert_eq!(config.todo.push_port, 3928);
        assert!(config.todo.auto_add);
        assert!(!config.notification.tts_enabled);
        assert_eq!(
            config.notification.tts_engine,
            crate::config::schema::TtsEngine::System
        );
        assert_eq!(config.marquee.tracks, 2);
        assert!(config.hook.reminder_states.is_empty());
    }

    #[test]
    fn legacy_notification_mode_migrates_to_source_switches_once() {
        for (mode, webhook, poll) in [
            (NotificationMode::Push, true, false),
            (NotificationMode::Pull, false, true),
            (NotificationMode::Both, true, true),
        ] {
            let mut config = AppConfig::default();
            config.general.mode = Some(mode);
            assert!(migrate_notification_mode(&mut config));
            assert_eq!(config.webhook.enabled, webhook);
            assert_eq!(config.poll.enabled, poll);
            assert!(config.general.mode.is_none());
            assert!(!migrate_notification_mode(&mut config));
        }
        let config = AppConfig::default();
        let encoded = toml::to_string_pretty(&config).expect("serialize config");
        assert!(!encoded.contains("mode ="));
    }

    #[test]
    fn legacy_todo_sources_migrate_to_notification_sources() {
        use crate::config::schema::{HttpMethod, TodoPullEndpoint};
        use std::collections::HashMap;

        let mut config = AppConfig::default();
        config.todo.pull_enabled = true;
        config.todo.pull_endpoints = vec![TodoPullEndpoint {
            id: "legacy-tasks".into(),
            name: "Legacy tasks".into(),
            enabled: true,
            url: "https://example.com/todos".into(),
            interval_secs: 120,
            method: HttpMethod::POST,
            headers: HashMap::from([("Authorization".into(), "Bearer token".into())]),
            body: Some("{\"scope\":\"mine\"}".into()),
        }];
        config.todo.push_enabled = true;

        assert!(migrate_legacy_todo(&mut config));
        assert!(config.poll.enabled);
        assert!(config.webhook.enabled);
        assert!(!config.todo.pull_enabled);
        assert!(config.todo.pull_endpoints.is_empty());
        assert_eq!(config.poll.endpoints.len(), 1);
        let endpoint = &config.poll.endpoints[0];
        assert_eq!(endpoint.id, "legacy-tasks");
        assert_eq!(endpoint.method, HttpMethod::POST);
        assert_eq!(endpoint.interval_secs, 120);
        assert_eq!(endpoint.timeout_secs, 30);
        assert_eq!(endpoint.body.as_deref(), Some("{\"scope\":\"mine\"}"));
        assert!(config.todo.push_enabled);
        assert!(!migrate_legacy_todo(&mut config));
    }

    #[test]
    fn embedded_partial_toml_overlays_defaults() {
        let mut config = parse_embedded(
            r#"
[server]
server_url = "https://alert.example.com"
device_id = "device-1"
ws_token = "ws-secret"
push_token = "fcm-token"
username = "alice"
display_name = "Alice"

[todo]
pull_enabled = true
push_port = 4000
"#,
        )
        .expect("partial embedded config must parse");
        assert!(migrate_legacy_server(&mut config));
        assert_eq!(config.server.endpoints.len(), 1);
        let endpoint = &config.server.endpoints[0];
        assert!(!endpoint.id.is_empty());
        assert_eq!(endpoint.server_url, "https://alert.example.com");
        assert_eq!(endpoint.device_id, "device-1");
        assert_eq!(endpoint.ws_token, "ws-secret");
        assert_eq!(endpoint.username, "alice");
        assert_eq!(endpoint.display_name, "Alice");
        assert_eq!(config.server.push_token, "fcm-token");
        assert!(config.server.server_url.is_empty());
        assert_eq!(endpoint.auth_method, Default::default());
        assert!(!migrate_legacy_server(&mut config));
        assert!(config.todo.pull_enabled);
        assert_eq!(config.todo.push_port, 4000);
        // Untouched fields keep their defaults
        assert_eq!(config.hook.approval_timeout_secs, 120);
        assert_eq!(config.marquee.tracks, 2);
        assert!(!config.general.run_on_startup || config.general.run_on_startup);
        // no panic
    }

    #[test]
    fn legacy_api_token_is_ignored_and_never_written_back() {
        let config: AppConfig = toml::from_str(
            r#"
[[server.endpoints]]
id = "legacy"
server_url = "wss://alert.example.com"
auth_method = "basic"
api_token = "legacy-user-token"
device_id = "device-1"
ws_token = "ws-secret"
ws_token_expires_at = "2027-01-01T00:00:00Z"
"#,
        )
        .expect("legacy config must parse");
        assert_eq!(config.server.endpoints[0].ws_token, "ws-secret");
        let encoded = toml::to_string_pretty(&config).expect("serialize config");
        assert!(!encoded.contains("api_token"));
        assert!(!encoded.contains("legacy-user-token"));
    }

    #[test]
    fn cli_reminder_state_roundtrips_through_toml() {
        let mut config = AppConfig::default();
        config.hook.reminder_states.insert(
            "kimi".into(),
            crate::config::schema::CliReminderState {
                notified: true,
                never_remind: false,
                snoozed_until: Some(chrono::Utc::now()),
            },
        );
        let encoded = toml::to_string_pretty(&config).expect("serialize reminder state");
        let decoded: AppConfig = toml::from_str(&encoded).expect("deserialize reminder state");
        let state = &decoded.hook.reminder_states["kimi"];
        assert!(state.notified);
        assert!(!state.never_remind);
        assert!(state.snoozed_until.is_some());
    }

    #[test]
    fn existing_config_gains_new_tools_without_resetting_tool_preferences() {
        let mut config = AppConfig::default();
        config
            .hook
            .cli_tools
            .retain(|tool| !matches!(tool.id.as_str(), "workbuddy" | "antigravity"));
        config.hook.cli_tools[0].enabled = true;

        merge_new_cli_tools(&mut config);

        assert!(config.hook.cli_tools[0].enabled);
        for id in ["workbuddy", "antigravity"] {
            assert!(config
                .hook
                .cli_tools
                .iter()
                .any(|tool| tool.id == id && !tool.enabled));
        }
    }

    #[test]
    fn embedded_empty_and_invalid_behave() {
        // Empty content parses to a full-default config
        let config = parse_embedded("").expect("empty parses");
        assert_eq!(config.todo.push_port, 3928);
        // Invalid TOML is an error (build.rs rejects it at compile time)
        assert!(parse_embedded("[not valid").is_err());
    }
}

#[cfg(test)]
mod notification_handling_tests {
    use super::*;
    use crate::config::schema::{NotificationHandlingRule, NotificationProjectMapping};

    #[test]
    fn default_handling_rule_matches_supported_tags_and_lets_user_choose_cli() {
        let config = AppConfig::default();
        assert_eq!(config.notification_handling.rules.len(), 1);
        let rule = &config.notification_handling.rules[0];
        assert_eq!(rule.tags, ["deepReview", "cli_handle"]);
        assert!(rule.enabled);
        assert!(rule.cli_id.is_empty());
        assert!(rule.source.is_none());
        assert!(rule.project.is_none());
        assert!(rule.event_type.is_none());
    }

    #[test]
    fn misspelled_built_in_rule_is_migrated() {
        let mut config = AppConfig::default();
        let rule = &mut config.notification_handling.rules[0];
        rule.name = "deepReivew".into();
        rule.tags = vec!["deepReivew".into()];
        rule.cli_id = "codex".into();

        assert!(migrate_default_notification_handling_rule(&mut config));
        let rule = &config.notification_handling.rules[0];
        assert_eq!(rule.name, "deepReview");
        assert_eq!(rule.tags, ["deepReview", "cli_handle"]);
        assert_eq!(rule.cli_id, "codex");
        assert!(!migrate_default_notification_handling_rule(&mut config));
    }

    #[test]
    fn default_rule_migration_runs_once_and_preserves_custom_rules() {
        let mut config = AppConfig::default();
        config.notification_handling.rules.clear();
        config.notification_handling.default_rule_initialized = false;
        assert!(migrate_default_notification_handling_rule(&mut config));
        assert_eq!(config.notification_handling.rules.len(), 1);
        assert!(config.notification_handling.default_rule_initialized);

        config.notification_handling.rules.clear();
        assert!(!migrate_default_notification_handling_rule(&mut config));
        assert!(config.notification_handling.rules.is_empty());

        let mut custom = AppConfig::default();
        custom.notification_handling.rules[0].id = "custom".into();
        custom.notification_handling.default_rule_initialized = false;
        assert!(migrate_default_notification_handling_rule(&mut custom));
        assert_eq!(custom.notification_handling.rules.len(), 1);
        assert_eq!(custom.notification_handling.rules[0].id, "custom");
    }

    #[test]
    fn handling_rules_and_project_mappings_roundtrip() {
        let mut config = AppConfig::default();
        config.notification_handling.rules.clear();
        config.notification_handling.default_cli_id = Some("codex".into());
        config
            .notification_handling
            .rules
            .push(NotificationHandlingRule {
                id: "rule-1".into(),
                name: "CI".into(),
                enabled: true,
                source: Some("github".into()),
                project: Some("deepNotifier".into()),
                event_type: Some("ci.failed".into()),
                tags: vec!["ci-failure".into()],
                cli_id: "codex".into(),
                prompt_template: "Fix {{project}}".into(),
            });
        config
            .notification_handling
            .project_mappings
            .push(NotificationProjectMapping {
                source: "github".into(),
                project: "najiejune/deepNotifier".into(),
                path: "E:/GoProject/deepNotifier".into(),
                last_used_at: "2026-12-24T00:00:00Z".into(),
            });
        let encoded = toml::to_string_pretty(&config).unwrap();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.notification_handling.rules.len(), 1);
        assert_eq!(decoded.notification_handling.rules[0].tags, ["ci-failure"]);
        assert_eq!(decoded.notification_handling.project_mappings.len(), 1);
        assert!(decoded.notification_handling.enabled);
    }
}
