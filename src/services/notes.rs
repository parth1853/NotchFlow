// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::settings::AppSettings;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const MAX_TODOS: usize = 200;
pub const MAX_NOTE_LENGTH: usize = 20000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct TodoItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub created: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct NotesData {
    note: String,
    todos: Vec<TodoItem>,
}

pub struct NotesService {
    note: String,
    todos: Vec<TodoItem>,
    dirty_until: Option<Instant>,
}

impl NotesService {
    fn file_path() -> PathBuf {
        AppSettings::local_appdata_dir().join("notes.json")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(data) = serde_json::from_str::<NotesData>(&raw) {
                let todos = data
                    .todos
                    .into_iter()
                    .filter(|t| !t.text.trim().is_empty())
                    .take(MAX_TODOS)
                    .collect();
                return Self {
                    note: data.note,
                    todos,
                    dirty_until: None,
                };
            } else {
                let backup = path.with_extension("json.unreadable");
                let _ = fs::copy(&path, backup);
            }
        }
        Self {
            note: String::new(),
            todos: Vec::new(),
            dirty_until: None,
        }
    }

    pub fn note(&self) -> &str {
        &self.note
    }

    pub fn set_note(&mut self, text: String) {
        let mut clipped = text;
        if clipped.chars().count() > MAX_NOTE_LENGTH {
            clipped = clipped.chars().take(MAX_NOTE_LENGTH).collect();
        }
        if clipped == self.note {
            return;
        }
        self.note = clipped;
        self.dirty_until = Some(Instant::now() + Duration::from_millis(500));
    }

    pub fn todos_ordered(&self) -> Vec<&TodoItem> {
        self.todos
            .iter()
            .filter(|t| !t.done)
            .chain(self.todos.iter().filter(|t| t.done))
            .collect()
    }

    pub fn open_count(&self) -> usize {
        self.todos.iter().filter(|t| !t.done).count()
    }

    pub fn done_count(&self) -> usize {
        self.todos.iter().filter(|t| t.done).count()
    }

    pub fn add_todo(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() || self.todos.len() >= MAX_TODOS {
            return false;
        }
        let clipped: String = trimmed.chars().take(300).collect();
        let id = format!(
            "{:016x}-{:016x}",
            Local::now().timestamp_nanos_opt().unwrap_or(0) as u64,
            self.todos.len() as u64
        );
        self.todos.push(TodoItem {
            id,
            text: clipped,
            done: false,
            created: Local::now().to_rfc3339(),
        });
        self.save_now();
        true
    }

    pub fn toggle_done(&mut self, id: &str) -> bool {
        if let Some(item) = self.todos.iter_mut().find(|t| t.id == id) {
            item.done = !item.done;
            self.save_now();
            return true;
        }
        false
    }

    pub fn remove_todo(&mut self, id: &str) -> bool {
        let before = self.todos.len();
        self.todos.retain(|t| t.id != id);
        if self.todos.len() != before {
            self.save_now();
            return true;
        }
        false
    }

    pub fn clear_done(&mut self) -> bool {
        let before = self.todos.len();
        self.todos.retain(|t| !t.done);
        if self.todos.len() != before {
            self.save_now();
            return true;
        }
        false
    }

    pub fn poll_save(&mut self, now: Instant) {
        if let Some(due) = self.dirty_until {
            if now >= due {
                self.save_now();
            }
        }
    }

    pub fn flush(&mut self) {
        if self.dirty_until.is_some() {
            self.save_now();
        }
    }

    pub fn save_now(&mut self) {
        self.dirty_until = None;
        let path = Self::file_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        let data = NotesData {
            note: self.note.clone(),
            todos: self.todos.clone(),
        };
        if let Ok(json) = serde_json::to_string(&data) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }
}

impl Drop for NotesService {
    fn drop(&mut self) {
        self.flush();
    }
}
