# Academic calendar

Status: **data layer done** (parse + validation, Supabase client, offline cache, `CalendarService`, `track_for_program`, and the queries `day_entry`, `day_order_for`, `semester_for`, `semester_bounds`, `calendar_days`). The calendar screen, notes and the remaining queries are still `todo!()`; the screen is not wired into `route.rs` yet. First user: the semester progress bar on the Attendance summary card.

### Which calendar a student gets

`logic::program::track_for_program(program, current_semester)` picks the track from the portal profile. There is **no manual picker**, so a student can't land on another programme's calendar. Only the start of the programme text is read (branch names never change the result); combined degrees are checked before their parts; anything unrecognised returns `None` (no calendar shown, never a guess). Kumbakonam follows the Thanjavur calendars, so the campus isn't checked. Verified against a real B.Tech profile; the other programmes' exact portal spellings are still unverified.

## Purpose

1. A screen that shows the official academic calendar for the student's programme. It has a month view, an agenda list, filters, search, a highlighted "today", the upcoming events, and private notes per date.
2. **The single source of truth** for:
   - the day order of any date: which weekday's timetable runs, or no classes and why
   - holidays
   - semester start and end dates

   Timetable, attendance (bunk planner, semester progress), home and the hostel/mess features all read this data from here. None of them parse or infer calendar data themselves.

Per user spec, the data comes from **Supabase**, not from sastrakit. It is read over PostgREST over HTTPS with the anon key, and the app caches it locally per calendar track. sastrakit has nothing to do with the calendar (see `docs/sastrakit-requirements.md`).

## User-facing behaviour

- **Programme (track) choice.** Each campus publishes one calendar per group of programmes, for example "B.Tech (II to IV year)" (`btech`) or "B.Tech I year" (`btech-1`). On first run the screen asks the user to "Choose your programme". The choice is pre-selected from the profile: the first-year track for freshers, otherwise the first track of the student's campus. The choice is global, so every consumer uses the same track. It can be changed from the TopBar Settings action.
- **Month view** (default):
  - The grid starts on Monday.
  - The day numbers are tinted by day kind: holiday, no classes, or instructional.
  - Today has a ring. The selected date is filled.
  - A Saturday that follows another weekday's order shows a small caption, for example "Wed".
  - Each cell shows up to 3 category dots and a dot when it has a note.
  - Prev/next buttons and a horizontal swipe change the month.
  - The initial month is today's month. If the calendar doesn't cover today, the nearest covered month is shown instead.
- **Day detail** (below the grid): the full date and the day status, for example "Classes · follows Wednesday", "Holiday — Pongal" or "No data for this date". It also lists the events on that date (multi-day windows included) and the personal note, with Add/Edit.
- **Agenda mode** (Month / Agenda pill toggle): the month's events in date order, each with "Today", "in 3 days" or "Ongoing". Past rows are muted. Tapping a row selects its date and returns to the month view.
- **Filters** (agenda): All · Holidays · Fests · Deadlines.
- **Search** (TopBar action): searches titles and notes across the whole track, plus dates ("14", "14 Jan", "2027-01-14"). An empty query lists the upcoming events. Upcoming results come first, then past ones, most recent first. Picking a result selects that date.
- **Today** (TopBar action): jumps to today's month and selects today.
- **Legend** (info action): what each colour, ring, caption and dot means.
- **Notes:** private, device-only, one per date. Saving a blank note deletes it.
- **Home widget `UpcomingCard`:** next holiday, "N working days left" in the current semester, and up to 3 upcoming events. Tapping it opens the calendar.
- Pull-to-refresh forces a re-download. Coming back to the foreground runs a cheap revision check through the shell's refresh registry.

Excluded: the club/event feed and fee-due merging. Fee dates belong to the fees feature. If fees wants them on the calendar, it passes them in as extra markers.

## Supabase schema

The schema lives in [`supabase/migrations/20261202000000_academic_calendar.sql`](../../supabase/migrations/20261202000000_academic_calendar.sql). There is no separate copy here, so the two can't drift.

