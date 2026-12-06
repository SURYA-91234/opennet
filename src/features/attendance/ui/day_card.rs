//! One day of the hour-wise list.

use dioxus::prelude::*;

use super::hour_chip::{hour_description, HourChip};
use crate::features::attendance::logic;
use crate::features::attendance::model::HourCell;
use crate::features::attendance::model::{DayRecord, DayTotals, LocalDate};
use crate::ui::primitives::{Align, Axis, Stack, Text, TextVariant};
use crate::ui::theme::{Space, Tone};

/// "Fri, 4 Dec 2026". Falls back to the plain numbers for an impossible date.
pub fn day_label(date: LocalDate) -> String {
    chrono::NaiveDate::from_ymd_opt(date.year, date.month.into(), date.day.into()).map_or_else(
        || format!("{}-{:02}-{:02}", date.year, date.month, date.day),
        |d| d.format("%a, %-d %b %Y").to_string(),
    )
}

/// "4 present · 1 absent", or "No classes marked" for an empty day.
pub fn totals_label(t: DayTotals) -> String {
    if t.scheduled == 0 {
        return "No classes marked".to_string();
    }
    format!("{} present · {} absent", t.present, t.absent)
}

/// Date + weekday (+ "follows Mon" for working Saturdays), day totals, row of HourChips;
/// tap expands to per-hour course names, times and absence reasons.
#[component]
pub fn DayCard(
    day: DayRecord,
    /// Edit mode: chips are tappable and the card doesn't expand.
    on_tap: Option<EventHandler<(LocalDate, HourCell)>>,
) -> Element {
    // Local "is this card open?" flag; each DayCard has its own.
    let mut expanded = use_signal(|| false);

    let totals = logic::day_totals(&day);
    let tone = if totals.absent > 0 {
        Tone::Danger
    } else {
        Tone::Success
    };
    let mut title = day_label(day.date);
    if let Some(order) = day.follows {
        title.push_str(&format!(" · follows {order:?}"));
    }
    let summary = totals_label(totals);
    let score = format!("{}/{}", totals.present, totals.scheduled);
    let date = day.date;

    rsx! {
        div {
            role: "button",
            aria_expanded: "{expanded()}",
            onclick: move |_| {
                if on_tap.is_none() {
                    expanded.toggle();
                }
            },
            Stack { gap: Space::Sm,
                Stack { axis: Axis::Horizontal, align: Align::Between,
                    Text { variant: TextVariant::Heading, "{title}" }
                    if totals.scheduled > 0 {
                        Text { variant: TextVariant::Heading, tone, "{score}" }
                    }
                }
                Stack { axis: Axis::Horizontal, gap: Space::Xs, wrap: true,
                    for cell in day.hours.iter() {
                        HourChip {
                            key: "{cell.period.0}",
                            date,
                            cell: cell.clone(),
                            on_tap: on_tap.map(|h| EventHandler::new(move |c: HourCell| h.call((date, c)))),
                        }
                    }
                }
                Text { variant: TextVariant::Caption, "{summary}" }
                if expanded() {
                    Stack { gap: Space::Xs,
                        for cell in day.hours.iter() {
                            Text { key: "{cell.period.0}", variant: TextVariant::Caption, "{hour_description(cell)}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_label_shows_weekday_and_date() {
        let d = LocalDate {
            year: 2026,
            month: 12,
            day: 4,
        };
        assert_eq!(day_label(d), "Fri, 4 Dec 2026");
    }

    #[test]
    fn impossible_date_falls_back_to_numbers() {
        let d = LocalDate {
            year: 2026,
            month: 2,
            day: 30,
        };
        assert_eq!(day_label(d), "2026-02-30");
    }

    #[test]
    fn totals_label_reads_naturally() {
        let t = DayTotals {
            present: 4,
            absent: 1,
            scheduled: 5,
        };
        assert_eq!(totals_label(t), "4 present · 1 absent");
        assert_eq!(totals_label(DayTotals::default()), "No classes marked");
    }
}
