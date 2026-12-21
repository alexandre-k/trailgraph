//! Edge Mapper data model: field records (a photographed OSM feature with its capture
//! telemetry) and recorded or imported tracks.
//!
//! Port of edge-mapper's `models/osm_record.dart`, `models/hike_trail.dart` and the
//! position math they carry. Times are Unix milliseconds (UTC) everywhere: on the wire, in
//! RelateDB and in the exports' conversions.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type TagMap = BTreeMap<String, String>;

const EARTH_RADIUS_METERS: f64 = 6_371_000.0;

/// Great-circle distance in meters between two WGS84 points.
pub fn haversine_meters(from_latitude: f64, from_longitude: f64, to_latitude: f64, to_longitude: f64) -> f64 {
    let delta_latitude = (to_latitude - from_latitude).to_radians();
    let delta_longitude = (to_longitude - from_longitude).to_radians();
    let from_latitude_radians = from_latitude.to_radians();
    let to_latitude_radians = to_latitude.to_radians();
    let half_chord = (delta_latitude / 2.0).sin().powi(2)
        + from_latitude_radians.cos() * to_latitude_radians.cos() * (delta_longitude / 2.0).sin().powi(2);
    let angular_distance = 2.0 * half_chord.sqrt().atan2((1.0 - half_chord).sqrt());
    EARTH_RADIUS_METERS * angular_distance
}

/// The point `distance_meters` from a start along a compass bearing (0–360° clockwise from
/// North): where the photographed feature stands in front of the camera.
pub fn extrapolate_coordinate(latitude: f64, longitude: f64, bearing_degrees: f64, distance_meters: f64) -> (f64, f64) {
    if distance_meters <= 0.0 {
        return (latitude, longitude);
    }
    let angular_distance = distance_meters / EARTH_RADIUS_METERS;
    let bearing = bearing_degrees.to_radians();
    let start_latitude = latitude.to_radians();
    let start_longitude = longitude.to_radians();
    let end_latitude = (start_latitude.sin() * angular_distance.cos()
        + start_latitude.cos() * angular_distance.sin() * bearing.cos())
    .clamp(-1.0, 1.0)
    .asin();
    let end_longitude = start_longitude
        + (bearing.sin() * angular_distance.sin() * start_latitude.cos())
            .atan2(angular_distance.cos() - start_latitude.sin() * end_latitude.sin());
    (end_latitude.to_degrees(), (end_longitude.to_degrees() + 540.0).rem_euclid(360.0) - 180.0)
}

/// `N`, `NE`, … for a heading, `--` without one.
pub fn cardinal_direction(heading_degrees: Option<f64>) -> &'static str {
    const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    match heading_degrees {
        None => "--",
        Some(heading) => {
            let normalized = heading.rem_euclid(360.0);
            DIRECTIONS[(((normalized + 22.5) / 45.0).floor() as usize) % 8]
        }
    }
}

/// True for a real fix: finite, in range, and not Null Island (0, 0).
pub fn has_valid_gps(latitude: f64, longitude: f64) -> bool {
    if latitude.is_nan() || longitude.is_nan() {
        return false;
    }
    if latitude.abs() < 0.0001 && longitude.abs() < 0.0001 {
        return false;
    }
    latitude.abs() <= 90.0 && longitude.abs() <= 180.0
}

/// What kind of route a track is; sets its default OSM way tags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityType {
    UrbanWalk,
    ParkStroll,
    #[default]
    Hiking,
    NatureWalk,
    Cycling,
    Running,
    Wheelchair,
    Stairway,
    SharedTrack,
}