- **`calendars`**: one row per track. Ids are short and stable: `btech` (B.Tech II to IV year and the programmes sharing its column), `btech-1` (B.Tech I year), `mba`, `sci-com`, `bed-1`, `bed-2-3`, `bed-4`, `law-1`, `law-2-5`. `campus` records Thanjavur.
- **`calendar_days`**: one row per date per track, with `kind` set to one of:
  - `instructional`: the official calendar prints a working-day number, so classes run, even if the cell also names something like Vijaya Dasami;
  - `holiday`: a named holiday;
  - `no_classes`: everything else (blank days including Saturdays and Sundays, CIA days with label "CIA I/II/III", fests, the gaps between semesters).

  A date with no row (outside the published year) is **unknown**, never an implicit holiday.
- **`calendar_events`**: holidays, fests, deadlines, academic and notice events. **Exam dates are not stored.** SASTRA publishes them separately later, so there is no exam category and no exam window.
- **`calendar_semesters`**: explicit odd/even semester bounds (the first and last instructional day).
- Anon access is read-only (RLS `select` only, writes revoked). Edits go through the dashboard or the service role. `updated_at` is set by triggers, and any child change bumps `calendars.updated_at`, which is what `calendar_revisions` exposes.
- **Each track is pulled on its own.** The app only ever requests the track the student chose (`calendar_bundle(<id>)`), never the whole table.

Queries (all requests send the `apikey: <anon>` and `Authorization: Bearer <anon>` headers):

| Purpose | Request |
|---|---|
| Track list | `GET /rest/v1/calendars?select=id,campus,label,audience,first_year,sort_order&active=is.true&order=campus,sort_order` |
| Revision check | `GET /rest/v1/calendar_revisions?calendar_id=eq.<id>&select=calendar_id,revision` |
| Full track | `POST /rest/v1/rpc/calendar_bundle` with body `{"p_calendar_id":"<id>"}` |

The app downloads whole snapshots per track, about 365 day rows plus around 100 events, which is a few tens of KB. It doesn't sync incrementally, so deletions need no tombstones.

Sync policy:

1. Show the cache immediately.
2. Then, if the cache is older than 12 h, on foreground, or on pull-to-refresh, check the revision and download only when it changed. Pull-to-refresh always downloads (`force`).
3. A payload that fails validation is rejected whole, and the cache stays as it was.

The Supabase URL and anon key are injected at build time through `option_env!("SUPABASE_URL")` and `option_env!("SUPABASE_ANON_KEY")`. If either is missing, the service returns `CalendarError::NotConfigured`.

## Seed data (Thanjavur 2026-27)

`supabase/seed/calendar_2026_27.sql` is generated from SASTRA's official calendar PDF (the PDF itself is not committed). To regenerate:

```bash
pip install --user pdfplumber            # only dependency
python3 -I tools/calendar/parse_calendar_pdf.py path/to/T_Calendar-2627U1.pdf --out supabase/seed/calendar_2026_27.sql
python3 -I tools/calendar/parse_calendar_pdf.py path/to/T_Calendar-2627U1.pdf --check   # report only
python3 -I -m unittest discover -s tools/calendar                                      # cell classifier tests
```

The script prints a validation report (per-track counts, semester bounds, numbering gaps, unmapped cells).

The full seed is about 300 KB, which is too big for the Supabase SQL editor or the Supabase MCP server. `python3 -I tools/calendar/compact_seed.py <pdf> --out /tmp/calendar_compact.sql` writes the same rows in about 27 KB. It also prints a verification query for each table and the md5 and count each one must return. A mismatch means the load is wrong. Load the seed after the migration by pasting it into the Supabase SQL editor (or `psql "$DATABASE_URL" -f ...`) as the postgres role. It is idempotent: it deletes the nine calendars (children cascade) and re-inserts them in one transaction.

Mapping rules (every PDF date gets a row on every track):
- A cell with a working-day number is an `instructional` day, whatever else it says. `N - Mon` sets `follows_weekday`.
- A named holiday without a number is a `holiday` day.
- Everything else is `no_classes`:
  - blank cells, including Saturdays and Sundays;
  - CIA days, labelled "CIA I/II/III" with no event;
  - fests, which also get a `fest` event;
  - exam "Starts" notices, which are dropped because exam dates come separately.

CIA days consume numbers from the working-day counter, so `instructional_day_no` jumps across a CIA window.

## Consumer API

