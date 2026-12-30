use std::path::{Path, PathBuf};

use dn_core::{NotificationEvent, NotificationProject, NotificationSource};

use crate::config::schema::{NotificationHandlingRule, NotificationProjectMapping};

pub fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}

pub fn source_key(source: &NotificationSource) -> String {
    match source {
        NotificationSource::GitHub => "github".into(),
        NotificationSource::GitLab => "gitlab".into(),
        NotificationSource::Bitbucket => "bitbucket".into(),
        NotificationSource::Custom => "custom".into(),
        NotificationSource::Timer => "timer".into(),
        NotificationSource::Pomodoro => "pomodoro".into(),
        NotificationSource::System => "system".into(),
        NotificationSource::Poll { endpoint_name } => format!("poll:{}", normalize(endpoint_name)),
        NotificationSource::Hook { cli_name } => {
            let normalized = normalize(cli_name);
            let cli_id = crate::hook::cli_configs::all_cli_metas()
                .iter()
                .find(|meta| meta.id == normalized || normalize(meta.name) == normalized)
                .map(|meta| meta.id)
                .unwrap_or(normalized.as_str());
            format!("hook:{cli_id}")
        }
    }
}

fn matches_category(rule_value: &str, source: &NotificationSource, category: &str) -> bool {
    normalize(rule_value) == category
        && match source {
            NotificationSource::Hook { .. } => category == "hook",
            NotificationSource::Poll { .. } => category == "poll",
            _ => false,
        }
}

fn matches_project(rule: &NotificationHandlingRule, project: &Option<NotificationProject>) -> bool {
    let Some(expected) = rule
        .project
        .as_deref()
        .map(normalize)
        .filter(|v| !v.is_empty())
    else {
        return true;
    };
    project.as_ref().is_some_and(|project| {
        project.source_id.as_deref().map(normalize).as_deref() == Some(expected.as_str())
            || project.name.as_deref().map(normalize).as_deref() == Some(expected.as_str())
    })
}

fn matches_tags(rule: &NotificationHandlingRule, event: &NotificationEvent) -> bool {
    if rule.tags.is_empty() {
        return true;
    }
    let actual = event
        .tag
        .iter()
        .chain(event.tags.iter().flatten())
        .map(|tag| normalize(tag))
        .collect::<Vec<_>>();
    rule.tags
        .iter()
        .map(|tag| normalize(tag))
        .any(|expected| actual.contains(&expected))
}

pub fn matched_rule<'a>(
    rules: &'a [NotificationHandlingRule],
    event: &NotificationEvent,
) -> Option<&'a NotificationHandlingRule> {
    let source = source_key(&event.source);
    rules.iter().find(|rule| {
        if !rule.enabled {
            return false;
        }
        let source_matches = rule
            .source
            .as_deref()
            .map(normalize)
            .filter(|value| !value.is_empty())
            .is_none_or(|expected| {
                expected == source
                    || matches_category(&expected, &event.source, "hook")
                    || matches_category(&expected, &event.source, "poll")
            });
        let event_matches = rule
            .event_type
            .as_deref()
            .map(normalize)
            .filter(|value| !value.is_empty())
            .is_none_or(|expected| expected == normalize(&event.event_type));
        source_matches
            && event_matches
            && matches_project(rule, &event.project)
            && matches_tags(rule, event)
    })
}

pub fn handling_prompt(
    event: &NotificationEvent,
    rule: Option<&NotificationHandlingRule>,
) -> String {
    if let Some(prompt) = event
        .handling_prompt
        .as_deref()
        .map(str::trim)
        .filter(|prompt| !prompt.is_empty())
    {
        return prompt.to_string();
    }
    let project_name = event
        .project
        .as_ref()
        .and_then(|project| project.name.clone())
        .unwrap_or_default();
    if let Some(template) = rule
        .map(|rule| rule.prompt_template.trim())
        .filter(|template| !template.is_empty())
    {
        let mut prompt = template.to_string();
        for (key, value) in [
            ("{{title}}", event.title.as_str()),
            ("{{body}}", event.body.as_str()),
            ("{{project}}", project_name.as_str()),
            ("{{source}}", source_key(&event.source).as_str()),
            ("{{event_type}}", event.event_type.as_str()),
        ] {
            prompt = prompt.replace(key, value);
        }
        let tags = event
            .tag
            .iter()
            .chain(event.tags.iter().flatten())
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        prompt = prompt.replace("{{tags}}", &tags);
        return prompt;
    }
    format!(
        "请分析并处理以下通知对应的问题。\n\n项目：{}\n事件类型：{}\n标题：{}\n内容：{}\n\n请先定位原因，再完成必要修复，并验证处理结果。",
        if project_name.is_empty() { "未指定" } else { &project_name },
        event.event_type,
        event.title,
        event.body,
    )
}

pub fn validate_project_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("Project path must be absolute".into());
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| format!("Project directory is unavailable: {error}"))?;
    if !canonical.is_dir() {
        return Err("Project path is not a directory".into());
    }
    Ok(path.to_path_buf())
}

