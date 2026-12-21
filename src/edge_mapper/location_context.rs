//! Where a capture or a track is: the country's language and region offline from the
//! coordinates (for `name:<lang>` tags with no network), and online a Nominatim reverse
//! geocode that names a track and guesses its activity and default `highway` / `surface`.
//!
//! Port of edge-mapper's `services/location_context_service.dart`.

use super::models::ActivityType;
use crate::osm::OSM_USER_AGENT;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const NOMINATIM_REVERSE_URL: &str = "https://nominatim.openstreetmap.org/reverse";
/// Nominatim's usage policy: at most one request per second.
const MIN_NOMINATIM_INTERVAL: Duration = Duration::from_millis(1100);

/// The local language of a position, from country bounding boxes (`en` elsewhere).
pub fn guess_country_language_offline(latitude: f64, longitude: f64) -> &'static str {
    let inside = |south: f64, north: f64, west: f64, east: f64| (south..=north).contains(&latitude) && (west..=east).contains(&longitude);
    if inside(24.0, 46.0, 122.0, 146.5) {
        "ja"
    } else if inside(33.0, 38.7, 124.5, 131.0) {
        "ko"
    } else if inside(18.0, 53.5, 73.5, 135.0) {
        "zh"
    } else if inside(41.3, 51.1, -5.2, 9.6) {
        "fr"
    } else if inside(47.2, 55.1, 5.8, 15.1) {
        "de"
    } else if inside(36.0, 43.8, -9.3, 4.3) {
        "es"
    } else if inside(36.6, 47.1, 6.6, 18.6) {
        "it"
    } else if inside(49.8, 60.9, -10.5, 1.8) {
        "en"
    } else if inside(5.6, 20.5, 97.3, 105.7) {
        "th"
    } else if inside(8.5, 23.4, 102.1, 109.5) {
        "vi"
    } else if inside(-33.8, 5.3, -74.0, -34.7) {
        "pt"
    } else {
        "en"
    }
}

/// The main language of an ISO 3166 country code.
pub fn language_for_country_code(country_code: &str) -> &'static str {
    match country_code.trim().to_lowercase().as_str() {
        "jp" => "ja",
        "fr" | "be" => "fr",
        "de" | "at" | "ch" => "de",
        "es" | "mx" | "ar" | "co" | "pe" | "cl" => "es",
        "it" => "it",
        "kr" => "ko",
        "cn" | "tw" | "hk" => "zh",
        "pt" | "br" => "pt",
        "nl" => "nl",
        "pl" => "pl",
        "ru" => "ru",
        "th" => "th",
        "vn" => "vi",
        "id" => "id",
        "sa" | "ae" | "eg" | "ma" => "ar",
        _ => "en",
    }
}

/// A readable country / region from the coordinates alone, when the box is known.
pub fn guess_region_offline(latitude: f64, longitude: f64) -> Option<&'static str> {
    if latitude.abs() < 0.0001 && longitude.abs() < 0.0001 {
        return None;
    }
    let inside = |south: f64, north: f64, west: f64, east: f64| (south..=north).contains(&latitude) && (west..=east).contains(&longitude);
    let regions: [(bool, &str); 14] = [
        (inside(33.0, 38.7, 124.5, 130.0), "South Korea"),
        (inside(24.0, 46.0, 122.0, 146.5), "Japan"),
        (inside(45.8, 47.85, 5.95, 10.5) && !(latitude < 46.15 && longitude < 7.0), "Switzerland"),
        (inside(46.3, 49.1, 9.5, 17.2), "Austria"),
        (inside(41.3, 51.1, -5.2, 9.6), "France"),
        (inside(47.2, 55.1, 5.8, 15.1), "Germany"),
        (inside(36.0, 43.8, -9.3, 4.3), "Spain"),
        (inside(36.6, 47.1, 6.6, 18.6), "Italy"),
        (inside(49.8, 60.9, -10.5, 1.8), "United Kingdom"),
        (inside(18.0, 53.5, 73.5, 135.0), "China"),
        (inside(5.6, 20.5, 97.3, 105.7), "Thailand"),
        (inside(8.5, 23.4, 102.1, 109.5), "Vietnam"),
        (inside(-33.8, 5.3, -74.0, -34.7), "Brazil"),
        (inside(24.5, 49.4, -125.0, -66.9), "United States"),
    ];
    regions.into_iter().find(|(is_inside, _)| *is_inside).map(|(_, name)| name)
}

