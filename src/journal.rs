//! Play Session Journal & Analytics (`sessions.json`), capped at 5,000 entries.
//!
//! Guards:
//! - Records sessions only when `duration_secs >= 60` (or `>= 30` when game notes are non-empty).
//! - Attaches FPS telemetry ONLY when `sample_count >= 120`.
//! - Reuses `game.notes` as single source of truth for "Where I Left Off".
//! - Exports omit local filesystem paths and SteamIDs.

use crate::storage::{read_json, write_json_atomic};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_JOURNAL_ENTRIES: usize = 5000;
pub const MIN_SESSION_SECS: u64 = 60;
pub const MIN_SESSION_SECS_WITH_NOTE: u64 = 30;
pub const MIN_FPS_SAMPLES: u64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub game_id: String,
    pub title: String,
    pub start_epoch: u64,
    pub duration_secs: u64,
    pub avg_fps: Option<f32>,
    pub low_1pct: Option<f32>,
    pub notes_snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SessionJournal {
    pub entries: Vec<SessionRecord>,
}

impl SessionJournal {
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_session(
        &mut self,
        game_id: &str,
        title: &str,
        start_epoch: u64,
        duration_secs: u64,
        avg_fps: Option<f32>,
        low_1pct: Option<f32>,
        sample_count: u64,
        notes: &str,
    ) -> bool {
        let trimmed_note = notes.trim();
        let min_secs = if trimmed_note.is_empty() {
            MIN_SESSION_SECS
        } else {
            MIN_SESSION_SECS_WITH_NOTE
        };
        if duration_secs < min_secs {
            return false;
        }
        let (safe_avg, safe_low) = if sample_count >= MIN_FPS_SAMPLES {
            (avg_fps.filter(|v| v.is_finite() && *v > 0.0), low_1pct.filter(|v| v.is_finite() && *v > 0.0))
        } else {
            (None, None)
        };
        self.entries.push(SessionRecord {
            game_id: game_id.to_string(),
            title: title.to_string(),
            start_epoch,
            duration_secs,
            avg_fps: safe_avg,
            low_1pct: safe_low,
            notes_snapshot: trimmed_note.chars().take(280).collect(),
        });
        if self.entries.len() > MAX_JOURNAL_ENTRIES {
            let overflow = self.entries.len() - MAX_JOURNAL_ENTRIES;
            self.entries.drain(0..overflow);
        }
        true
    }

    pub fn total_hours(&self) -> f64 {
        self.entries.iter().map(|e| e.duration_secs as f64).sum::<f64>() / 3600.0
    }

    /// Returns total seconds played per day-of-week (`0` = Mon .. `6` = Sun, UTC approximate if local unavailable).
    pub fn weekday_breakdown_secs(&self) -> [u64; 7] {
        let mut bins = [0u64; 7];
        for e in &self.entries {
            // 1970-01-01 was Thursday (index 3 in Mon=0..Sun=6)
            let days = e.start_epoch / 86400;
            let dow = ((days + 3) % 7) as usize;
            bins[dow] = bins[dow].saturating_add(e.duration_secs);
        }
        bins
    }

    /// Returns total seconds played per recent week bucket (oldest..newest, last `weeks` weeks).
    pub fn weekly_totals_secs(&self, now_epoch: u64, weeks: usize) -> Vec<u64> {
        let w = weeks.clamp(1, 52);
        let mut bins = vec![0u64; w];
        for e in &self.entries {
            let age_secs = now_epoch.saturating_sub(e.start_epoch);
            let age_weeks = (age_secs / (7 * 86400)) as usize;
            if age_weeks < w {
                bins[w - 1 - age_weeks] = bins[w - 1 - age_weeks].saturating_add(e.duration_secs);
            }
        }
        bins
    }

    /// Privacy-safe CSV export (no filesystem paths or SteamIDs).
    pub fn export_csv(&self) -> String {
        let mut out = String::from("title,start_epoch,duration_secs,avg_fps,low_1pct,note\n");
        let esc = |s: &str| {
            if s.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_string()
            }
        };
        for e in &self.entries {
            let avg = e.avg_fps.map(|v| format!("{v:.1}")).unwrap_or_default();
            let low = e.low_1pct.map(|v| format!("{v:.1}")).unwrap_or_default();
            out.push_str(&format!(
                "{},{},{},{},{},{}\n",
                esc(&e.title),
                e.start_epoch,
                e.duration_secs,
                avg,
                low,
                esc(&e.notes_snapshot)
            ));
        }
        out
    }

    /// Privacy-safe JSON export (strips internal `game_id` paths/IDs if any, keeping only title & stats).
    pub fn export_privacy_json(&self) -> Result<String, String> {
        #[derive(Serialize)]
        struct SafeRec<'a> {
            title: &'a str,
            start_epoch: u64,
            duration_secs: u64,
            avg_fps: Option<f32>,
            low_1pct: Option<f32>,
            note: &'a str,
        }
        let rows: Vec<SafeRec<'_>> = self
            .entries
            .iter()
            .map(|e| SafeRec {
                title: &e.title,
                start_epoch: e.start_epoch,
                duration_secs: e.duration_secs,
                avg_fps: e.avg_fps,
                low_1pct: e.low_1pct,
                note: &e.notes_snapshot,
            })
            .collect();
        serde_json::to_string_pretty(&rows).map_err(|e| format!("Failed serializing journal: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_thresholds_cap_and_privacy_export() {
        let mut j = SessionJournal::default();
        assert!(!j.record_session("g1", "Hades", 1000, 45, Some(120.0), Some(90.0), 500, ""));
        assert!(j.record_session("g1", "Hades", 1000, 35, Some(120.0), Some(90.0), 50, "Beat Meg"));
        assert_eq!(j.entries[0].avg_fps, None, "must omit FPS when samples < 120");
        assert!(j.record_session("g1", "Hades", 2000, 120, Some(144.0), Some(110.0), 240, ""));
        assert_eq!(j.entries[1].avg_fps, Some(144.0));

        let csv = j.export_csv();
        assert!(csv.contains("Hades"));
        assert!(!csv.contains("game_id"));
        let json = j.export_privacy_json().unwrap();
        assert!(!json.contains("g1"));

        for i in 0..MAX_JOURNAL_ENTRIES + 25 {
            j.record_session("g", "T", i as u64, 60, None, None, 0, "");
        }
        assert_eq!(j.entries.len(), MAX_JOURNAL_ENTRIES);
    }
}