Pure functions live in `academic_calendar::logic::query` and all take `&AcademicCalendar`. Reactive access goes through `academic_calendar::use_calendar().calendar` (`Signal<Option<AcademicCalendar>>`), which is provided once in `AppShell` by `use_calendar_provider`.

| Function | Returns | Notes |
|---|---|---|
| `day_order_for(cal, date)` | `timetable::model::DayOrder` | Calendar only, no user overrides. If there's no row for the date (outside the published year): Sunday → `NoClasses(Sunday)`, any other day → `Unknown`. |
| `is_holiday(cal, date)` / `is_instructional(cal, date)` | `bool` | |
| `semester_for(cal, date)` | `Option<&Semester>` | Between semesters, returns the next one. |
| `semester_bounds(cal, date)` | `Option<SemesterBounds>` | Instruction start and end. |
| `calendar_days(cal, from, to)` | `Vec<timetable::model::CalendarDay>` | Adapter for the existing `&[CalendarDay]` signatures. |
| `working_days_between(cal, from, to)` | `u16` | |
| `events_on(cal, date)` / `events_between(cal, from, to)` | `Vec<&CalendarEvent>` | Windows included. |
| `logic::agenda::upcoming_summary(cal, today, n)` | `UpcomingSummary` | Used by the home widget. |
| `CalendarService::cached(track)` | `Option<AcademicCalendar>` | Synchronous; for other features' services. |

### Which existing skeleton functions should delegate

| Existing function | Change |
|---|---|
| `timetable::service::TimetableService::calendar_days()` | Return `academic_calendar::logic::calendar_days(cal, sem.start, sem.end)` from the app-wide calendar, or drop it and have `TimetableState.calendar` read `use_calendar()`. |
| `timetable::logic::day_order_for(date, user_overrides, calendar)` | Keep the user-override layer. The "calendar source" step becomes `academic_calendar::logic::day_order_for`. The signature can stay the same by feeding it `calendar_days(..)`. |
| `attendance::bunk_planner::logic::semester_bounds(calendar, today)` | Replace with `academic_calendar::logic::semester_bounds(cal, today)`. These are explicit rows, so there's no gap-inference heuristic. |
| `attendance::bunk_planner::model::SemesterBounds` | Make it `pub use crate::features::academic_calendar::model::SemesterBounds`. |
| `attendance::bunk_planner::logic::exam_kind(label)` + `model::ExamKind` | Keep for now. The calendar only labels CIA days ("CIA I/II/III" on `no_classes` rows); the exam feed is published separately. |
| `attendance::bunk_planner::logic::count_working_days` | Can stay as is (fed by `calendar_days`), or delegate to `working_days_between` plus a per-weekday split. |
| `attendance::semester_progress` markers | `events_between(cal, sem.start, sem.end)` filtered to `Fest`, plus the CIA-labelled days. |
| `home::service::today_info(public, today)` | Take `Option<&AcademicCalendar>` and use `day_order_for` + `events_on`. Home's own `Weekday` / `Today` types duplicate the timetable ones and should be converted at the edge. |
| `bunk_planner::service` doc comment ("calendar comes from `TimetableService::calendar_days()`") | Point it at the calendar feature instead. |

The hostel/mess "is it a holiday today" check (mess menu) should use `is_holiday` too.

## UI tree

```
AcademicCalendarScreen
└─ Screen { header, on_refresh → state.refresh(true) }
   ├─ header: CalendarHeader → TopBar { "Academic calendar", subtitle: track | "Updating…", back,
   │                                    actions: Search · Today · Settings(track) }
   ├─ StaleBanner                (Ready + last_error)
   ├─ [NeedsTrack | CalendarLoading | CalendarFailed]   (per LoadState)
   └─ Ready:
      ├─ MonthNav                (‹ January 2027 › + Tabs{Pill}: Month | Agenda)
      ├─ Month mode:
      │  ├─ MonthGridView        (Grid{columns:7}: weekday header + DayCellView × 35/42, swipe)
      │  └─ DayDetail            (Section: status row, event rows w/ Badge, note + Edit)
      ├─ Agenda mode:
      │  ├─ FilterTabs           (Chip × 5)
      │  └─ AgendaList → AgendaRow* | EmptyState
      └─ ActiveSheet: TrackSheet | SearchSheet | NoteSheet | LegendSheet

Home: UpcomingCard (Section → Card → ListRow*)
```