impl ActivityType {
    pub const ALL: [ActivityType; 9] = [
        ActivityType::UrbanWalk,
        ActivityType::ParkStroll,
        ActivityType::Hiking,
        ActivityType::NatureWalk,
        ActivityType::Cycling,
        ActivityType::Running,
        ActivityType::Wheelchair,
        ActivityType::Stairway,
        ActivityType::SharedTrack,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ActivityType::UrbanWalk => "urban_walk",
            ActivityType::ParkStroll => "park_stroll",
            ActivityType::Hiking => "hiking",
            ActivityType::NatureWalk => "nature_walk",
            ActivityType::Cycling => "cycling",
            ActivityType::Running => "running",
            ActivityType::Wheelchair => "wheelchair",
            ActivityType::Stairway => "stairway",
            ActivityType::SharedTrack => "shared_track",
        }
    }

    /// Unknown values fall back to `hiking`, as edge-mapper did.
    pub fn parse(text: &str) -> ActivityType {
        ActivityType::ALL
            .into_iter()
            .find(|activity| activity.as_str() == text.trim())
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            ActivityType::UrbanWalk => "City / Street Walk",
            ActivityType::ParkStroll => "Park Stroll",
            ActivityType::Hiking => "Mountain Hike",
            ActivityType::NatureWalk => "Nature / Forest Walk",
            ActivityType::Cycling => "Cycling Route",
            ActivityType::Running => "Jog / Run",
            ActivityType::Wheelchair => "Accessible Route",
            ActivityType::Stairway => "Stairs / Steps",
            ActivityType::SharedTrack => "Rural / Farm Track",
        }
    }

    pub fn default_tags(self) -> TagMap {
        let pairs: &[(&str, &str)] = match self {
            ActivityType::UrbanWalk => &[("highway", "footway"), ("surface", "paved"), ("foot", "yes")],
            ActivityType::ParkStroll => &[("highway", "footway"), ("surface", "compacted"), ("foot", "yes"), ("informal", "no")],
            ActivityType::Hiking => &[("highway", "path"), ("surface", "ground"), ("foot", "yes"), ("sac_scale", "hiking")],
            ActivityType::NatureWalk => &[("highway", "path"), ("surface", "dirt"), ("foot", "yes")],
            ActivityType::Cycling => &[("highway", "cycleway"), ("surface", "asphalt"), ("bicycle", "designated")],
            ActivityType::Running => &[("highway", "path"), ("surface", "gravel"), ("foot", "yes")],
            ActivityType::Wheelchair => &[("highway", "footway"), ("surface", "asphalt"), ("wheelchair", "yes"), ("smoothness", "good")],
            ActivityType::Stairway => &[("highway", "steps"), ("surface", "concrete"), ("foot", "yes")],
            ActivityType::SharedTrack => &[("highway", "track"), ("surface", "gravel"), ("foot", "yes")],
        };
        pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }
}

/// One fix of a track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrailPoint {
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude_meters: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy_meters: Option<f64>,
    /// Unix milliseconds.
    pub recorded_at: i64,
}

/// A recorded walk / hike / ride, or a track imported from a GPS log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HikeTrail {
    pub id: String,
    pub name: String,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub activity_type: ActivityType,
    #[serde(default)]
    pub tags: TagMap,
    #[serde(default)]
    pub points: Vec<TrailPoint>,
    /// Set when the track was recorded offline: its name is guessed once the server is online.
    #[serde(default)]
    pub needs_location_guess: bool,
    #[serde(default)]
    pub location_context: String,
    /// The OSM way it was uploaded as (`way/123`) once published.
    #[serde(default)]
    pub osm_element: Option<String>,
}

/// Figures shown for a track.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrailStatistics {
    pub point_count: usize,
    pub total_distance_meters: f64,
    pub elevation_gain_meters: f64,
    pub elevation_loss_meters: f64,
    pub average_accuracy_meters: Option<f64>,
    pub suspect_jump_count: usize,
    pub duration_seconds: i64,
    pub average_speed_kmh: f64,
}

impl HikeTrail {
    pub fn total_distance_meters(&self) -> f64 {
        self.points
            .windows(2)
            .map(|pair| haversine_meters(pair[0].latitude, pair[0].longitude, pair[1].latitude, pair[1].longitude))
            .sum()
    }

    /// Climb summed over steps of more than 1 m (smaller steps are altimeter noise).
    pub fn elevation_gain_meters(&self) -> f64 {
        self.points
            .windows(2)
            .filter_map(|pair| match (pair[0].altitude_meters, pair[1].altitude_meters) {
                (Some(previous), Some(current)) if current - previous > 1.0 => Some(current - previous),
                _ => None,
            })
            .sum()
    }

