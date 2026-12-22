use std::fs;
use std::path::PathBuf;

use crate::todo::models::TodoItem;

pub struct TodoStore {
    path: PathBuf,
    items: Vec<TodoItem>,
}

impl TodoStore {
    pub fn new(config_dir: &PathBuf) -> Self {
        let path = config_dir.join("todos.json");
        let items = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { path, items }
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.items) {
            let _ = fs::write(&self.path, json);
        }
    }

    pub fn list(&self) -> Vec<TodoItem> {
        self.items.clone()
    }

    pub fn add(&mut self, item: TodoItem) {
        self.items.push(item);
        self.save();
    }

    pub fn update(&mut self, id: &str, text: String, due_date: String) -> Option<TodoItem> {
        let item = self.items.iter_mut().find(|item| item.id == id)?;
        item.text = text;
        item.due_date = due_date;
        let updated = item.clone();
        self.save();
        Some(updated)
    }

    pub fn toggle(&mut self, id: &str) {
        if let Some(item) = self.items.iter_mut().find(|t| t.id == id) {
            item.completed = !item.completed;
            self.save();
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.items.retain(|t| t.id != id);
        self.save();
    }

    pub fn increment_pomodoro(&mut self, id: &str) -> bool {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.pomodoro_count = item.pomodoro_count.saturating_add(1);
            self.save();
            return true;
        }
        false
    }

    pub fn import_pomodoro_counts(
        &mut self,
        counts: &std::collections::HashMap<String, u32>,
    ) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            if let Some(imported) = counts.get(&item.id) {
                let imported = *imported;
                if imported > item.pomodoro_count {
                    item.pomodoro_count = imported;
                    changed = true;
                }
            }
        }
        if changed {
            self.save();
        }
        changed
    }

    pub fn upsert(&mut self, mut item: TodoItem, update_completed: bool) -> (TodoItem, bool) {
        let existing = if item.id.is_empty() {
            self.items
                .iter()
                .position(|current| current.text == item.text && current.due_date == item.due_date)
        } else {
            self.items.iter().position(|current| current.id == item.id)
        };

        if let Some(index) = existing {
            let current = &mut self.items[index];
            let mut changed = current.text != item.text
                || current.due_date != item.due_date
                || current.source != item.source;
            current.text = item.text;
            current.due_date = item.due_date;
            current.source = item.source;
            if update_completed && current.completed != item.completed {
                current.completed = item.completed;
                changed = true;
            }
            let result = current.clone();
            if changed {
                self.save();
            }
            return (result, changed);
        }

        if item.id.is_empty() {
            item.id = uuid::Uuid::new_v4().to_string();
        }
        self.items.push(item.clone());
        self.save();
        (item, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::todo::models::TodoSource;

    fn item(id: &str, text: &str) -> TodoItem {
        TodoItem {
            id: id.into(),
            text: text.into(),
            completed: false,
            due_date: "2026-08-01".into(),
            created_at: "2026-07-24T12:00:00+08:00".into(),
            source: TodoSource::Pull,
            pomodoro_count: 0,
        }
    }

    fn store() -> (PathBuf, TodoStore) {
        let dir = std::env::temp_dir().join(format!("deepnotifier-todo-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let store = TodoStore::new(&dir);
        (dir, store)
    }

    #[test]
    fn upsert_updates_by_stable_id_without_duplicating() {
        let (dir, mut store) = store();
        let (_, added) = store.upsert(item("todo-1", "Release"), true);
        assert!(added);

        let mut completed = item("todo-1", "Release v1");
        completed.completed = true;
        let (_, changed) = store.upsert(completed, true);
        assert!(changed);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].text, "Release v1");
        assert!(store.items[0].completed);

        let (_, changed) = store.upsert(item("todo-1", "Release v1"), false);
        assert!(!changed);
        assert!(store.items[0].completed);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn update_changes_title_and_due_date_and_persists() {
        let (dir, mut store) = store();
        store.add(item("todo-1", "Release"));

        let updated = store
            .update("todo-1", "Release v2".into(), "2026-08-02".into())
            .unwrap();
        assert_eq!(updated.text, "Release v2");
        assert_eq!(updated.due_date, "2026-08-02");
        assert!(store
            .update("missing", "Missing".into(), String::new())
            .is_none());

        let reloaded = TodoStore::new(&dir);
        assert_eq!(reloaded.items[0].text, "Release v2");
        assert_eq!(reloaded.items[0].due_date, "2026-08-02");
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn missing_id_falls_back_to_text_and_due_date() {
        let (dir, mut store) = store();
        let (first, _) = store.upsert(item("", "Release"), true);
        let (second, changed) = store.upsert(item("", "Release"), true);
        assert!(!changed);
        assert_eq!(first.id, second.id);
        assert_eq!(store.items.len(), 1);
        fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod pomodoro_tests {
    use super::*;
    use crate::todo::models::TodoSource;

    #[test]
    fn pomodoro_count_persists_and_remote_upsert_does_not_reset_it() {
        let dir =
            std::env::temp_dir().join(format!("deepnotifier-todo-count-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut store = TodoStore::new(&dir);
        let item = TodoItem {
            id: "todo-1".into(),
            text: "Release".into(),
            completed: false,
            due_date: String::new(),
            created_at: "2026-07-24T12:00:00+08:00".into(),
            source: TodoSource::Pull,
            pomodoro_count: 0,
        };
        store.add(item.clone());
        assert!(store.increment_pomodoro("todo-1"));
        assert!(!store.increment_pomodoro("missing"));

        let reloaded = TodoStore::new(&dir);
        assert_eq!(reloaded.items[0].pomodoro_count, 1);
        let mut store = reloaded;
        store.upsert(item, false);
        assert_eq!(store.items[0].pomodoro_count, 1);

        let imported = std::collections::HashMap::from([("todo-1".to_string(), 3)]);
        assert!(store.import_pomodoro_counts(&imported));
        assert!(
            !store.import_pomodoro_counts(&std::collections::HashMap::from([(
                "todo-1".to_string(),
                2
            )]))
        );
        assert_eq!(store.items[0].pomodoro_count, 3);
        fs::remove_dir_all(dir).ok();
    }
}
