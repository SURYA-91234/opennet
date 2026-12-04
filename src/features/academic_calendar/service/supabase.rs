//! Minimal read-only PostgREST client (anon key, RLS select-only).
//! Requires an HTTP client crate (see doc: wiring); kept behind this file.

use super::dto::{BundleDto, RevisionDto, TrackDto};
use super::CalendarError;
use crate::core::supabase::http;
use crate::features::academic_calendar::logic::parse::ParseError;
use crate::features::academic_calendar::model::TrackId;

/// Supabase project URL + anon key, injected at build time
/// (`option_env!("SUPABASE_URL")`, `option_env!("SUPABASE_ANON_KEY")`).
#[derive(Clone, Debug)]
pub struct SupabaseConfig {
    pub url: String,
    pub anon_key: String,
}

impl SupabaseConfig {
    /// Reads the compiled-in config; `None` when either value is missing.
    pub fn from_build_env() -> Option<Self> {
        // One reader for the whole app (src/core/supabase.rs); copy its values.
        let core = crate::core::supabase::SupabaseConfig::from_build_env()?;
        Some(Self {
            url: core.url,
            anon_key: core.anon_key,
        })
    }
}

/// Thin HTTP wrapper; sends `apikey` + `Authorization: Bearer <anon>` over the
/// shared client (`core::supabase::http`, 15 s timeout). It does not call
/// `report_network` itself: that needs the Dioxus runtime, so the caller in the
/// component tree reports `CalendarError::Offline`.
#[derive(Clone)]
pub struct SupabaseClient {
    config: SupabaseConfig,
}

impl SupabaseClient {
    /// Wraps a config.
    pub fn new(config: SupabaseConfig) -> Self {
        Self { config }
    }

    /// `GET /rest/v1/calendars?select=...&active=is.true&order=sort_order`.
    pub async fn fetch_tracks(&self) -> Result<Vec<TrackDto>, CalendarError> {
        let response = self
            .get("calendars")
            .query(&[
                ("select", "id,campus,label,audience,first_year,sort_order"),
                ("active", "is.true"),
                ("order", "sort_order"),
            ])
            .send()
            .await
            .map_err(|_| CalendarError::Offline)?;
        decode(response).await
    }

    /// `GET /rest/v1/calendar_revisions?calendar_id=eq.<id>` (one tiny row).
    pub async fn fetch_revision(&self, track: &TrackId) -> Result<RevisionDto, CalendarError> {
        let response = self
            .get("calendar_revisions")
            .query(&[
                ("select", "calendar_id,revision".to_string()),
                ("calendar_id", format!("eq.{}", track.0)),
            ])
            .send()
            .await
            .map_err(|_| CalendarError::Offline)?;
        // PostgREST answers a filter with a list: zero or one row here.
        let rows: Vec<RevisionDto> = decode(response).await?;
        rows.into_iter()
            .next()
            .ok_or_else(|| CalendarError::Http(404, format!("no calendar {:?}", track.0)))
    }

    /// `GET <url>/rest/v1/<table>` with the anon key headers.
    fn get(&self, table: &str) -> reqwest::RequestBuilder {
        http()
            .get(format!("{}/rest/v1/{table}", self.config.url))
            .header("apikey", &self.config.anon_key)
            .bearer_auth(&self.config.anon_key)
    }

    /// `POST /rest/v1/rpc/calendar_bundle {"p_calendar_id": id}`: days,
    /// events and semesters read in one transaction (consistent snapshot).
    pub async fn fetch_bundle(&self, track: &TrackId) -> Result<BundleDto, CalendarError> {
        let response = http()
            .post(format!("{}/rest/v1/rpc/calendar_bundle", self.config.url))
            .header("apikey", &self.config.anon_key)
            .bearer_auth(&self.config.anon_key)
            .json(&serde_json::json!({ "p_calendar_id": track.0 }))
            .send()
            .await
            .map_err(|_| CalendarError::Offline)?;
        decode(response).await
    }
}

/// Non-2xx -> `Http(status, first 200 chars of the body)`; a body that isn't
/// the expected JSON shape -> `Parse` (the cache is left as it was).
async fn decode<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, CalendarError> {
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let short: String = body.chars().take(200).collect();
        return Err(CalendarError::Http(status.as_u16(), short));
    }
    response.json::<T>().await.map_err(|e| {
        CalendarError::Parse(ParseError::Inconsistent(format!("unexpected JSON: {e}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_config_matches_the_shared_one() {
        // Local builds get both values from .cargo/config.toml; CI may not.
        let ours = SupabaseConfig::from_build_env();
        let core = crate::core::supabase::SupabaseConfig::from_build_env();
        assert_eq!(ours.is_some(), core.is_some());
        if let (Some(a), Some(b)) = (ours, core) {
            assert_eq!(a.url, b.url);
            assert!(!a.url.ends_with('/'));
            assert_eq!(a.anon_key, b.anon_key);
        }
    }

    /// Live check (network): `cargo test fetch_tracks_live -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn fetch_tracks_live() {
        let Some(config) = SupabaseConfig::from_build_env() else {
            return;
        };
        let tracks = SupabaseClient::new(config).fetch_tracks().await.unwrap();
        // Every track parses, and every id track_for_program can return exists.
        for t in &tracks {
            crate::features::academic_calendar::logic::parse::track(t).unwrap();
        }
        let ids: Vec<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
        for id in [
            "btech", "btech-1", "mba", "sci-com", "bed-1", "bed-2-3", "bed-4", "law-1", "law-2-5",
        ] {
            assert!(ids.contains(&id), "missing track {id}");
        }
        println!("tracks: {ids:?}");
    }

    /// Live check (network): `cargo test fetch_revision_live -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn fetch_revision_live() {
        let Some(config) = SupabaseConfig::from_build_env() else {
            return;
        };
        let client = SupabaseClient::new(config);
        let rev = client
            .fetch_revision(&TrackId("btech".into()))
            .await
            .unwrap();
        assert_eq!(rev.calendar_id, "btech");
        assert!(!rev.revision.is_empty());
        // It must equal the revision inside the full bundle (same snapshot).
        let bundle = client.fetch_bundle(&TrackId("btech".into())).await.unwrap();
        assert_eq!(rev.revision, bundle.revision);
        // An unknown calendar is a clear error, not an empty success.
        assert!(matches!(
            client
                .fetch_revision(&TrackId("no-such-track".into()))
                .await,
            Err(CalendarError::Http(404, _))
        ));
        println!("btech revision {}", rev.revision);
    }

    /// Live check against the real project (network). Run by hand:
    /// `cargo test fetch_bundle_live -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn fetch_bundle_live() {
        let Some(config) = SupabaseConfig::from_build_env() else {
            return; // build without Supabase: nothing to check
        };
        let client = SupabaseClient::new(config);
        let dto = client.fetch_bundle(&TrackId("btech".into())).await.unwrap();
        assert!(!dto.days.is_empty());
        assert!(!dto.semesters.is_empty());
        let cal = crate::features::academic_calendar::logic::parse::bundle(
            crate::features::academic_calendar::logic::parse::track(&TrackDto {
                id: "btech".into(),
                campus: "thanjavur".into(),
                label: "B.Tech".into(),
                audience: "Engineering & Technology".into(),
                first_year: false,
                sort_order: 10,
            })
            .unwrap(),
            dto,
            0,
        )
        .expect("live calendar passes validation");
        println!(
            "days {}, events {}, semesters {:?}",
            cal.days.len(),
            cal.events.len(),
            cal.semesters
                .iter()
                .map(|s| (s.term, s.instruction))
                .collect::<Vec<_>>()
        );
    }
}