    pub fn elevation_loss_meters(&self) -> f64 {
        self.points
            .windows(2)
            .filter_map(|pair| match (pair[0].altitude_meters, pair[1].altitude_meters) {
                (Some(previous), Some(current)) if previous - current > 1.0 => Some(previous - current),
                _ => None,
            })
            .sum()
    }

    pub fn average_accuracy_meters(&self) -> Option<f64> {
        let accuracies: Vec<f64> = self.points.iter().filter_map(|point| point.accuracy_meters).collect();
        if accuracies.is_empty() {
            None
        } else {
            Some(accuracies.iter().sum::<f64>() / accuracies.len() as f64)
        }
    }

    /// Steps that look like GPS glitches: faster than 45 m/s, or more than 150 m in ≤ 3 s.
    pub fn suspect_jump_count(&self) -> usize {
        self.points
            .windows(2)
            .filter(|pair| is_suspect_jump(&pair[0], &pair[1]))
            .count()
    }

    pub fn duration_milliseconds(&self, now_milliseconds: i64) -> i64 {
        (self.ended_at.unwrap_or(now_milliseconds) - self.started_at).max(0)
    }

    pub fn average_speed_kmh(&self, now_milliseconds: i64) -> f64 {
        let seconds = self.duration_milliseconds(now_milliseconds) / 1000;
        let meters = self.total_distance_meters();
        if seconds <= 0 || meters <= 0.0 {
            return 0.0;
        }
        (meters / 1000.0) / (seconds as f64 / 3600.0)
    }

    pub fn statistics(&self, now_milliseconds: i64) -> TrailStatistics {
        TrailStatistics {
            point_count: self.points.len(),
            total_distance_meters: self.total_distance_meters(),
            elevation_gain_meters: self.elevation_gain_meters(),
            elevation_loss_meters: self.elevation_loss_meters(),
            average_accuracy_meters: self.average_accuracy_meters(),
            suspect_jump_count: self.suspect_jump_count(),
            duration_seconds: self.duration_milliseconds(now_milliseconds) / 1000,
            average_speed_kmh: self.average_speed_kmh(now_milliseconds),
        }
    }
}

/// The glitch test of `HikeTrail::suspect_jump_count`, for one step.
pub fn is_suspect_jump(previous: &TrailPoint, current: &TrailPoint) -> bool {
    let distance = haversine_meters(previous.latitude, previous.longitude, current.latitude, current.longitude);
    let elapsed_seconds = ((current.recorded_at - previous.recorded_at) as f64 / 1000.0).max(0.5);
    let speed_meters_per_second = distance / elapsed_seconds;
    speed_meters_per_second > 45.0 || (distance > 150.0 && elapsed_seconds <= 3.0)
}

/// Which engine produced a record's tags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiSource {
    /// TrailGraph's OpenAI-compatible VLM (`VLM_URL`), edge-mapper's cloud AI tier.
    Vlm,
    /// Offline keyword / script heuristics on the mapper's note and the photo's labels.
    OfflineHeuristics,
    #[default]
    Manual,
}

impl AiSource {
    pub fn label(self) -> &'static str {
        match self {
            AiSource::Vlm => "VLM",
            AiSource::OfflineHeuristics => "Offline heuristics",
            AiSource::Manual => "Manual",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    #[default]
    DraftOffline,
    AiEnriched,
    ReadyToUpload,
    Uploaded,
}

impl RecordStatus {
    pub fn label(self) -> &'static str {
        match self {
            RecordStatus::DraftOffline => "Offline Draft",
            RecordStatus::AiEnriched => "AI Enriched",
            RecordStatus::ReadyToUpload => "Ready for OSM",
            RecordStatus::Uploaded => "Submitted",
        }
    }
}

/// One photo of a record and the telemetry it was taken with (live GPS at the shutter, or
/// the JPEG's EXIF GPS for a gallery photo).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordPhoto {
    /// File name under the record's photo folder.
    pub photo_id: String,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub accuracy_meters: Option<f64>,
    #[serde(default)]
    pub altitude_meters: Option<f64>,
    #[serde(default)]
    pub heading_degrees: Option<f64>,
    /// `Live GPS`, `Photo EXIF` or `No GPS`.
    #[serde(default)]
    pub source_label: String,
    #[serde(default)]
    pub captured_at: Option<i64>,
}

