use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::hook::cli_configs::{all_cli_metas, resolve_binary_on_path, CliMeta};

fn cli_meta(cli_id: &str) -> Result<CliMeta, String> {
    all_cli_metas()
        .into_iter()
        .find(|meta| meta.id == cli_id)
        .ok_or_else(|| format!("Unsupported CLI: {cli_id}"))
}

fn cli_binary(meta: &CliMeta) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    meta.binary_names
        .iter()
        .find_map(|binary| resolve_binary_on_path(binary, &cwd))
        .ok_or_else(|| format!("{} executable was not found on PATH", meta.name))
}

#[cfg(target_os = "windows")]
fn windows_terminal_binary() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    resolve_binary_on_path("wt.exe", &cwd).or_else(|| resolve_binary_on_path("wt", &cwd))
}

#[cfg(target_os = "macos")]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

#[cfg(target_os = "macos")]
fn applescript_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(target_os = "windows")]
fn windows_launch_command(terminal: PathBuf, binary: PathBuf, project_path: &Path) -> Command {
    let mut command = Command::new(terminal);
    command.current_dir(project_path);
    command.arg("-d").arg(project_path);
    if binary.extension().is_some_and(|extension| {
        matches!(
            extension.to_string_lossy().to_lowercase().as_str(),
            "cmd" | "bat"
        )
    }) {
        command
            .arg("cmd.exe")
            .arg("/d")
            .arg("/s")
            .arg("/c")
            .arg(format!("\"{}\"", binary.display()));
    } else {
        command.arg(&binary);
    }
    command
}

#[cfg(target_os = "windows")]
fn windows_system_launch_command(binary: PathBuf, project_path: &Path) -> Command {
    let mut command = Command::new("cmd.exe");
    command.current_dir(project_path);
    command.arg("/d").arg("/s").arg("/c").arg("start");
    command.arg("").arg("/d").arg(project_path);
    command.arg(&binary);
    command
}

#[cfg(target_os = "windows")]
fn windows_powershell_launch_command(binary: PathBuf, project_path: &Path) -> Command {
    let mut command = Command::new("cmd.exe");
    command.current_dir(project_path);
    command.arg("/d").arg("/s").arg("/c").arg("start");
    command.arg("").arg("/d").arg(project_path);
    command
        .arg("powershell.exe")
        .arg("-NoLogo")
        .arg("-NoExit")
        .arg("-Command");
    command.arg(format!(
        "& '{}'",
        binary.to_string_lossy().replace('\'', "''")
    ));
    command
}

#[cfg(target_os = "windows")]
pub fn terminal_availability() -> Vec<(&'static str, bool)> {
    let cwd = std::env::current_dir().ok();
    let on_path = |binary: &str| {
        cwd.as_ref()
            .is_some_and(|cwd| resolve_binary_on_path(binary, cwd).is_some())
    };
    vec![
        ("system", true),
        ("windows-terminal", windows_terminal_binary().is_some()),
        ("cmd", on_path("cmd.exe")),
        ("powershell", on_path("powershell.exe")),
    ]
}

#[cfg(not(target_os = "windows"))]
pub fn terminal_availability() -> Vec<(&'static str, bool)> {
    vec![("system", true)]
}

fn output_text(bytes: &[u8]) -> String {
    const MAX_LOG_BYTES: usize = 16 * 1024;
    let truncated = bytes.len() > MAX_LOG_BYTES;
    let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_LOG_BYTES)]).into_owned();
    if truncated {
        text.push_str("\n[output truncated]");
    }
    text
}

fn wait_and_log(child: Child, cli_name: String) {
    let launcher_pid = child.id();
    match child.wait_with_output() {
        Ok(output) => {
            let exit_code = output.status.code();
            let stdout = output_text(&output.stdout);
            let stderr = output_text(&output.stderr);
            if output.status.success() {
                tracing::info!(
                    cli = cli_name,
                    launcher_pid,
                    exit_code = ?exit_code,
                    stdout = %stdout,
                    stderr = %stderr,
                    "CLI launcher exited"
                );
            } else {
                tracing::warn!(
                    cli = cli_name,
                    launcher_pid,
                    exit_code = ?exit_code,
                    stdout = %stdout,
                    stderr = %stderr,
                    "CLI launcher exited with failure"
                );
            }
        }
        Err(error) => {
            tracing::warn!(
                cli = cli_name,
                launcher_pid,
                %error,
                "Failed to collect CLI launcher output"
            );
        }
    }
}

fn spawn_and_log(
    mut command: Command,
    cli_name: &str,
    terminal: &str,
    project_path: &Path,
) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let arguments = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::error!(
                cli = cli_name,
                terminal,
                project_path = %project_path.display(),
                program,
                arguments = ?arguments,
                %error,
                "CLI launcher spawn failed"
            );
            return Err(format!("Failed to open {cli_name}: {error}"));
        }
    };
    let launcher_pid = child.id();
    tracing::info!(
        cli = cli_name,
        terminal,
        project_path = %project_path.display(),
        program,
        arguments = ?arguments,
        launcher_pid,
        "CLI launcher started"
    );
    let cli_name = cli_name.to_string();
    std::thread::spawn(move || wait_and_log(child, cli_name));
    Ok(())
}