Only `crate::ui` names are used: `TopBar, Screen, Section, Card, ListRow, Badge, Chip, Tabs, TabItem, Grid, Stack, Text, Icon, IconName, Button, Sheet, TextField, EmptyState, Skeleton, Banner, Tone`. The category and day-kind → `Tone` mapping lives only in `ui/tone.rs`: holiday = Info, fest = Success, deadline = Warning, academic = Primary, notice = Neutral. Raw colours are never used.

## States

| State | Render |
|---|---|
| `NeedsTrack` | `EmptyState` "Choose your programme" + button → `TrackSheet` (not dismissible) |
| `Loading` (no cache) | `CalendarLoading` grid-shaped `Skeleton` |
| `Ready { refreshing }` | Content. TopBar subtitle shows "Updating…" while refreshing. |
| `Ready { last_error }` | Content + `StaleBanner` (Warning, "Couldn't refresh · updated 2 d ago") |
| `Failed(NotConfigured)` | `EmptyState` Danger "Calendar isn't available in this build" (no retry) |
| `Failed(Offline / Http / Parse)` | `EmptyState` Danger + Retry |
| Month without data | Grid renders; DayDetail says "No data for this date" |
| Agenda empty | `EmptyState` Neutral "Nothing in this month" |
| Consumers, no calendar | `day_order_for` is unavailable, so consumers fall back to their own defaults (weekday follows itself, Saturday `Unknown`). They must never treat a missing calendar as a holiday. |

## Skeleton file map

```
src/features/academic_calendar/
├─ mod.rs              layering doc + re-exports (screen, UpcomingCard, use_calendar*)
├─ model/
│  ├─ mod.rs           re-exports + timetable LocalDate/Weekday/DayOrder/CalendarDay/NoClassReason
│  ├─ track.rs         Campus, TrackId, CalendarTrack
│  ├─ day.rs           DayKind, DayEntry
│  ├─ event.rs         EventId, EventCategory, CalendarEvent
│  ├─ semester.rs      Term, SemesterBounds, Semester
│  ├─ snapshot.rs      Revision, AcademicCalendar, DateNotes
│  └─ view.rs          MonthCursor, CalendarFilter, DayCell, MonthGrid, AgendaItem, UpcomingSummary
├─ logic/
│  ├─ mod.rs
│  ├─ query.rs         consumer API (day_order_for, is_holiday, semester_bounds, ...)
│  ├─ month.rs         month_of, add_months, days_in_month, month_grid, nearest_month_with_data
│  ├─ agenda.rs        matches_filter, agenda, search, upcoming_summary
│  └─ parse.rs         ParseError, parse_date/format_date, enum mapping, bundle → AcademicCalendar
├─ service/
│  ├─ mod.rs           CalendarError, CalendarService (cached / tracks / refresh)
│  ├─ supabase.rs      SupabaseConfig, SupabaseClient (tracks, revision, bundle RPC)
│  ├─ dto.rs           serde row shapes (TrackDto, DayDto, EventDto, SemesterDto, BundleDto)
│  ├─ cache.rs         per-track bundle + track list files, atomic writes, prune
│  ├─ prefs.rs         selected track, suggest()
│  └─ notes.rs         date notes file
├─ state.rs            LoadState, CalendarState (app-wide), CalendarView (screen), BodyMode, OpenSheet
└─ ui/
   ├─ mod.rs  screen.rs  header.rs  month_nav.rs  month_grid.rs  day_cell.rs
   ├─ day_detail.rs  filter_tabs.rs  agenda_list.rs  search_sheet.rs
   ├─ track_sheet.rs  note_sheet.rs  legend_sheet.rs  states.rs  tone.rs
   └─ upcoming_card.rs
```

Wiring notes:

- Add an HTTP client to `Cargo.toml`, for example `reqwest` with `default-features = false, features = ["json", "rustls-tls"]`. Alternatively, reuse sastrakit's client if it exposes one. Keep it inside `service/supabase.rs`.
- Call `use_calendar_provider(CalendarService::new()?)` in `AppShell`, above the outlet, so every tab can read it. Add `Route::AcademicCalendar`. Add a home quick link, and `UpcomingCard` on home.
- Register the refresher key `"academic_calendar"` with `use_refresh`.
- `logic::parse` imports `service::dto` types. These are plain serde structs with no IO, so this is the only allowed `logic → service` edge.

