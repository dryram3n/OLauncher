//! Smart Playlists, Backlog Completion Status, Star Ratings, and Play Next Queue.
//!
//! Smart playlists are evaluated inside `OLauncherApp::refresh_caches()` (never per-frame).

use crate::game_info::GameInfoCache;
use crate::models::{GameEntry, GameSource};
use crate::storage::now_epoch;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_RULES_PER_PLAYLIST: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompletionStatus {
    #[default]
    None,
    Backlog,
    Playing,
    Beaten,
    Completed100,
    Dropped,
}

impl CompletionStatus {
    pub const ALL: &'static [CompletionStatus] = &[
        CompletionStatus::None,
        CompletionStatus::Backlog,
        CompletionStatus::Playing,
        CompletionStatus::Beaten,
        CompletionStatus::Completed100,
        CompletionStatus::Dropped,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CompletionStatus::None => "Unset",
            CompletionStatus::Backlog => "Backlog",
            CompletionStatus::Playing => "Playing",
            CompletionStatus::Beaten => "Beaten",
            CompletionStatus::Completed100 => "100%",
            CompletionStatus::Dropped => "Dropped",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum PlaylistRule {
    UnplayedOnly,
    MinPlaytimeHours(f32),
    MaxPlaytimeHours(f32),
    MaxHltbHours(f32),
    MinSizeGb(f32),
    MaxSizeGb(f32),
    UntouchedDays(u32),
    HasTag(String),
    SourceIs(GameSource),
    MinRating(u8),
    StatusIs(CompletionStatus),
    FavoriteOnly,
}

impl PlaylistRule {
    pub fn label(&self) -> String {
        match self {
            PlaylistRule::UnplayedOnly => "Unplayed only".to_string(),
            PlaylistRule::MinPlaytimeHours(h) => format!("Playtime >= {h:.0}h"),
            PlaylistRule::MaxPlaytimeHours(h) => format!("Playtime <= {h:.0}h"),
            PlaylistRule::MaxHltbHours(h) => format!("HLTB <= {h:.0}h"),
            PlaylistRule::MinSizeGb(g) => format!("Size >= {g:.0} GB"),
            PlaylistRule::MaxSizeGb(g) => format!("Size <= {g:.0} GB"),
            PlaylistRule::UntouchedDays(d) => format!("Untouched >= {d}d"),
            PlaylistRule::HasTag(t) => format!("Tag: {t}"),
            PlaylistRule::SourceIs(s) => format!("Source: {}", s.label()),
            PlaylistRule::MinRating(r) => format!("Rating >= {r}*"),
            PlaylistRule::StatusIs(st) => format!("Status: {}", st.label()),
            PlaylistRule::FavoriteOnly => "Favorites only".to_string(),
        }
    }

    pub fn matches(&self, g: &GameEntry, info_cache: &GameInfoCache, now: u64) -> bool {
        match self {
            PlaylistRule::UnplayedOnly => g.playtime_secs == 0 && g.last_played_epoch == 0,
            PlaylistRule::MinPlaytimeHours(h) => g.playtime_secs as f32 / 3600.0 >= *h,
            PlaylistRule::MaxPlaytimeHours(h) => g.playtime_secs as f32 / 3600.0 <= *h,
            PlaylistRule::MaxHltbHours(h) => {
                let est = g.hltb_hours_override.or_else(|| {
                    info_cache
                        .get(&g.id)
                        .and_then(|c| c.time_to_beat.as_ref())
                        .map(|t| t.main_hours as f32)
                        .filter(|v| *v > 0.0)
                });
                est.is_some_and(|v| v <= *h)
            }
            PlaylistRule::MinSizeGb(gb) => {
                g.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0) >= *gb as f64
            }
            PlaylistRule::MaxSizeGb(gb) => {
                g.size_bytes > 0 && g.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0) <= *gb as f64
            }
            PlaylistRule::UntouchedDays(days) => {
                g.last_played_epoch == 0
                    || now.saturating_sub(g.last_played_epoch) >= (*days as u64) * 86400
            }
            PlaylistRule::HasTag(tag) => {
                let t = tag.trim().to_ascii_lowercase();
                !t.is_empty() && g.tags.iter().any(|gt| gt.to_ascii_lowercase() == t)
            }
            PlaylistRule::SourceIs(src) => g.source == *src,
            PlaylistRule::MinRating(r) => g.user_rating >= *r,
            PlaylistRule::StatusIs(st) => g.completion_status == *st,
            PlaylistRule::FavoriteOnly => g.favorite,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SmartPlaylist {
    pub id: String,
    pub name: String,
    pub rules: Vec<PlaylistRule>,
    #[serde(default)]
    pub builtin: bool,
}

impl SmartPlaylist {
    pub fn matches(&self, g: &GameEntry, info_cache: &GameInfoCache, now: u64) -> bool {
        if g.hidden || !g.installed {
            return false;
        }
        self.rules
            .iter()
            .take(MAX_RULES_PER_PLAYLIST)
            .all(|r| r.matches(g, info_cache, now))
    }

