//! Track import from GPS logs of ham radios and handheld units: NMEA-0183 (Icom, Yaesu,
//! Kenwood: `RMC`, `GGA`, `GLL`, `WPL`), APRS TNC2 packets (uncompressed, Base-91 compressed
//! and Mic-E, with a callsign filter), GPX 1.0 / 1.1, KML (`gx:Track`, `coordinates`) and CSV
//! (Anytone, aprs.fi, APRSdroid, OpenGD77; header detection).
//!
//! Port of edge-mapper's `services/ham_radio_gps_import_service.dart`.

use super::models::{haversine_meters, ActivityType, HikeTrail, TrailPoint};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, TimeZone, Utc};
use regex::{Regex, RegexBuilder};
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::OnceLock;

pub const MAX_IMPORT_CHARS: usize = 12 * 1024 * 1024;
pub const MAX_IMPORTED_POINTS: usize = 250_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GpsLogFormat {
    Nmea0183,
    Aprs,
    Gpx,
    Kml,
    Csv,
    Unknown,
}

impl GpsLogFormat {
    pub fn label(self) -> &'static str {
        match self {
            GpsLogFormat::Nmea0183 => "NMEA-0183 (Icom / Yaesu / Kenwood)",
            GpsLogFormat::Aprs => "APRS Packet Log (TNC2 / Mic-E)",
            GpsLogFormat::Gpx => "GPX Track (aprs.fi / Radio Export)",
            GpsLogFormat::Kml => "KML Track",
            GpsLogFormat::Csv => "CSV GPS Log (Anytone / DMR / aprs.fi)",
            GpsLogFormat::Unknown => "Unknown Format",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImportedGpsPoint {
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_meters: Option<f64>,
    pub accuracy_meters: Option<f64>,
    pub recorded_at: i64,
    pub callsign: Option<String>,
    pub comment: Option<String>,
}

impl ImportedGpsPoint {
    fn at(latitude: f64, longitude: f64, recorded_at: i64) -> Self {
        ImportedGpsPoint { latitude, longitude, altitude_meters: None, accuracy_meters: None, recorded_at, callsign: None, comment: None }
    }

    pub fn to_trail_point(&self) -> TrailPoint {
        TrailPoint {
            latitude: self.latitude,
            longitude: self.longitude,
            altitude_meters: self.altitude_meters,
            accuracy_meters: self.accuracy_meters,
            recorded_at: self.recorded_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImportedGpsTrack {
    pub format: GpsLogFormat,
    pub format_label: &'static str,
    pub suggested_name: String,
    pub points: Vec<ImportedGpsPoint>,
    pub callsigns: Vec<String>,
    pub skipped_entries: usize,
    pub removed_duplicates: usize,
    pub warnings: Vec<String>,
}

impl ImportedGpsTrack {
    fn new(format: GpsLogFormat, suggested_name: String, points: Vec<ImportedGpsPoint>) -> Self {
        ImportedGpsTrack {
            format,
            format_label: format.label(),
            suggested_name,
            points,
            callsigns: Vec::new(),
            skipped_entries: 0,
            removed_duplicates: 0,
            warnings: Vec::new(),
        }
    }

    pub fn total_distance_meters(&self) -> f64 {
        self.points
            .windows(2)
            .map(|pair| haversine_meters(pair[0].latitude, pair[0].longitude, pair[1].latitude, pair[1].longitude))
            .sum()
    }

    /// The imported track as a finished trail with `activity_type`'s default tags.
    pub fn to_trail(&self, trail_id: &str, name: Option<&str>, activity_type: ActivityType, now_milliseconds: i64) -> HikeTrail {
        let name = name.map(str::trim).filter(|name| !name.is_empty()).unwrap_or(&self.suggested_name);
        HikeTrail {
            id: trail_id.into(),
            name: name.into(),
            started_at: self.points.first().map(|point| point.recorded_at).unwrap_or(now_milliseconds),
            ended_at: Some(self.points.last().map(|point| point.recorded_at).unwrap_or(now_milliseconds)),
            is_active: false,
            activity_type,
            tags: activity_type.default_tags(),
            points: self.points.iter().map(ImportedGpsPoint::to_trail_point).collect(),
            needs_location_guess: false,
            location_context: String::new(),
            osm_element: None,
        }
    }
}

fn case_insensitive(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("valid built-in pattern")
}

macro_rules! cached_regex {
    ($builder:expr) => {{
        static PATTERN: OnceLock<Regex> = OnceLock::new();
        PATTERN.get_or_init(|| $builder)
    }};
}

fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line))
}

/// Which format `content` is, from its text and its file name.
pub fn detect_format(content: &str, file_name: Option<&str>) -> GpsLogFormat {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return GpsLogFormat::Unknown;
    }
    let lower = trimmed.to_lowercase();
    let extension = file_name.unwrap_or("").to_lowercase();
    if lower.contains("<gpx") || lower.contains("<trkpt") || lower.contains("<rtept") || extension.ends_with(".gpx") {
        return GpsLogFormat::Gpx;
    }
    if lower.contains("<kml")
        || lower.contains("<gx:track")
        || (lower.contains("<coordinates>") && lower.contains("<placemark"))
        || extension.ends_with(".kml")
    {
        return GpsLogFormat::Kml;
    }
    if cached_regex!(case_insensitive(r"\$G[PNLAB](RMC|GGA|GLL|WPL),")).is_match(trimmed) {
        return GpsLogFormat::Nmea0183;
    }
    if cached_regex!(case_insensitive(r"[A-Z0-9]{3,9}(?:-\d{1,2})?>[A-Z0-9-]{3,9}[^:\r\n]*:[!=/@`']")).is_match(trimmed) {
        return GpsLogFormat::Aprs;
    }
    if extension.ends_with(".csv") || looks_like_csv_gps(trimmed) {
        return GpsLogFormat::Csv;
    }
    if extension.ends_with(".nmea") {
        return GpsLogFormat::Nmea0183;
    }
    if extension.ends_with(".aprs") {
        return GpsLogFormat::Aprs;
    }
    GpsLogFormat::Unknown
}

fn looks_like_csv_gps(text: &str) -> bool {
    let first_lines: Vec<&str> = split_lines(text).map(str::trim).filter(|line| !line.is_empty()).take(5).collect();
    let Some(first) = first_lines.first() else {
        return false;
    };
    let header = first.to_lowercase();
    (header.contains("lat") && (header.contains("lon") || header.contains("lng")))
        || (first_lines.len() >= 2
            && first.contains(',')
            && cached_regex!(Regex::new(r"-?\d{1,2}\.\d+,-?\d{1,3}\.\d+").unwrap()).is_match(first_lines[1]))
}

fn is_valid_coordinate(latitude: f64, longitude: f64) -> bool {
    latitude.is_finite()
        && longitude.is_finite()
        && latitude.abs() <= 90.0
        && longitude.abs() <= 180.0
        && !(latitude.abs() < 0.0001 && longitude.abs() < 0.0001)
}

fn stem_name(file_name: Option<&str>, fallback: &str) -> String {
    let Some(file_name) = file_name.map(str::trim).filter(|name| !name.is_empty()) else {
        return fallback.into();
    };
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = match base.rfind('.') {
        Some(dot) if dot > 0 => &base[..dot],
        _ => base,
    };
    let cleaned = cached_regex!(Regex::new(r"[_-]+").unwrap()).replace_all(stem, " ").trim().to_string();
    if cleaned.is_empty() {
        fallback.into()
    } else {
        cleaned
    }
}

fn parse_number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok()
}

