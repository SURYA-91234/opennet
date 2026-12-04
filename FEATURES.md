# Features

Everything opennet does or is going to do, in one place. Update this file
whenever a feature is added, planned, changed or dropped.

**Status key:** ✅ done · 🧪 working prototype · 🔨 in progress · 📋 planned · 💭 idea (not decided)

**Ground rules:**
- Everything runs on the phone.
- Portal logic lives in [sastrakit](https://github.com/Opennet-sastra/sastrakit).
- Android UI is WebView-only: no Kotlin.
- Location only ever leaves the phone as a zone id, never as coordinates.

---

## Summary

| # | Feature | Status | Docs |
|---|---|---|---|
| 1 | Student portal data | ✅ | [README](README.md#what-it-does) |
| 2 | Public website data | ✅ | [README](README.md#what-it-does) |
| 3 | Captcha auto-solve | ✅ desktop · 🧪 Android | [README](README.md#building) |
| 4 | Offline campus map + "which building am I in" | 🧪 | [campus-map.md](docs/campus-map.md) |
| 5 | Friends on the map (live presence) | 🚧 backend written, app pending | [map-friends.md](docs/features/map-friends.md) |
| 6 | Friends' timetables | 📋 | [friends-timetable.md](docs/friends-timetable.md) |
| 7 | Data kept between launches | ✅ store · 🔨 features (sastrakit store opened at startup; each feature reads it as it lands) | [auth.md](docs/features/auth.md) |
| 7a | Sign in, session redirect, sign out | 🧪 (untested against the live portal) | [auth.md](docs/features/auth.md) |
| 7b | Student details (hosteller, gender, DOB) | 🧪 (asked after sign-in, editable in Settings) | [student-details.md](docs/features/student-details.md) |
| 8 | Privacy controls (ghost mode, hide, requests) | 📋 later | — |
| 9 | Release builds (Android + desktop) | ✅ (v0.1.0 out; APK signing key still to add) | [releasing.md](docs/releasing.md) |
| 10 | Code cleanup: feature-folder layout | ✅ | [README](README.md#project-layout) |
| 11 | Final app name | 📋 | — |
| 12 | Attendance | 🔨 course-wise + hour-wise working · bunk planner, OD overrides, streaks, semester progress, hostel log 📋 | [attendance.md](docs/features/attendance.md) |

---

## 1. Student portal data ✅

Log in with your register number, password and captcha. Your password is only
ever sent to SASTRA's portal.

Tabs: **Profile · Attendance · Internal marks · Grades & GPA · Exam schedule ·
Hostel · Absent hours · Course history**.

## 2. Public website data ✅

No login needed: **Academic updates · News & events · Curriculum · Faculty
directory · Academic calendar**.

## 3. Captcha auto-solve ✅ / 🧪

The captcha is read on the device with an ONNX model, run by `tract` (pure
Rust) inside sastrakit. There is no captcha field and nothing to install: the
model and runtime are compiled into the app on every platform.
- Next: confirm it on a phone.

## 4. Offline campus map 🧪

A full-screen MapLibre map of the campus with no internet: 2.5D buildings,
labels, your position, and the building or area you're in (60 zones from
OpenStreetMap). Zone matching is unit-tested Rust, and GPS jitter is smoothed.
- Works on Android and desktop (on desktop, click to fake GPS).
- Next: finer zones (split big buildings, canopies), and battery tuning.

## 5. Friends on the map (live presence) 📋

See which building your friends are in right now.
- Your phone works out its own zone and sends **only the zone id** to
  Supabase.
- You only get back **friends'** zones. Postgres row-level security enforces
  this.
- Only while the app is open: no background location.
- The UI exists as a demo (👥 button with fake friends). There's no backend
  yet.
- Open: friend requests/QR pairing, how often to poll, how stale data is shown.

## 6. Friends' timetables 📋

Add a friend with their reg no + DOB. Your phone logs into SASTRA's parent
portal, scrapes their timetable and stores it locally. There's no opennet
server.
- Views: what each friend has right now, a weekly grid, "free together".
- Needs in sastrakit: a parent-portal login, a timetable scraper, friend
  storage.
- Optional link with the map: current class room → building hint, without
  sharing location.

## 7. Data kept between launches ✅ / 🔨

sastrakit's persistent store is opened at startup, so the session and portal
data survive a restart. Each feature screen reads from it as it is built.
This is also a prerequisite for feature 6 being usable.

## 8. Privacy controls 📋 (later, deliberately postponed)

Ghost mode (hide from everyone), hide from specific friends, accepting friend
requests, and how often location is polled or shared.

## 9. Release builds ✅

Bumping `version` in `Cargo.toml` on `main` builds the Android APK, the
Windows zip and the Linux tarball and publishes them
as a GitHub Release. See [releasing.md](docs/releasing.md).
- Next: add the Android signing key so updates install over old versions,
  and set the Supabase variables so calendar and mess data load.

## 10. Code cleanup ✅

The code is organised as `core/` (logging), `ui/` (design system) and
`features/<name>/` (one folder per feature). See
[Project layout](README.md#project-layout).
The app now launches the `ui` shell (`AppRoot`: router, bottom tabs, top
bar, Light/Dark/Auto theme) with placeholder screens in `src/screens.rs`.
The old single-page `App` (`src/app/`) and its raw portal views have been
removed, and the app depends on a single sastrakit version. Next: build each feature screen on the shell.

## 11. Final app name 📋

`opennet` is a working name.

---

## Ideas 💭 (not decided)

- Share your own timetable by QR code (alternative to reg + DOB).
- "Friend is free now" notifications.
- Attendance helpers ("you can skip N classes and stay above 75%").
- Better indoor accuracy using campus Wi-Fi access points.

Ideas move up into the table once they're agreed.
