//! Playback history and resume support, persisted as JSON.
//!
//! The dataset is tiny (a few hundred entries at most), so a JSON file with
//! atomic rewrite is deliberately preferred over SQLite — the data volume
//! does not justify a database engine.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub path: String,
    pub title: String,
    pub last_position: f64,
    pub duration: f64,
    pub last_played: u64,
    pub play_count: u32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct HistoryData {
    entries: Vec<HistoryEntry>,
}

pub struct HistoryStore {
    file: PathBuf,
    data: HistoryData,
}

impl HistoryStore {
    pub fn load() -> Self {
        let file = paths::data_dir().join("history.json");
        let data = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<HistoryData>(&text).ok())
            .unwrap_or_default();
        Self { file, data }
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.data) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Record progress for a file. Called periodically and at exit.
    pub fn upsert(&mut self, path: &str, title: &str, position: f64, duration: f64) {
        let entry = match self
            .data
            .entries
            .iter_mut()
            .find(|e| e.path == path)
        {
            Some(e) => {
                e.last_position = position;
                e.duration = duration;
                e.last_played = Self::now();
                e.play_count += 0; // incremented only on open
                e
            }
            None => {
                self.data.entries.push(HistoryEntry {
                    path: path.to_string(),
                    title: title.to_string(),
                    last_position: position,
                    duration,
                    last_played: Self::now(),
                    play_count: 1,
                });
                self.data.entries.last_mut().unwrap()
            }
        };
        let _ = entry;
        self.data.entries.sort_by(|a, b| b.last_played.cmp(&a.last_played));
        // Keep the list bounded.
        self.data.entries.truncate(500);
        self.save();
    }

    /// Mark a file as opened (increments play counter without touching position).
    pub fn mark_opened(&mut self, path: &str, title: &str) {
        let now = Self::now();
        if let Some(e) = self.data.entries.iter_mut().find(|e| e.path == path) {
            e.last_played = now;
            e.play_count += 1;
        } else {
            self.data.entries.push(HistoryEntry {
                path: path.to_string(),
                title: title.to_string(),
                last_position: 0.0,
                duration: 0.0,
                last_played: now,
                play_count: 1,
            });
        }
        self.data.entries.sort_by(|a, b| b.last_played.cmp(&a.last_played));
        self.save();
    }

    /// Most recently played files (newest first).
    pub fn recents(&self, max: usize) -> Vec<HistoryEntry> {
        self.data.entries.iter().take(max).cloned().collect()
    }

    /// Resume position for a path if it is worth resuming (>= 30 s and
    /// before 95 % of the duration).
    pub fn resume_position(&self, path: &str, auto_resume: bool) -> Option<f64> {
        if !auto_resume {
            return None;
        }
        let e = self.data.entries.iter().find(|e| e.path == path)?;
        if e.last_position < 30.0 {
            return None;
        }
        if e.duration > 0.0 && e.last_position > e.duration * 0.95 {
            return None;
        }
        Some(e.last_position)
    }

    /// Clear remembered position for a file (user finished watching).
    pub fn clear_position(&mut self, path: &str) {
        if let Some(e) = self.data.entries.iter_mut().find(|e| e.path == path) {
            e.last_position = 0.0;
            self.save();
        }
    }
}
