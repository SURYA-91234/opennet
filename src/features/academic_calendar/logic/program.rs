//! Which calendar track a student follows, worked out from the portal profile
//! (`program` + `current_semester`). There is no manual picker: a student can
//! never end up on another programme's calendar. Anything that doesn't match a
//! rule exactly returns `None` ("not linked yet") rather than a guess.
//!
//! Rules come from the track titles of the official calendar PDF
//! (supabase/seed/calendar_2026_27.sql). Kumbakonam follows the same calendars
//! as Thanjavur, so the campus isn't checked.

use crate::features::academic_calendar::model::TrackId;

/// Degree families that decide the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Degree {
    BTech,
    MTechIntegrated,
    MTech,
    Mca,
    MSc,
    MScIntegrated,
    BOptom,
    Mba,
    BSc,
    BCom,
    BEd, // B.A./B.Sc./B.Com. + B.Ed. (integrated)
    Law, // B.A./B.B.A./B.Com. + LL.B. (Hons.)
}

/// Uppercase with spaces and dots removed: "B.Tech.Computer" -> "BTECHCOMPUTER".
fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .flat_map(char::to_uppercase)
        .collect()
}

/// True when the text right after a degree marks an integrated programme:
/// "(Intg.)", "(Integrated)", "Integrated" (but not e.g. "Internet").
fn integrated(rest: &str) -> bool {
    let rest = rest.trim_start_matches('(');
    rest.starts_with("INTG") || rest.starts_with("INTEGRATED")
}

/// The degree at the very start of the programme text. Only the start is read,
/// so a branch name ("…Embedded Systems") can never change the result. Combined
/// degrees are checked before their single parts ("B.Sc.,B.Ed." before "B.Sc.").
fn degree_of(program: &str) -> Option<Degree> {
    let p = squash(program);
    // (prefix, degree), most specific first.
    const COMBINED: [(&str, Degree); 6] = [
        ("BA,BED", Degree::BEd),
        ("BSC,BED", Degree::BEd),
        ("BCOM,BED", Degree::BEd),
        ("BA,LLB", Degree::Law),
        ("BBA,LLB", Degree::Law),
        ("BCOM,LLB", Degree::Law),
    ];
    if let Some((_, d)) = COMBINED.iter().find(|(prefix, _)| p.starts_with(prefix)) {
        return Some(*d);
    }
    if let Some(rest) = p.strip_prefix("MTECH") {
        return Some(if integrated(rest) {
            Degree::MTechIntegrated
        } else {
            Degree::MTech
        });
    }
    if let Some(rest) = p.strip_prefix("MSC") {
        return Some(if integrated(rest) {
            Degree::MScIntegrated
        } else {
            Degree::MSc
        });
    }
    // B.A. or B.B.A. alone have no published calendar: no match -> None.
    const SINGLE: [(&str, Degree); 6] = [
        ("BTECH", Degree::BTech),
        ("MCA", Degree::Mca),
        ("BOPTOM", Degree::BOptom),
        ("MBA", Degree::Mba),
        ("BSC", Degree::BSc),
        ("BCOM", Degree::BCom),
    ];
    SINGLE
        .iter()
        .find(|(prefix, _)| p.starts_with(prefix))
        .map(|(_, d)| *d)
}

/// Year of study from the semester: 1–2 -> 1, 3–4 -> 2, …; `None` for 0 / unknown.
fn year_of(current_semester: Option<u8>) -> Option<u8> {
    match current_semester {
        Some(s) if s >= 1 => Some(s.div_ceil(2)),
        _ => None,
    }
}

