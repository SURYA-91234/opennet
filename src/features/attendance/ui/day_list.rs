//! Hour-wise list.

use dioxus::prelude::*;

use super::day_card::DayCard;
use crate::features::attendance::logic;
use crate::features::attendance::model::{DayFilter, DayRecord, HourCell, LocalDate};
use crate::ui::primitives::{Card, EmptyState, IconName, Stack, TabItem, Tabs, TabsVariant};
use crate::ui::theme::{Space, Tone};

/// The days to show for a filter: all of them, or only days with an absence.
pub fn filtered(days: &[DayRecord], filter: DayFilter) -> Vec<DayRecord> {
    match filter {
        DayFilter::All => days.to_vec(),
        DayFilter::AbsentOnly => logic::absent_days(days).into_iter().cloned().collect(),
    }
}

/// DayCards newest first, with an "All days | Absent only" pill filter;
/// EmptyState when nothing has been marked yet or the filter matches nothing.
#[component]
pub fn DayList(
    days: Vec<DayRecord>,
    /// Edit mode (Mark OD / Mark absent): chip taps go here.
    on_tap: Option<EventHandler<(LocalDate, HourCell)>>,
) -> Element {
    // Filter choice lives here: it only matters while this list is on screen.
    let mut filter = use_signal(DayFilter::default);

    if days.is_empty() {
        return rsx! {
            EmptyState {
                icon: IconName::Clock,
                title: "No hour-wise attendance yet",
                pull_hint: true,
                message: "Nothing has been marked on the portal this semester.",
            }
        };
    }

    let shown = filtered(&days, filter());
    let items = vec![
        TabItem {
            key: "all".into(),
            label: "All days".into(),
        },
        TabItem {
            key: "absent".into(),
            label: "Absent only".into(),
        },
    ];
    let selected = match filter() {
        DayFilter::All => "all",
        DayFilter::AbsentOnly => "absent",
    };

    rsx! {
        Stack { gap: Space::Md,
            Tabs {
                items,
                selected,
                variant: TabsVariant::Pill,
                equal_width: true,
                onchange: move |k: String| {
                    filter.set(if k == "absent" { DayFilter::AbsentOnly } else { DayFilter::All });
                },
            }
            if shown.is_empty() {
                EmptyState {
                    icon: IconName::Clock,
                    title: "No absences",
                    message: "You haven't missed an hour this semester.",
                    tone: Tone::Success,
                }
            } else {
                Card {
                    Stack { gap: Space::Lg,
                        for d in shown.into_iter() {
                            DayCard { key: "{d.date.year}-{d.date.month}-{d.date.day}", day: d, on_tap }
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
    use crate::features::attendance::model::{
        HourCell, HourOverride, HourStatus, LocalDate, PlannedSlot,
    };
    use crate::features::timetable::model::PeriodNo;

    fn day(d: u8, status: HourStatus) -> DayRecord {
        DayRecord {
            date: LocalDate {
                year: 2026,
                month: 12,
                day: d,
            },
            follows: None,
            hours: vec![HourCell {
                period: PeriodNo(1),
                raw: status,
                effective: status,
                override_kind: HourOverride::None,
                course_code: None,
                course_name: None,
                time_label: None,
                planned: PlannedSlot::Unknown,
            }],
        }
    }

    #[test]
    fn all_keeps_every_day_absent_only_keeps_absences() {
        let days = vec![day(2, HourStatus::Present), day(1, HourStatus::Absent)];
        assert_eq!(filtered(&days, DayFilter::All).len(), 2);
        let absent = filtered(&days, DayFilter::AbsentOnly);
        assert_eq!(absent.len(), 1);
        assert_eq!(absent[0].date.day, 1);
    }
}