## Tests to write (logic)

- `day_order_for`:
  - instructional with no `follows` → own weekday
  - Saturday `follows = Wed` → `Follows(Wed)`
  - holiday label carried into `NoClassReason::Holiday`
  - no row on Sunday → `NoClasses(Sunday)`
  - no row on Saturday → `Unknown`
- `semester_for`: inside instruction, in the gap between semesters (returns the next one), after the last semester (`None`).
- `month_grid`:
  - Monday-first padding
  - leap February
  - a month starting on Monday (no leading padding)
  - 6-week months
  - `swapped_to` is set only when it differs from the date's own weekday
- `events_on`: a multi-day window covers its middle date.
- `search`: case-insensitive matching; date queries; ordering puts upcoming before past.
- `parse::bundle`:
  - rejects a duplicate date
  - rejects `ends_on < starts_on`
  - rejects unknown enum values
  - rejects overlapping semesters
  - `parse_date` never involves a timezone

## Pitfalls — do not replicate

- **Spreadsheet columns as the schema.** The source calendar was keyed on multi-line programme column headers with embedded `\n` and slashes, matched by normalised string and then by a chain of per-programme `includes(...)` fallbacks. Use stable track ids instead.
- **Classifying days by keyword guessing.** A long `includes("pongal" | "deepavali" | ...)` list decided holiday vs event vs exam. The source data spelt "Chritmas", so Christmas was never classified as a holiday, and a fest name was misspelt in the keyword list. Make the kind and category explicit columns.
- **Empty cell = holiday.** Blank Saturdays, meaning no data, were rendered as holidays, and a regular day whose value wasn't numeric was also re-tinted as a holiday in the grid. Store blank days explicitly as `no_classes`; a missing row means *unknown*.
- **Semester split by a magic string.** Semesters were split at the first "CIA III", and the counter only knew Mon–Fri keys, so a "45 - Sat"-style value would crash or miscount. Publish semester bounds explicitly.
- **Saturday order parsed from text** (`"45 - Wed"`, with a fallback to the last 3 characters). Store `follows_weekday` as a number.
- **Exam type from `includes("cia")` / `includes("exam")`.** "CIA II · Last date for exam fee" became an exam day, and "release of exam schedule" was "important". Exams are not part of the calendar at all.
- **UTC keys for local dates.** Notes were keyed by `toISOString().split("T")[0]` of a local-midnight date. In IST that is the *previous* day, so notes landed on the wrong date and the "has note" dots were shifted by one day. Key everything by `LocalDate`.
- **Per-day storage reads.** The month view read 28–31 storage keys one by one to find which days had notes. Load one notes file.
- **Linear lookup per cell.** Every grid cell did `events.find(...)` over the whole year. Index by date (`BTreeMap`).
- **Two cache layers with separate TTLs**, raw API data and processed events, that could disagree. In dev builds the processed cache was bypassed, so behaviour differed between dev and release. Keep one cache with a revision check.
- **Silent fallback to a bundled JSON** when the API failed. Stale bundled data silently gave wrong day orders after the calendar changed. Show "Couldn't refresh" over the cache, or a failure state with no cache, and never ship a calendar inside the binary.
- **Separate hook instances per consumer.** The timetable screen, the home timetable card, the home state and the mess holiday check each instantiated the calendar loader and fetched and processed independently. Provide it once, app-wide.
- **Campus guessed from the first digit of the registration number** (`startsWith("2")`). Use the profile's campus as a *suggestion* only, and keep the user's explicit track choice.
- **Fee dues mutated into calendar events**, with the label rewritten to `"...\nFee Due: ₹..."`. That made the calendar depend on fees data and polluted search. Keep fees in the fees feature.
- **Hard-coded hex colours per type**, duplicated in three components (grid, month view, search) with slightly different values. Map to `Tone` once in `ui/tone.rs`.
- **Bespoke walkthrough overlay and floating FABs** for today and search. Use TopBar actions, and use the shell's generic "seen" Sheet pattern if onboarding is wanted.
- **Debug logging of every processing step in production.** Don't do this.
