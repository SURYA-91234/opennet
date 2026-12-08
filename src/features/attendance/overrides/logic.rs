//! Pure override rules.

use super::model::{
    HourKey, ManualAbsent, OdMark, OriginalStatus, OverrideStore, RejectReason, ToggleOutcome,
};
use crate::features::attendance::logic::effective_status;
use crate::features::attendance::model::{
    DayRecord, EditMode, HourCell, HourOverride, HourStatus, LocalDate,
};

/// OD may be placed on Absent or NotScheduled hours, not Present, not future.
pub fn can_mark_od(raw: HourStatus, date: LocalDate, today: LocalDate) -> bool {
    // An OD turns a missed hour into a present one; a future hour hasn't happened.
    raw != HourStatus::Present && date <= today
}

/// Manual absent only on NotScheduled hours of past/today dates.
pub fn can_mark_manual_absent(raw: HourStatus, date: LocalDate, today: LocalDate) -> bool {
    // Only fills a slot the portal hasn't posted yet; never overrules a posted value.
    raw == HourStatus::NotScheduled && date <= today
}

/// Adds or removes an OD mark (records original status); OD and manual
/// absent on the same hour are mutually exclusive.
pub fn toggle_od(
    store: &mut OverrideStore,
    key: HourKey,
    raw: HourStatus,
    now_unix: i64,
    today: LocalDate,
) -> ToggleOutcome {
    // Second tap on a marked hour: always allowed to take it back.
    if let Some(i) = store.od.iter().position(|m| m.key == key) {
        store.od.remove(i);
        return ToggleOutcome::Unmarked;
    }
    if key.date > today {
        return ToggleOutcome::Rejected(RejectReason::FutureDate);
    }
    if !can_mark_od(raw, key.date, today) {
        return ToggleOutcome::Rejected(RejectReason::AlreadyPresent);
    }
    // One hour can't be both "on duty" and "absent".
    store.manual_absent.retain(|m| m.key != key);
    store.od.push(OdMark {
        key,
        original: OriginalStatus(raw),
        created_unix: now_unix,
    });
    ToggleOutcome::Marked
}

/// Adds or removes a manual absent.
pub fn toggle_manual_absent(
    store: &mut OverrideStore,
    key: HourKey,
    raw: HourStatus,
    now_unix: i64,
    today: LocalDate,
) -> ToggleOutcome {
    if let Some(i) = store.manual_absent.iter().position(|m| m.key == key) {
        store.manual_absent.remove(i);
        return ToggleOutcome::Unmarked;
    }
    if key.date > today {
        return ToggleOutcome::Rejected(RejectReason::FutureDate);
    }
    if !can_mark_manual_absent(raw, key.date, today) {
        return ToggleOutcome::Rejected(RejectReason::PortalAlreadyHasValue);
    }
    store.od.retain(|m| m.key != key);
    store.manual_absent.push(ManualAbsent {
        key,
        created_unix: now_unix,
    });
    ToggleOutcome::Marked
}

/// One tap on an hour chip in an edit mode. Taking a mark back is always
/// allowed; a new mark on an empty hour needs a class from the timetable,
/// otherwise it couldn't count towards any course.
pub fn tap(
    store: &mut OverrideStore,
    mode: EditMode,
    date: LocalDate,
    cell: &HourCell,
    now_unix: i64,
    today: LocalDate,
) -> Option<ToggleOutcome> {
    let key = HourKey {
        date,
        period: cell.period,
    };
    let marked = match mode {
        EditMode::View => return None,
        EditMode::MarkOd => store.od.iter().any(|m| m.key == key),
        EditMode::MarkAbsent => store.manual_absent.iter().any(|m| m.key == key),
    };
    if !marked && cell.raw == HourStatus::NotScheduled && cell.course_code.is_none() {
        return Some(ToggleOutcome::Rejected(RejectReason::NoClass));
    }
    Some(match mode {
        EditMode::MarkOd => toggle_od(store, key, cell.raw, now_unix, today),
        _ => toggle_manual_absent(store, key, cell.raw, now_unix, today),
    })
}