/// An ISO 8601 timestamp (offset or `Z`; without one it is taken as UTC) in Unix milliseconds.
pub fn parse_iso_timestamp(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
        return Some(parsed.timestamp_millis());
    }
    let normalized = text.replacen(' ', "T", 1);
    for format in ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%dT%H:%M:%S%.f%:z", "%Y-%m-%dT%H:%M%z"] {
        if let Ok(parsed) = DateTime::parse_from_str(&normalized, format) {
            return Some(parsed.timestamp_millis());
        }
    }
    let without_zulu = normalized.trim_end_matches(['Z', 'z']);
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(without_zulu, format) {
            return Some(parsed.and_utc().timestamp_millis());
        }
    }
    NaiveDate::parse_from_str(without_zulu, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|date_time| date_time.and_utc().timestamp_millis())
}

/// Parse `content` (format detected), keep `callsign_filter`'s points if given, and drop
/// consecutive fixes under 1 m apart when `deduplicate_close_points`.
pub fn parse_gps_log(
    content: &str,
    file_name: Option<&str>,
    callsign_filter: Option<&str>,
    deduplicate_close_points: bool,
    now_milliseconds: i64,
) -> ImportedGpsTrack {
    if content.len() > MAX_IMPORT_CHARS {
        let mut track = ImportedGpsTrack::new(GpsLogFormat::Unknown, "Imported Radio Track".into(), Vec::new());
        track.warnings.push("GPS log exceeds the 12 MB import size limit.".into());
        return track;
    }
    let format = detect_format(content, file_name);
    let mut track = match format {
        GpsLogFormat::Nmea0183 => parse_nmea(content, file_name, now_milliseconds),
        GpsLogFormat::Aprs => parse_aprs(content, file_name, now_milliseconds),
        GpsLogFormat::Gpx => parse_gpx(content, file_name, now_milliseconds),
        GpsLogFormat::Kml => parse_kml(content, file_name, now_milliseconds),
        GpsLogFormat::Csv => parse_csv(content, file_name, now_milliseconds),
        GpsLogFormat::Unknown => {
            let mut unknown = ImportedGpsTrack::new(GpsLogFormat::Unknown, "Imported Radio Track".into(), Vec::new());
            unknown.warnings.push(
                "Unrecognized GPS format. Supported: NMEA-0183 (.nmea/.log/.txt), APRS TNC2 / Mic-E, GPX, KML, and CSV.".into(),
            );
            unknown
        }
    };

    let mut points: Vec<ImportedGpsPoint> = std::mem::take(&mut track.points)
        .into_iter()
        .filter(|point| point.latitude.is_finite() && point.longitude.is_finite())
        .map(|mut point| {
            point.altitude_meters = point.altitude_meters.filter(|altitude| altitude.is_finite());
            point.accuracy_meters = point.accuracy_meters.filter(|accuracy| accuracy.is_finite());
            point
        })
        .collect();
    if points.len() > MAX_IMPORTED_POINTS {
        points.truncate(MAX_IMPORTED_POINTS);
        track.warnings.push(format!("Track truncated to {MAX_IMPORTED_POINTS} points to protect device memory."));
    }
    let normalized_callsign = callsign_filter.map(|callsign| callsign.trim().to_uppercase()).filter(|callsign| !callsign.is_empty());
    if let Some(callsign) = &normalized_callsign {
        points.retain(|point| point.callsign.as_deref().unwrap_or("").to_uppercase() == *callsign);
    }
    if deduplicate_close_points && points.len() > 1 {
        let mut deduplicated: Vec<ImportedGpsPoint> = Vec::with_capacity(points.len());
        for point in points {
            if let Some(previous) = deduplicated.last() {
                let distance = haversine_meters(previous.latitude, previous.longitude, point.latitude, point.longitude);
                if distance < 1.0 && (point.altitude_meters.is_none() || previous.altitude_meters == point.altitude_meters) {
                    track.removed_duplicates += 1;
                    continue;
                }
            }
            deduplicated.push(point);
        }
        points = deduplicated;
    }
    let jump_count = points
        .windows(2)
        .filter(|pair| haversine_meters(pair[0].latitude, pair[0].longitude, pair[1].latitude, pair[1].longitude) > 500.0)
        .count();
    if jump_count > 0 {
        track.warnings.push(format!(
            "Detected {jump_count} large GPS jump{} (>500m) — you can clean individual points after importing.",
            if jump_count == 1 { "" } else { "s" }
        ));
    }
    if let Some(callsign) = &normalized_callsign {
        if !track.suggested_name.to_uppercase().contains(callsign.as_str()) {
            track.suggested_name = format!("{} ({callsign})", track.suggested_name);
        }
    }
    track.points = points;
    track
}

// ---- NMEA-0183 ----

