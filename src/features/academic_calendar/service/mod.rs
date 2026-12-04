//! IO for the academic calendar: Supabase reads, the on-disk cache, the
//! selected track preference and personal date notes. No date logic here.

pub mod cache;
pub mod dto;
pub mod notes;
pub mod prefs;
pub mod supabase;

use super::logic::parse::ParseError;
use super::model::{AcademicCalendar, CalendarTrack, Revision, TrackId};
use supabase::SupabaseClient;

/// Errors surfaced to the calendar state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarError {
    /// Network unreachable / Supabase down; cached data stays visible.
    Offline,
    /// Non-2xx from PostgREST (status, short body).
    Http(u16, String),
    /// Payload failed validation; the cache is left untouched.
    Parse(ParseError),
    /// Supabase URL / anon key missing from the build.
    NotConfigured,
    /// Local read/write failed.
    Storage(String),
}

/// Facade the state layer talks to. Cheap to clone.
#[derive(Clone)]
pub struct CalendarService {
    client: SupabaseClient,
}

impl CalendarService {
    /// Builds the service from the compiled-in Supabase config.
    pub fn new() -> Result<Self, CalendarError> {
        let config =
            supabase::SupabaseConfig::from_build_env().ok_or(CalendarError::NotConfigured)?;
        Ok(Self {
            client: SupabaseClient::new(config),
        })
    }

    /// Cached calendar for `track`, if any (sync, used for first paint and
    /// by other features' services).
    pub fn cached(&self, track: &TrackId) -> Option<AcademicCalendar> {
        cache::load_bundle(track).and_then(from_cache)
    }

    /// Selectable tracks (network, falls back to the cached list).
    pub async fn tracks(&self) -> Result<Vec<CalendarTrack>, CalendarError> {
        let rows = match self.client.fetch_tracks().await {
            Ok(rows) => {
                // Keep a copy for offline use; a failed save isn't fatal.
                if let Err(e) = cache::save_tracks(&rows) {
                    log::warn!("calendar: could not save track list: {e:?}");
                }
                rows
            }
            Err(CalendarError::Offline) => {
                let saved = cache::load_tracks();
                if saved.is_empty() {
                    return Err(CalendarError::Offline);
                }
                saved
            }
            Err(e) => return Err(e),
        };
        parse_tracks(&rows)
    }

    /// Re-downloads `track` only when the server revision differs from
    /// `known` (or `force`). `Ok(None)` = unchanged. On success the new
    /// snapshot is written to the cache before being returned.
    pub async fn refresh(
        &self,
        track: &CalendarTrack,
        known: Option<&Revision>,
        force: bool,
    ) -> Result<Option<AcademicCalendar>, CalendarError> {
        // Cheap check first: a ~60-byte revision instead of the whole calendar.
        if let (Some(known), false) = (known, force) {
            let server = self.client.fetch_revision(&track.id).await?;
            if server.revision == known.0 {
                return Ok(None);
            }
        }
        let dto = self.client.fetch_bundle(&track.id).await?;
        let fetched_at = chrono::Utc::now().timestamp();
        // Validate before saving: a broken publish never replaces a good cache.
        let calendar = super::logic::parse::bundle(track.clone(), dto.clone(), fetched_at)
            .map_err(CalendarError::Parse)?;
        let entry = cache::CachedBundle {
            fetched_at,
            track: track_to_dto(track),
            bundle: dto,
        };
        if let Err(e) = cache::save_bundle(&entry) {
            // Still show the fresh calendar; it'll be saved on the next refresh.
            log::warn!("calendar: could not save {}: {e:?}", track.id.0);
        }
        Ok(Some(calendar))
    }
}

/// The reverse of `parse::track`, for the cache file.
fn track_to_dto(track: &CalendarTrack) -> dto::TrackDto {
    dto::TrackDto {
        id: track.id.0.clone(),
        campus: match track.campus {
            super::model::Campus::Thanjavur => "thanjavur",
            super::model::Campus::Kumbakonam => "kumbakonam",
        }
        .to_string(),
        label: track.label.clone(),
        audience: track.audience.clone(),
        first_year: track.first_year,
        sort_order: track.sort_order,
    }
}

/// Rows -> tracks; one bad row rejects the list (like `parse::bundle`).
fn parse_tracks(rows: &[dto::TrackDto]) -> Result<Vec<CalendarTrack>, CalendarError> {
    rows.iter()
        .map(|row| super::logic::parse::track(row).map_err(CalendarError::Parse))
        .collect()
}

/// A saved bundle -> calendar. `None` if it no longer passes validation
/// (e.g. saved by an older app version), so the next refresh replaces it.
fn from_cache(entry: cache::CachedBundle) -> Option<AcademicCalendar> {
    let track = super::logic::parse::track(&entry.track).ok()?;
    super::logic::parse::bundle(track, entry.bundle, entry.fetched_at).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_bundle_becomes_a_calendar() {
        let entry = cache::tests::entry("btech", "r1");
        let cal = from_cache(entry).unwrap();
        assert_eq!(cal.track.id, TrackId("btech".into()));
        assert_eq!(cal.revision, Revision("r1".into()));
        assert_eq!(cal.fetched_at, 1_700_000_000);
        assert_eq!(cal.days.len(), 1);
    }

    #[test]
    fn track_to_dto_round_trips() {
        for campus in ["thanjavur", "kumbakonam"] {
            let mut row = cache::tests::entry("btech", "r1").track;
            row.campus = campus.into();
            let track = super::super::logic::parse::track(&row).unwrap();
            let back = track_to_dto(&track);
            assert_eq!(super::super::logic::parse::track(&back).unwrap(), track);
        }
    }

    /// Live (network, writes the real calendar cache like the app does):
    /// `cargo test refresh_live -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn refresh_live() {
        let Ok(service) = CalendarService::new() else {
            return;
        };
        let btech = service
            .tracks()
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.id.0 == "btech")
            .unwrap();
        let first = service.refresh(&btech, None, false).await.unwrap().unwrap();
        // Same revision again: nothing is downloaded.
        let again = service
            .refresh(&btech, Some(&first.revision), false)
            .await
            .unwrap();
        assert!(again.is_none());
        // force downloads anyway.
        assert!(service
            .refresh(&btech, Some(&first.revision), true)
            .await
            .unwrap()
            .is_some());
        // And the saved copy now opens instantly.
        let t = std::time::Instant::now();
        let cached = service.cached(&btech.id).unwrap();
        println!(
            "cached() took {:?} for {} days",
            t.elapsed(),
            cached.days.len()
        );
        assert_eq!(cached.revision, first.revision);
    }

    #[test]
    fn track_rows_parse_all_or_nothing() {
        let good = cache::tests::entry("btech", "r1").track;
        let mut bad = cache::tests::entry("mba", "r1").track;
        assert_eq!(parse_tracks(&[good.clone()]).unwrap().len(), 1);
        bad.campus = "chennai".into();
        assert!(matches!(
            parse_tracks(&[good, bad]),
            Err(CalendarError::Parse(_))
        ));
    }

    #[test]
    fn a_saved_bundle_that_fails_validation_is_ignored() {
        let mut entry = cache::tests::entry("btech", "r1");
        entry.bundle.days[0].kind = "party".into();
        assert!(from_cache(entry).is_none());
    }
}