impl RecordPhoto {
    pub fn has_coordinates(&self) -> bool {
        match (self.latitude, self.longitude) {
            (Some(latitude), Some(longitude)) => has_valid_gps(latitude, longitude),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionUncertaintySeverity {
    HighPrecision,
    Moderate,
    NeedsCorrection,
}

/// GPS measurement error combined with the extrapolation error (distance estimate ±25 %,
/// compass ±12°), so the mapper can decide whether to move the pin by hand.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PositionUncertainty {
    pub gps_measurement_error_meters: Option<f64>,
    pub distance_calculation_error_meters: f64,
    pub bearing_calculation_error_meters: f64,
    pub extrapolation_error_meters: f64,
    pub total_combined_error_meters: f64,
    pub is_manual_override: bool,
    pub severity: PositionUncertaintySeverity,
}

impl PositionUncertainty {
    pub fn compute(
        gps_accuracy_meters: Option<f64>,
        heading_degrees: Option<f64>,
        estimated_offset_meters: f64,
        is_manual_override: bool,
    ) -> PositionUncertainty {
        if is_manual_override {
            return PositionUncertainty {
                gps_measurement_error_meters: None,
                distance_calculation_error_meters: 0.0,
                bearing_calculation_error_meters: 0.0,
                extrapolation_error_meters: 0.0,
                total_combined_error_meters: 2.0,
                is_manual_override: true,
                severity: PositionUncertaintySeverity::HighPrecision,
            };
        }
        let valid_gps_error = gps_accuracy_meters.filter(|accuracy| *accuracy > 0.0);
        let assumed_gps_error = valid_gps_error.unwrap_or(10.0);
        let has_extrapolation = heading_degrees.is_some() && estimated_offset_meters > 0.2;
        let distance_error = if has_extrapolation { (estimated_offset_meters * 0.25).max(1.5) } else { 0.0 };
        let bearing_error = if has_extrapolation { estimated_offset_meters * 12.0_f64.to_radians().sin() } else { 0.0 };
        let extrapolation_error = if has_extrapolation {
            (distance_error * distance_error + bearing_error * bearing_error).sqrt()
        } else {
            0.0
        };
        let total_error = (assumed_gps_error * assumed_gps_error + extrapolation_error * extrapolation_error).sqrt();
        let severity = match valid_gps_error {
            None => PositionUncertaintySeverity::NeedsCorrection,
            Some(gps_error) if total_error > 18.0 || gps_error > 20.0 => PositionUncertaintySeverity::NeedsCorrection,
            Some(_) if total_error > 8.0 => PositionUncertaintySeverity::Moderate,
            Some(_) => PositionUncertaintySeverity::HighPrecision,
        };
        PositionUncertainty {
            gps_measurement_error_meters: valid_gps_error,
            distance_calculation_error_meters: distance_error,
            bearing_calculation_error_meters: bearing_error,
            extrapolation_error_meters: extrapolation_error,
            total_combined_error_meters: total_error,
            is_manual_override: false,
            severity,
        }
    }
}

fn default_offset_meters() -> f64 {
    6.0
}

fn default_osm_type() -> String {
    "node".into()
}

fn default_language() -> String {
    "en".into()
}

/// A field capture: the camera's position and heading, the feature's estimated position in
/// front of it, and the OSM tags describing that feature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmRecord {
    pub id: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub photos: Vec<RecordPhoto>,
    /// Which photo's telemetry gives the record's camera position.
    #[serde(default)]
    pub primary_location_photo_index: usize,
    #[serde(default)]
    pub is_manual_pin_override: bool,
    /// Camera position.
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub accuracy_meters: Option<f64>,
    #[serde(default)]
    pub altitude_meters: Option<f64>,
    #[serde(default)]
    pub heading_degrees: Option<f64>,
    /// The feature's position (camera position moved `estimated_offset_meters` along the heading).
    #[serde(default)]
    pub extrapolated_latitude: Option<f64>,
    #[serde(default)]
    pub extrapolated_longitude: Option<f64>,
    #[serde(default = "default_offset_meters")]
    pub estimated_offset_meters: f64,
    #[serde(default)]
    pub distance_reasoning: String,
    /// `node`, `way` or `area`.
    #[serde(default = "default_osm_type")]
    pub osm_type: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default = "default_language")]
    pub detected_language: String,
    #[serde(default)]
    pub tags: TagMap,
    #[serde(default)]
    pub detected_labels: Vec<String>,
    /// `key=value` → probability 0–1, for the ranked tag selector.
    #[serde(default)]
    pub tag_candidates: BTreeMap<String, f64>,
    #[serde(default)]
    pub ai_source: AiSource,
    #[serde(default)]
    pub status: RecordStatus,
    /// The track it was captured on, if any.
    #[serde(default)]
    pub trail_id: Option<String>,
    #[serde(default)]
    pub notes: String,
    /// The OSM element it was uploaded as (`node/123`) once published.
    #[serde(default)]
    pub osm_element: Option<String>,
}

