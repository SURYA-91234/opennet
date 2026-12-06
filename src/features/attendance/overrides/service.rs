//! On-device persistence for overrides, in sastrakit's own per-account table
//! `user_attendance_overrides` (one row per date + hour, survives re-syncs,
//! deleted together with the student's data). The reason tags list is a
//! per-account setting. One account's marks never show up in another's.

use std::collections::BTreeMap;

use sastrakit::{AttendanceOverride, NewAttendanceOverride, Sastrakit};

use super::model::{AbsenceReason, HourKey, ManualAbsent, OdMark, OriginalStatus, OverrideStore};
use crate::features::attendance::model::{HourStatus, LocalDate, PeriodNo};

/// Row `status` values (the app's vocabulary in sastrakit's table).
const OD_ON_ABSENT: &str = "od";
const OD_ON_EMPTY: &str = "od-unposted"; // placed before the portal posted the hour
const MANUAL_ABSENT: &str = "absent";
const REASON_ONLY: &str = "reason"; // a reason on a portal absent, no override
/// Reason notes: "tag:Sick" or free text.
const TAG_PREFIX: &str = "tag:";
/// Settings key for the user's reason tags.
const KEY_TAGS: &str = "attendance.reason_tags";

/// Tags offered in the absence-reason sheet until the user edits them.
pub const DEFAULT_TAGS: [&str; 5] = ["Sick", "Event", "Club", "Travel", "Hospital"];

/// Loads overrides; unreadable data or no account -> empty store (never panics).
pub fn load(kit: &Sastrakit) -> OverrideStore {
    let Some(student) = kit.student_id() else {
        return store_from_rows(&[], None);
    };
    let rows = kit
        .store()
        .attendance_overrides(student)
        .unwrap_or_else(|e| {
            log::warn!("attendance: cannot read overrides: {e}");
            Vec::new()
        });
    let tags = kit.store().setting(student, KEY_TAGS).ok().flatten();
    store_from_rows(&rows, tags.as_deref())
}

