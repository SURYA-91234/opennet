//! One hour cell.

use dioxus::prelude::*;

use crate::features::attendance::model::{
    HourCell, HourOverride, HourStatus, LocalDate, PlannedSlot,
};
use crate::ui::primitives::{Badge, BadgeFill};
use crate::ui::theme::Tone;

/// Colour role of an hour: present green, absent red, no class grey.
pub fn hour_tone(status: HourStatus) -> Tone {
    match status {
        HourStatus::Present => Tone::Success,
        HourStatus::Absent => Tone::Danger,
        HourStatus::NotScheduled => Tone::Neutral,
    }
}

/// Solid for what the portal posted; outlined for the student's own marks
/// (OD = green outline, absent-not-posted-yet = red outline), so the two are
/// never confused.
pub fn hour_solid(cell: &HourCell) -> bool {
    cell.effective != HourStatus::NotScheduled
        && !matches!(
            cell.override_kind,
            HourOverride::Od | HourOverride::ManualAbsent
        )
}

/// Background of an hour: light sage for anything that is neither present
/// nor absent (free hour, lunch, not marked yet, no class). Present /
/// absent are solid, so the fill doesn't apply to them.
pub fn hour_fill(cell: &HourCell) -> BadgeFill {
    match cell.effective {
        HourStatus::NotScheduled => BadgeFill::Soft,
        _ => BadgeFill::Outline,
    }
}

/// Words for an hour, shown in the expanded day card and as hover /
/// screen-reader text, e.g. "Hour 2 (9:45–10:45): Present · Operating Systems".
pub fn hour_description(cell: &HourCell) -> String {
    let course = cell.course_name.as_deref().or(cell.course_code.as_deref());
    let status = match (cell.effective, cell.override_kind) {
        (HourStatus::Present, HourOverride::Od) => with_course("On duty", course),
        (HourStatus::Absent, HourOverride::ManualAbsent) => {
            with_course("Absent (not posted yet)", course)
        }
        (HourStatus::Present, _) => with_course("Present", course),
        (HourStatus::Absent, _) => with_course("Absent", course),
        // Nothing marked: say what the timetable expected in this slot.
        (HourStatus::NotScheduled, _) => match &cell.planned {
            PlannedSlot::Free => "Free hour".to_string(),
            PlannedSlot::Lunch => "Lunch".to_string(),
            PlannedSlot::Class(name) => format!("Not marked yet · {name}"),
            PlannedSlot::Unknown => "No class marked".to_string(),
        },
    };
    let time = cell
        .time_label
        .as_deref()
        .map(|t| format!(" ({t})"))
        .unwrap_or_default();
    format!("Hour {}{time}: {status}", cell.period.0)
}

/// "Present" or "Present · Operating Systems".
fn with_course(status: &str, course: Option<&str>) -> String {
    match course {
        Some(c) => format!("{status} · {c}"),
        None => status.to_string(),
    }
}