/// The calendar track for a student, or `None` when the programme isn't
/// recognised (or the year is needed but unknown). Never guesses.
pub fn track_for_program(program: &str, current_semester: Option<u8>) -> Option<TrackId> {
    let degree = degree_of(program)?;
    let year = year_of(current_semester);
    let id = match degree {
        // Same calendar in every year.
        Degree::MTech | Degree::Mca | Degree::MSc | Degree::BOptom => "btech",
        Degree::Mba => "mba",
        Degree::BSc | Degree::BCom => "sci-com",
        // The year decides.
        Degree::BTech | Degree::MTechIntegrated => match year? {
            1 => "btech-1",
            _ => "btech",
        },
        Degree::MScIntegrated => match year? {
            1..=3 => "sci-com",
            4 | 5 => "btech",
            _ => return None,
        },
        Degree::BEd => match year? {
            1 => "bed-1",
            2 | 3 => "bed-2-3",
            4 => "bed-4",
            _ => return None,
        },
        Degree::Law => match year? {
            1 => "law-1",
            2..=5 => "law-2-5",
            _ => return None,
        },
    };
    Some(TrackId(id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(program: &str, sem: Option<u8>) -> Option<String> {
        track_for_program(program, sem).map(|id| id.0)
    }

    const MY_PROGRAM: &str =
        "B.Tech.Computer Science & Engineering (Artificial Intelligence & Data Science)";

    #[test]
    fn real_portal_btech_text_maps_to_btech() {
        // Exact text from a real portal profile, 5th semester.
        assert_eq!(t(MY_PROGRAM, Some(5)), Some("btech".into()));
    }

    #[test]
    fn btech_first_year_has_its_own_calendar() {
        assert_eq!(t(MY_PROGRAM, Some(1)), Some("btech-1".into()));
        assert_eq!(t(MY_PROGRAM, Some(2)), Some("btech-1".into()));
        assert_eq!(t(MY_PROGRAM, Some(3)), Some("btech".into()));
        assert_eq!(t(MY_PROGRAM, Some(8)), Some("btech".into()));
    }

    #[test]
    fn year_dependent_programmes_need_the_semester() {
        assert_eq!(t(MY_PROGRAM, None), None);
        assert_eq!(t(MY_PROGRAM, Some(0)), None);
        // MBA doesn't depend on the year.
        assert_eq!(t("M.B.A.", None), Some("mba".into()));
    }

    #[test]
    fn branch_names_never_change_the_degree() {
        // "EMBEDDED" contains "BED" and "MBA" letters, but only the start counts.
        assert_eq!(t("B.Tech.Embedded Systems", Some(5)), Some("btech".into()));
        assert_eq!(
            t("M.Tech.Internet of Things", Some(1)),
            Some("btech".into())
        );
    }

    #[test]
    fn masters_and_others_on_the_btech_calendar() {
        for p in ["M.Tech.VLSI Design", "M.C.A.", "M.Sc.Physics", "B.Optom."] {
            assert_eq!(t(p, Some(1)), Some("btech".into()), "{p}");
        }
    }

    #[test]
    fn integrated_programmes_split_by_year() {
        assert_eq!(
            t("M.Tech (Intg.) Software Engineering", Some(1)),
            Some("btech-1".into())
        );
        assert_eq!(t("M.Tech (Integrated) CSE", Some(7)), Some("btech".into()));
        assert_eq!(
            t("M.Sc. (Intg.) Mathematics", Some(5)),
            Some("sci-com".into())
        );
        assert_eq!(
            t("M.Sc. (Intg.) Mathematics", Some(7)),
            Some("btech".into())
        );
        assert_eq!(t("M.Sc. (Intg.) Mathematics", Some(11)), None);
    }

    #[test]
    fn arts_science_commerce_calendar() {
        assert_eq!(t("B.Sc.Chemistry", Some(3)), Some("sci-com".into()));
        assert_eq!(t("B.Com. (CA)", Some(1)), Some("sci-com".into()));
        assert_eq!(t("B.Com. (BFSI)", Some(5)), Some("sci-com".into()));
    }

    #[test]
    fn bed_combined_degrees_split_by_year() {
        assert_eq!(t("B.Sc.,B.Ed.", Some(1)), Some("bed-1".into()));
        assert_eq!(t("B.A.,B.Ed.", Some(4)), Some("bed-2-3".into()));
        assert_eq!(t("B.Com.,B.Ed.", Some(7)), Some("bed-4".into()));
        assert_eq!(t("B.Sc.,B.Ed.", Some(9)), None);
    }

    #[test]
    fn law_combined_degrees_split_by_year() {
        assert_eq!(t("B.A.,LL.B. (Hons.)", Some(2)), Some("law-1".into()));
        assert_eq!(t("B.B.A.,LL.B. (Hons.)", Some(3)), Some("law-2-5".into()));
        assert_eq!(t("B.Com.,LL.B. (Hons.)", Some(10)), Some("law-2-5".into()));
        assert_eq!(t("B.A.,LL.B. (Hons.)", Some(11)), None);
    }

    #[test]
    fn unknown_programmes_are_never_guessed() {
        for p in ["", "B.A. English", "B.B.A.", "Ph.D.", "Diploma in Nursing"] {
            assert_eq!(t(p, Some(3)), None, "{p}");
        }
    }
}
