//! Explorer progress computed from the mapper's records and tracks: XP, level, rank, streak
//! of mapping days and badges.
//!
//! Port of edge-mapper's `services/gamification_service.dart`. Its procedural RPG avatar,
//! the leaderboard of OSM contributors, the Firebase backup badge and the Bitcoin bounties
//! are not part of TrailGraph.

use super::models::{ActivityType, AiSource, HikeTrail, OsmRecord, RecordStatus};
use chrono::{Duration, NaiveDate, TimeZone, Utc};
use serde::Serialize;
use std::collections::HashSet;

const RANKS: [&str; 8] = [
    "Trail Rookie",
    "Street Scout",
    "Pathfinder",
    "Cartographer",
    "Field Explorer",
    "Atlas Artisan",
    "World Builder",
    "OSM Legend",
];

const TIPS: [&str; 5] = [
    "Snap a local cafe or bench to earn +25 XP!",
    "Add 2+ angles of a shop to one record (+10 bonus XP)!",
    "Add a bilingual tag (name:<lang>) for +10 bonus XP!",
    "Take a stroll in a park & map the path for +30 XP/km!",
    "Import a GPS log from your radio to map a route you already walked!",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExplorerBadge {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub unlocked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExplorerProfile {
    pub xp: i64,
    pub level: i64,
    pub rank_title: &'static str,
    pub xp_into_level: i64,
    pub xp_for_next_level: i64,
    pub active_day_streak: i64,
    pub badges: Vec<ExplorerBadge>,
    pub unlocked_badge_count: usize,
    pub daily_tip: &'static str,
    pub total_trail_kilometers: f64,
}

/// `(level, xp into it, xp the level needs)`: thresholds 100, 150, 200, 250, …
pub fn level_for_xp(xp: i64) -> (i64, i64, i64) {
    let mut level = 1;
    let mut remaining = xp;
    let mut threshold = 100;
    while remaining >= threshold {
        remaining -= threshold;
        level += 1;
        threshold = 100 + (level - 1) * 50;
    }
    (level, remaining, threshold)
}

fn utc_day(milliseconds: i64) -> NaiveDate {
    Utc.timestamp_millis_opt(milliseconds).single().map(|date_time| date_time.date_naive()).unwrap_or_default()
}

pub fn compute_profile(records: &[OsmRecord], trails: &[HikeTrail], now_milliseconds: i64) -> ExplorerProfile {
    let mut xp: i64 = 0;
    let (mut multi_photo_count, mut multilingual_count, mut offline_count) = (0, 0, 0);
    for record in records {
        xp += 25;
        if matches!(record.status, RecordStatus::AiEnriched | RecordStatus::ReadyToUpload | RecordStatus::Uploaded) {
            xp += 15;
        }
        if record.has_multilingual_tags() {
            xp += 10;
            multilingual_count += 1;
        }
        if record.tags.len() >= 5 {
            xp += 10;
        }
        if record.photos.len() > 1 {
            xp += 10;
            multi_photo_count += 1;
        }
        if record.ai_source == AiSource::OfflineHeuristics {
            offline_count += 1;
        }
    }
    let mut total_meters = 0.0;
    for trail in trails {
        let meters = trail.total_distance_meters();
        total_meters += meters;
        if !trail.is_active {
            xp += 20;
        }
        xp += ((meters / 1000.0) * 30.0).round() as i64;
    }
    let (level, xp_into_level, xp_for_next_level) = level_for_xp(xp);

    let mut active_days: HashSet<NaiveDate> = records.iter().map(|record| utc_day(record.created_at)).collect();
    active_days.extend(trails.iter().map(|trail| utc_day(trail.started_at)));
    let mut streak = 0;
    if !active_days.is_empty() {
        let mut cursor = utc_day(now_milliseconds);
        if !active_days.contains(&cursor) {
            cursor -= Duration::days(1);
        }
        while active_days.contains(&cursor) {
            streak += 1;
            cursor -= Duration::days(1);
        }
    }

    let badge = |id, title, description, unlocked| ExplorerBadge { id, title, description, unlocked };
    let badges = vec![
        badge("first_pin", "First Pin!", "Capture your very first OpenStreetMap place.", !records.is_empty()),
        badge("multi_angle", "Multi-Angle Pro", "Attach 2+ photos of the same place to one record.", multi_photo_count > 0),
        badge("polyglot", "Polyglot Mapper", "Tag a place with multilingual name:<lang> tags.", multilingual_count > 0),
        badge("trailblazer", "Trailblazer", "Finish recording a walk, park stroll, or hike.", trails.iter().any(|trail| !trail.is_active)),
        badge(
            "park_wanderer",
            "Park Wanderer",
            "Record a park stroll or neighborhood city walk.",
            trails.iter().any(|trail| matches!(trail.activity_type, ActivityType::ParkStroll | ActivityType::UrbanWalk)),
        ),
        badge("off_grid", "Off-Grid Explorer", "Tag a place with the offline heuristics, no network needed.", offline_count > 0),
        badge("detail_pro", "Precision Scout", "Add 5 or more rich OSM tags to a single place.", records.iter().any(|record| record.tags.len() >= 5)),
        badge("distance_1k", "Kilometer Club", "Record 1.0 km or more of total mapped routes.", total_meters >= 1000.0),
    ];
    ExplorerProfile {
        xp,
        level,
        rank_title: RANKS[((level - 1).max(0) as usize).min(RANKS.len() - 1)],
        xp_into_level,
        xp_for_next_level,
        active_day_streak: streak,
        unlocked_badge_count: badges.iter().filter(|badge| badge.unlocked).count(),
        badges,
        daily_tip: TIPS[(records.len() + trails.len()) % TIPS.len()],
        total_trail_kilometers: total_meters / 1000.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_grow_by_fifty() {
        assert_eq!(level_for_xp(0), (1, 0, 100));
        assert_eq!(level_for_xp(99), (1, 99, 100));
        assert_eq!(level_for_xp(100), (2, 0, 150));
        assert_eq!(level_for_xp(260), (3, 10, 200));
    }

    #[test]
    fn empty_profile() {
        let profile = compute_profile(&[], &[], 0);
        assert_eq!(profile.xp, 0);
        assert_eq!(profile.rank_title, "Trail Rookie");
        assert_eq!(profile.unlocked_badge_count, 0);
        assert_eq!(profile.active_day_streak, 0);
    }
}