/// Toast text for a refused tap.
pub fn reject_text(reason: RejectReason) -> &'static str {
    match reason {
        RejectReason::AlreadyPresent => "Already present on the portal: no OD needed.",
        RejectReason::PortalAlreadyHasValue => {
            "The portal has already posted this hour. Use OD to claim an absent."
        }
        RejectReason::FutureDate => "That day hasn't happened yet.",
        RejectReason::NoClass => "No class in this hour on your timetable.",
    }
}

/// True when an OD was placed on a NotScheduled hour that the portal now
/// reports as Present/Absent (the portal value wins; mark shown as superseded).
/// Also true once the portal shows the hour as Present (the OD was accepted
/// there), so it isn't counted twice.
pub fn is_od_superseded(store: &OverrideStore, key: HourKey, raw_now: HourStatus) -> bool {
    let Some(mark) = store.od.iter().find(|m| m.key == key) else {
        return false;
    };
    let placed_on_empty = mark.original.0 == HourStatus::NotScheduled;
    raw_now == HourStatus::Present || (placed_on_empty && raw_now != HourStatus::NotScheduled)
}

/// After a refresh: drop manual absents the portal has since posted, keep
/// superseded ODs flagged, drop overrides for dates no longer in the grid's semester.
pub fn reconcile(store: &mut OverrideStore, days: &[DayRecord]) {
    // An empty grid (portal down, new semester not posted) never wipes marks.
    let Some(first) = days.iter().map(|d| d.date).min() else {
        return;
    };
    let posted = |key: &HourKey| {
        days.iter()
            .filter(|d| d.date == key.date)
            .flat_map(|d| d.hours.iter())
            .any(|c| c.period == key.period && c.raw != HourStatus::NotScheduled)
    };
    // Older than this semester's first day: from a previous semester.
    store.od.retain(|m| m.key.date >= first);
    store.reasons.retain(|(k, _)| k.date >= first);
    store
        .manual_absent
        .retain(|m| m.key.date >= first && !posted(&m.key));
}

/// Applies OD / manual-absent flags to the merged grid (sets effective + override_kind).
pub fn apply_to_grid(store: &OverrideStore, days: &mut [DayRecord]) {
    for day in days.iter_mut() {
        for cell in day.hours.iter_mut() {
            let key = HourKey {
                date: day.date,
                period: cell.period,
            };
            let is_od = store.od.iter().any(|m| m.key == key);
            let is_manual = store.manual_absent.iter().any(|m| m.key == key);
            // Always start from the portal value, so applying twice changes nothing.
            let (effective, kind) = effective_status(
                cell.raw,
                is_od,
                is_od && is_od_superseded(store, key, cell.raw),
                is_manual,
            );
            cell.effective = effective;
            cell.override_kind = kind;
        }
    }
}

