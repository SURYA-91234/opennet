//! Semester timeline bar.

use dioxus::prelude::*;

use crate::features::attendance::bunk_planner::model::ExamKind;
use crate::features::attendance::model::LocalDate;
use crate::features::attendance::semester_progress::model::{
    MarkerKind, ProgressMarker, SemesterProgress,
};
use crate::ui::primitives::{
    Align, Axis, Badge, BarMarker, Button, ButtonSize, ButtonVariant, IconName, ProgressBar, Stack,
    Text, TextVariant,
};
use crate::ui::theme::{Space, Tone};

/// "4 Jan".
pub fn short_date(date: LocalDate) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS
        .get(usize::from(date.month).wrapping_sub(1))
        .copied()
        .unwrap_or("?");
    format!("{} {month}", date.day)
}

/// Name only, as written under a tick: "CIA 2", "Kuruksastra".
pub fn marker_name(marker: &ProgressMarker) -> &str {
    match &marker.kind {
        MarkerKind::Exam(ExamKind::Cia1) => "CIA 1",
        MarkerKind::Exam(ExamKind::Cia2) => "CIA 2",
        MarkerKind::Exam(ExamKind::Cia3) => "CIA 3",
        MarkerKind::Exam(ExamKind::EndSemester) => "End semester",
        MarkerKind::Exam(ExamKind::Other) => "Exam",
        MarkerKind::Event(name) => name,
    }
}

/// "CIA 2 · 12 Aug": tooltip and the opened list.
pub fn marker_label(marker: &ProgressMarker) -> String {
    format!("{} · {}", marker_name(marker), short_date(marker.date))
}

/// Only exams (CIA 1/2/3) get a tick on the bar; fests and other events
/// are listed under "Exam & event dates" only.
pub fn bar_markers(markers: &[ProgressMarker]) -> Vec<ProgressMarker> {
    markers
        .iter()
        .filter(|m| matches!(m.kind, MarkerKind::Exam(_)))
        .cloned()
        .collect()
}

/// Which ticks get a name under them: a name closer than `MIN_GAP` to the
/// previous shown one would overlap it, so it's left out (its tick and
/// tooltip stay, and the opened list still has it).
pub fn caption_flags(markers: &[ProgressMarker]) -> Vec<bool> {
    const MIN_GAP: f32 = 0.14;
    let mut last: Option<f32> = None;
    markers
        .iter()
        .map(|m| {
            let show = last.is_none_or(|prev| m.position - prev >= MIN_GAP);
            if show {
                last = Some(m.position);
            }
            show
        })
        .collect()
}

/// The line under the bar, only before the semester starts (once it runs,
/// no constant countdown).
pub fn caption(p: &SemesterProgress) -> Option<String> {
    (!p.started).then(|| {
        format!(
            "Next semester starts {} · {} class hours planned",
            short_date(p.start),
            p.hours_total
        )
    })
}

/// ProgressBar at `fraction` with CIA ticks named underneath; the dated
/// list of exams and events stays closed until "Exam & event dates" is tapped.
#[component]
pub fn SemesterProgressBar(progress: SemesterProgress) -> Element {
    // Closed on every visit, so dates aren't pushed at the student.
    let mut open = use_signal(|| false);
    let exams = bar_markers(&progress.markers);
    let ticks: Vec<BarMarker> = exams
        .iter()
        .zip(caption_flags(&exams))
        .map(|(m, show)| BarMarker {
            at: m.position * 100.0,
            label: Some(marker_label(m)),
            caption: show.then(|| marker_name(m).to_string()),
        })
        .collect();
    let percent = (progress.fraction * 100.0).round();
    let heading = if progress.started {
        format!("Semester {percent}% done")
    } else {
        "Semester not started".to_string()
    };
    rsx! {
        Stack { gap: Space::Sm,
            Text { variant: TextVariant::Label, "{heading}" }
            ProgressBar {
                value: progress.fraction * 100.0,
                markers: ticks,
                label: heading.clone(),
            }
            if let Some(line) = caption(&progress) {
                Text { variant: TextVariant::Caption, "{line}" }
            }
            if !progress.markers.is_empty() {
                Stack { align: Align::Start,
                    Button {
                        label: "Exam & event dates",
                        icon: if open() { IconName::ChevronDown } else { IconName::ChevronRight },
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Sm,
                        onclick: move |_| open.toggle(),
                    }
                }
                if open() {
                    Stack { axis: Axis::Horizontal, gap: Space::Xs, wrap: true,
                        for m in progress.markers.iter() {
                            Badge {
                                label: marker_label(m),
                                tone: if progress.started && m.position <= progress.fraction {
                                    Tone::Neutral
                                } else if matches!(m.kind, MarkerKind::Exam(_)) {
                                    Tone::Warning
                                } else {
                                    Tone::Info
                                },
                            }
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

    fn d(year: i32, month: u8, day: u8) -> LocalDate {
        LocalDate { year, month, day }
    }

    #[test]
    fn short_dates() {
        assert_eq!(short_date(d(2027, 1, 4)), "4 Jan");
        assert_eq!(short_date(d(2026, 12, 25)), "25 Dec");
    }

    #[test]
    fn marker_labels() {
        let m = ProgressMarker {
            kind: MarkerKind::Exam(ExamKind::Cia2),
            date: d(2026, 9, 14),
            position: 0.5,
        };
        assert_eq!(marker_name(&m), "CIA 2");
        assert_eq!(marker_label(&m), "CIA 2 · 14 Sep");
        let m = ProgressMarker {
            kind: MarkerKind::Event("Kuruksastra".into()),
            ..m
        };
        assert_eq!(marker_label(&m), "Kuruksastra · 14 Sep");
    }

    #[test]
    fn captions_before_and_during() {
        let mut p = SemesterProgress {
            fraction: 0.0,
            hours_done: 0,
            hours_total: 420,
            markers: vec![],
            start: d(2027, 1, 4),
            end: d(2027, 4, 23),
            started: false,
        };
        assert_eq!(
            caption(&p).as_deref(),
            Some("Next semester starts 4 Jan · 420 class hours planned")
        );
        // Once it runs: no line.
        p.started = true;
        assert_eq!(caption(&p), None);
    }

    #[test]
    fn only_exams_get_a_tick() {
        let at = |kind: MarkerKind| ProgressMarker {
            kind,
            date: d(2027, 3, 5),
            position: 0.5,
        };
        let all = [
            at(MarkerKind::Exam(ExamKind::Cia1)),
            at(MarkerKind::Event("Daksh".into())),
            at(MarkerKind::Exam(ExamKind::Cia2)),
        ];
        let names: Vec<String> = bar_markers(&all)
            .iter()
            .map(|m| marker_name(m).to_string())
            .collect();
        assert_eq!(names, ["CIA 1", "CIA 2"]);
    }

    #[test]
    fn close_names_are_not_drawn_on_top_of_each_other() {
        let at = |position: f32| ProgressMarker {
            kind: MarkerKind::Event("x".into()),
            date: d(2026, 9, 1),
            position,
        };
        let markers = [at(0.20), at(0.25), at(0.40), at(0.50), at(0.98)];
        assert_eq!(
            caption_flags(&markers),
            vec![true, false, true, false, true]
        );
        assert!(caption_flags(&[]).is_empty());
    }
}