pub fn direct_project(event: &NotificationEvent) -> Option<NotificationProject> {
    let project = event.project.as_ref()?;
    let path = project.path.as_deref()?;
    let canonical = validate_project_path(Path::new(path)).ok()?;
    Some(NotificationProject {
        path: Some(canonical.to_string_lossy().into_owned()),
        ..project.clone()
    })
}

pub fn saved_project(
    mappings: &[NotificationProjectMapping],
    event: &NotificationEvent,
) -> Option<NotificationProject> {
    let source = source_key(&event.source);
    let project = event.project.as_ref()?;
    let identity = project
        .source_id
        .as_deref()
        .or(project.name.as_deref())
        .map(normalize)
        .filter(|value| !value.is_empty())?;
    let mapping = mappings.iter().find(|mapping| {
        normalize(&mapping.source) == source && normalize(&mapping.project) == identity
    })?;
    let canonical = validate_project_path(Path::new(&mapping.path)).ok()?;
    Some(NotificationProject {
        name: project.name.clone().or_else(|| {
            canonical
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        }),
        source_id: project.source_id.clone(),
        path: Some(canonical.to_string_lossy().into_owned()),
    })
}

pub fn resolved_project(
    mappings: &[NotificationProjectMapping],
    event: &NotificationEvent,
) -> Option<NotificationProject> {
    direct_project(event).or_else(|| saved_project(mappings, event))
}

pub fn mapping_identity(project: &NotificationProject) -> Option<String> {
    project
        .source_id
        .as_deref()
        .or(project.name.as_deref())
        .map(normalize)
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dn_core::Severity;

    fn event(source: NotificationSource) -> NotificationEvent {
        NotificationEvent {
            id: "event-1".into(),
            source,
            event_type: "ci.failed".into(),
            notification_type: None,
            title: "Build failed".into(),
            tag: Some("ci-failure".into()),
            tags: Some(vec!["backend".into()]),
            description: None,
            body: "Tests failed".into(),
            severity: Severity::Critical,
            timestamp: chrono::Local::now(),
            raw_payload: None,
            url: None,
            styles: None,
            pid: None,
            todo: None,
            expires_at: None,
            project: Some(NotificationProject {
                name: Some("deepNotifier".into()),
                source_id: Some("najiejune/deepNotifier".into()),
                path: None,
            }),
            handling_prompt: None,
            handling_state: None,
            device_state: None,
        }
    }

    fn rule() -> NotificationHandlingRule {
        NotificationHandlingRule {
            id: "rule-1".into(),
            name: "CI".into(),
            enabled: true,
            source: Some("github".into()),
            project: Some("DEEPNOTIFIER".into()),
            event_type: Some("CI.FAILED".into()),
            tags: vec!["backend".into(), "missing".into()],
            cli_id: "codex".into(),
            prompt_template: "Fix {{project}}: {{title}}. {{body}}".into(),
        }
    }

    #[test]
    fn matching_uses_source_project_event_and_any_tag_case_insensitively() {
        let event = event(NotificationSource::GitHub);
        assert_eq!(
            matched_rule(&[rule()], &event).map(|rule| rule.id.as_str()),
            Some("rule-1")
        );
        assert_eq!(
            handling_prompt(&event, matched_rule(&[rule()], &event)),
            "Fix deepNotifier: Build failed. Tests failed"
        );
    }

    #[test]
    fn unmatched_project_or_tag_falls_through_to_next_rule() {
        let event = event(NotificationSource::GitHub);
        let mut first = rule();
        first.project = Some("other".into());
        let mut second = rule();
        second.id = "fallback".into();
        second.project = None;
        second.tags = Vec::new();
        assert_eq!(
            matched_rule(&[first, second], &event).map(|rule| rule.id.as_str()),
            Some("fallback")
        );
    }

    #[test]
    fn saved_mapping_resolves_the_last_selected_project_directory() {
        let directory =
            std::env::temp_dir().join(format!("deepnotifier-project-map-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let event = event(NotificationSource::GitHub);
        let mappings = vec![NotificationProjectMapping {
            source: "github".into(),
            project: "najiejune/deepNotifier".into(),
            path: directory.to_string_lossy().into_owned(),
            last_used_at: "2026-12-24T00:00:00Z".into(),
        }];
        let resolved = saved_project(&mappings, &event).unwrap();
        assert_eq!(
            resolved.path.as_deref(),
            Some(directory.to_string_lossy().as_ref())
        );
        assert_eq!(resolved.name.as_deref(), Some("deepNotifier"));
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn built_in_rule_matches_deep_review_and_cli_handle_tags() {
        let rules = crate::config::schema::NotificationHandlingConfig::default().rules;
        for tag in ["deepReview", "cli_handle"] {
            let mut event = event(NotificationSource::Custom);
            event.tag = Some(tag.into());
            event.tags = Some(vec!["NB_RD_2/flystone-slim".into()]);
            assert_eq!(
                matched_rule(&rules, &event).map(|rule| rule.id.as_str()),
                Some("default-deepreivew")
            );
        }
    }

    #[test]
    fn hook_category_matches_any_cli() {
        let mut rule = rule();
        rule.source = Some("hook".into());
        rule.project = None;
        let event = event(NotificationSource::Hook {
            cli_name: "claude".into(),
        });
        assert!(matched_rule(&[rule], &event).is_some());
    }
}