pub fn launch_cli(cli_id: &str, project_path: &Path, terminal: &str) -> Result<(), String> {
    let meta = cli_meta(cli_id)?;
    let binary = cli_binary(&meta)?;

    #[cfg(target_os = "windows")]
    {
        let command = match terminal {
            "windows-terminal" => {
                let terminal = windows_terminal_binary().ok_or_else(|| {
                    "Windows Terminal (wt.exe) is required to open a CLI".to_string()
                })?;
                windows_launch_command(terminal, binary, project_path)
            }
            "system" => match windows_terminal_binary() {
                Some(terminal) => windows_launch_command(terminal, binary, project_path),
                None => windows_system_launch_command(binary, project_path),
            },
            "cmd" => windows_system_launch_command(binary, project_path),
            "powershell" => windows_powershell_launch_command(binary, project_path),
            _ => return Err(format!("Unsupported terminal: {terminal}")),
        };
        return spawn_and_log(command, meta.name, terminal, project_path);
    }

    #[cfg(target_os = "macos")]
    {
        if !matches!(terminal, "system" | "terminal") {
            return Err(format!("Unsupported terminal: {terminal}"));
        }
        let script = format!(
            "cd {} && exec {}",
            shell_quote(&project_path.to_string_lossy()),
            shell_quote(&binary.to_string_lossy()),
        );
        let mut command = Command::new("osascript");
        command.arg("-e").arg(format!(
            "tell application \"Terminal\" to do script {}",
            applescript_quote(&script)
        ));
        return spawn_and_log(command, meta.name, terminal, project_path);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if !matches!(terminal, "system" | "x-terminal-emulator") {
            return Err(format!("Unsupported terminal: {terminal}"));
        }
        let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
        let terminal_binary = resolve_binary_on_path("x-terminal-emulator", &cwd)
            .ok_or_else(|| "x-terminal-emulator is required to open a CLI".to_string())?;
        let mut command = Command::new(&terminal_binary);
        command.current_dir(project_path).arg("-e").arg(&binary);
        return spawn_and_log(command, meta.name, terminal, project_path);
    }

    #[allow(unreachable_code)]
    Err("Opening a CLI is not supported on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn unsupported_cli_is_rejected_before_process_launch() {
        let directory = std::env::temp_dir();
        assert!(launch_cli("cli-not-in-the-allowlist", &directory, "system").is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_arguments_keep_project_and_binary_literal_without_a_prompt() {
        let project = Path::new("E:/work/demo & calc");
        let binary = PathBuf::from("E:/tools/codex.cmd");
        let command = windows_launch_command(PathBuf::from("E:/terminal/wt.exe"), binary, project);
        let arguments = command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            arguments,
            [
                "-d",
                "E:/work/demo & calc",
                "cmd.exe",
                "/d",
                "/s",
                "/c",
                "\"E:/tools/codex.cmd\"",
            ]
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_system_fallback_uses_cmd_start_with_project_directory() {
        let project = Path::new("E:/work/demo & calc");
        let binary = PathBuf::from("E:/tools/claude.exe");
        let command = windows_system_launch_command(binary, project);
        let arguments = command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            arguments,
            [
                "/d",
                "/s",
                "/c",
                "start",
                "",
                "/d",
                "E:/work/demo & calc",
                "E:/tools/claude.exe",
            ]
        );
        assert_eq!(command.get_current_dir(), Some(project));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_powershell_arguments_quote_binary_for_powershell() {
        let project = Path::new("E:/work/demo & calc");
        let binary = PathBuf::from("E:/tools/it's claude.cmd");
        let command = windows_powershell_launch_command(binary, project);
        let arguments = command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            arguments,
            [
                "/d",
                "/s",
                "/c",
                "start",
                "",
                "/d",
                "E:/work/demo & calc",
                "powershell.exe",
                "-NoLogo",
                "-NoExit",
                "-Command",
                "& 'E:/tools/it''s claude.cmd'",
            ]
        );
        assert_eq!(command.get_current_dir(), Some(project));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn shell_and_applescript_quoting_preserve_literal_arguments() {
        assert_eq!(shell_quote("/tmp/a'b"), "'/tmp/a'\"'\"'b'");
        assert_eq!(applescript_quote("a\\b\"c"), "\"a\\\\b\\\"c\"");
    }

    #[derive(Clone, Default)]
    struct LogCapture(Arc<std::sync::Mutex<Vec<u8>>>);

    struct LogWriter(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogWriter {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
        type Writer = LogWriter;

        fn make_writer(&'a self) -> Self::Writer {
            LogWriter(self.0.clone())
        }
    }

    fn captured_logs(logs: &LogCapture) -> String {
        String::from_utf8(logs.0.lock().unwrap().clone()).unwrap()
    }

    #[test]
    fn failed_spawn_returns_an_error_and_logs_launch_arguments() {
        let logs = LogCapture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_writer(logs.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let mut command = Command::new(std::env::temp_dir().join(format!(
                "missing-deepnotifier-launcher-{}",
                uuid::Uuid::new_v4()
            )));
            command.arg("--test-argument");
            let error = spawn_and_log(
                command,
                "Test CLI",
                "test-terminal",
                Path::new("E:/work/demo"),
            )
            .unwrap_err();
            assert!(error.contains("Failed to open Test CLI"));
        });
        let logs = captured_logs(&logs);
        assert!(logs.contains("--test-argument"));
        assert!(logs.contains("test-terminal"));
        assert!(logs.contains("E:/work/demo"));
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn launcher_exit_diagnostics_include_status_and_output() {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd.exe");
            command
                .arg("/d")
                .arg("/s")
                .arg("/c")
                .arg("echo launcher-out&echo launcher-err 1>&2&exit 7");
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("/bin/sh");
            command
                .arg("-c")
                .arg("echo launcher-out; echo launcher-err >&2; exit 7");
            command
        };
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let child = command.spawn().unwrap();
        let logs = LogCapture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_writer(logs.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            wait_and_log(child, "Test CLI".into());
        });
        let logs = captured_logs(&logs);
        assert!(logs.contains("exit_code=Some(7)"), "{logs}");
        assert!(logs.contains("launcher-out"), "{logs}");
        assert!(logs.contains("launcher-err"), "{logs}");
    }
}