/// What a reverse geocode says about a track's place.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LocationGuess {
    pub suggested_route_name: String,
    pub activity_type: ActivityType,
    pub highway: String,
    pub surface: String,
    pub country_code: String,
    pub country_language: String,
    pub location_context: String,
}

fn address_text(address: &JsonValue, keys: &[&str]) -> String {
    keys.iter()
        .filter_map(|key| address[*key].as_str())
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Read a Nominatim `jsonv2` reverse reply into a route name, activity and way defaults.
pub fn parse_nominatim_response(data: &JsonValue, latitude: f64, longitude: f64) -> LocationGuess {
    let category = data["category"].as_str().or_else(|| data["class"].as_str()).unwrap_or("").to_lowercase();
    let place_type = data["type"].as_str().unwrap_or("").to_lowercase();
    let name = data["name"].as_str().unwrap_or("").trim().to_string();
    let address = &data["address"];
    let country_code = address["country_code"].as_str().unwrap_or("").to_lowercase();
    let country_language = if country_code.is_empty() {
        guess_country_language_offline(latitude, longitude)
    } else {
        language_for_country_code(&country_code)
    };
    let park_name = address_text(address, &["leisure", "park"]);
    let road_name = address_text(address, &["road", "footway", "pedestrian", "path"]);
    let area_name = address_text(address, &["suburb", "neighbourhood", "city", "town", "village"]);
    let natural_name = address_text(address, &["natural", "peak", "mountain"]);
    let combined = format!("{category} {place_type} {name} {park_name} {road_name} {natural_name}").to_lowercase();

    let (activity_type, highway, surface, route_suffix) = if (category == "leisure"
        && matches!(place_type.as_str(), "park" | "garden" | "nature_reserve"))
        || !park_name.is_empty()
        || ["park", "parc", "garden", "公園"].iter().any(|word| combined.contains(word))
    {
        (ActivityType::ParkStroll, "footway", "compacted", "Park Stroll")
    } else if category == "natural"
        || matches!(place_type.as_str(), "peak" | "wood" | "forest" | "mountain")
        || ["mountain", "trail", "ridge", "山", "森"].iter().any(|word| combined.contains(word))
    {
        (ActivityType::Hiking, "path", "ground", "Trail Hike")
    } else if place_type == "cycleway" {
        (ActivityType::Cycling, "cycleway", "asphalt", "Bike Ride")
    } else if place_type == "steps" {
        (ActivityType::Stairway, "steps", "concrete", "Steps")
    } else if place_type == "track" {
        (ActivityType::SharedTrack, "track", "gravel", "Track Walk")
    } else if place_type == "path" || place_type == "bridleway" {
        (ActivityType::NatureWalk, "path", "dirt", "Nature Walk")
    } else if place_type == "pedestrian" {
        (ActivityType::UrbanWalk, "pedestrian", "paving_stones", "City Walk")
    } else {
        (ActivityType::UrbanWalk, "footway", "paved", "Walk")
    };

    let primary_place = [&park_name, &natural_name, &name, &road_name, &area_name]
        .into_iter()
        .find(|place| !place.is_empty())
        .cloned()
        .unwrap_or_else(|| "Local".into());
    let primary_lower = primary_place.to_lowercase();
    let suggested_route_name = if primary_lower.contains("park") || primary_lower.contains("trail") || primary_place.contains("公園") {
        format!("{primary_place} Walk")
    } else {
        format!("{primary_place} {route_suffix}")
    };
    let mut context_parts: Vec<String> = Vec::new();
    if primary_place != "Local" {
        context_parts.push(primary_place.clone());
    }
    if !area_name.is_empty() && area_name != primary_place {
        context_parts.push(area_name.clone());
    }
    if !country_code.is_empty() {
        context_parts.push(country_code.to_uppercase());
    }
    LocationGuess {
        suggested_route_name: suggested_route_name.trim().to_string(),
        activity_type,
        highway: highway.into(),
        surface: surface.into(),
        country_code,
        country_language: country_language.into(),
        location_context: context_parts.join(", "),
    }
}

fn last_nominatim_request() -> &'static Mutex<Option<Instant>> {
    static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);
    &LAST_REQUEST
}