    #[cfg(test)]
    pub fn add_rule(&mut self, rule: PlaylistRule) -> bool {
        if self.rules.len() >= MAX_RULES_PER_PLAYLIST {
            return false;
        }
        self.rules.push(rule);
        true
    }
}

pub fn default_smart_playlists() -> Vec<SmartPlaylist> {
    vec![
        SmartPlaylist {
            id: "sp_unplayed_gems".to_string(),
            name: "Unplayed Gems".to_string(),
            rules: vec![PlaylistRule::UnplayedOnly, PlaylistRule::FavoriteOnly],
            builtin: true,
        },
        SmartPlaylist {
            id: "sp_quick_10h".to_string(),
            name: "Quick < 10h".to_string(),
            rules: vec![PlaylistRule::MaxHltbHours(10.0)],
            builtin: true,
        },
        SmartPlaylist {
            id: "sp_dusty_40gb".to_string(),
            name: "Dusty Heavyweights".to_string(),
            rules: vec![PlaylistRule::MinSizeGb(40.0), PlaylistRule::UntouchedDays(60)],
            builtin: true,
        },
        SmartPlaylist {
            id: "sp_playing_now".to_string(),
            name: "Playing Now".to_string(),
            rules: vec![PlaylistRule::StatusIs(CompletionStatus::Playing)],
            builtin: true,
        },
    ]
}

/// Remove IDs from `play_next_queue` that no longer exist in `games`.
pub fn prune_play_next_queue(queue: &mut Vec<String>, games: &[GameEntry]) -> bool {
    let valid: HashSet<&str> = games.iter().map(|g| g.id.as_str()).collect();
    let before = queue.len();
    queue.retain(|id| valid.contains(id.as_str()));
    queue.len() != before
}

pub fn evaluate_playlist_counts(
    playlists: &[SmartPlaylist],
    games: &[GameEntry],
    info_cache: &GameInfoCache,
) -> Vec<(String, usize)> {
    let now = now_epoch();
    playlists
        .iter()
        .map(|sp| {
            let count = games
                .iter()
                .filter(|g| sp.matches(g, info_cache, now))
                .count();
            (sp.id.clone(), count)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_playlists_rule_cap_and_queue_pruning() {
        let mut sp = SmartPlaylist {
            id: "custom".to_string(),
            name: "Custom".to_string(),
            rules: Vec::new(),
            builtin: false,
        };
        for _ in 0..MAX_RULES_PER_PLAYLIST {
            assert!(sp.add_rule(PlaylistRule::FavoriteOnly));
        }
        assert!(!sp.add_rule(PlaylistRule::UnplayedOnly));

        let g1 = GameEntry {
            id: "g1".to_string(),
            title: "Indie Hit".to_string(),
            favorite: true,
            installed: true,
            size_bytes: 50 * 1024 * 1024 * 1024,
            completion_status: CompletionStatus::Playing,
            user_rating: 5,
            hltb_hours_override: Some(6.0),
            ..Default::default()
        };
        let cache = GameInfoCache::default();
        let starters = default_smart_playlists();
        assert_eq!(starters.len(), 4);
        assert!(starters[0].matches(&g1, &cache, now_epoch()));
        assert!(starters[1].matches(&g1, &cache, now_epoch()));
        assert!(starters[2].matches(&g1, &cache, now_epoch()));
        assert!(starters[3].matches(&g1, &cache, now_epoch()));

        let mut queue = vec!["g1".to_string(), "deleted_game".to_string()];
        assert!(prune_play_next_queue(&mut queue, &[g1]));
        assert_eq!(queue, vec!["g1"]);
    }
}