/// True when the sentence's `*hh` checksum matches (or it has none).
pub fn verify_nmea_checksum(sentence: &str) -> bool {
    let Some(star) = sentence.rfind('*') else {
        return true;
    };
    let Some(dollar) = sentence.find('$') else {
        return false;
    };
    if star <= dollar + 1 {
        return false;
    }
    let expected_hex: String = sentence[star + 1..].trim().chars().filter(char::is_ascii_hexdigit).collect();
    if expected_hex.len() < 2 {
        return false;
    }
    let checksum = sentence.as_bytes()[dollar + 1..star].iter().fold(0u8, |accumulator, byte| accumulator ^ byte);
    format!("{checksum:02X}") == expected_hex[..2].to_uppercase()
}

/// `ddmm.mmmm` / `dddmm.mmmm` with its hemisphere, in signed degrees.
fn parse_nmea_coordinate(raw: &str, hemisphere: &str) -> Option<f64> {
    let text = raw.trim();
    let dot = text.find('.')?;
    if dot < 3 {
        return None;
    }
    let degrees: i64 = text[..dot - 2].parse().ok()?;
    let minutes: f64 = text[dot - 2..].parse().ok()?;
    let mut value = degrees as f64 + minutes / 60.0;
    if matches!(hemisphere.trim().to_uppercase().as_str(), "S" | "W") {
        value = -value;
    }
    Some(value)
}

fn nmea_utc_time(hhmmss: &str, date_base: NaiveDate) -> i64 {
    let clean = hhmmss.trim();
    let midnight = date_base.and_hms_opt(0, 0, 0).expect("midnight exists").and_utc();
    if clean.len() < 6 || !clean.is_char_boundary(6) {
        return midnight.timestamp_millis();
    }
    let field = |range: std::ops::Range<usize>| clean[range].parse::<i64>().unwrap_or(0);
    let (hours, minutes, seconds) = (field(0..2), field(2..4), field(4..6));
    let mut milliseconds = 0;
    if let Some(dot) = clean.find('.') {
        let fraction: String = clean[dot + 1..].chars().chain(std::iter::repeat('0')).take(3).collect();
        milliseconds = fraction.parse::<i64>().unwrap_or(0);
    }
    midnight.timestamp_millis() + ((hours * 60 + minutes) * 60 + seconds) * 1000 + milliseconds
}

fn parse_nmea_date(ddmmyy: &str) -> Option<NaiveDate> {
    let clean = ddmmyy.trim();
    if clean.len() != 6 || !clean.is_ascii() {
        return None;
    }
    let day: u32 = clean[0..2].parse().ok()?;
    let month: u32 = clean[2..4].parse().ok()?;
    let two_digit_year: i32 = clean[4..6].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let year = if two_digit_year >= 80 { 1900 + two_digit_year } else { 2000 + two_digit_year };
    NaiveDate::from_ymd_opt(year, month, day)
}

fn utc_date_of(milliseconds: i64) -> NaiveDate {
    Utc.timestamp_millis_opt(milliseconds).single().map(|date_time| date_time.date_naive()).unwrap_or_default()
}

fn parse_nmea(content: &str, file_name: Option<&str>, now_milliseconds: i64) -> ImportedGpsTrack {
    let mut points: Vec<ImportedGpsPoint> = Vec::new();
    let mut skipped = 0;
    let mut current_date = utc_date_of(now_milliseconds);
    let mut last_time_key: Option<String> = None;
    for raw_line in split_lines(content) {
        let Some(dollar) = raw_line.find('$') else {
            continue;
        };
        let line = raw_line[dollar..].trim();
        if !verify_nmea_checksum(line) {
            skipped += 1;
            continue;
        }
        let body = match line.rfind('*') {
            Some(star) => &line[..star],
            None => line,
        };
        let fields: Vec<&str> = body.split(',').collect();
        if fields.len() < 6 {
            continue;
        }
        let sentence_type = fields[0].to_uppercase();
        let time_key_of = |time_text: &str| (time_text.len() >= 6 && time_text.is_char_boundary(6)).then(|| time_text[..6].to_string());

        if sentence_type.ends_with("RMC") && fields.len() >= 10 {
            if fields[2].trim().to_uppercase() != "A" {
                skipped += 1;
                continue;
            }
            let (Some(latitude), Some(longitude)) = (parse_nmea_coordinate(fields[3], fields[4]), parse_nmea_coordinate(fields[5], fields[6])) else {
                skipped += 1;
                continue;
            };
            if !is_valid_coordinate(latitude, longitude) {
                skipped += 1;
                continue;
            }
            if let Some(date) = parse_nmea_date(fields[9]) {
                current_date = date;
            }
            let time_text = fields[1].trim();
            let timestamp = nmea_utc_time(time_text, current_date);
            let time_key = time_key_of(time_text);
            if time_key.is_some() && time_key == last_time_key && !points.is_empty() {
                // GGA of the same second came first: give it RMC's date.
                points.last_mut().expect("not empty").recorded_at = timestamp;
            } else {
                points.push(ImportedGpsPoint::at(latitude, longitude, timestamp));
                last_time_key = time_key;
            }
        } else if sentence_type.ends_with("GGA") && fields.len() >= 10 {
            if fields[6].trim().parse::<i64>().unwrap_or(0) <= 0 {
                skipped += 1;
                continue;
            }
            let (Some(latitude), Some(longitude)) = (parse_nmea_coordinate(fields[2], fields[3]), parse_nmea_coordinate(fields[4], fields[5])) else {
                skipped += 1;
                continue;
            };
            if !is_valid_coordinate(latitude, longitude) {
                skipped += 1;
                continue;
            }
            let accuracy = parse_number(fields[8]).filter(|hdop| *hdop > 0.0).map(|hdop| (hdop * 5.0).clamp(2.0, 100.0));
            let mut altitude = parse_number(fields[9]);
            if fields.len() > 10 && fields[10].trim().eq_ignore_ascii_case("F") {
                altitude = altitude.map(|feet| feet * 0.3048);
            }
            let time_text = fields[1].trim();
            let timestamp = nmea_utc_time(time_text, current_date);
            let time_key = time_key_of(time_text);
            if time_key.is_some() && time_key == last_time_key && !points.is_empty() {
                // Altitude and HDOP for the RMC fix of the same second.
                let previous = points.last_mut().expect("not empty");
                previous.latitude = latitude;
                previous.longitude = longitude;
                previous.altitude_meters = altitude.or(previous.altitude_meters);
                previous.accuracy_meters = accuracy.or(previous.accuracy_meters);
            } else {
                let mut point = ImportedGpsPoint::at(latitude, longitude, timestamp);
                point.altitude_meters = altitude;
                point.accuracy_meters = accuracy;
                points.push(point);
                last_time_key = time_key;
            }
        } else if sentence_type.ends_with("GLL") && fields.len() >= 7 {
            if fields[6].trim().to_uppercase() != "A" {
                skipped += 1;
                continue;
            }
            let (Some(latitude), Some(longitude)) = (parse_nmea_coordinate(fields[1], fields[2]), parse_nmea_coordinate(fields[3], fields[4])) else {
                skipped += 1;
                continue;
            };
            if !is_valid_coordinate(latitude, longitude) {
                skipped += 1;
                continue;
            }
            let time_text = fields[5].trim();
            let time_key = time_key_of(time_text);
            if time_key.is_some() && time_key == last_time_key {
                continue;
            }
            points.push(ImportedGpsPoint::at(latitude, longitude, nmea_utc_time(time_text, current_date)));
            last_time_key = time_key;
        } else if sentence_type.ends_with("WPL") && fields.len() >= 5 {
            let (Some(latitude), Some(longitude)) = (parse_nmea_coordinate(fields[1], fields[2]), parse_nmea_coordinate(fields[3], fields[4])) else {
                skipped += 1;
                continue;
            };
            if !is_valid_coordinate(latitude, longitude) {
                skipped += 1;
                continue;
            }
            let midnight = current_date.and_hms_opt(0, 0, 0).expect("midnight exists").and_utc().timestamp_millis();
            let mut point = ImportedGpsPoint::at(latitude, longitude, midnight + points.len() as i64 * 1000);
            point.comment = fields.get(5).map(|name| name.trim().to_string());
            points.push(point);
        }
    }
    let mut track = ImportedGpsTrack::new(GpsLogFormat::Nmea0183, stem_name(file_name, "Ham Radio NMEA Track"), points);
    track.skipped_entries = skipped;
    track
}