/// Reverse-geocode a position with Nominatim (one request per second at most, TrailGraph's
/// user agent) and guess the track's name and activity.
pub async fn guess_from_coordinates_online(latitude: f64, longitude: f64) -> Result<LocationGuess, String> {
    if latitude.abs() < 0.0001 && longitude.abs() < 0.0001 {
        return Err("no GPS position".into());
    }
    let wait = {
        let mut last = last_nominatim_request().lock().map_err(|_| "Nominatim gate poisoned".to_string())?;
        let now = Instant::now();
        let next_allowed = last.map(|previous| previous + MIN_NOMINATIM_INTERVAL).unwrap_or(now);
        let wait = next_allowed.saturating_duration_since(now);
        *last = Some(now + wait);
        wait
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    let url = format!("{NOMINATIM_REVERSE_URL}?format=jsonv2&lat={latitude:.6}&lon={longitude:.6}&zoom=17&addressdetails=1");
    let client = crate::http_client::client_builder()?
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .user_agent(OSM_USER_AGENT)
        .build()
        .map_err(|error| format!("build HTTP client: {error}"))?;
    let response = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| format!("Nominatim: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("Nominatim answered HTTP {}", response.status()));
    }
    let data: JsonValue = response.json().await.map_err(|error| format!("Nominatim reply: {error}"))?;
    Ok(parse_nominatim_response(&data, latitude, longitude))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offline_language_and_region() {
        assert_eq!(guess_country_language_offline(35.68, 139.76), "ja");
        assert_eq!(guess_country_language_offline(48.85, 2.35), "fr");
        assert_eq!(guess_country_language_offline(40.7, -74.0), "en");
        assert_eq!(guess_region_offline(35.68, 139.76), Some("Japan"));
        assert_eq!(guess_region_offline(46.95, 7.45), Some("Switzerland"));
        assert_eq!(guess_region_offline(0.0, 0.0), None);
        assert_eq!(language_for_country_code("BR"), "pt");
    }

    #[test]
    fn park_reply_becomes_a_park_stroll() {
        let reply = json!({
            "category": "leisure", "type": "park", "name": "Yoyogi Park",
            "address": {"leisure": "Yoyogi Park", "suburb": "Shibuya", "country_code": "jp"}
        });
        let guess = parse_nominatim_response(&reply, 35.67, 139.69);
        assert_eq!(guess.activity_type, ActivityType::ParkStroll);
        assert_eq!(guess.suggested_route_name, "Yoyogi Park Walk");
        assert_eq!(guess.surface, "compacted");
        assert_eq!(guess.country_language, "ja");
        assert_eq!(guess.location_context, "Yoyogi Park, Shibuya, JP");
    }

    #[test]
    fn mountain_and_street_replies() {
        let mountain = json!({"category": "natural", "type": "peak", "name": "Mont Blanc", "address": {"country_code": "fr"}});
        let guess = parse_nominatim_response(&mountain, 45.83, 6.86);
        assert_eq!(guess.activity_type, ActivityType::Hiking);
        assert_eq!(guess.suggested_route_name, "Mont Blanc Trail Hike");
        let street = json!({"category": "highway", "type": "residential", "address": {"road": "Rue Oberkampf", "city": "Paris"}});
        let street_guess = parse_nominatim_response(&street, 48.86, 2.37);
        assert_eq!(street_guess.activity_type, ActivityType::UrbanWalk);
        assert_eq!(street_guess.suggested_route_name, "Rue Oberkampf Walk");
        assert_eq!(street_guess.country_language, "fr");
    }
}
