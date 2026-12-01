// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::settings::AppSettings;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_SHELF_ITEMS: usize = 60;

pub struct ShelfService {
    items: Vec<String>,
}

impl ShelfService {
    fn file_path() -> PathBuf {
        AppSettings::local_appdata_dir().join("shelf.json")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(saved) = serde_json::from_str::<Vec<String>>(&raw) {
                let items = saved
                    .into_iter()
                    .filter(|p| !p.trim().is_empty())
                    .take(MAX_SHELF_ITEMS)
                    .collect();
                return Self { items };
            }
        }
        Self { items: Vec::new() }
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn add(&mut self, paths: &[String]) -> usize {
        let mut added = 0;
        for p in paths {
            if self.items.len() >= MAX_SHELF_ITEMS {
                break;
            }
            if self.items.iter().any(|existing| existing.eq_ignore_ascii_case(p)) {
                continue;
            }
            self.items.push(p.clone());
            added += 1;
        }
        if added > 0 {
            self.save();
        }
        added
    }

    pub fn remove(&mut self, path: &str) {
        let before = self.items.len();
        self.items.retain(|p| !p.eq_ignore_ascii_case(path));
        if self.items.len() != before {
            self.save();
        }
    }

    pub fn remove_missing(&mut self) {
        let before = self.items.len();
        self.items.retain(|p| Path::new(p).exists());
        if self.items.len() != before {
            self.save();
        }
    }

    pub fn clear(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.items.clear();
        self.save();
    }

    fn save(&self) {
        let path = Self::file_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string(&self.items) {
            let _ = fs::write(path, json);
        }
    }
}