/// Counts for the absent-dates sheet header: (absent hours, absent days, OD hours).
/// Reads effective statuses, so pass the grid with marks applied: an hour
/// covered by an OD is not an absence, and a manual absent is one.
pub fn absence_counts(days: &[DayRecord]) -> (u32, u32, u32) {
    let (mut absent_hours, mut absent_days, mut od_hours) = (0u32, 0u32, 0u32);
    for day in days {
        let absent_here = day
            .hours
            .iter()
            .filter(|h| h.effective == HourStatus::Absent)
            .count();
        absent_hours = absent_hours.saturating_add(u32::try_from(absent_here).unwrap_or(u32::MAX));
        if absent_here > 0 {
            absent_days = absent_days.saturating_add(1);
        }
        let od_here = day
            .hours
            .iter()
            .filter(|h| h.override_kind == HourOverride::Od)
            .count();
        od_hours = od_hours.saturating_add(u32::try_from(od_here).unwrap_or(u32::MAX));
    }
    (absent_hours, absent_days, od_hours)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u8) -> LocalDate {
        LocalDate {
            year: 2026,
            month: 12,
            day,
        }
    }

    #[test]
    fn od_on_absent_or_empty_hours_up_to_today() {
        let today = d(6);
        assert!(can_mark_od(HourStatus::Absent, d(5), today));
        assert!(can_mark_od(HourStatus::NotScheduled, d(6), today));
        // Already present: nothing to claim.
        assert!(!can_mark_od(HourStatus::Present, d(5), today));
        // Tomorrow hasn't happened.
        assert!(!can_mark_od(HourStatus::Absent, d(7), today));
    }

    fn key(day: u8, period: u8) -> HourKey {
        HourKey {
            date: d(day),
            period: crate::features::attendance::model::PeriodNo(period),
        }
    }

    #[test]
    fn toggle_od_marks_then_unmarks() {
        let mut store = OverrideStore::default();
        let k = key(5, 2);
        let out = toggle_od(&mut store, k, HourStatus::Absent, 100, d(6));
        assert_eq!(out, ToggleOutcome::Marked);
        assert_eq!(store.od.len(), 1);
        assert_eq!(store.od[0].original, OriginalStatus(HourStatus::Absent));
        assert_eq!(store.od[0].created_unix, 100);
        assert_eq!(
            toggle_od(&mut store, k, HourStatus::Absent, 200, d(6)),
            ToggleOutcome::Unmarked
        );
        assert!(store.od.is_empty());
    }

    #[test]
    fn toggle_od_refuses_present_and_future() {
        let mut store = OverrideStore::default();
        assert_eq!(
            toggle_od(&mut store, key(5, 1), HourStatus::Present, 0, d(6)),
            ToggleOutcome::Rejected(RejectReason::AlreadyPresent)
        );
        assert_eq!(
            toggle_od(&mut store, key(7, 1), HourStatus::Absent, 0, d(6)),
            ToggleOutcome::Rejected(RejectReason::FutureDate)
        );
        assert_eq!(store, OverrideStore::default());
    }

    #[test]
    fn od_replaces_a_manual_absent_on_the_same_hour() {
        let mut store = OverrideStore::default();
        let k = key(5, 3);
        store.manual_absent.push(ManualAbsent {
            key: k,
            created_unix: 1,
        });
        toggle_od(&mut store, k, HourStatus::NotScheduled, 2, d(6));
        assert!(store.manual_absent.is_empty());
        assert_eq!(store.od.len(), 1);
    }

    #[test]
    fn toggle_manual_absent_marks_unmarks_and_refuses() {
        let mut store = OverrideStore::default();
        let k = key(5, 4);
        assert_eq!(
            toggle_manual_absent(&mut store, k, HourStatus::NotScheduled, 9, d(6)),
            ToggleOutcome::Marked
        );
        assert_eq!(store.manual_absent[0].created_unix, 9);
        assert_eq!(
            toggle_manual_absent(&mut store, k, HourStatus::NotScheduled, 9, d(6)),
            ToggleOutcome::Unmarked
        );
        assert_eq!(
            toggle_manual_absent(&mut store, k, HourStatus::Present, 9, d(6)),
            ToggleOutcome::Rejected(RejectReason::PortalAlreadyHasValue)
        );
        assert_eq!(
            toggle_manual_absent(&mut store, key(8, 1), HourStatus::NotScheduled, 9, d(6)),
            ToggleOutcome::Rejected(RejectReason::FutureDate)
        );
        assert!(store.manual_absent.is_empty());
    }

    #[test]
    fn manual_absent_replaces_an_od_on_the_same_hour() {
        let mut store = OverrideStore::default();
        let k = key(5, 3);
        toggle_od(&mut store, k, HourStatus::NotScheduled, 1, d(6));
        toggle_manual_absent(&mut store, k, HourStatus::NotScheduled, 2, d(6));
        assert!(store.od.is_empty());
        assert_eq!(store.manual_absent.len(), 1);
    }

    #[test]
    fn od_superseded_once_the_portal_fills_or_accepts_it() {
        let mut store = OverrideStore::default();
        let (on_empty, on_absent) = (key(5, 1), key(5, 2));
        toggle_od(&mut store, on_empty, HourStatus::NotScheduled, 0, d(6));
        toggle_od(&mut store, on_absent, HourStatus::Absent, 0, d(6));
        // Nothing changed on the portal: the OD still applies.
        assert!(!is_od_superseded(
            &store,
            on_empty,
            HourStatus::NotScheduled
        ));
        assert!(!is_od_superseded(&store, on_absent, HourStatus::Absent));
        // The empty slot got a posted value: portal wins.
        assert!(is_od_superseded(&store, on_empty, HourStatus::Absent));
        assert!(is_od_superseded(&store, on_empty, HourStatus::Present));
        // The absent turned present on the portal: don't count it twice.
        assert!(is_od_superseded(&store, on_absent, HourStatus::Present));
        // No OD at all.
        assert!(!is_od_superseded(&store, key(5, 9), HourStatus::Present));
    }

    fn grid(day: u8, raws: &[HourStatus]) -> DayRecord {
        use crate::features::attendance::model::{HourCell, HourOverride, PeriodNo, PlannedSlot};
        DayRecord {
            date: d(day),
            follows: None,
            hours: raws
                .iter()
                .enumerate()
                .map(|(i, &raw)| HourCell {
                    period: PeriodNo(i as u8 + 1),
                    raw,
                    effective: raw,
                    override_kind: HourOverride::None,
                    course_code: None,
                    course_name: None,
                    time_label: None,
                    planned: PlannedSlot::Unknown,
                })
                .collect(),
        }
    }

    #[test]
    fn apply_to_grid_sets_effective_status_and_kind() {
        use crate::features::attendance::model::HourOverride;
        use HourStatus::{Absent, NotScheduled, Present};
        let mut store = OverrideStore::default();
        toggle_od(&mut store, key(5, 1), Absent, 0, d(6));
        toggle_manual_absent(&mut store, key(5, 3), NotScheduled, 0, d(6));
        let mut days = vec![grid(5, &[Absent, Present, NotScheduled])];
        apply_to_grid(&store, &mut days);
        let h = &days[0].hours;
        assert_eq!(
            (h[0].effective, h[0].override_kind),
            (Present, HourOverride::Od)
        );
        assert_eq!(
            (h[1].effective, h[1].override_kind),
            (Present, HourOverride::None)
        );
        assert_eq!(
            (h[2].effective, h[2].override_kind),
            (Absent, HourOverride::ManualAbsent)
        );
        // Raw values are never touched; applying again gives the same grid.
        assert_eq!(h[0].raw, Absent);
        let once = days.clone();
        apply_to_grid(&store, &mut days);
        assert_eq!(days, once);
        // Unmarking and re-applying returns to the portal values.
        toggle_od(&mut store, key(5, 1), Absent, 0, d(6));
        apply_to_grid(&store, &mut days);
        assert_eq!(days[0].hours[0].effective, Absent);
    }

    #[test]
    fn reconcile_drops_posted_manual_absents_and_old_semesters() {
        use super::super::model::AbsenceReason;
        use HourStatus::{Absent, NotScheduled};
        let mut store = OverrideStore::default();
        toggle_manual_absent(&mut store, key(5, 1), NotScheduled, 0, d(6));
        toggle_manual_absent(&mut store, key(5, 2), NotScheduled, 0, d(6));
        toggle_od(&mut store, key(5, 3), NotScheduled, 0, d(6));
        toggle_od(&mut store, key(1, 1), Absent, 0, d(6)); // previous semester
        store
            .reasons
            .push((key(1, 1), AbsenceReason::Tag("Sick".into())));
        // The portal posted hour 1 (absent) and hour 3; hour 2 is still empty.
        let days = vec![grid(5, &[Absent, NotScheduled, Absent]), grid(4, &[Absent])];
        reconcile(&mut store, &days);
        let manual: Vec<_> = store.manual_absent.iter().map(|m| m.key).collect();
        assert_eq!(manual, vec![key(5, 2)]);
        // Superseded OD is kept (flagged when shown); the old one is gone.
        let od: Vec<_> = store.od.iter().map(|m| m.key).collect();
        assert_eq!(od, vec![key(5, 3)]);
        assert!(store.reasons.is_empty());
    }

    #[test]
    fn reconcile_never_wipes_on_an_empty_grid() {
        let mut store = OverrideStore::default();
        toggle_od(&mut store, key(1, 1), HourStatus::Absent, 0, d(6));
        let before = store.clone();
        reconcile(&mut store, &[]);
        assert_eq!(store, before);
    }

    #[test]
    fn tap_follows_the_mode_and_needs_a_class_for_empty_hours() {
        use HourStatus::{Absent, NotScheduled};
        let mut store = OverrideStore::default();
        let day = grid(5, &[Absent, NotScheduled, NotScheduled]);
        let (absent, empty_class, empty_free) = {
            let mut h = day.hours.clone();
            h[1].course_code = Some("CSE301".into());
            (h[0].clone(), h[1].clone(), h[2].clone())
        };
        let t = |store: &mut OverrideStore, mode, cell: &HourCell| {
            tap(store, mode, d(5), cell, 0, d(6))
        };
        assert_eq!(t(&mut store, EditMode::View, &absent), None);
        assert_eq!(
            t(&mut store, EditMode::MarkOd, &absent),
            Some(ToggleOutcome::Marked)
        );
        assert_eq!(
            t(&mut store, EditMode::MarkAbsent, &empty_class),
            Some(ToggleOutcome::Marked)
        );
        assert_eq!(
            t(&mut store, EditMode::MarkOd, &empty_free),
            Some(ToggleOutcome::Rejected(RejectReason::NoClass))
        );
        // Taking marks back.
        assert_eq!(
            t(&mut store, EditMode::MarkOd, &absent),
            Some(ToggleOutcome::Unmarked)
        );
        assert_eq!(
            t(&mut store, EditMode::MarkAbsent, &empty_class),
            Some(ToggleOutcome::Unmarked)
        );
        assert_eq!(store.od.len() + store.manual_absent.len(), 0);
    }

    #[test]
    fn every_refusal_has_words() {
        for r in [
            RejectReason::AlreadyPresent,
            RejectReason::PortalAlreadyHasValue,
            RejectReason::FutureDate,
            RejectReason::NoClass,
        ] {
            assert!(!reject_text(r).is_empty());
        }
    }

    #[test]
    fn manual_absent_only_on_empty_hours_up_to_today() {
        let today = d(6);
        assert!(can_mark_manual_absent(
            HourStatus::NotScheduled,
            d(6),
            today
        ));
        // The portal already has a value: it wins.
        assert!(!can_mark_manual_absent(HourStatus::Present, d(5), today));
        assert!(!can_mark_manual_absent(HourStatus::Absent, d(5), today));
        assert!(!can_mark_manual_absent(
            HourStatus::NotScheduled,
            d(7),
            today
        ));
    }

    #[test]
    fn absence_counts_reads_the_marked_grid() {
        use crate::features::attendance::model::HourOverride;
        use HourStatus::{Absent, NotScheduled, Present};
        assert_eq!(absence_counts(&[]), (0, 0, 0));
        // Day 3: two absents. Day 4: one absent covered by an OD, one manual
        // absent. Day 5: all present.
        let mut day4 = grid(4, &[Absent, NotScheduled, Present]);
        day4.hours[0].effective = Present;
        day4.hours[0].override_kind = HourOverride::Od;
        day4.hours[1].effective = Absent;
        day4.hours[1].override_kind = HourOverride::ManualAbsent;
        let days = [
            grid(5, &[Present, Present]),
            day4,
            grid(3, &[Absent, Present, Absent]),
        ];
        // 3 absent hours (2 on day 3 + the manual one), on 2 days, 1 OD hour.
        assert_eq!(absence_counts(&days), (3, 2, 1));
    }
}
