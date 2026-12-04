//! Validates and converts Supabase rows (`service::dto`) into the model.
//! Pure: no IO. Rejects the whole bundle on structural errors so a broken
//! publish never replaces a good cache.

use crate::features::academic_calendar::model::{
    AcademicCalendar, CalendarEvent, CalendarTrack, Campus, DayEntry, DayKind, EventCategory,
    EventId, LocalDate, Revision, Semester, SemesterBounds, Term, TrackId, Weekday,
};
use crate::features::academic_calendar::service::dto::{BundleDto, TrackDto};

/// Why a server payload was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    BadDate(String),
    UnknownEnum {
        field: &'static str,
        value: String,
    },
    /// Same date twice, ends_on < starts_on, overlapping semesters, etc.
    Inconsistent(String),
}

/// "YYYY-MM-DD" (Postgres `date`) -> `LocalDate`. No timezone involved.
pub fn parse_date(s: &str) -> Result<LocalDate, ParseError> {
    use chrono::Datelike;
    let d = chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .map_err(|_| ParseError::BadDate(s.to_string()))?;
    Ok(LocalDate {
        year: d.year(),
        // chrono guarantees 1..=12 and 1..=31, so these always fit in a u8.
        month: d.month() as u8,
        day: d.day() as u8,
    })
}

