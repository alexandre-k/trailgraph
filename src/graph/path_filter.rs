//! Smart Search path filter: which path edges a map shows and routes over.
//!
//! The web client turns a search ("beginner ski paths") or a keyword chip into
//! `{"difficulty": ["beginner"], "path_type": ["ski_run"], "step_free": false}`, sent as the
//! `path_filter` query parameter of `GET /api/route` (JSON text) and as `$path_filter` of
//! `CALL trailgraph.route_from_gps(...)`. Values of one field are alternatives, fields combine
//! with AND. Connectors (`SNAPPED_TO`, `poi_snap` edges) always pass, so POIs stay reachable.
//! Lifts carry the placeholder grade `easy`: a grade term never matches a lift unless `lift`
//! is one of the requested path types ("beginner runs and lifts").

use serde_json::Value as JsonValue;

use super::proximity::path_type_for;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathFilter {
    /// Canonical grades: `beginner`, `intermediate`, `expert`.
    pub difficulties: Vec<String>,
    /// `path_type` values: `ski_run`, `lift`, `hiking_trail`, `walkway`, `road`, `exit`.
    pub path_types: Vec<String>,
    pub step_free_only: bool,
}

/// Grade synonyms stored on edges (`easy` / `moderate` / `hard` on walkways and trails).
pub fn canonical_difficulty(difficulty: &str) -> Option<&'static str> {
    match difficulty.trim().to_ascii_lowercase().as_str() {
        "beginner" | "easy" | "green" => Some("beginner"),
        "intermediate" | "moderate" | "red" | "blue" => Some("intermediate"),
        "expert" | "hard" | "advanced" | "black" => Some("expert"),
        _ => None,
    }
}

impl PathFilter {
    /// Parse the wire object; `None` for a missing, empty or malformed filter.
    pub fn from_json(value: &JsonValue) -> Option<Self> {
        let object = value.as_object()?;
        let strings = |key: &str| -> Vec<String> {
            match object.get(key) {
                Some(JsonValue::Array(items)) => items
                    .iter()
                    .filter_map(JsonValue::as_str)
                    .map(|item| item.trim().to_ascii_lowercase())
                    .filter(|item| !item.is_empty())
                    .collect(),
                Some(JsonValue::String(item)) if !item.trim().is_empty() => vec![item.trim().to_ascii_lowercase()],
                _ => Vec::new(),
            }
        };
        let mut difficulties: Vec<String> = strings("difficulty")
            .iter()
            .filter_map(|difficulty| canonical_difficulty(difficulty))
            .map(str::to_string)
            .collect();
        difficulties.dedup();
        let path_types = strings("path_type");
        let step_free_only = object.get("step_free").and_then(JsonValue::as_bool).unwrap_or(false);
        let filter = PathFilter { difficulties, path_types, step_free_only };
        (!filter.is_empty()).then_some(filter)
    }

    /// Parse the JSON text of a query parameter.
    pub fn from_json_text(text: &str) -> Option<Self> {
        serde_json::from_str::<JsonValue>(text).ok().as_ref().and_then(Self::from_json)
    }

    pub fn is_empty(&self) -> bool {
        self.difficulties.is_empty() && self.path_types.is_empty() && !self.step_free_only
    }

    /// Whether an edge (`type(r)`, `r.kind`, `r.path_type` if stored, `r.difficulty`,
    /// `r.step_free`) is kept.
    pub fn matches(
        &self,
        relationship_type: &str,
        kind: &str,
        stored_path_type: Option<&str>,
        difficulty: &str,
        step_free: Option<bool>,
    ) -> bool {
        if relationship_type == "SNAPPED_TO" || kind == "poi_snap" {
            return true;
        }
        let path_type = stored_path_type
            .filter(|path_type| !path_type.is_empty())
            .unwrap_or_else(|| path_type_for(relationship_type, kind));
        if !self.path_types.is_empty() && !self.path_types.iter().any(|wanted| wanted == path_type) {
            return false;
        }
        if self.step_free_only && step_free == Some(false) {
            return false;
        }
        if !self.difficulties.is_empty() {
            if path_type == "lift" {
                return self.path_types.iter().any(|wanted| wanted == "lift");
            }
            let grade = canonical_difficulty(difficulty).unwrap_or("beginner");
            if !self.difficulties.iter().any(|wanted| wanted == grade) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn grades_path_types_and_connectors() {
        let filter = PathFilter::from_json(&json!({"difficulty": ["beginner"], "path_type": []})).unwrap();
        assert!(filter.matches("SKI_RUN", "ski_run", Some("ski_run"), "beginner", Some(false)));
        assert!(!filter.matches("SKI_RUN", "ski_run", Some("ski_run"), "expert", Some(false)));
        // Walkway grades: easy is beginner.
        assert!(filter.matches("PATH_TO", "road", None, "easy", Some(true)));
        // Lifts are ungraded unless asked for.
        assert!(!filter.matches("LIFT_TO", "lift", Some("lift"), "easy", Some(false)));
        assert!(filter.matches("SNAPPED_TO", "poi_snap", None, "easy", None));

        let runs_and_lifts =
            PathFilter::from_json(&json!({"difficulty": ["green"], "path_type": ["ski_run", "lift"]})).unwrap();
        assert_eq!(runs_and_lifts.difficulties, vec!["beginner".to_string()]);
        assert!(runs_and_lifts.matches("LIFT_TO", "lift", None, "easy", Some(false)));
        assert!(!runs_and_lifts.matches("PATH_TO", "road", None, "easy", Some(true)));

        let step_free = PathFilter::from_json_text(r#"{"step_free": true}"#).unwrap();
        assert!(!step_free.matches("PATH_TO", "trail", None, "moderate", Some(false)));
        assert!(PathFilter::from_json(&json!({"difficulty": ["unknown"]})).is_none());
        assert!(PathFilter::from_json_text("not json").is_none());
    }
}