/// Keys whose value names what a feature is, in display priority.
pub const PRIMARY_CATEGORY_KEYS: [&str; 10] = [
    "amenity", "shop", "tourism", "highway", "leisure", "natural", "historic", "information", "building", "man_made",
];

/// `key=value` of the first primary category key in `tags`, else the first tag, else `fallback`.
pub fn primary_category_of(tags: &TagMap, fallback: &str) -> String {
    for key in PRIMARY_CATEGORY_KEYS {
        if let Some(value) = tags.get(key).filter(|value| !value.is_empty()) {
            return format!("{key}={value}");
        }
    }
    tags.iter()
        .next()
        .map(|(key, value)| format!("{key}={value}"))
        .unwrap_or_else(|| fallback.to_string())
}

pub const UNNAMED_FEATURE: &str = "Unnamed OSM Feature";

impl OsmRecord {
    pub fn effective_latitude(&self) -> f64 {
        self.extrapolated_latitude.unwrap_or(self.latitude)
    }

    pub fn effective_longitude(&self) -> f64 {
        self.extrapolated_longitude.unwrap_or(self.longitude)
    }

    pub fn display_name(&self) -> String {
        for key in ["name", "name:en"] {
            if let Some(name) = self.tags.get(key).map(|value| value.trim()).filter(|value| !value.is_empty()) {
                return name.to_string();
            }
        }
        if !self.summary.trim().is_empty() {
            return self.summary.trim().to_string();
        }
        UNNAMED_FEATURE.to_string()
    }

    pub fn primary_category_tag(&self) -> String {
        primary_category_of(&self.tags, "unclassified")
    }

    pub fn has_multilingual_tags(&self) -> bool {
        self.tags.keys().any(|key| key.starts_with("name:") && key.len() > 5)
    }

    pub fn position_uncertainty(&self) -> PositionUncertainty {
        PositionUncertainty::compute(
            self.accuracy_meters,
            self.heading_degrees,
            self.estimated_offset_meters,
            self.is_manual_pin_override,
        )
    }

    /// Recompute the feature position from the camera position, heading and offset.
    pub fn recompute_extrapolation(&mut self) {
        let (latitude, longitude) = match self.heading_degrees {
            Some(heading) => extrapolate_coordinate(self.latitude, self.longitude, heading, self.estimated_offset_meters),
            None => (self.latitude, self.longitude),
        };
        self.extrapolated_latitude = Some(latitude);
        self.extrapolated_longitude = Some(longitude);
    }

    /// Take the camera position from photo `index` (its telemetry, when it has a fix) and
    /// recompute the feature position from it.
    pub fn select_main_location_photo(&mut self, index: usize) {
        if self.photos.is_empty() {
            return;
        }
        let safe_index = index.min(self.photos.len() - 1);
        let photo = self.photos[safe_index].clone();
        if photo.has_coordinates() {
            self.latitude = photo.latitude.unwrap_or(self.latitude);
            self.longitude = photo.longitude.unwrap_or(self.longitude);
            self.accuracy_meters = photo.accuracy_meters;
            self.altitude_meters = photo.altitude_meters.or(self.altitude_meters);
            self.heading_degrees = photo.heading_degrees;
        }
        self.primary_location_photo_index = safe_index;
        self.is_manual_pin_override = false;
        self.recompute_extrapolation();
    }