// ---- APRS ----

fn line_prefix_timestamp(line: &str) -> Option<i64> {
    let iso = cached_regex!(Regex::new(r"(\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?)").unwrap());
    iso.captures(line).and_then(|captures| parse_iso_timestamp(&captures[1]))
}

/// `DDHHMMz` / `DDHHMM/` (day, hour, minute) or `HHMMSSh` relative to `reference_milliseconds`.
fn aprs_inline_timestamp(timestamp_text: &str, reference_milliseconds: i64) -> Option<i64> {
    if timestamp_text.len() != 7 || !timestamp_text.is_ascii() {
        return None;
    }
    let first: u32 = timestamp_text[0..2].parse().ok()?;
    let second: u32 = timestamp_text[2..4].parse().ok()?;
    let third: u32 = timestamp_text[4..6].parse().ok()?;
    let reference = Utc.timestamp_millis_opt(reference_milliseconds).single()?;
    let utc = |year, month, day, hour, minute, seconds| {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, seconds).single().map(|date_time| date_time.timestamp_millis())
    };
    match &timestamp_text[6..] {
        "z" | "/" => utc(reference.year(), reference.month(), first.clamp(1, 31), second % 24, third % 60, 0),
        "h" => utc(reference.year(), reference.month(), reference.day(), first % 24, second % 60, third % 60),
        _ => None,
    }
}

fn aprs_altitude_feet_to_meters(text: &str) -> Option<f64> {
    let altitude = cached_regex!(Regex::new(r"/A=(-?\d{6})").unwrap());
    altitude
        .captures(text)
        .and_then(|captures| captures[1].parse::<i64>().ok())
        .map(|feet| feet as f64 * 0.3048)
}

/// APRS 1.01 Mic-E position (Yaesu FT5DR / FT3DR, Kenwood TH-D74 / D75, Anytone AT-D878UV):
/// latitude in the destination callsign, longitude in the information field.
fn decode_mic_e(destination_callsign: &str, information: &str) -> Option<(f64, f64, Option<f64>)> {
    let destination = destination_callsign.split('-').next()?.trim().to_uppercase();
    let destination = destination.as_bytes();
    let information = information.as_bytes();
    if destination.len() != 6 || information.len() < 9 {
        return None;
    }
    let mut digits = [0i64; 6];
    for (index, code) in destination.iter().enumerate() {
        digits[index] = match code {
            b'0'..=b'9' => (code - b'0') as i64,
            b'A'..=b'J' => (code - b'A') as i64,
            b'P'..=b'Y' => (code - b'P') as i64,
            b'K' | b'L' | b'Z' => 0,
            _ => return None,
        };
    }
    let is_north = (b'P'..=b'Z').contains(&destination[3]);
    let longitude_offset = if (b'P'..=b'Z').contains(&destination[4]) { 100 } else { 0 };
    let is_west = (b'P'..=b'Z').contains(&destination[5]);
    let latitude_degrees = digits[0] * 10 + digits[1];
    let latitude_minutes = (digits[2] * 10 + digits[3]) as f64 + (digits[4] * 10 + digits[5]) as f64 / 100.0;
    let mut latitude = latitude_degrees as f64 + latitude_minutes / 60.0;
    if !is_north {
        latitude = -latitude;
    }
    let mut degrees = information[1] as i64 - 28 + longitude_offset;
    if (180..=189).contains(&degrees) {
        degrees -= 80;
    } else if (190..=199).contains(&degrees) {
        degrees -= 190;
    }
    let mut minutes = information[2] as i64 - 28;
    if minutes >= 60 {
        minutes -= 60;
    }
    let hundredths = information[3] as i64 - 28;
    if !(0..=180).contains(&degrees) || !(0..60).contains(&minutes) || !(0..100).contains(&hundredths) {
        return None;
    }
    let mut longitude = degrees as f64 + (minutes as f64 + hundredths as f64 / 100.0) / 60.0;
    if is_west {
        longitude = -longitude;
    }
    let mut altitude_meters = None;
    if information.len() > 9 {
        let tail = &information[9..];
        if let Some(close) = tail.iter().position(|byte| *byte == b'}') {
            if close >= 3 {
                let base91 = |byte: u8| byte as i64 - 33;
                let (high, middle, low) = (base91(tail[close - 3]), base91(tail[close - 2]), base91(tail[close - 1]));
                if [high, middle, low].iter().all(|value| (0..91).contains(value)) {
                    altitude_meters = Some((high * 8281 + middle * 91 + low - 10_000) as f64);
                }
            }
        }
    }
    is_valid_coordinate(latitude, longitude).then_some((latitude, longitude, altitude_meters))
}

