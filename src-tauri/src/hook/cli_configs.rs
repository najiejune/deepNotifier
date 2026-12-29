use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfigFormat {
    Json,
    Toml,
    Yaml,
}

#[derive(Debug, Clone)]
pub struct CliMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub _vendor: &'static str,
    pub stop_event: Option<&'static str>,
    pub notification_event: Option<&'static str>,
    /// Prompt event used to cache user instructions for completion notifications.
    pub prompt_event: Option<&'static str>,
    /// SessionStart event used by CLIs that expose a title only at startup.
    pub title_event: Option<&'static str>,
    /// Kiro exposes USER_PROMPT in the environment instead of the JSON event.
    pub prompt_from_env: bool,
    pub pretool_event: Option<&'static str>,
    pub posttool_event: Option<&'static str>,
    pub config_paths: &'static [&'static str],
    pub config_format: ConfigFormat,
    pub plugin_create_dirs: &'static [&'static str],
    pub approval_timeout_supported: bool,
    pub binary_names: &'static [&'static str],
    pub sentinel_paths: &'static [&'static str],
}

pub fn all_cli_metas() -> Vec<CliMeta> {
    vec![
        CliMeta {
            id: "claude",
            name: "Claude Code",
            _vendor: "Anthropic",
            stop_event: Some("Stop"),
            notification_event: Some("Notification"),
            prompt_event: Some("UserPromptSubmit"),
            title_event: Some("SessionStart"),
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.claude/settings.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["claude", "claude.exe"],
            sentinel_paths: &["~/.claude/settings.json"],
        },
        CliMeta {
            id: "codex",
            name: "Codex",
            _vendor: "OpenAI",
            stop_event: Some("Stop"),
            notification_event: None,
            prompt_event: Some("UserPromptSubmit"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.codex/config.toml"],
            config_format: ConfigFormat::Toml,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["codex", "codex.exe"],
            sentinel_paths: &["~/.codex/"],
        },
        CliMeta {
            id: "opencode",
            name: "OpenCode",
            _vendor: "SST",
            stop_event: Some("session.idle"),
            notification_event: Some("tui.toast.show"),
            prompt_event: None, // handled natively by the OpenCode plugin
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("tool.execute.before"),
            posttool_event: Some("tool.execute.after"),
            config_paths: &["opencode.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[".opencode/plugins/deepnotifier"],
            approval_timeout_supported: true,
            binary_names: &["opencode", "opencode.exe"],
            sentinel_paths: &["~/.config/opencode/"],
        },
        CliMeta {
            id: "gemini",
            name: "Gemini CLI",
            _vendor: "Google",
            stop_event: Some("AfterAgent"),
            notification_event: Some("Notification"),
            prompt_event: Some("BeforeAgent"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("BeforeTool"),
            posttool_event: Some("AfterTool"),
            config_paths: &["~/.gemini/settings.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["gemini", "gemini.exe"],
            sentinel_paths: &["~/.gemini/settings.json"],
        },
        CliMeta {
            id: "antigravity",
            name: "Antigravity",
            _vendor: "Google",
            stop_event: Some("Stop"),
            notification_event: None,
            prompt_event: Some("PreInvocation"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.gemini/config/hooks.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["agy", "agy.exe", "antigravity", "antigravity.exe"],
            sentinel_paths: &[
                "~/.gemini/config/hooks.json",
                "~/.gemini/antigravity/",
                "~/.gemini/antigravity-cli/",
                "~/.gemini/antigravity-ide/",
            ],
        },
        CliMeta {
            id: "kiro",
            name: "Kiro",
            _vendor: "Amazon",
            stop_event: Some("stop"),
            notification_event: None,
            prompt_event: Some("userPromptSubmit"),
            title_event: None,
            prompt_from_env: true,
            pretool_event: Some("preToolUse"),
            posttool_event: Some("postToolUse"),
            config_paths: &["kiro.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["kiro", "kiro.exe"],
            sentinel_paths: &["~/.kiro/"],
        },
        CliMeta {
            id: "codebuddy",
            name: "CodeBuddy",
            _vendor: "Tencent",
            stop_event: Some("Stop"),
            notification_event: Some("Notification"),
            prompt_event: Some("UserPromptSubmit"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.codebuddy/settings.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["codebuddy", "codebuddy.exe", "cbc"],
            sentinel_paths: &["~/.codebuddy/"],
        },
        CliMeta {
            id: "workbuddy",
            name: "WorkBuddy",
            _vendor: "Tencent",
            stop_event: Some("Stop"),
            notification_event: Some("Notification"),
            prompt_event: Some("UserPromptSubmit"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &[
                "~/.workbuddy-ai/settings.json",
                "~/.workbuddy/settings.json",
            ],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &[],
            sentinel_paths: &[
                "~/.workbuddy-ai/settings.json",
                "~/.workbuddy/settings.json",
            ],
        },
        CliMeta {
            id: "qoder",
            name: "Qoder",
            _vendor: "QoderAI",
            stop_event: Some("Stop"),
            notification_event: Some("Notification"),
            prompt_event: Some("UserPromptSubmit"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.qoder/settings.json"],
            config_format: ConfigFormat::Json,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["qoder", "qoder.exe"],
            sentinel_paths: &["~/.qoder/"],
        },
        CliMeta {
            id: "kimi",
            name: "Kimi Code",
            _vendor: "Moonshot AI",
            // Kimi Code hooks are [[hooks]] array tables in config.toml.
            // TurnStarted reliably carries prompt text; some Kimi versions send
            // an empty prompt for interactive UserPromptSubmit events.
            stop_event: Some("Stop"),
            notification_event: Some("Notification"),
            prompt_event: Some("TurnStarted"),
            title_event: Some("SessionStart"),
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.kimi-code/config.toml", "~/.kimi/config.toml"],
            config_format: ConfigFormat::Toml,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            binary_names: &["kimi", "kimi.exe", "kimi-cli"],
            sentinel_paths: &["~/.kimi/", "~/.kimi-code/"],
        },
        CliMeta {
            id: "deepseek",
            name: "DeepSeek",
            _vendor: "DeepSeek",
            // DeepSeek Harness (dsh) reads no static hook config; hooks run
            // through the bundled @deepseek-ai/dsh-hooks-claude-code bridge
            // plugin, mounted in ~/.dsh/cordis.patch.yml with a configPath
            // pointing at a Claude Code format hooks.json. The bridge has no
            // Notification event, so only Stop/PreToolUse/PostToolUse are wired.
            stop_event: Some("Stop"),
            notification_event: None,
            prompt_event: Some("UserPromptSubmit"),
            title_event: None,
            prompt_from_env: false,
            pretool_event: Some("PreToolUse"),
            posttool_event: Some("PostToolUse"),
            config_paths: &["~/.dsh/cordis.patch.yml"],
            config_format: ConfigFormat::Yaml,
            plugin_create_dirs: &[],
            approval_timeout_supported: true,
            // Note: Debian/Ubuntu ship an unrelated `dsh` (dancer's shell),
            // so the binary probe can false-positive there; the ~/.dsh/
            // sentinel is the reliable signal.
            binary_names: &["dsh", "dsh.exe", "dsh-tui", "dsh-tui.exe"],
            sentinel_paths: &["~/.dsh/"],
        },
    ]
}

#[cfg(all(windows, test))]
fn binary_in_directories(
    binary: &str,
    directories: &[PathBuf],
    path_extensions: &[std::ffi::OsString],
) -> bool {
    let mut candidates = vec![std::ffi::OsString::from(binary)];
    if Path::new(binary).extension().is_none() {
        candidates.extend(path_extensions.iter().map(|extension| {
            let mut candidate = std::ffi::OsString::from(binary);
            candidate.push(extension);
            candidate
        }));
    }
    directories.iter().any(|directory| {
        candidates
            .iter()
            .any(|candidate| directory.join(candidate).is_file())
    })
}

#[cfg(windows)]
pub fn resolve_binary_on_path(binary: &str, project_dir: &Path) -> Option<PathBuf> {
    let path_extensions = std::env::var_os("PATHEXT")
        .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into())
        .to_string_lossy()
        .split(';')
        .filter(|extension| !extension.is_empty())
        .map(std::ffi::OsString::from)
        .collect::<Vec<_>>();
    let directories = std::iter::once(project_dir.to_path_buf())
        .chain(
            std::env::var_os("PATH")
                .as_deref()
                .map(std::env::split_paths)
                .into_iter()
                .flatten(),
        )
        .collect::<Vec<_>>();
    let mut candidates = vec![std::ffi::OsString::from(binary)];
    if Path::new(binary).extension().is_none() {
        candidates.extend(path_extensions.iter().map(|extension| {
            let mut candidate = std::ffi::OsString::from(binary);
            candidate.push(extension);
            candidate
        }));
    }
    directories.iter().find_map(|directory| {
        candidates.iter().find_map(|candidate| {
            let path = directory.join(candidate);
            path.is_file()
                .then(|| std::fs::canonicalize(&path).unwrap_or(path))
        })
    })
}

#[cfg(windows)]
fn binary_on_path(binary: &str, project_dir: &Path) -> bool {
    resolve_binary_on_path(binary, project_dir).is_some()
}

#[cfg(not(windows))]
pub fn resolve_binary_on_path(binary: &str, _project_dir: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    std::env::var_os("PATH")
        .as_deref()
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .find_map(|directory| {
            let candidate = directory.join(binary);
            candidate
                .is_file()
                .then(|| {
                    candidate
                        .metadata()
                        .ok()
                        .filter(|metadata| metadata.permissions().mode() & 0o111 != 0)
                        .map(|_| std::fs::canonicalize(&candidate).unwrap_or(candidate))
                })
                .flatten()
        })
}

#[cfg(not(windows))]
fn binary_on_path(binary: &str, project_dir: &Path) -> bool {
    resolve_binary_on_path(binary, project_dir).is_some()
}

/// Check if a CLI tool appears to be installed.
/// Checks both sentinel config paths and binaries on PATH.
pub fn check_cli_installed(meta: &CliMeta, project_dir: &Path) -> bool {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));

    #[cfg(desktop)]
    if meta.id == "workbuddy"
        && (crate::hook::workbuddy::settings_path(&home).exists()
            || crate::hook::workbuddy::desktop_installed(&home))
    {
        return true;
    }

    #[cfg(desktop)]
    if meta.id == "antigravity" && crate::hook::antigravity::desktop_installed(&home) {
        return true;
    }

    // Check sentinel config paths
    for path in meta.sentinel_paths {
        let resolved = if let Some(rest) = path.strip_prefix("~/") {
            home.join(rest)
        } else if path.starts_with('~') {
            home.join(&path[1..])
        } else {
            project_dir.join(path)
        };
        if resolved.exists() {
            return true;
        }
    }

    meta.binary_names
        .iter()
        .any(|binary| binary_on_path(binary, project_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_and_antigravity_detection_do_not_share_sentinels() {
        let metas = all_cli_metas();
        let gemini = metas.iter().find(|meta| meta.id == "gemini").unwrap();
        let antigravity = metas.iter().find(|meta| meta.id == "antigravity").unwrap();
        assert_eq!(gemini.sentinel_paths, &["~/.gemini/settings.json"]);
        assert!(antigravity
            .sentinel_paths
            .iter()
            .all(|path| path.starts_with("~/.gemini/config/")
                || path.starts_with("~/.gemini/antigravity")));
        for path in gemini.sentinel_paths {
            assert!(!antigravity.sentinel_paths.contains(path));
        }
    }

    #[cfg(windows)]
    #[test]
    fn direct_path_search_supports_pathext_exact_names_and_spaces() {
        let directory =
            std::env::temp_dir().join(format!("deepnotifier-path-search-{}", uuid::Uuid::new_v4()));
        let with_spaces = directory.join("agent tools");
        std::fs::create_dir_all(&with_spaces).unwrap();
        std::fs::write(with_spaces.join("agent.cmd"), "").unwrap();
        std::fs::write(with_spaces.join("exact.exe"), "").unwrap();
        let directories = vec![with_spaces];
        let extensions = vec![".EXE".into(), ".CMD".into()];

        assert!(binary_in_directories("agent", &directories, &extensions));
        assert!(binary_in_directories("exact.exe", &directories, &[]));
        assert!(!binary_in_directories("missing", &directories, &extensions));
        std::fs::remove_dir_all(directory).ok();
    }
}
