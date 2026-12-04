//! On-disk cache in the app data dir:
//! `academic_calendar/tracks.json` and `academic_calendar/<track_id>.json`
//! (`{ fetched_at, track, bundle }`). Atomic writes (temp + rename).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::dto::{BundleDto, TrackDto};
use super::CalendarError;
use crate::features::academic_calendar::model::TrackId;
use crate::ui::theme::prefs::data_dir;

/// Cached bundle for a track plus its fetch time (unix seconds).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedBundle {
    pub fetched_at: i64,
    pub track: TrackDto,
    pub bundle: BundleDto,
}

/// Reads a track's cached bundle; `None` if missing or unreadable.
pub fn load_bundle(track: &TrackId) -> Option<CachedBundle> {
    load_bundle_in(&cache_dir()?, track)
}

fn load_bundle_in(dir: &Path, track: &TrackId) -> Option<CachedBundle> {
    let bytes = std::fs::read(bundle_path(dir, track)?).ok()?;
    let entry: CachedBundle = serde_json::from_slice(&bytes).ok()?;
    // A file renamed by hand must not pass as another track's calendar.
    (entry.track.id == track.0).then_some(entry)
}

/// Writes a track's bundle atomically.
pub fn save_bundle(entry: &CachedBundle) -> Result<(), CalendarError> {
    let dir = cache_dir().ok_or_else(|| CalendarError::Storage("no app data folder".into()))?;
    save_bundle_in(&dir, entry)
}

/// `<app data>/academic_calendar`.
fn cache_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("academic_calendar"))
}

/// `<dir>/<track id>.json`. Track ids are short slugs ("btech-1"); anything
/// else is refused so an id can never point outside the cache folder.
fn bundle_path(dir: &Path, track: &TrackId) -> Option<PathBuf> {
    let id = track.0.as_str();
    let safe = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    safe.then(|| dir.join(format!("{id}.json")))
}

fn save_bundle_in(dir: &Path, entry: &CachedBundle) -> Result<(), CalendarError> {
    let path = bundle_path(dir, &TrackId(entry.track.id.clone()))
        .ok_or_else(|| CalendarError::Storage(format!("bad track id {:?}", entry.track.id)))?;
    let json = serde_json::to_vec(entry).map_err(|e| CalendarError::Storage(e.to_string()))?;
    write_atomic(dir, &path, &json)
}

/// Cached track list (picker works offline).
pub fn load_tracks() -> Vec<TrackDto> {
    cache_dir()
        .map(|dir| load_tracks_in(&dir))
        .unwrap_or_default()
}

fn load_tracks_in(dir: &Path) -> Vec<TrackDto> {
    std::fs::read(dir.join("tracks.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Saves the track list.
pub fn save_tracks(tracks: &[TrackDto]) -> Result<(), CalendarError> {
    let dir = cache_dir().ok_or_else(|| CalendarError::Storage("no app data folder".into()))?;
    save_tracks_in(&dir, tracks)
}

fn save_tracks_in(dir: &Path, tracks: &[TrackDto]) -> Result<(), CalendarError> {
    let json = serde_json::to_vec(tracks).map_err(|e| CalendarError::Storage(e.to_string()))?;
    write_atomic(dir, &dir.join("tracks.json"), &json)
}

/// Creates `dir`, writes `path` via a temp file and renames it into place:
/// a crash mid-write leaves the previous file intact, never a half-written one.
fn write_atomic(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), CalendarError> {
    let storage = |e: std::io::Error| CalendarError::Storage(e.to_string());
    std::fs::create_dir_all(dir).map_err(storage)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(storage)?;
    std::fs::rename(&tmp, path).map_err(storage)
}

/// Deletes every cached bundle except `keep` (after switching track).
pub fn prune(keep: &TrackId) -> Result<(), CalendarError> {
    todo!()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::features::academic_calendar::service::dto::DayDto;

    /// A fresh, empty folder under the system temp dir (never the app's data).
    pub fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "opennet-test-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    pub fn entry(id: &str, revision: &str) -> CachedBundle {
        CachedBundle {
            fetched_at: 1_700_000_000,
            track: TrackDto {
                id: id.into(),
                campus: "thanjavur".into(),
                label: "B.Tech".into(),
                audience: "Engineering & Technology".into(),
                first_year: false,
                sort_order: 10,
            },
            bundle: BundleDto {
                revision: revision.into(),
                days: vec![DayDto {
                    date: "2026-08-10".into(),
                    kind: "no_classes".into(),
                    follows_weekday: None,
                    instructional_day_no: None,
                    label: Some("CIA I".into()),
                }],
                events: vec![],
                semesters: vec![],
            },
        }
    }

    #[test]
    fn save_writes_one_json_file_per_track_and_no_temp_file() {
        let dir = temp_dir("save");
        save_bundle_in(&dir, &entry("btech", "r1")).unwrap();
        let text = std::fs::read_to_string(dir.join("btech.json")).unwrap();
        assert!(text.contains("\"revision\":\"r1\""));
        assert!(text.contains("CIA I"));
        assert!(!dir.join("btech.json.tmp").exists());
        // Saving again replaces the file.
        save_bundle_in(&dir, &entry("btech", "r2")).unwrap();
        let text = std::fs::read_to_string(dir.join("btech.json")).unwrap();
        assert!(text.contains("\"revision\":\"r2\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_reads_back_what_save_wrote() {
        let dir = temp_dir("load");
        save_bundle_in(&dir, &entry("btech", "r7")).unwrap();
        let back = load_bundle_in(&dir, &TrackId("btech".into())).unwrap();
        assert_eq!(back.bundle.revision, "r7");
        assert_eq!(back.track.id, "btech");
        assert_eq!(back.bundle.days[0].label.as_deref(), Some("CIA I"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_is_none_when_missing_corrupt_or_mislabelled() {
        let dir = temp_dir("load-bad");
        let btech = TrackId("btech".into());
        assert!(load_bundle_in(&dir, &btech).is_none()); // nothing saved yet
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("btech.json"), b"{ not json").unwrap();
        assert!(load_bundle_in(&dir, &btech).is_none()); // corrupt
        save_bundle_in(&dir, &entry("mba", "r1")).unwrap();
        std::fs::rename(dir.join("mba.json"), dir.join("btech.json")).unwrap();
        assert!(load_bundle_in(&dir, &btech).is_none()); // another track's file
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tracks_writes_the_list() {
        let dir = temp_dir("tracks-save");
        let list = vec![entry("btech", "r1").track, entry("mba", "r1").track];
        save_tracks_in(&dir, &list).unwrap();
        let text = std::fs::read_to_string(dir.join("tracks.json")).unwrap();
        assert!(text.contains("\"btech\"") && text.contains("\"mba\""));
        assert!(!dir.join("tracks.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_tracks_reads_back_the_list_or_nothing() {
        let dir = temp_dir("tracks-load");
        assert!(load_tracks_in(&dir).is_empty()); // nothing saved
        let list = vec![entry("btech", "r1").track, entry("mba", "r1").track];
        save_tracks_in(&dir, &list).unwrap();
        let ids: Vec<String> = load_tracks_in(&dir).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["btech", "mba"]);
        std::fs::write(dir.join("tracks.json"), b"oops").unwrap();
        assert!(load_tracks_in(&dir).is_empty()); // corrupt
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsafe_track_ids_are_refused() {
        let dir = temp_dir("unsafe");
        for bad in ["", "../evil", "a/b", "BTECH", "b tech"] {
            assert!(
                matches!(
                    save_bundle_in(&dir, &entry(bad, "r1")),
                    Err(CalendarError::Storage(_))
                ),
                "{bad}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