/// Formats a date as "YYYY-MM-DD" (query params and cache keys).
pub fn format_date(date: LocalDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

/// ISO weekday number 1..=5 (Mon..Fri) -> `Weekday` (`follows_weekday`).
pub fn weekday_from_iso(n: i16) -> Option<Weekday> {
    match n {
        1 => Some(Weekday::Mon),
        2 => Some(Weekday::Tue),
        3 => Some(Weekday::Wed),
        4 => Some(Weekday::Thu),
        5 => Some(Weekday::Fri),
        // A Saturday can only follow Mon..Fri (the column's check constraint).
        _ => None,
    }
}

/// `kind` column -> `DayKind`.
pub fn day_kind(s: &str) -> Result<DayKind, ParseError> {
    // Values of the `calendar_day_kind` Postgres enum.
    match s {
        "instructional" => Ok(DayKind::Instructional),
        "holiday" => Ok(DayKind::Holiday),
        "no_classes" => Ok(DayKind::NoClasses),
        other => Err(ParseError::UnknownEnum {
            field: "kind",
            value: other.to_string(),
        }),
    }
}

/// `category` column -> `EventCategory`.
pub fn event_category(category: &str) -> Result<EventCategory, ParseError> {
    // Values of the `calendar_event_category` Postgres enum.
    match category {
        "holiday" => Ok(EventCategory::Holiday),
        "fest" => Ok(EventCategory::Fest),
        "deadline" => Ok(EventCategory::Deadline),
        "academic" => Ok(EventCategory::Academic),
        "notice" => Ok(EventCategory::Notice),
        other => Err(ParseError::UnknownEnum {
            field: "category",
            value: other.to_string(),
        }),
    }
}

/// One `calendars` row -> `CalendarTrack`.
pub fn track(dto: &TrackDto) -> Result<CalendarTrack, ParseError> {
    let campus = match dto.campus.as_str() {
        "thanjavur" => Campus::Thanjavur,
        "kumbakonam" => Campus::Kumbakonam,
        other => {
            return Err(ParseError::UnknownEnum {
                field: "campus",
                value: other.to_string(),
            })
        }
    };
    Ok(CalendarTrack {
        id: TrackId(dto.id.clone()),
        campus,
        label: dto.label.clone(),
        audience: dto.audience.clone(),
        first_year: dto.first_year,
        sort_order: dto.sort_order,
    })
}

/// Whole RPC bundle -> `AcademicCalendar` (sorted, indexed, validated).
pub fn bundle(
    track: CalendarTrack,
    dto: BundleDto,
    fetched_at: i64,
) -> Result<AcademicCalendar, ParseError> {
    use std::collections::BTreeMap;

    // Days: one entry per date, keyed by date (a BTreeMap keeps them sorted).
    let mut days = BTreeMap::new();
    for d in &dto.days {
        let date = parse_date(&d.date)?;
        let follows = match d.follows_weekday {
            None => None,
            Some(n) => Some(weekday_from_iso(n).ok_or_else(|| ParseError::UnknownEnum {
                field: "follows_weekday",
                value: n.to_string(),
            })?),
        };
        let instructional_day_no = match d.instructional_day_no {
            None => None,
            Some(n) => Some(u16::try_from(n).map_err(|_| {
                ParseError::Inconsistent(format!("negative instructional day {n} on {}", d.date))
            })?),
        };
        let entry = DayEntry {
            date,
            kind: day_kind(&d.kind)?,
            follows,
            instructional_day_no,
            label: d.label.clone(),
        };
        // `insert` hands back the old value if the date was already there.
        if days.insert(date, entry).is_some() {
            return Err(ParseError::Inconsistent(format!(
                "date {} listed twice",
                d.date
            )));
        }
    }

    // Events: sorted by start date, then id.
    let mut events = Vec::with_capacity(dto.events.len());
    for e in &dto.events {
        let starts_on = parse_date(&e.starts_on)?;
        let ends_on = parse_date(&e.ends_on)?;
        if ends_on < starts_on {
            return Err(ParseError::Inconsistent(format!(
                "event {} ends before it starts",
                e.id
            )));
        }
        events.push(CalendarEvent {
            id: EventId(e.id),
            title: e.title.clone(),
            category: event_category(&e.category)?,
            starts_on,
            ends_on,
            note: e.note.clone(),
        });
    }
    events.sort_by(|a, b| (a.starts_on, a.id.0).cmp(&(b.starts_on, b.id.0)));

    // Semesters: sorted by start, and no two may overlap.
    let mut semesters = Vec::with_capacity(dto.semesters.len());
    for s in &dto.semesters {
        let term = match s.term.as_str() {
            "odd" => Term::Odd,
            "even" => Term::Even,
            other => {
                return Err(ParseError::UnknownEnum {
                    field: "term",
                    value: other.to_string(),
                })
            }
        };
        let start = parse_date(&s.starts_on)?;
        let end = parse_date(&s.ends_on)?;
        if end < start {
            return Err(ParseError::Inconsistent(format!(
                "semester {} {} ends before it starts",
                s.academic_year, s.term
            )));
        }
        semesters.push(Semester {
            academic_year: s.academic_year.clone(),
            term,
            instruction: SemesterBounds { start, end },
        });
    }
    semesters.sort_by_key(|s| s.instruction.start);
    // `windows(2)` looks at each neighbouring pair: [a, b], [b, c], ...
    for pair in semesters.windows(2) {
        if pair[1].instruction.start <= pair[0].instruction.end {
            return Err(ParseError::Inconsistent(format!(
                "semesters {} and {} overlap",
                pair[0].academic_year, pair[1].academic_year
            )));
        }
    }

    Ok(AcademicCalendar {
        track,
        revision: Revision(dto.revision),
        fetched_at,
        days,
        events,
        semesters,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> LocalDate {
        LocalDate { year, month, day }
    }

    #[test]
    fn parses_postgres_dates() {
        assert_eq!(parse_date("2026-08-10"), Ok(date(2026, 8, 10)));
        assert_eq!(parse_date(" 2027-01-04 "), Ok(date(2027, 1, 4)));
    }

    #[test]
    fn rejects_bad_or_impossible_dates() {
        for bad in ["", "10-08-2026", "2026-13-01", "2026-02-30", "soon"] {
            assert_eq!(parse_date(bad), Err(ParseError::BadDate(bad.to_string())));
        }
    }

    #[test]
    fn formats_with_leading_zeros() {
        assert_eq!(format_date(date(2026, 8, 1)), "2026-08-01");
        assert_eq!(format_date(date(2027, 12, 31)), "2027-12-31");
    }

    #[test]
    fn format_and_parse_round_trip() {
        let d = date(2026, 7, 9);
        assert_eq!(parse_date(&format_date(d)), Ok(d));
    }

    #[test]
    fn iso_weekdays_map_mon_to_fri_only() {
        assert_eq!(weekday_from_iso(1), Some(Weekday::Mon));
        assert_eq!(weekday_from_iso(5), Some(Weekday::Fri));
        for n in [0, 6, 7, -1] {
            assert_eq!(weekday_from_iso(n), None);
        }
    }

    #[test]
    fn day_kinds_match_the_postgres_enum() {
        assert_eq!(day_kind("instructional"), Ok(DayKind::Instructional));
        assert_eq!(day_kind("holiday"), Ok(DayKind::Holiday));
        assert_eq!(day_kind("no_classes"), Ok(DayKind::NoClasses));
    }

    #[test]
    fn unknown_day_kind_is_an_error() {
        assert_eq!(
            day_kind("exam"),
            Err(ParseError::UnknownEnum {
                field: "kind",
                value: "exam".into()
            })
        );
    }

    #[test]
    fn event_categories_match_the_postgres_enum() {
        let all = [
            ("holiday", EventCategory::Holiday),
            ("fest", EventCategory::Fest),
            ("deadline", EventCategory::Deadline),
            ("academic", EventCategory::Academic),
            ("notice", EventCategory::Notice),
        ];
        for (text, expected) in all {
            assert_eq!(event_category(text), Ok(expected));
        }
        assert!(matches!(
            event_category("party"),
            Err(ParseError::UnknownEnum {
                field: "category",
                ..
            })
        ));
    }

    fn track_dto(campus: &str) -> TrackDto {
        TrackDto {
            id: "btech".into(),
            campus: campus.into(),
            label: "B.Tech / M.Tech (Intg.)".into(),
            audience: "Engineering & Technology".into(),
            first_year: false,
            sort_order: 10,
        }
    }

    #[test]
    fn track_copies_the_row_and_reads_the_campus() {
        let t = track(&track_dto("thanjavur")).unwrap();
        assert_eq!(t.id, TrackId("btech".into()));
        assert_eq!(t.campus, Campus::Thanjavur);
        assert_eq!(t.audience, "Engineering & Technology");
        assert_eq!(t.sort_order, 10);
        assert!(!t.first_year);
        assert_eq!(
            track(&track_dto("kumbakonam")).unwrap().campus,
            Campus::Kumbakonam
        );
    }

    #[test]
    fn unknown_campus_rejects_the_track() {
        assert!(matches!(
            track(&track_dto("chennai")),
            Err(ParseError::UnknownEnum {
                field: "campus",
                ..
            })
        ));
    }
    // bundle
    use crate::features::academic_calendar::service::dto::{DayDto, EventDto, SemesterDto};

    fn day(date: &str, kind: &str, follows: Option<i16>, label: Option<&str>) -> DayDto {
        DayDto {
            date: date.into(),
            kind: kind.into(),
            follows_weekday: follows,
            instructional_day_no: None,
            label: label.map(Into::into),
        }
    }

    fn event(id: i64, starts: &str, ends: &str) -> EventDto {
        EventDto {
            id,
            title: format!("event {id}"),
            category: "holiday".into(),
            starts_on: starts.into(),
            ends_on: ends.into(),
            note: None,
        }
    }

    fn semester(year: &str, term: &str, starts: &str, ends: &str) -> SemesterDto {
        SemesterDto {
            academic_year: year.into(),
            term: term.into(),
            starts_on: starts.into(),
            ends_on: ends.into(),
        }
    }

    fn sample() -> BundleDto {
        BundleDto {
            revision: "r1".into(),
            days: vec![
                day("2026-08-10", "no_classes", None, Some("CIA I")),
                day("2026-08-08", "instructional", Some(1), None),
                day("2026-08-15", "holiday", None, Some("Independence Day")),
            ],
            events: vec![
                event(2, "2026-10-02", "2026-10-02"),
                event(1, "2026-08-15", "2026-08-15"),
            ],
            semesters: vec![
                semester("2026-27", "even", "2027-01-04", "2027-04-23"),
                semester("2026-27", "odd", "2026-07-09", "2026-10-28"),
            ],
        }
    }

    fn btech() -> CalendarTrack {
        track(&track_dto("thanjavur")).unwrap()
    }

    #[test]
    fn bundle_builds_a_sorted_calendar() {
        let cal = bundle(btech(), sample(), 1_700_000_000).unwrap();
        assert_eq!(cal.revision, Revision("r1".into()));
        assert_eq!(cal.days.len(), 3);
        // A working Saturday that follows Monday.
        let sat = &cal.days[&date(2026, 8, 8)];
        assert_eq!(sat.kind, DayKind::Instructional);
        assert_eq!(sat.follows, Some(Weekday::Mon));
        assert_eq!(cal.days[&date(2026, 8, 10)].label.as_deref(), Some("CIA I"));
        // Events and semesters come out in date order.
        assert_eq!(cal.events[0].id, EventId(1));
        assert_eq!(cal.semesters[0].term, Term::Odd);
        assert_eq!(cal.semesters[1].instruction.start, date(2027, 1, 4));
    }

    #[test]
    fn duplicate_date_rejects_the_bundle() {
        let mut b = sample();
        b.days.push(day("2026-08-10", "holiday", None, None));
        assert!(matches!(
            bundle(btech(), b, 0),
            Err(ParseError::Inconsistent(_))
        ));
    }

    #[test]
    fn event_ending_before_it_starts_rejects_the_bundle() {
        let mut b = sample();
        b.events.push(event(9, "2026-09-02", "2026-09-01"));
        assert!(matches!(
            bundle(btech(), b, 0),
            Err(ParseError::Inconsistent(_))
        ));
    }

    #[test]
    fn overlapping_semesters_reject_the_bundle() {
        let mut b = sample();
        b.semesters
            .push(semester("2027-28", "odd", "2027-04-01", "2027-08-01"));
        assert!(matches!(
            bundle(btech(), b, 0),
            Err(ParseError::Inconsistent(_))
        ));
    }

    #[test]
    fn bad_values_reject_the_bundle() {
        let mut b = sample();
        b.days
            .push(day("2026-08-22", "instructional", Some(6), None)); // Saturday can't follow Saturday
        assert!(matches!(
            bundle(btech(), b, 0),
            Err(ParseError::UnknownEnum {
                field: "follows_weekday",
                ..
            })
        ));
        let mut b = sample();
        b.semesters[0].term = "summer".into();
        assert!(matches!(
            bundle(btech(), b, 0),
            Err(ParseError::UnknownEnum { field: "term", .. })
        ));
    }
}