/// Saves overrides (only rows that changed); returns Err so the UI can roll
/// back the optimistic change.
pub fn save(kit: &Sastrakit, store: &OverrideStore) -> Result<(), String> {
    let student = kit.student_id().ok_or("not signed in")?;
    let db = kit.store();
    let existing = db
        .attendance_overrides(student)
        .map_err(|e| e.to_string())?;
    let wanted: BTreeMap<_, _> = rows_from_store(store)
        .into_iter()
        .map(|r| ((r.log_date, r.period_no), r))
        .collect();
    for row in &existing {
        match wanted.get(&(row.log_date, row.period_no)) {
            None => {
                db.delete_attendance_override(student, row.id)
                    .map_err(|e| e.to_string())?;
            }
            Some(w) if w.status == row.status && w.note == row.note => {}
            Some(w) => {
                db.set_attendance_override(student, w)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    for (slot, w) in &wanted {
        if !existing.iter().any(|r| (r.log_date, r.period_no) == *slot) {
            db.set_attendance_override(student, w)
                .map_err(|e| e.to_string())?;
        }
    }
    let tags = serde_json::to_string(&store.reason_tags).map_err(|e| e.to_string())?;
    db.set_setting(student, KEY_TAGS, &tags)
        .map_err(|e| e.to_string())
}

/// Wipes everything for the signed-in account (Settings -> clear attendance overrides).
pub fn clear(kit: &Sastrakit) -> Result<(), String> {
    let student = kit.student_id().ok_or("not signed in")?;
    let db = kit.store();
    for row in db
        .attendance_overrides(student)
        .map_err(|e| e.to_string())?
    {
        db.delete_attendance_override(student, row.id)
            .map_err(|e| e.to_string())?;
    }
    db.remove_setting(student, KEY_TAGS)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn to_naive(d: LocalDate) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(d.year, u32::from(d.month), u32::from(d.day))
}

fn from_naive(d: chrono::NaiveDate) -> LocalDate {
    use chrono::Datelike;
    LocalDate {
        year: d.year(),
        month: d.month() as u8,
        day: d.day() as u8,
    }
}

fn reason_note(r: &AbsenceReason) -> String {
    match r {
        AbsenceReason::Tag(t) => format!("{TAG_PREFIX}{t}"),
        AbsenceReason::Custom(t) => t.clone(),
    }
}

fn reason_from_note(note: &str) -> Option<AbsenceReason> {
    let note = note.trim();
    match note.strip_prefix(TAG_PREFIX) {
        Some(tag) if !tag.trim().is_empty() => Some(AbsenceReason::Tag(tag.trim().into())),
        Some(_) => None,
        None if note.is_empty() => None,
        None => Some(AbsenceReason::Custom(note.into())),
    }
}

/// Store -> one row per hour (OD and manual absent never share an hour;
/// a reason rides on the same row as the note).
pub fn rows_from_store(store: &OverrideStore) -> Vec<NewAttendanceOverride> {
    let mut rows: BTreeMap<HourKey, NewAttendanceOverride> = BTreeMap::new();
    fn put(rows: &mut BTreeMap<HourKey, NewAttendanceOverride>, key: HourKey, status: &str) {
        if let Some(log_date) = to_naive(key.date) {
            rows.insert(
                key,
                NewAttendanceOverride {
                    log_date,
                    period_no: key.period.0,
                    course_code: None,
                    status: status.into(),
                    note: None,
                },
            );
        }
    }
    for m in &store.od {
        let status = if m.original.0 == HourStatus::NotScheduled {
            OD_ON_EMPTY
        } else {
            OD_ON_ABSENT
        };
        put(&mut rows, m.key, status);
    }
    for m in &store.manual_absent {
        put(&mut rows, m.key, MANUAL_ABSENT);
    }
    for (key, reason) in &store.reasons {
        if !rows.contains_key(key) {
            put(&mut rows, *key, REASON_ONLY);
        }
        if let Some(row) = rows.get_mut(key) {
            row.note = Some(reason_note(reason));
        }
    }
    rows.into_values().collect()
}

/// Rows -> store. Unknown statuses are skipped, not fatal.
pub fn store_from_rows(rows: &[AttendanceOverride], tags: Option<&str>) -> OverrideStore {
    let mut store = OverrideStore {
        reason_tags: tags
            .and_then(|t| serde_json::from_str::<Vec<String>>(t).ok())
            .unwrap_or_else(|| DEFAULT_TAGS.iter().map(|t| t.to_string()).collect()),
        ..OverrideStore::default()
    };
    for row in rows {
        if row.period_no == 0 {
            continue;
        }
        let key = HourKey {
            date: from_naive(row.log_date),
            period: PeriodNo(row.period_no),
        };
        match row.status.as_str() {
            OD_ON_ABSENT | OD_ON_EMPTY => store.od.push(OdMark {
                key,
                original: OriginalStatus(if row.status == OD_ON_EMPTY {
                    HourStatus::NotScheduled
                } else {
                    HourStatus::Absent
                }),
                created_unix: row.created_at,
            }),
            MANUAL_ABSENT => store.manual_absent.push(ManualAbsent {
                key,
                created_unix: row.created_at,
            }),
            REASON_ONLY => {}
            other => {
                log::warn!("attendance: unknown override status {other:?}, skipped");
                continue;
            }
        }
        if let Some(reason) = row.note.as_deref().and_then(reason_from_note) {
            store.reasons.push((key, reason));
        }
    }
    store
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(day: u8, period: u8) -> HourKey {
        HourKey {
            date: LocalDate {
                year: 2026,
                month: 12,
                day,
            },
            period: PeriodNo(period),
        }
    }

    /// What sastrakit hands back after saving `new` rows.
    fn saved(new: Vec<NewAttendanceOverride>) -> Vec<AttendanceOverride> {
        new.into_iter()
            .enumerate()
            .map(|(i, r)| AttendanceOverride {
                id: i as i64 + 1,
                log_date: r.log_date,
                period_no: r.period_no,
                course_code: r.course_code,
                status: r.status,
                note: r.note,
                created_at: 1_765_000_000,
            })
            .collect()
    }

    #[test]
    fn rows_round_trip() {
        let store = OverrideStore {
            od: vec![
                OdMark {
                    key: k(5, 2),
                    original: OriginalStatus(HourStatus::NotScheduled),
                    created_unix: 1_765_000_000,
                },
                OdMark {
                    key: k(5, 3),
                    original: OriginalStatus(HourStatus::Absent),
                    created_unix: 1_765_000_000,
                },
            ],
            manual_absent: vec![ManualAbsent {
                key: k(4, 6),
                created_unix: 1_765_000_000,
            }],
            reasons: vec![
                (k(4, 6), AbsenceReason::Tag("Sick".into())),
                (k(3, 1), AbsenceReason::Custom("Bus late".into())),
            ],
            reason_tags: vec!["Sick".into(), "Placement".into()],
        };
        let rows = rows_from_store(&store);
        // One row per hour: the reason on (4, 6) shares the manual-absent row.
        assert_eq!(rows.len(), 4);
        let back = store_from_rows(&saved(rows), Some(r#"["Sick","Placement"]"#));
        let sorted = |mut v: Vec<(HourKey, AbsenceReason)>| {
            v.sort_by_key(|(key, _)| *key);
            v
        };
        assert_eq!(back.od, store.od);
        assert_eq!(back.manual_absent, store.manual_absent);
        assert_eq!(sorted(back.reasons), sorted(store.reasons));
        assert_eq!(back.reason_tags, store.reason_tags);
    }

    #[test]
    fn no_rows_gives_an_empty_store_with_default_tags() {
        for tags in [None, Some("not json")] {
            let s = store_from_rows(&[], tags);
            assert!(s.od.is_empty() && s.manual_absent.is_empty() && s.reasons.is_empty());
            assert_eq!(s.reason_tags, DEFAULT_TAGS);
        }
    }

    #[test]
    fn unknown_statuses_and_empty_notes_are_skipped() {
        let mut rows = saved(rows_from_store(&OverrideStore {
            manual_absent: vec![ManualAbsent {
                key: k(5, 1),
                created_unix: 0,
            }],
            ..OverrideStore::default()
        }));
        rows.push(AttendanceOverride {
            status: "medical?".into(),
            ..rows[0].clone()
        });
        rows[0].note = Some("  ".into());
        let s = store_from_rows(&rows, None);
        assert_eq!(s.manual_absent.len(), 1);
        assert!(s.od.is_empty() && s.reasons.is_empty());
    }
}
