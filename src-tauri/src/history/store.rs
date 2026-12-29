use std::fs;
use std::path::{Path, PathBuf};

use crate::notifier::dispatcher::NotificationEvent;
use dn_core::NotificationDeviceState;

pub struct NotificationHistory {
    path: PathBuf,
    events: Vec<NotificationEvent>,
    max_size: usize,
}

impl NotificationHistory {
    pub fn load(config_dir: &Path, max_size: usize) -> Self {
        let path = config_dir.join("history.json");
        let events = match fs::read_to_string(&path) {
            Ok(content) => match serde_json::from_str(&content) {
                Ok(events) => events,
                Err(error) => {
                    tracing::warn!("Failed to parse notification history: {}", error);
                    Vec::new()
                }
            },
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!("Failed to read notification history: {}", error);
                Vec::new()
            }
            _ => Vec::new(),
        };
        let mut history = Self {
            path,
            events,
            max_size: max_size.max(1),
        };
        if history.events.len() > history.max_size {
            let excess = history.events.len() - history.max_size;
            history.events.drain(..excess);
            history.save();
        }
        history
    }

    fn save(&self) {
        match serde_json::to_string(&self.events) {
            Ok(json) => {
                if let Err(error) = fs::write(&self.path, json) {
                    tracing::warn!("Failed to save notification history: {}", error);
                }
            }
            Err(error) => tracing::warn!("Failed to serialize notification history: {}", error),
        }
    }

    pub fn push(&mut self, event: NotificationEvent) {
        if self.events.len() >= self.max_size {
            self.events.remove(0);
        }
        self.events.push(event);
        self.save();
    }

    pub fn set_max_size(&mut self, max_size: usize) {
        self.max_size = max_size.max(1);
        if self.events.len() > self.max_size {
            let excess = self.events.len() - self.max_size;
            self.events.drain(..excess);
            self.save();
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &NotificationEvent> {
        self.events.iter().rev()
    }

    pub fn contains_id(&self, id: &str) -> bool {
        self.events.iter().any(|e| e.id == id)
    }

    pub fn update_device_state(&mut self, id: &str, state: NotificationDeviceState) -> bool {
        let Some(event) = self.events.iter_mut().find(|event| event.id == id) else {
            return false;
        };
        event.device_state = Some(state);
        self.save();
        true
    }

    pub fn device_state(&self, id: &str) -> Option<NotificationDeviceState> {
        self.events
            .iter()
            .find(|event| event.id == id)
            .and_then(|event| event.device_state.clone())
    }

    pub fn update_handling_state(
        &mut self,
        id: &str,
        state: dn_core::NotificationHandlingState,
    ) -> bool {
        let Some(event) = self.events.iter_mut().find(|event| event.id == id) else {
            return false;
        };
        event.handling_state = Some(state);
        self.save();
        true
    }

    pub fn clear(&mut self) -> usize {
        let deleted = self.events.len();
        self.events.clear();
        self.save();
        deleted
    }

    pub fn clear_before(&mut self, cutoff: chrono::DateTime<chrono::Utc>) -> usize {
        let previous_len = self.events.len();
        self.events
            .retain(|event| event.timestamp.with_timezone(&chrono::Utc) >= cutoff);
        let deleted = previous_len - self.events.len();
        if deleted > 0 {
            self.save();
        }
        deleted
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifier::dispatcher::{NotificationSource, Severity};

    fn event_at(id: &str, timestamp: chrono::DateTime<chrono::Local>) -> NotificationEvent {
        NotificationEvent {
            id: id.into(),
            source: NotificationSource::Custom,
            event_type: "test".into(),
            notification_type: None,
            title: format!("Notification {id}"),
            tag: None,
            tags: None,
            description: None,
            body: "Body".into(),
            severity: Severity::Info,
            timestamp,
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
        }
    }

    fn event(id: &str) -> NotificationEvent {
        event_at(id, chrono::Local::now())
    }

    fn config_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "deepnotifier-history-{test}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn history_survives_reload_and_clear_is_persisted() {
        let dir = config_dir("reload");
        let mut history = NotificationHistory::load(&dir, 2);
        history.push(event("one"));
        history.push(event("two"));
        history.push(event("three"));
        assert_eq!(history.len(), 2);
        drop(history);

        let mut restored = NotificationHistory::load(&dir, 2);
        let ids: Vec<_> = restored.iter().map(|event| event.id.as_str()).collect();
        assert_eq!(ids, ["three", "two"]);
        assert_eq!(restored.clear(), 2);
        assert!(restored.is_empty());
        drop(restored);

        assert!(NotificationHistory::load(&dir, 2).is_empty());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn interaction_state_survives_reload() {
        let dir = config_dir("interaction-state");
        let mut history = NotificationHistory::load(&dir, 3);
        history.push(event("one"));
        let opened_at = chrono::Local::now();
        assert!(history.update_device_state(
            "one",
            NotificationDeviceState {
                opened_at: Some(opened_at),
                closed_at: None,
                popup_shown: true,
            }
        ));
        drop(history);

        let restored = NotificationHistory::load(&dir, 3);
        let state = restored.device_state("one").unwrap();
        assert_eq!(state.opened_at, Some(opened_at));
        assert!(state.closed_at.is_none());
        assert!(state.popup_shown);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn clear_before_deletes_only_older_events_and_persists() {
        let dir = config_dir("clear-before");
        let cutoff = chrono::Utc::now();
        let mut history = NotificationHistory::load(&dir, 3);
        for (id, timestamp) in [
            ("older", cutoff - chrono::Duration::seconds(1)),
            ("boundary", cutoff),
            ("newer", cutoff + chrono::Duration::seconds(1)),
        ] {
            history.push(event_at(id, timestamp.with_timezone(&chrono::Local)));
        }

        assert_eq!(history.clear_before(cutoff), 1);
        let ids: Vec<_> = history.iter().map(|event| event.id.as_str()).collect();
        assert_eq!(ids, ["newer", "boundary"]);
        drop(history);

        let restored = NotificationHistory::load(&dir, 3);
        let ids: Vec<_> = restored.iter().map(|event| event.id.as_str()).collect();
        assert_eq!(ids, ["newer", "boundary"]);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reducing_limit_persists_only_the_newest_events() {
        let dir = config_dir("limit");
        let mut history = NotificationHistory::load(&dir, 3);
        for id in ["one", "two", "three"] {
            history.push(event(id));
        }
        history.set_max_size(1);
        drop(history);

        let restored = NotificationHistory::load(&dir, 3);
        assert_eq!(restored.len(), 1);
        assert_eq!(restored.iter().next().unwrap().id, "three");
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn handling_state_survives_reload() {
        let dir = config_dir("handling-state");
        let mut history = NotificationHistory::load(&dir, 3);
        history.push(event("one"));
        assert!(history.update_handling_state(
            "one",
            dn_core::NotificationHandlingState {
                opened_at: chrono::Local::now(),
                cli_id: "codex".into(),
                project_path: "E:/GoProject/deepNotifier".into(),
            },
        ));
        drop(history);

        let restored = NotificationHistory::load(&dir, 3);
        let state = restored
            .iter()
            .next()
            .unwrap()
            .handling_state
            .as_ref()
            .unwrap();
        assert_eq!(state.cli_id, "codex");
        assert_eq!(state.project_path, "E:/GoProject/deepNotifier");
        fs::remove_dir_all(dir).ok();
    }
}
