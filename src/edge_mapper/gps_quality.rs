//! GPS fix quality: Null Island, mock locations, teleport jumps, stale fixes and poor
//! accuracy, graded so the capture form can warn before a wrong position is mapped.
//!
//! Port of edge-mapper's `services/gps_quality_service.dart` (`evaluateRaw`).

use super::models::haversine_meters;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GpsQualityLevel {
    Good,
    Fair,
    Poor,
    Suspect,
    Unavailable,
}

impl GpsQualityLevel {
    pub fn should_advertise_warning(self) -> bool {
        matches!(self, GpsQualityLevel::Poor | GpsQualityLevel::Suspect | GpsQualityLevel::Unavailable)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GpsQualityReport {
    pub level: GpsQualityLevel,
    pub headline: String,
    pub detail: String,
    pub accuracy_meters: Option<f64>,
    pub jump_meters: Option<f64>,
    pub is_mocked: bool,
    pub should_warn: bool,
    /// True when this fix may serve as the previous fix of the next evaluation.
    pub is_reliable: bool,
}

/// One fix, with the previous reliable fix if there is one.
#[derive(Clone, Debug, Deserialize)]
pub struct GpsFix {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_meters: f64,
    /// Unix milliseconds of the fix.
    pub timestamp: i64,
    #[serde(default)]
    pub is_mocked: bool,
    #[serde(default)]
    pub previous_latitude: Option<f64>,
    #[serde(default)]
    pub previous_longitude: Option<f64>,
    #[serde(default)]
    pub previous_timestamp: Option<i64>,
}

fn report(level: GpsQualityLevel, headline: String, detail: &str, accuracy_meters: Option<f64>, is_reliable: bool) -> GpsQualityReport {
    GpsQualityReport {
        level,
        headline,
        detail: detail.into(),
        accuracy_meters,
        jump_meters: None,
        is_mocked: false,
        should_warn: level.should_advertise_warning(),
        is_reliable,
    }
}

/// No fix at all.
pub fn unavailable_report(location_error: Option<&str>) -> GpsQualityReport {
    report(
        GpsQualityLevel::Unavailable,
        "GPS Not Locked".into(),
        location_error.unwrap_or("No GPS fix yet — location on the map may be missing or wrong."),
        None,
        false,
    )
}

/// Grade `fix` at `now_milliseconds`.
pub fn evaluate(fix: &GpsFix, now_milliseconds: i64) -> GpsQualityReport {
    let (latitude, longitude, accuracy) = (fix.latitude, fix.longitude, fix.accuracy_meters);
    if latitude.is_nan()
        || longitude.is_nan()
        || latitude.abs() > 90.0
        || longitude.abs() > 180.0
        || (latitude.abs() < 0.0001 && longitude.abs() < 0.0001)
    {
        return report(
            GpsQualityLevel::Suspect,
            "Suspected Invalid GPS (0, 0)".into(),
            "Your GPS is reporting Null Island (0°, 0°). Wait for a real satellite lock before mapping.",
            None,
            false,
        );
    }
    if fix.is_mocked {
        return GpsQualityReport {
            is_mocked: true,
            ..report(
                GpsQualityLevel::Suspect,
                "Simulated / Mocked GPS Detected".into(),
                "A mock location app is providing coordinates. Disable mock locations for real field mapping.",
                Some(accuracy),
                false,
            )
        };
    }
    if let (Some(previous_latitude), Some(previous_longitude), Some(previous_timestamp)) =
        (fix.previous_latitude, fix.previous_longitude, fix.previous_timestamp)
    {
        let jump_meters = haversine_meters(previous_latitude, previous_longitude, latitude, longitude);
        let elapsed_seconds = ((fix.timestamp - previous_timestamp).abs() as f64 / 1000.0).max(0.5);
        let speed = jump_meters / elapsed_seconds;
        if jump_meters > 120.0 && (speed > 45.0 || elapsed_seconds <= 3.0) {
            return GpsQualityReport {
                jump_meters: Some(jump_meters),
                detail: format!(
                    "Location jumped +{jump_meters:.0}m in {elapsed_seconds:.1}s. Check the map — GPS may have drifted indoors or near tall buildings."
                ),
                ..report(GpsQualityLevel::Suspect, "Suspected GPS Jump Detected!".into(), "", Some(accuracy), false)
            };
        }
    }
    let age_seconds = (now_milliseconds - fix.timestamp) / 1000;
    if age_seconds > 45 {
        return report(
            GpsQualityLevel::Poor,
            format!("Stale GPS Location ({age_seconds}s old)"),
            "Coordinates have not updated recently. Tap refresh or move to open sky.",
            Some(accuracy),
            false,
        );
    }
    if accuracy > 65.0 {
        return report(
            GpsQualityLevel::Suspect,
            format!("Very Low GPS Accuracy (±{accuracy:.0}m)"),
            "Location is likely inaccurate (indoors, urban canyon, or heavy canopy). Verify position on the map!",
            Some(accuracy),
            false,
        );
    }
    if accuracy > 30.0 {
        return GpsQualityReport {
            detail: format!("Position may be offset by ~{accuracy:.0}m. Give GPS a few seconds to settle."),
            ..report(GpsQualityLevel::Poor, format!("Weak GPS Signal (±{accuracy:.0}m)"), "", Some(accuracy), true)
        };
    }
    if accuracy <= 12.0 {
        return report(
            GpsQualityLevel::Good,
            format!("GPS Locked (±{accuracy:.0}m)"),
            "High-precision satellite fix.",
            Some(accuracy),
            true,
        );
    }
    report(GpsQualityLevel::Fair, format!("GPS Fair (±{accuracy:.0}m)"), "Good enough for field mapping.", Some(accuracy), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(latitude: f64, longitude: f64, accuracy_meters: f64, timestamp: i64) -> GpsFix {
        GpsFix {
            latitude,
            longitude,
            accuracy_meters,
            timestamp,
            is_mocked: false,
            previous_latitude: None,
            previous_longitude: None,
            previous_timestamp: None,
        }
    }

    #[test]
    fn grades_fixes() {
        assert_eq!(evaluate(&fix(0.0, 0.0, 5.0, 0), 0).level, GpsQualityLevel::Suspect);
        assert_eq!(evaluate(&fix(35.0, 139.0, 5.0, 0), 1_000).level, GpsQualityLevel::Good);
        assert_eq!(evaluate(&fix(35.0, 139.0, 20.0, 0), 1_000).level, GpsQualityLevel::Fair);
        let weak = evaluate(&fix(35.0, 139.0, 40.0, 0), 1_000);
        assert_eq!(weak.level, GpsQualityLevel::Poor);
        assert!(weak.is_reliable);
        assert_eq!(evaluate(&fix(35.0, 139.0, 80.0, 0), 1_000).level, GpsQualityLevel::Suspect);
        assert_eq!(evaluate(&fix(35.0, 139.0, 5.0, 0), 60_000).headline, "Stale GPS Location (60s old)");
        let mut mocked = fix(35.0, 139.0, 5.0, 0);
        mocked.is_mocked = true;
        assert!(evaluate(&mocked, 0).is_mocked);
    }

    #[test]
    fn detects_teleport_jumps() {
        let mut jumped = fix(35.01, 139.0, 5.0, 2_000);
        jumped.previous_latitude = Some(35.0);
        jumped.previous_longitude = Some(139.0);
        jumped.previous_timestamp = Some(0);
        let graded = evaluate(&jumped, 2_000);
        assert_eq!(graded.level, GpsQualityLevel::Suspect);
        assert!(graded.jump_meters.unwrap() > 1_000.0);
        assert!(graded.detail.starts_with("Location jumped +1112m in 2.0s"));
    }
}