    /// The mapper placed the feature by hand (tapping the map).
    pub fn set_manual_pin(&mut self, latitude: f64, longitude: f64) {
        self.extrapolated_latitude = Some(latitude);
        self.extrapolated_longitude = Some(longitude);
        self.is_manual_pin_override = true;
        self.distance_reasoning = "Manually corrected pin on OSM map".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(latitude: f64, longitude: f64, recorded_at: i64, altitude_meters: Option<f64>) -> TrailPoint {
        TrailPoint { latitude, longitude, altitude_meters, accuracy_meters: None, recorded_at }
    }

    #[test]
    fn extrapolates_north_and_east() {
        let (north_latitude, north_longitude) = extrapolate_coordinate(35.0, 139.0, 0.0, 111.195);
        assert!((north_latitude - 35.001).abs() < 1e-5);
        assert!((north_longitude - 139.0).abs() < 1e-9);
        let (east_latitude, east_longitude) = extrapolate_coordinate(0.0, 10.0, 90.0, 111_195.0);
        assert!(east_latitude.abs() < 1e-6);
        assert!((east_longitude - 11.0).abs() < 1e-3);
        assert_eq!(extrapolate_coordinate(1.0, 2.0, 45.0, 0.0), (1.0, 2.0));
    }

    #[test]
    fn cardinal_directions() {
        assert_eq!(cardinal_direction(None), "--");
        assert_eq!(cardinal_direction(Some(0.0)), "N");
        assert_eq!(cardinal_direction(Some(359.0)), "N");
        assert_eq!(cardinal_direction(Some(95.0)), "E");
        assert_eq!(cardinal_direction(Some(-90.0)), "W");
        assert_eq!(cardinal_direction(Some(200.0)), "S");
    }

    #[test]
    fn trail_statistics() {
        let trail = HikeTrail {
            id: "t".into(),
            name: "Test".into(),
            started_at: 0,
            ended_at: Some(3_600_000),
            is_active: false,
            activity_type: ActivityType::Hiking,
            tags: ActivityType::Hiking.default_tags(),
            points: vec![
                point(35.0, 139.0, 0, Some(100.0)),
                point(35.001, 139.0, 60_000, Some(110.0)),
                point(35.002, 139.0, 120_000, Some(105.0)),
                // 5 km in one second: a glitch.
                point(35.047, 139.0, 121_000, Some(105.5)),
            ],
            needs_location_guess: false,
            location_context: String::new(),
            osm_element: None,
        };
        assert!((trail.total_distance_meters() - 5_226.0).abs() < 10.0);
        assert_eq!(trail.elevation_gain_meters(), 10.0);
        assert_eq!(trail.elevation_loss_meters(), 5.0);
        assert_eq!(trail.suspect_jump_count(), 1);
        assert!((trail.average_speed_kmh(0) - 5.226).abs() < 0.02);
    }

    #[test]
    fn uncertainty_grades() {
        let precise = PositionUncertainty::compute(Some(4.0), Some(10.0), 5.0, false);
        assert_eq!(precise.severity, PositionUncertaintySeverity::HighPrecision);
        let unknown_gps = PositionUncertainty::compute(None, None, 5.0, false);
        assert_eq!(unknown_gps.severity, PositionUncertaintySeverity::NeedsCorrection);
        let far = PositionUncertainty::compute(Some(8.0), Some(10.0), 40.0, false);
        assert_eq!(far.severity, PositionUncertaintySeverity::Moderate);
        assert!(PositionUncertainty::compute(Some(50.0), None, 5.0, true).is_manual_override);
    }

    #[test]
    fn activity_types_round_trip() {
        for activity in ActivityType::ALL {
            assert_eq!(ActivityType::parse(activity.as_str()), activity);
            assert_eq!(serde_json::to_value(activity).unwrap(), activity.as_str());
        }
        assert_eq!(ActivityType::parse("skating"), ActivityType::Hiking);
    }
}