/// APRS Base-91 compressed position: table, `YYYY`, `XXXX`, symbol, `csT`.
fn decode_compressed_aprs(payload: &str) -> Option<(f64, f64, Option<f64>)> {
    let bytes = payload.as_bytes();
    if bytes.len() < 13 {
        return None;
    }
    let table = bytes[0];
    if table != b'/' && table != b'\\' && !(table.is_ascii_alphabetic() && (table.is_ascii_uppercase() || table <= b'j')) && !table.is_ascii_digit() {
        return None;
    }
    let decode_base91 = |slice: &[u8]| -> Option<i64> {
        slice.iter().try_fold(0i64, |value, byte| {
            let digit = *byte as i64 - 33;
            (0..91).contains(&digit).then_some(value * 91 + digit)
        })
    };
    let latitude = 90.0 - decode_base91(&bytes[1..5])? as f64 / 380_926.0;
    let longitude = -180.0 + decode_base91(&bytes[5..9])? as f64 / 190_463.0;
    if !is_valid_coordinate(latitude, longitude) {
        return None;
    }
    let (course, speed, compression_type) = (bytes[10], bytes[11], bytes[12]);
    let mut altitude_meters = None;
    if (33..=123).contains(&course) && (33..=123).contains(&speed) && compression_type >= 33 {
        let type_bits = compression_type - 33;
        if type_bits & 0x18 == 0x10 {
            let exponent = (course as i64 - 33) * 91 + (speed as i64 - 33);
            if (0..=50_000).contains(&exponent) {
                let computed = 1.002_f64.powi(exponent as i32) * 0.3048;
                if computed.is_finite() && (-500.0..=100_000.0).contains(&computed) {
                    altitude_meters = Some(computed);
                }
            }
        }
    }
    Some((latitude, longitude, altitude_meters))
}

fn parse_aprs(content: &str, file_name: Option<&str>, now_milliseconds: i64) -> ImportedGpsTrack {
    let packet = cached_regex!(case_insensitive(r"([A-Z0-9]{3,9}(?:-\d{1,2})?)>([A-Z0-9-]{3,9})[^:\r\n]*:(.*)$"));
    let uncompressed = cached_regex!(case_insensitive(r"^(\d{4}\.\d{2})([NS]).(\d{5}\.\d{2})([EW])"));
    let mut points: Vec<ImportedGpsPoint> = Vec::new();
    let mut callsigns: BTreeSet<String> = BTreeSet::new();
    let mut skipped = 0;
    for raw_line in split_lines(content) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(captures) = packet.captures(trimmed) else {
            continue;
        };
        let callsign = captures[1].to_uppercase();
        let destination = captures[2].to_uppercase();
        let information = captures[3].to_string();
        let Some(data_type) = information.chars().next() else {
            continue;
        };
        let prefix_timestamp = line_prefix_timestamp(trimmed);
        let mut timestamp = prefix_timestamp.unwrap_or(now_milliseconds + points.len() as i64 * 30_000);
        let decoded = match data_type {
            '`' | '\'' => match decode_mic_e(&destination, &information) {
                Some(decoded) => Some(decoded),
                None => {
                    skipped += 1;
                    continue;
                }
            },
            '!' | '=' | '/' | '@' => {
                let mut payload = &information[1..];
                if (data_type == '/' || data_type == '@') && payload.len() >= 7 && payload.is_char_boundary(7) {
                    if let Some(inline) = aprs_inline_timestamp(&payload[..7], prefix_timestamp.unwrap_or(now_milliseconds)) {
                        if prefix_timestamp.is_none() {
                            timestamp = inline;
                        }
                    }
                    payload = &payload[7..];
                }
                if let Some(position) = uncompressed.captures(payload) {
                    match (parse_nmea_coordinate(&position[1], &position[2]), parse_nmea_coordinate(&position[3], &position[4])) {
                        (Some(latitude), Some(longitude)) => Some((latitude, longitude, aprs_altitude_feet_to_meters(payload))),
                        _ => None,
                    }
                } else {
                    decode_compressed_aprs(payload)
                        .map(|(latitude, longitude, altitude)| (latitude, longitude, altitude.or_else(|| aprs_altitude_feet_to_meters(payload))))
                }
            }
            _ => continue,
        };
        let Some((latitude, longitude, altitude_meters)) = decoded.filter(|(latitude, longitude, _)| is_valid_coordinate(*latitude, *longitude)) else {
            skipped += 1;
            continue;
        };
        callsigns.insert(callsign.clone());
        let mut point = ImportedGpsPoint::at(latitude, longitude, timestamp);
        point.altitude_meters = altitude_meters;
        point.callsign = Some(callsign);
        points.push(point);
    }
    let sorted_callsigns: Vec<String> = callsigns.into_iter().collect();
    let name = if sorted_callsigns.len() == 1 {
        format!("APRS Track ({})", sorted_callsigns[0])
    } else {
        stem_name(file_name, "APRS Ham Radio Track")
    };
    let mut track = ImportedGpsTrack::new(GpsLogFormat::Aprs, name, points);
    track.callsigns = sorted_callsigns;
    track.skipped_entries = skipped;
    track
}

// ---- GPX ----

fn first_capture(pattern: &Regex, text: &str) -> Option<String> {
    pattern.captures(text).map(|captures| captures[1].trim().to_string())
}

