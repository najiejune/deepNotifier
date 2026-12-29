use std::collections::HashSet;
use std::io::BufRead;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::rules::{normalize, validate_project_path};

#[derive(Debug, Clone, Serialize)]
pub struct CliProjectCandidate {
    pub name: String,
    pub path: String,
    pub last_used_at: Option<String>,
    pub source: String,
}

fn read_jsonl_cwd(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    for line in std::io::BufReader::new(file).lines().take(32) {
        let line = line.ok()?;
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if let Some(cwd) = value
            .get("cwd")
            .or_else(|| value.get("payload").and_then(|payload| payload.get("cwd")))
            .and_then(serde_json::Value::as_str)
        {
            return Some(cwd.to_string());
        }
    }
    None
}

fn candidate(path: &Path, source: &str) -> Option<CliProjectCandidate> {
    let path = validate_project_path(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let last_used_at = std::fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .map(|time| chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339());
    Some(CliProjectCandidate {
        name,
        path: path.to_string_lossy().into_owned(),
        last_used_at,
        source: source.into(),
    })
}

fn jsonl_files(root: &Path, depth: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth > 0 {
            files.extend(jsonl_files(&path, depth - 1));
        } else if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            files.push(path);
        }
    }
    files
}

fn recent_jsonl_files(root: &Path, depth: usize) -> Vec<PathBuf> {
    let mut files = jsonl_files(root, depth);
    files.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .map(std::cmp::Reverse)
    });
    files.truncate(50);
    files
}

fn discover_claude(home: &Path) -> Vec<CliProjectCandidate> {
    let root = home.join(".claude").join("projects");
    recent_jsonl_files(&root, 1)
        .iter()
        .filter_map(|file| read_jsonl_cwd(file))
        .filter_map(|cwd| candidate(Path::new(&cwd), "claude_history"))
        .collect()
}

fn discover_codex(home: &Path) -> Vec<CliProjectCandidate> {
    let root = home.join(".codex").join("sessions");
    recent_jsonl_files(&root, 3)
        .iter()
        .filter_map(|file| read_jsonl_cwd(file))
        .filter_map(|cwd| candidate(Path::new(&cwd), "codex_history"))
        .collect()
}

pub fn discover_projects(cli_id: &str) -> Vec<CliProjectCandidate> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut projects = match cli_id {
        "claude" => discover_claude(&home),
        "codex" => discover_codex(&home),
        _ => Vec::new(),
    };
    let mut seen = HashSet::new();
    projects.retain(|project| seen.insert(normalize(&project.path)));
    projects.sort_by(|left, right| right.last_used_at.cmp(&left.last_used_at));
    projects.truncate(20);
    projects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claude_and_codex_cwd_shapes() {
        let directory =
            std::env::temp_dir().join(format!("deepnotifier-cli-history-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let claude = directory.join("claude.jsonl");
        std::fs::write(
            &claude,
            "{\"sessionId\":\"one\"}\n{\"cwd\":\"E:/work/demo\"}\n",
        )
        .unwrap();
        assert_eq!(read_jsonl_cwd(&claude).as_deref(), Some("E:/work/demo"));

        let codex = directory.join("codex.jsonl");
        std::fs::write(
            &codex,
            "{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"E:/work/codex\"}}\n",
        )
        .unwrap();
        assert_eq!(read_jsonl_cwd(&codex).as_deref(), Some("E:/work/codex"));
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn unsupported_cli_has_no_candidates() {
        assert!(discover_projects("not-a-cli").is_empty());
    }
}