/// Colour by effective status; OD / manual-absent / superseded styles. In
/// MarkOd / MarkAbsent mode a tap calls overrides::logic::toggle_* and shows a
/// toast on Rejected; in View mode a tap on an absent opens AbsenceReasonSheet.
// TODO(attendance overrides): AbsenceReasonSheet on an absent tap in View mode.
#[component]
pub fn HourChip(
    date: LocalDate,
    cell: HourCell,
    /// In an edit mode: called on tap (the card doesn't expand then).
    on_tap: Option<EventHandler<HourCell>>,
) -> Element {
    let tone = hour_tone(cell.effective);
    let solid = hour_solid(&cell);
    let title = hour_description(&cell);
    let tap_cell = cell.clone();
    rsx! {
        span {
            title: "{title}",
            aria_label: "{title}",
            role: if on_tap.is_some() { "button" } else { "img" },
            class: if on_tap.is_some() { "ui-press" } else { "" },
            onclick: move |e| {
                if let Some(handler) = on_tap {
                    e.stop_propagation();
                    handler.call(tap_cell.clone());
                }
            },
            Badge {
                label: cell.period.0.to_string(),
                tone,
                solid,
                fill: hour_fill(&cell),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::timetable::model::PeriodNo;

    fn cell(effective: HourStatus, kind: HourOverride, name: Option<&str>) -> HourCell {
        HourCell {
            period: PeriodNo(3),
            raw: effective,
            effective,
            override_kind: kind,
            course_code: None,
            course_name: name.map(str::to_string),
            time_label: None,
            planned: PlannedSlot::Unknown,
        }
    }

    #[test]
    fn quiet_hours_are_soft_sage() {
        let mut c = cell(HourStatus::NotScheduled, HourOverride::None, None);
        for planned in [
            PlannedSlot::Free,
            PlannedSlot::Lunch,
            PlannedSlot::Class("OS".into()),
            PlannedSlot::Unknown,
        ] {
            c.planned = planned;
            assert_eq!(hour_fill(&c), BadgeFill::Soft);
        }
        // Present / absent stay solid, the fill doesn't apply.
        let p = cell(HourStatus::Present, HourOverride::None, None);
        assert_eq!(hour_fill(&p), BadgeFill::Outline);
    }

    #[test]
    fn own_marks_are_outlined_portal_values_solid() {
        let mut c = cell(HourStatus::Present, HourOverride::None, None);
        assert!(hour_solid(&c));
        c.override_kind = HourOverride::Od;
        assert!(!hour_solid(&c));
        let mut m = cell(HourStatus::Absent, HourOverride::ManualAbsent, None);
        assert!(!hour_solid(&m));
        m.override_kind = HourOverride::None;
        assert!(hour_solid(&m));
        // A superseded OD shows the portal's value, solid.
        let s = cell(HourStatus::Present, HourOverride::OdSuperseded, None);
        assert!(hour_solid(&s));
        assert!(!hour_solid(&cell(
            HourStatus::NotScheduled,
            HourOverride::None,
            None
        )));
    }

    #[test]
    fn tones_follow_status() {
        assert_eq!(hour_tone(HourStatus::Present), Tone::Success);
        assert_eq!(hour_tone(HourStatus::Absent), Tone::Danger);
        assert_eq!(hour_tone(HourStatus::NotScheduled), Tone::Neutral);
    }

    #[test]
    fn description_names_hour_status_and_course() {
        let c = cell(
            HourStatus::Absent,
            HourOverride::None,
            Some("Operating Systems"),
        );
        assert_eq!(hour_description(&c), "Hour 3: Absent · Operating Systems");
        let c = cell(HourStatus::Present, HourOverride::None, None);
        assert_eq!(hour_description(&c), "Hour 3: Present");
        let c = cell(HourStatus::Present, HourOverride::Od, None);
        assert_eq!(hour_description(&c), "Hour 3: On duty");
    }

    #[test]
    fn description_shows_the_time_when_known() {
        let mut c = cell(HourStatus::Present, HourOverride::None, Some("OS"));
        c.time_label = Some("9:45–10:45".into());
        assert_eq!(hour_description(&c), "Hour 3 (9:45–10:45): Present · OS");
    }

    #[test]
    fn grey_hours_say_what_the_timetable_planned() {
        let mut c = cell(HourStatus::NotScheduled, HourOverride::None, None);
        assert_eq!(hour_description(&c), "Hour 3: No class marked");
        c.planned = PlannedSlot::Free;
        assert_eq!(hour_description(&c), "Hour 3: Free hour");
        c.planned = PlannedSlot::Lunch;
        assert_eq!(hour_description(&c), "Hour 3: Lunch");
        c.planned = PlannedSlot::Class("Computer Networks".into());
        assert_eq!(
            hour_description(&c),
            "Hour 3: Not marked yet · Computer Networks"
        );
    }
}
