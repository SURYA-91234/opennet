//! Absent dates for one course.

use dioxus::prelude::*;

use super::course_row::hours;
use super::day_card::day_label;
use crate::features::attendance::logic::course_absences;
use crate::features::attendance::model::{DayRecord, HourCell, HourOverride, HourStatus};
use crate::features::attendance::overrides::logic::absence_counts;
use crate::ui::patterns::{StatGrid, StatItem};
use crate::ui::primitives::{Card, IconName, ListRow, Sheet, Stack, Text, TextVariant};
use crate::ui::theme::{Space, Tone};

/// Words and colour for one listed hour.
pub fn absence_status(cell: &HourCell) -> (&'static str, Tone) {
    match (cell.effective, cell.override_kind) {
        (HourStatus::Present, HourOverride::Od) => ("On duty", Tone::Success),
        (HourStatus::Absent, HourOverride::ManualAbsent) => ("Not posted yet", Tone::Warning),
        _ => ("Absent", Tone::Danger),
    }
}

/// "Hour 3 · 10:00 – 10:50", or just "Hour 3" without a timetable.
pub fn hour_line(cell: &HourCell) -> String {
    match &cell.time_label {
        Some(t) => format!("Hour {} · {t}", cell.period.0),
        None => format!("Hour {}", cell.period.0),
    }
}

/// Sheet listing one course's missed hours (and OD-covered ones), newest day
/// first, with header counts (absent hours, days, OD hours). `days` is the
/// hour-wise grid with the student's marks applied.
#[component]
pub fn AbsentDatesSheet(
    course_code: String,
    course_name: String,
    days: Vec<DayRecord>,
    on_close: EventHandler<()>,
) -> Element {
    let missed = course_absences(&days, &course_code);
    let (absent_hours, absent_days, od_hours) = absence_counts(&missed);
    let stats = vec![
        StatItem {
            key: "hours",
            value: absent_hours.to_string(),
            label: "Absent hours".to_string(),
            hint: None,
            icon: Some(IconName::Alert),
            tone: if absent_hours == 0 {
                Tone::Neutral
            } else {
                Tone::Danger
            },
        },
        StatItem {
            key: "days",
            value: absent_days.to_string(),
            label: "Days".to_string(),
            hint: None,
            icon: None,
            tone: Tone::Neutral,
        },
        StatItem {
            key: "od",
            value: od_hours.to_string(),
            label: "On duty".to_string(),
            hint: Some(hours(od_hours)),
            icon: None,
            tone: Tone::Neutral,
        },
    ];
    let rows: Vec<(String, HourCell)> = missed
        .iter()
        .flat_map(|d| {
            let label = day_label(d.date);
            d.hours.iter().map(move |h| (label.clone(), h.clone()))
        })
        .collect();
    rsx! {
        Sheet { open: true, on_close, title: format!("Absent dates · {course_name}"),
            Stack { gap: Space::Md,
                StatGrid { items: stats, columns: 3 }
                if rows.is_empty() {
                    Text { variant: TextVariant::Caption, "No absences for this course. Keep it up!" }
                } else {
                    Card { padded: false,
                        for (i , (date , cell)) in rows.into_iter().enumerate() {
                            {
                                let (status, tone) = absence_status(&cell);
                                rsx! {
                                    ListRow {
                                        key: "{i}",
                                        title: date,
                                        subtitle: hour_line(&cell),
                                        initial: cell.period.0.to_string(),
                                        value: status.to_string(),
                                        status_tone: tone,
                                    }
                                }
                            }
                        }
                    }
                    Text { variant: TextVariant::Caption,
                        "Includes your own marks: an OD hour is listed but not counted as absent."
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::attendance::model::PlannedSlot;
    use crate::features::timetable::model::PeriodNo;

    fn cell(effective: HourStatus, kind: HourOverride, time: Option<&str>) -> HourCell {
        HourCell {
            period: PeriodNo(3),
            raw: effective,
            effective,
            override_kind: kind,
            course_code: Some("CSE101".into()),
            course_name: None,
            time_label: time.map(str::to_string),
            planned: PlannedSlot::Unknown,
        }
    }

    #[test]
    fn status_words_for_each_kind() {
        let absent = cell(HourStatus::Absent, HourOverride::None, None);
        let manual = cell(HourStatus::Absent, HourOverride::ManualAbsent, None);
        let od = cell(HourStatus::Present, HourOverride::Od, None);
        assert_eq!(absence_status(&absent), ("Absent", Tone::Danger));
        assert_eq!(absence_status(&manual), ("Not posted yet", Tone::Warning));
        assert_eq!(absence_status(&od), ("On duty", Tone::Success));
    }

    #[test]
    fn hour_line_with_and_without_time() {
        let with = cell(
            HourStatus::Absent,
            HourOverride::None,
            Some("10:00 – 10:50"),
        );
        assert_eq!(hour_line(&with), "Hour 3 · 10:00 – 10:50");
        let without = cell(HourStatus::Absent, HourOverride::None, None);
        assert_eq!(hour_line(&without), "Hour 3");
    }
}