fn parse_gpx(content: &str, file_name: Option<&str>, now_milliseconds: i64) -> ImportedGpsTrack {
    let track_name = cached_regex!(case_insensitive(r"(?s)<trk>.*?<name>(?:<!\[CDATA\[)?([^<\]]+)(?:\]\]>)?</name>"));
    // `regex` has no back-references: match each element kind with its own closing tag.
    let point_patterns: &[Regex] = {
        static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
        PATTERNS.get_or_init(|| {
            ["trkpt", "rtept", "wpt"]
                .iter()
                .map(|tag| case_insensitive(&format!(r"(?s)<{tag}\b([^>]*?)(?:/>|>(.*?)</{tag}>)")))
                .collect()
        })
    };
    let latitude_attribute = cached_regex!(case_insensitive(r#"lat\s*=\s*["']([^"']+)["']"#));
    let longitude_attribute = cached_regex!(case_insensitive(r#"lon\s*=\s*["']([^"']+)["']"#));
    let elevation = cached_regex!(case_insensitive(r"<ele>\s*([^<]+?)\s*</ele>"));
    let time = cached_regex!(case_insensitive(r"<time>\s*([^<]+?)\s*</time>"));
    let hdop = cached_regex!(case_insensitive(r"<hdop>\s*([^<]+?)\s*</hdop>"));

    // Points in document order across the three element kinds.
    let mut matches: Vec<(usize, String, String)> = Vec::new();
    for pattern in point_patterns {
        for captures in pattern.captures_iter(content) {
            let start = captures.get(0).map(|whole| whole.start()).unwrap_or(0);
            matches.push((
                start,
                captures.get(1).map(|attributes| attributes.as_str().to_string()).unwrap_or_default(),
                captures.get(2).map(|inner| inner.as_str().to_string()).unwrap_or_default(),
            ));
        }
    }
    matches.sort_by_key(|(start, _, _)| *start);

    let mut points = Vec::new();
    let mut skipped = 0;
    for (_, attributes, inner) in matches {
        let latitude = first_capture(latitude_attribute, &attributes).and_then(|text| parse_number(&text));
        let longitude = first_capture(longitude_attribute, &attributes).and_then(|text| parse_number(&text));
        let (Some(latitude), Some(longitude)) = (latitude, longitude) else {
            skipped += 1;
            continue;
        };
        if !is_valid_coordinate(latitude, longitude) {
            skipped += 1;
            continue;
        }
        let timestamp = first_capture(time, &inner)
            .and_then(|text| parse_iso_timestamp(&text))
            .unwrap_or(now_milliseconds + points.len() as i64 * 1000);
        let mut point = ImportedGpsPoint::at(latitude, longitude, timestamp);
        point.altitude_meters = first_capture(elevation, &inner).and_then(|text| parse_number(&text));
        point.accuracy_meters = first_capture(hdop, &inner)
            .and_then(|text| parse_number(&text))
            .filter(|value| *value > 0.0)
            .map(|value| (value * 5.0).clamp(2.0, 100.0));
        points.push(point);
    }
    let name = first_capture(track_name, content)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| stem_name(file_name, "Imported GPX Route"));
    let mut track = ImportedGpsTrack::new(GpsLogFormat::Gpx, name, points);
    track.skipped_entries = skipped;
    track
}

// ---- KML ----

fn parse_kml(content: &str, file_name: Option<&str>, now_milliseconds: i64) -> ImportedGpsTrack {
    let track_name = cached_regex!(case_insensitive(r"<name>(?:<!\[CDATA\[)?([^<\]]+)(?:\]\]>)?</name>"));
    let gx_track = cached_regex!(case_insensitive(r"(?s)<gx:Track\b[^>]*>(.*?)</gx:Track>"));
    let when = cached_regex!(case_insensitive(r"<when>\s*([^<]+?)\s*</when>"));
    let gx_coordinate = cached_regex!(case_insensitive(r"<gx:coord>\s*([^<]+?)\s*</gx:coord>"));
    let coordinates = cached_regex!(case_insensitive(r"(?s)<coordinates>\s*(.*?)\s*</coordinates>"));
    let mut points: Vec<ImportedGpsPoint> = Vec::new();
    let mut skipped = 0;

    for track_block in gx_track.captures_iter(content) {
        let body = &track_block[1];
        let whens: Vec<Option<i64>> = when.captures_iter(body).map(|captures| parse_iso_timestamp(&captures[1])).collect();
        for (index, coordinate) in gx_coordinate.captures_iter(body).enumerate() {
            let parts: Vec<&str> = coordinate[1].split_whitespace().collect();
            if parts.len() < 2 {
                skipped += 1;
                continue;
            }
            let (Some(longitude), Some(latitude)) = (parse_number(parts[0]), parse_number(parts[1])) else {
                skipped += 1;
                continue;
            };
            if !is_valid_coordinate(latitude, longitude) {
                skipped += 1;
                continue;
            }
            let timestamp = whens.get(index).copied().flatten().unwrap_or(now_milliseconds + points.len() as i64 * 1000);
            let mut point = ImportedGpsPoint::at(latitude, longitude, timestamp);
            point.altitude_meters = parts.get(2).and_then(|altitude| parse_number(altitude));
            points.push(point);
        }
    }
    if points.is_empty() {
        for block in coordinates.captures_iter(content) {
            for tuple in block[1].split_whitespace() {
                let parts: Vec<&str> = tuple.split(',').collect();
                if parts.len() < 2 {
                    skipped += 1;
                    continue;
                }
                let (Some(longitude), Some(latitude)) = (parse_number(parts[0]), parse_number(parts[1])) else {
                    skipped += 1;
                    continue;
                };
                if !is_valid_coordinate(latitude, longitude) {
                    skipped += 1;
                    continue;
                }
                let mut point = ImportedGpsPoint::at(latitude, longitude, now_milliseconds + points.len() as i64 * 1000);
                point.altitude_meters = parts.get(2).and_then(|altitude| parse_number(altitude));
                points.push(point);
            }
        }
    }
    let name = first_capture(track_name, content)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| stem_name(file_name, "Imported KML Route"));
    let mut track = ImportedGpsTrack::new(GpsLogFormat::Kml, name, points);
    track.skipped_entries = skipped;
    track
}

// ---- CSV ----

fn split_csv_line(line: &str, delimiter: char) -> Vec<String> {
    let mut columns = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for character in line.chars() {
        if character == '"' {
            in_quotes = !in_quotes;
        } else if character == delimiter && !in_quotes {
            columns.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(character);
        }
    }
    columns.push(current.trim().to_string());
    columns
}

fn parse_csv(content: &str, file_name: Option<&str>, now_milliseconds: i64) -> ImportedGpsTrack {
    let lines: Vec<&str> = split_lines(content).map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).collect();
    let Some(first_line) = lines.first() else {
        return ImportedGpsTrack::new(GpsLogFormat::Csv, stem_name(file_name, "Imported CSV Route"), Vec::new());
    };
    let delimiter = if first_line.contains('\t') {
        '\t'
    } else if first_line.contains(';') && !first_line.contains(',') {
        ';'
    } else {
        ','
    };
    let header: Vec<String> = split_csv_line(first_line, delimiter).into_iter().map(|column| column.to_lowercase()).collect();
    let (mut latitude_column, mut longitude_column) = (None, None);
    let (mut altitude_column, mut time_column, mut date_column, mut accuracy_column, mut callsign_column) = (None, None, None, None, None);
    let mut has_header = false;
    for (index, name) in header.iter().enumerate() {
        if name == "lat" || name == "latitude" || name.contains("lat") {
            latitude_column = Some(index);
            has_header = true;
        } else if matches!(name.as_str(), "lon" | "lng" | "long" | "longitude") || name.contains("lon") {
            longitude_column = Some(index);
            has_header = true;
        } else if name.contains("alt") || name == "ele" || name.contains("elevation") {
            altitude_column = Some(index);
        } else if name == "date" {
            date_column = Some(index);
        } else if name.contains("time") || name == "utc" || name == "datetime" {
            time_column = Some(index);
        } else if name.contains("hdop") || name.contains("acc") {
            accuracy_column = Some(index);
        } else if name.contains("call") || matches!(name.as_str(), "station" | "src" | "name") {
            callsign_column = Some(index);
        }
    }
    if !has_header && header.len() >= 2 {
        latitude_column = Some(0);
        longitude_column = Some(1);
        if header.len() >= 3 {
            altitude_column = Some(2);
        }
        if header.len() >= 4 {
            time_column = Some(3);
        }
    }

    let mut points = Vec::new();
    let mut callsigns: BTreeSet<String> = BTreeSet::new();
    let mut skipped = 0;
    for line in lines.iter().skip(usize::from(has_header)) {
        let columns = split_csv_line(line, delimiter);
        let column = |index: Option<usize>| index.and_then(|index| columns.get(index)).map(String::as_str);
        let (Some(latitude), Some(longitude)) = (column(latitude_column).and_then(parse_number), column(longitude_column).and_then(parse_number)) else {
            skipped += 1;
            continue;
        };
        if !is_valid_coordinate(latitude, longitude) {
            skipped += 1;
            continue;
        }
        let mut timestamp = None;
        if let Some(raw_time) = column(time_column) {
            if let Some(epoch) = raw_time.parse::<i64>().ok().filter(|epoch| *epoch > 1_000_000_000) {
                timestamp = Some(if epoch > 100_000_000_000 { epoch } else { epoch * 1000 });
            } else {
                let combined = match column(date_column) {
                    Some(date) if !raw_time.contains('-') => format!("{date}T{raw_time}"),
                    _ => raw_time.replacen(' ', "T", 1),
                };
                timestamp = parse_iso_timestamp(&combined);
            }
        }
        let callsign = column(callsign_column).filter(|value| !value.is_empty()).map(str::to_uppercase);
        if let Some(callsign) = &callsign {
            callsigns.insert(callsign.clone());
        }
        let mut point = ImportedGpsPoint::at(latitude, longitude, timestamp.unwrap_or(now_milliseconds + points.len() as i64 * 1000));
        point.altitude_meters = column(altitude_column).and_then(parse_number).filter(|value| value.is_finite());
        point.accuracy_meters = column(accuracy_column).and_then(parse_number).filter(|value| value.is_finite());
        point.callsign = callsign;
        points.push(point);
    }
    let mut track = ImportedGpsTrack::new(GpsLogFormat::Csv, stem_name(file_name, "Ham Radio CSV Track"), points);
    track.callsigns = callsigns.into_iter().collect();
    track.skipped_entries = skipped;
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_765_000_000_000;

    fn nmea_sentence(body: &str) -> String {
        let checksum = body.bytes().fold(0u8, |accumulator, byte| accumulator ^ byte);
        format!("${body}*{checksum:02X}")
    }

    #[test]
    fn checksums() {
        assert!(verify_nmea_checksum("$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47"));
        assert!(!verify_nmea_checksum("$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*48"));
        assert!(verify_nmea_checksum("$GPGGA,no,checksum"));
    }

    #[test]
    fn nmea_rmc_and_gga_merge_per_second() {
        let log = [
            nmea_sentence("GPRMC,123519,A,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W"),
            nmea_sentence("GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,"),
            nmea_sentence("GPRMC,123529,A,4807.538,N,01131.000,E,022.4,084.4,230394,003.1,W"),
            nmea_sentence("GPRMC,123539,V,4807.538,N,01131.000,E,022.4,084.4,230394,003.1,W"),
        ]
        .join("\r\n");
        let track = parse_gps_log(&log, Some("ft5dr_log.nmea"), None, true, NOW);
        assert_eq!(track.format, GpsLogFormat::Nmea0183);
        assert_eq!(track.points.len(), 2);
        assert_eq!(track.skipped_entries, 1);
        let first = &track.points[0];
        assert!((first.latitude - 48.1173).abs() < 1e-4);
        assert!((first.longitude - 11.516_666).abs() < 1e-4);
        assert_eq!(first.altitude_meters, Some(545.4));
        assert_eq!(first.accuracy_meters, Some(4.5));
        assert_eq!(first.recorded_at, Utc.with_ymd_and_hms(1994, 3, 23, 12, 35, 19).unwrap().timestamp_millis());
        assert_eq!(track.suggested_name, "ft5dr log");
    }

    #[test]
    fn aprs_uncompressed_compressed_and_callsign_filter() {
        let log = "\
2026-11-23T09:15:00Z JA1ABC-9>APRS,WIDE1-1:!3539.24N/13945.60E>/A=000328 hiking
2026-11-23T09:16:00Z JA1ABC-9>APRS,WIDE1-1:!3539.30N/13945.70E>
2026-11-23T09:16:30Z JA1XYZ>APRS:=/5L!!<*e7>{?!
";
        let track = parse_gps_log(log, None, None, true, NOW);
        assert_eq!(track.format, GpsLogFormat::Aprs);
        assert_eq!(track.callsigns, vec!["JA1ABC-9".to_string(), "JA1XYZ".to_string()]);
        assert_eq!(track.points.len(), 3);
        assert!((track.points[0].latitude - 35.654).abs() < 1e-3);
        assert!((track.points[0].altitude_meters.unwrap() - 99.97).abs() < 0.1);
        assert_eq!(track.points[0].recorded_at, parse_iso_timestamp("2026-11-23T09:15:00Z").unwrap());
        // Base-91 example from the APRS 1.01 specification: 49°30' N, 72°45' W.
        assert!((track.points[2].latitude - 49.5).abs() < 1e-3);
        assert!((track.points[2].longitude + 72.75).abs() < 1e-3);

        let filtered = parse_gps_log(log, None, Some("ja1abc-9"), true, NOW);
        assert_eq!(filtered.points.len(), 2);
        assert_eq!(filtered.suggested_name, "APRS Ham Radio Track (JA1ABC-9)");
    }

    #[test]
    fn aprs_mic_e() {
        // Destination S32UPT: latitude digits 3 3 2 5 0 4 = 33°25.04', `U` north, `P` adds 100° to the
        // longitude, `T` west. Information `(_f: 40−28+100 = 112°, 95−28−60 = 7', 102−28 = .74'.
        let log = "N0CALL>S32UPT:`(_fn\"Oj/]";
        let track = parse_gps_log(log, None, None, false, NOW);
        assert_eq!(track.points.len(), 1);
        assert!((track.points[0].latitude - 33.417_33).abs() < 1e-4);
        assert!((track.points[0].longitude + 112.129).abs() < 1e-3);
    }

    #[test]
    fn gpx_points_in_order_with_names() {
        let gpx = r#"<?xml version="1.0"?><gpx><trk><name>Mt Takao Loop</name><trkseg>
            <trkpt lat="35.6251" lon="139.2436"><ele>200.5</ele><time>2026-11-23T01:00:00Z</time><hdop>1.2</hdop></trkpt>
            <trkpt lat='35.6260' lon='139.2440'/>
            <trkpt lat="0" lon="0"></trkpt>
        </trkseg></trk><wpt lat="35.627" lon="139.245"><name>Peak</name></wpt></gpx>"#;
        let track = parse_gps_log(gpx, None, None, true, NOW);
        assert_eq!(track.format, GpsLogFormat::Gpx);
        assert_eq!(track.suggested_name, "Mt Takao Loop");
        assert_eq!(track.points.len(), 3);
        assert_eq!(track.skipped_entries, 1);
        assert_eq!(track.points[0].altitude_meters, Some(200.5));
        assert_eq!(track.points[0].accuracy_meters, Some(6.0));
        assert!((track.points[2].latitude - 35.627).abs() < 1e-9);
    }

    #[test]
    fn kml_gx_track_and_coordinates() {
        let kml = r#"<kml><Placemark><name>Ridge</name><gx:Track>
            <when>2026-11-23T01:00:00Z</when><when>2026-11-23T01:01:00Z</when>
            <gx:coord>139.24 35.62 210</gx:coord><gx:coord>139.25 35.63 220</gx:coord>
        </gx:Track></Placemark></kml>"#;
        let track = parse_gps_log(kml, None, None, true, NOW);
        assert_eq!(track.format, GpsLogFormat::Kml);
        assert_eq!(track.points.len(), 2);
        assert_eq!(track.points[1].altitude_meters, Some(220.0));
        assert_eq!(track.points[1].recorded_at, parse_iso_timestamp("2026-11-23T01:01:00Z").unwrap());

        let plain = "<kml><Placemark><LineString><coordinates>139.1,35.1,10 139.2,35.2,20</coordinates></LineString></Placemark></kml>";
        assert_eq!(parse_gps_log(plain, None, None, true, NOW).points.len(), 2);
    }

    #[test]
    fn csv_with_header_and_headerless() {
        let csv = "time,callsign,latitude,longitude,altitude\n2026-11-23 09:00:00,JA1ABC,35.60,139.70,12\n1763888460,JA1ABC,35.61,139.71,13\n";
        let track = parse_gps_log(csv, Some("anytone.csv"), None, true, NOW);
        assert_eq!(track.format, GpsLogFormat::Csv);
        assert_eq!(track.points.len(), 2);
        assert_eq!(track.callsigns, vec!["JA1ABC".to_string()]);
        assert_eq!(track.points[0].recorded_at, parse_iso_timestamp("2026-11-23T09:00:00Z").unwrap());
        assert_eq!(track.points[1].recorded_at, 1_763_888_460_000);

        let headerless = "35.60,139.70\n35.61,139.71\n";
        let headerless_track = parse_gps_log(headerless, None, None, true, NOW);
        assert_eq!(headerless_track.format, GpsLogFormat::Csv);
        assert_eq!(headerless_track.points.len(), 2);
    }

    #[test]
    fn duplicates_and_jumps() {
        let csv = "lat,lon\n35.6000000,139.7000000\n35.6000001,139.7000001\n35.70,139.70\n";
        let track = parse_gps_log(csv, None, None, true, NOW);
        assert_eq!(track.removed_duplicates, 1);
        assert_eq!(track.points.len(), 2);
        assert!(track.warnings.iter().any(|warning| warning.starts_with("Detected 1 large GPS jump (>500m)")));
    }

    #[test]
    fn unknown_format_warns() {
        let track = parse_gps_log("hello world", None, None, true, NOW);
        assert_eq!(track.format, GpsLogFormat::Unknown);
        assert!(track.points.is_empty());
        assert!(!track.warnings.is_empty());
    }

    #[test]
    fn iso_timestamps() {
        assert_eq!(parse_iso_timestamp("1970-01-01T00:00:01Z"), Some(1000));
        assert_eq!(parse_iso_timestamp("1970-01-01 00:00:02"), Some(2000));
        assert_eq!(parse_iso_timestamp("1970-01-01T09:00:00+09:00"), Some(0));
        assert_eq!(parse_iso_timestamp("1970-01-02"), Some(86_400_000));
        assert_eq!(parse_iso_timestamp("tomorrow"), None);
    }
}
