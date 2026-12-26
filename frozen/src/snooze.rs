//! Thread snooze rules (`client-runtime/state/threadSettled.ts`,
//! `Sidebar.snooze.ts`): wake presets, when a thread may snooze and when a
//! snoozed thread still hides from the inbox.
use chrono::{DateTime, Datelike, Duration, Local, LocalResult, NaiveDateTime, TimeZone, Utc};
use pluto_core::snooze_presets::{self, Day, INDEFINITE_UNTIL, SnoozePreset, When};
use serde_json::Value;

use crate::model::Thread;
use crate::timeline::parse_time;

/// A queued turn start stops counting after this grace window.
const QUEUED_TURN_START_GRACE_MS: i64 = 2 * 60 * 1000;

pub struct Preset {
    pub id: String,
    pub label: String,
    /// Menu-row time column ("9:00 AM", "Mon 9:00 AM"); empty for a snooze without an end.
    pub when: String,
    pub until: DateTime<Utc>,
    /// How long it lasts, for an option that counts from the moment it is chosen.
    pub lasts: Option<Duration>,
}

fn iso(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn time_of_day(date: DateTime<Local>) -> String {
    crate::ui::widgets::hour_minute(date)
}

/// `nextSnoozeOccurrence`: when a wall-clock time comes. One that the end of summer time repeats
/// is its first occurrence still ahead; one that its start skips never comes.
fn occurrence<Z: TimeZone>(naive: &NaiveDateTime, now: &DateTime<Z>) -> Option<DateTime<Z>> {
    match now.timezone().from_local_datetime(naive) {
        LocalResult::Single(at) => Some(at),
        LocalResult::Ambiguous(one, other) => {
            // chrono says that the earliest comes first; on Linux, winter's does, the latest.
            let (first, second) = if one < other {
                (one, other)
            } else {
                (other, one)
            };
            Some(if first > *now { first } else { second })
        }
        LocalResult::None => None,
    }
}

/// `snoozeDateAt`: a time that the start of summer time skips comes as much later as the clock
/// jumped.
fn local_at<Z: TimeZone>(
    now: &DateTime<Z>,
    days: i64,
    hour: u32,
    minute: u32,
) -> Option<DateTime<Z>> {
    let day = now.date_naive() + Duration::days(days);
    let naive = day.and_hms_opt(hour, minute, 0)?;
    occurrence(&naive, now).or_else(|| {
        let day_before = occurrence(&(naive - Duration::days(1)), now)?;
        Some(day_before + Duration::days(1))
    })
}

/// "In 3 hours", "In 90 minutes", "In 2 days": the largest unit that divides evenly.
fn duration_label(minutes: u32) -> String {
    let (count, unit) = match minutes {
        m if m % (24 * 60) == 0 => (m / (24 * 60), "day"),
        m if m % 60 == 0 => (m / 60, "hour"),
        m => (m, "minute"),
    };
    format!("In {count} {unit}{}", if count == 1 { "" } else { "s" })
}

/// `snoozePresetLabel`: labels follow the actual gap, so a Monday option on a Sunday reads
/// "Tomorrow".
fn day_label(day: Day, days_ahead: i64, hour: u32) -> String {
    match (days_ahead, day) {
        (0, _) if hour < 12 => "This morning".into(),
        (0, _) if hour < 17 => "This afternoon".into(),
        (0, _) => "This evening".into(),
        (1, _) | (_, Day::Today | Day::Tomorrow) => "Tomorrow".into(),
        (_, Day::Next(chrono::Weekday::Mon)) => "Next week".into(),
        (_, Day::Next(weekday)) => {
            let name = match weekday {
                chrono::Weekday::Mon => "Monday",
                chrono::Weekday::Tue => "Tuesday",
                chrono::Weekday::Wed => "Wednesday",
                chrono::Weekday::Thu => "Thursday",
                chrono::Weekday::Fri => "Friday",
                chrono::Weekday::Sat => "Saturday",
                chrono::Weekday::Sun => "Sunday",
            };
            if days_ahead == 7 {
                format!("Next {name}")
            } else {
                name.to_owned()
            }
        }
    }
}

/// `resolveSnoozePreset`: what an option gives now; `None` for a time of today that has passed,
/// and for an option this client does not know.
pub fn resolve(setting: &SnoozePreset, now: DateTime<Local>) -> Option<Preset> {
    let (wake, label, names_day) = match setting.when {
        When::After(minutes) => (
            now + Duration::minutes(minutes.into()),
            duration_label(minutes),
            false,
        ),
        When::At { day, hour, minute } => {
            let days_ahead = match day {
                Day::Today => 0,
                Day::Tomorrow => 1,
                Day::Next(weekday) => match weekday.days_since(now.weekday()) {
                    0 => 7,
                    days => days.into(),
                },
            };
            let wake = local_at(&now, days_ahead, hour, minute).filter(|wake| *wake > now)?;
            let label = day_label(day, days_ahead, hour);
            let names_day = label != "Next week";
            (wake, label, names_day)
        }
        When::Unknown => return None,
    };
    let time = time_of_day(wake);
    let when = if names_day || wake.date_naive() == now.date_naive() {
        time
    } else {
        // A weekday alone is ambiguous a week or more out.
        let far = wake.date_naive() >= now.date_naive() + Duration::days(7);
        let day = match (far, wake.year() == now.year()) {
            (false, _) => wake.format("%a"),
            (true, true) => wake.format("%b %-d"),
            (true, false) => wake.format("%b %-d, %Y"),
        };
        format!("{day} {time}")
    };
    Some(Preset {
        id: setting.id(),
        label,
        when,
        until: wake.with_timezone(&Utc),
        lasts: match setting.when {
            When::After(minutes) => Some(Duration::minutes(minutes.into())),
            _ => None,
        },
    })
}

/// The snooze menu of the server whose `config` this is.
pub fn presets(config: &Value, now: DateTime<Local>) -> Vec<Preset> {
    menu(&snooze_presets::saved(config), now)
}

/// `resolveSnoozePresets`: what `options` give, the soonest first and one row per wake minute,
/// then a snooze without an end.
pub fn menu(options: &[SnoozePreset], now: DateTime<Local>) -> Vec<Preset> {
    let minute = |preset: &Preset| preset.until.timestamp().div_euclid(60);
    let mut presets: Vec<Preset> = options
        .iter()
        .filter_map(|setting| resolve(setting, now))
        .collect();
    // Stable: of two options for one minute, the first of the settings stays.
    presets.sort_by_key(minute);
    presets.dedup_by_key(|preset| minute(preset));
    presets.extend(parse_time(INDEFINITE_UNTIL).map(|until| Preset {
        id: "indefinite".into(),
        label: "Indefinitely".into(),
        when: String::new(),
        until,
        lasts: None,
    }));
    presets
}

/// `pickSnoozePreset`: when a thread wakes that is snoozed now by the option `id` of a menu that
/// shows `menu`. A duration counts from now. A time of day is the one shown, or "Tomorrow" chosen
/// past midnight would come a day later than it reads; `None` once it has passed.
pub fn pick(menu: &[Preset], id: &str, now: DateTime<Utc>) -> Option<String> {
    let preset = menu.iter().find(|preset| preset.id == id)?;
    let until = preset.lasts.map_or(preset.until, |lasts| now + lasts);
    (until > now).then(|| iso(until))
}

fn ms(iso: Option<&str>) -> Option<i64> {
    iso.and_then(parse_time).map(|d| d.timestamp_millis())
}

/// `hasQueuedTurnStart`: a run being prepared or queued, or a user message
/// no run has adopted yet (within the adoption grace window).
fn has_queued_turn_start(thread: &Thread, now: DateTime<Utc>) -> bool {
    let runtime = thread.runtime.as_ref().map(|r| r.status.as_str());
    if matches!(runtime, Some("preparing" | "queued" | "starting")) {
        return true;
    }
    let Some(message_at) = ms(thread.latest_user_message_at.as_deref()) else {
        return false;
    };
    if (now.timestamp_millis() - message_at).abs() > QUEUED_TURN_START_GRACE_MS {
        return false;
    }
    let Some(run) = &thread.latest_run else {
        return true;
    };
    [
        run.requested_at.as_deref(),
        run.started_at.as_deref(),
        run.completed_at.as_deref(),
    ]
    .into_iter()
    .all(|at| ms(at).is_none_or(|at| at < message_at))
}

/// Whether the agent waits on the user for more than an answer to its question: an approval, a
/// sign-in, or whatever a subagent asks.
fn is_blocked(thread: &Thread) -> bool {
    let request = thread.pending_runtime_request.as_ref();
    thread.has_pending_approvals
        || request.is_some_and(|request| request.kind != "user_input")
        || thread.pending_subagent_request.is_some()
}

/// `canSnooze`: never while the agent is blocked, or a message waits for its run. A question can
/// wait. Whether the server agrees is [`crate::app::App::can_snooze`]'s to say.
pub fn can_snooze(thread: &Thread, now: DateTime<Utc>) -> bool {
    !is_blocked(thread) && !has_queued_turn_start(thread, now)
}

/// `failureEdgeAt`: when the thread failed, `Some(None)` when it does not say. The runtime's own
/// time moves with more than failures: a failed run tells better.
fn failed_at(thread: &Thread) -> Option<Option<&str>> {
    let runtime = thread.runtime.as_ref();
    let runtime = runtime.filter(|r| matches!(r.status.as_str(), "error" | "failed"))?;
    let run = thread.latest_run.as_ref();
    Some(match run.filter(|run| run.status == "failed") {
        Some(run) => run.completed_at.as_deref(),
        None => Some(&runtime.updated_at),
    })
}

/// When the user was last asked for words, or for something to do; empty when the server does not
/// say.
fn asked_at(thread: &Thread) -> Option<&str> {
    let asked = thread.has_pending_user_input;
    asked.then(|| thread.input_asked_at().unwrap_or_default())
}

/// `threadRaisedHandWhileSnoozed`: only a request for the user or a fresh failure ends a snooze
/// early. A completed run never does: a long-running thread wakes itself for its background work.
/// Nor does a question asked before the snooze, which means "ask me later".
fn raised_hand(thread: &Thread) -> bool {
    let snoozed_at = ms(thread.snoozed_at.as_deref());
    let fresh_question = asked_at(thread).is_some_and(|at| {
        let before = ms(Some(at)).zip(snoozed_at);
        before.is_none_or(|(asked, snoozed)| asked > snoozed)
    });
    let fresh_failure = failed_at(thread).is_some_and(|at| {
        snoozed_at.is_none_or(|snoozed| ms(at).is_some_and(|failed| failed > snoozed))
    });
    is_blocked(thread) || fresh_question || fresh_failure
}

/// `effectiveSnoozed`: hidden while the wake time is ahead and nothing
/// raised the thread's hand.
pub fn effective_snoozed(thread: &Thread, now: DateTime<Utc>) -> bool {
    match ms(thread.snoozed_until.as_deref()) {
        Some(wake) if wake > now.timestamp_millis() => !raised_hand(thread),
        _ => false,
    }
}

/// `isSnoozedForNotification`: whether the thread finishes in silence, asleep now or when its run
/// ended.
pub fn finishes_asleep(thread: &Thread, now: DateTime<Utc>) -> bool {
    if effective_snoozed(thread, now) {
        return true;
    }
    let run = thread.latest_run.as_ref();
    let ended = run.and_then(|run| crate::timeline::parse_time(run.completed_at.as_deref()?));
    ended.is_some_and(|ended| {
        let before =
            ms(thread.snoozed_at.as_deref()).is_some_and(|at| ended.timestamp_millis() < at);
        !before && effective_snoozed(thread, ended)
    })
}

/// `threadWokeAt`: when a snoozed thread woke (its wake time, or what
/// raised its hand), or `None` while it still sleeps or never snoozed.
pub fn woke_at(thread: &Thread, now: DateTime<Utc>) -> Option<String> {
    let until = thread.snoozed_until.as_deref()?;
    let wake = ms(Some(until))?;
    if raised_hand(thread) {
        let snoozed_at = ms(thread.snoozed_at.as_deref());
        // The later of the two, when both woke it.
        let latest = [asked_at(thread), failed_at(thread).flatten()]
            .into_iter()
            .flatten()
            .filter(|at| ms(Some(at)) > snoozed_at)
            .max_by_key(|at| ms(Some(at)));
        let runtime = thread.runtime.as_ref().map(|r| r.updated_at.as_str());
        let woke = latest.or(runtime).or(thread.snoozed_at.as_deref());
        return woke.map(str::to_owned);
    }
    (wake <= now.timestamp_millis()).then(|| until.to_owned())
}

/// `snoozeWakeLabel`: time left until the wake ("45m", "3h", "2d"), "∞" without an end. It counts
/// the clock's minutes, so that "In 1 hour" reads "1h", and never "60m" or "24h".
pub fn wake_label(until: &str, now: DateTime<Utc>) -> String {
    let Some(wake) = ms(Some(until)) else {
        return "now".into();
    };
    if Some(wake) >= ms(Some(INDEFINITE_UNTIL)) {
        return "∞".into();
    }
    let now = now.timestamp_millis();
    if wake <= now {
        return "now".into();
    }
    let minutes = (wake.div_euclid(60_000) - now.div_euclid(60_000)).max(1);
    match minutes {
        ..60 => format!("{minutes}m"),
        // Rounded up.
        60..1440 => format!("{}h", (minutes + 59) / 60),
        _ => format!("{}d", (minutes + 1439) / 1440),
    }
}

/// `ThreadStatusLine`'s words for a snoozed thread, which round as the list does.
pub fn status_label(until: Option<&str>, now: DateTime<Utc>) -> String {
    match until.map(|until| wake_label(until, now)).as_deref() {
        None | Some("∞" | "now") => "Snoozed".into(),
        Some(left) => format!("Snoozed, {left} left"),
    }
}

/// `CustomSnoozeInput`: a local date and time, or an elapsed duration.
pub enum CustomSnooze {
    At(NaiveDateTime),
    /// An amount of minutes, hours or days (unit 0, 1, 2).
    For(String, usize),
}

/// `resolveCustomSnooze`: the wake time in the future, or `None` for a past,
/// nonexistent (DST gap) or non-positive choice.
pub fn resolve_custom(input: &CustomSnooze, now: DateTime<Utc>) -> Option<String> {
    let wake = match input {
        CustomSnooze::For(amount, unit) => {
            let amount: f64 = amount.trim().parse().ok().filter(|a: &f64| a.is_finite())?;
            if amount <= 0.0 {
                return None;
            }
            let unit_ms = [60_000.0, 3_600_000.0, 86_400_000.0][(*unit).min(2)];
            // An amount typed past the dates chrono holds is no wake time; adding it panics.
            let delay = Duration::try_milliseconds((amount * unit_ms) as i64)?;
            now.checked_add_signed(delay)?
        }
        CustomSnooze::At(naive) => {
            occurrence(naive, &now.with_timezone(&Local))?.with_timezone(&Utc)
        }
    };
    (wake > now).then(|| iso(wake))
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate};
    use pluto_core::model::{PendingRequestSummary, RunSummary, RuntimeSummary};

    use super::*;

    #[test]
    fn custom_snoozes_must_lie_ahead() {
        let now = Utc.with_ymd_and_hms(2026, 10, 21, 10, 0, 0).unwrap();
        assert_eq!(
            resolve_custom(&CustomSnooze::For("2".into(), 1), now).as_deref(),
            Some("2026-10-21T12:00:00.000Z")
        );
        assert_eq!(
            resolve_custom(&CustomSnooze::For("1.5".into(), 0), now).as_deref(),
            Some("2026-10-21T10:01:30.000Z")
        );
        assert!(resolve_custom(&CustomSnooze::For("0".into(), 2), now).is_none());
        assert!(resolve_custom(&CustomSnooze::For("x".into(), 2), now).is_none());
        let past = (now - Duration::hours(30))
            .with_timezone(&Local)
            .naive_local();
        assert!(resolve_custom(&CustomSnooze::At(past), now).is_none());
        let ahead = (now + Duration::hours(30))
            .with_timezone(&Local)
            .naive_local();
        assert!(resolve_custom(&CustomSnooze::At(ahead), now).is_some());
    }

    fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    /// "label | when" for each row of the menu.
    fn menu(saved: Value, now: DateTime<Local>) -> Vec<String> {
        let config = serde_json::json!({"settings": {"snoozePresets": saved}});
        presets(&config, now)
            .iter()
            .map(|preset| format!("{} | {}", preset.label, preset.when))
            .collect()
    }

    #[test]
    fn a_server_without_presets_offers_the_defaults() {
        let labels = |now| -> Vec<String> {
            let presets = presets(&Value::Null, now);
            presets.into_iter().map(|p| p.label).collect()
        };
        // Tuesday afternoon: every preset is offered, the soonest first.
        assert_eq!(
            labels(local(2026, 10, 20, 14, 0)),
            [
                "In 1 hour",
                "In 3 hours",
                "This evening",
                "Tomorrow",
                "Next week",
                "Indefinitely"
            ]
        );
        assert_eq!(
            labels(local(2026, 10, 20, 17, 30)),
            [
                "This evening",
                "In 1 hour",
                "In 3 hours",
                "Tomorrow",
                "Next week",
                "Indefinitely"
            ]
        );
        // The evening has passed.
        assert_eq!(
            labels(local(2026, 10, 20, 18, 0)),
            [
                "In 1 hour",
                "In 3 hours",
                "Tomorrow",
                "Next week",
                "Indefinitely"
            ]
        );
    }

    #[test]
    fn two_options_for_the_same_minute_are_one_row() {
        // On a Sunday, next Monday 9:00 is tomorrow 9:00.
        let sunday = presets(&Value::Null, local(2026, 10, 25, 20, 0));
        let ids: Vec<&str> = sunday.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            ["after:60", "after:180", "at:tomorrow:09:00", "indefinite"]
        );
        // On a Monday, it is in a week, where a weekday alone would mean today.
        let monday = presets(&Value::Null, local(2026, 10, 26, 20, 0));
        let next_week = &monday[monday.len() - 2];
        assert_eq!(next_week.when, "Nov 2 9:00 AM");
    }

    #[test]
    fn the_users_own_times_read_like_upstream() {
        use serde_json::json;
        let at = |day: &str, time: &str| json!({"kind": "at", "day": day, "time": time});
        let after = |minutes: u32| json!({"kind": "after", "minutes": minutes});
        // Wednesday, 23:30.
        assert_eq!(
            menu(
                json!([
                    after(43_200),
                    at("wednesday", "08:05"),
                    after(1),
                    after(90),
                    after(1440),
                    at("friday", "14:00"),
                    at("monday", "09:00"),
                    at("today", "23:45"),
                    {"kind": "at", "day": "today", "time": "08:00"},
                    {"kind": "sunrise"},
                ]),
                local(2026, 12, 23, 23, 30)
            ),
            [
                "In 1 minute | 11:31 PM",
                "This evening | 11:45 PM",
                "In 90 minutes | Thu 1:00 AM",
                "In 1 day | Thu 11:30 PM",
                "Friday | 2:00 PM",
                "Next week | Mon 9:00 AM",
                "Next Wednesday | 8:05 AM",
                "In 30 days | Jan 22, 2027 11:30 PM",
                "Indefinitely | ",
            ]
        );
        assert_eq!(
            menu(
                json!([
                    at("today", "11:59"),
                    at("today", "12:00"),
                    at("today", "17:00")
                ]),
                local(2026, 12, 23, 8, 0)
            ),
            [
                "This morning | 11:59 AM",
                "This afternoon | 12:00 PM",
                "This evening | 5:00 PM",
                "Indefinitely | "
            ]
        );
        assert_eq!(
            menu(json!([]), local(2026, 12, 23, 8, 0)),
            ["Indefinitely | "]
        );
    }

    #[test]
    fn a_snooze_without_an_end_is_sent_as_the_server_names_it() {
        let presets = presets(&Value::Null, Local::now());
        let until = pick(&presets, "indefinite", Utc::now()).unwrap();
        assert_eq!(until, INDEFINITE_UNTIL);
        assert_eq!(wake_label(&until, Utc::now()), "∞");
        let thread = Thread {
            snoozed_until: Some(until),
            ..Default::default()
        };
        assert!(effective_snoozed(&thread, Utc::now()));
        assert_eq!(woke_at(&thread, Utc::now()), None);
    }

    #[test]
    fn a_menu_left_open_past_midnight_gives_the_times_it_shows() {
        let opened = local(2026, 12, 23, 23, 50);
        let shown = presets(&Value::Null, opened);
        let picked = |id: &str, now: DateTime<Local>| {
            let until = pick(&shown, id, now.with_timezone(&Utc))?;
            Some(parse_time(&until).unwrap().with_timezone(&Local))
        };
        let nine = local(2026, 12, 24, 9, 0);
        let after_midnight = local(2026, 12, 24, 0, 5);
        assert_eq!(picked("at:tomorrow:09:00", after_midnight), Some(nine));
        // A duration counts from the choice.
        let an_hour_later = after_midnight + Duration::hours(1);
        assert_eq!(picked("after:60", after_midnight), Some(an_hour_later));
        assert_eq!(picked("at:tomorrow:09:00", nine), None, "it has passed");
        assert_eq!(picked("at:friday:09:00", opened), None, "never offered");
    }

    #[test]
    fn wake_labels_round_up() {
        let now = Utc::now();
        let label = |minutes: i64| wake_label(&iso(now + Duration::minutes(minutes)), now);
        assert_eq!(label(45), "45m");
        assert_eq!(label(61), "2h");
        assert_eq!(label(60 * 30), "2d");
        assert_eq!(label(-5), "now");
    }

    #[test]
    fn wake_labels_count_the_minutes_of_the_clock() {
        // 9:00:20: "In 1 hour", taken at 9:00:00, reads as it was asked.
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 9, 0, 20).unwrap();
        let label = |seconds: i64| wake_label(&iso(now + Duration::seconds(seconds)), now);
        assert_eq!(label(10), "1m", "this minute");
        assert_eq!(label(45), "1m", "9:01:05");
        assert_eq!(label(59 * 60 + 39), "59m", "9:59:59");
        assert_eq!(label(59 * 60 + 40), "1h", "10:00:00, not 60m");
        assert_eq!(label(60 * 60 + 39), "1h", "10:00:59");
        assert_eq!(label(60 * 60 + 40), "2h", "10:01:00");
        assert_eq!(label(24 * 60 * 60 - 21), "24h", "tomorrow 8:59:59");
        assert_eq!(label(24 * 60 * 60 - 20), "1d", "tomorrow 9:00:00, not 24h");
        assert_eq!(label(0), "now");
    }

    /// The time in Paris in 2026, as chrono tells a computer's own on Linux: of the two times of
    /// a repeated hour, winter's comes first, although it is the later one.
    #[derive(Clone, Copy, Debug)]
    struct Paris;

    impl Paris {
        const SUMMER: i32 = 2 * 3600;
        const WINTER: i32 = 3600;

        fn offset(seconds: i32) -> FixedOffset {
            FixedOffset::east_opt(seconds).unwrap()
        }

        fn at(month: u32, day: u32, hour: u32, minute: u32, offset: i32) -> DateTime<Paris> {
            Paris::offset(offset)
                .with_ymd_and_hms(2026, month, day, hour, minute, 0)
                .unwrap()
                .with_timezone(&Paris)
        }
    }

    impl TimeZone for Paris {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Paris
        }

        fn offset_from_local_date(&self, day: &NaiveDate) -> LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
        }

        fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> LocalResult<FixedOffset> {
            let hour = |month, day, hour| {
                let day = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
                day.and_hms_opt(hour, 0, 0).unwrap()
            };
            let (summer, winter) = (Paris::offset(Self::SUMMER), Paris::offset(Self::WINTER));
            if (hour(3, 29, 2)..hour(3, 29, 3)).contains(at) {
                LocalResult::None
            } else if (hour(10, 25, 2)..hour(10, 25, 3)).contains(at) {
                LocalResult::Ambiguous(winter, summer)
            } else if (hour(3, 29, 3)..hour(10, 25, 2)).contains(at) {
                LocalResult::Single(summer)
            } else {
                LocalResult::Single(winter)
            }
        }

        fn offset_from_utc_date(&self, day: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
        }

        fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> FixedOffset {
            let one = |month, day| {
                let day = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
                day.and_hms_opt(1, 0, 0).unwrap()
            };
            let summer = (one(3, 29)..one(10, 25)).contains(at);
            Paris::offset(if summer { Self::SUMMER } else { Self::WINTER })
        }
    }

    #[test]
    fn a_time_that_the_end_of_summer_repeats_comes_at_its_first_occurrence_ahead() {
        let (summer, winter) = (Paris::SUMMER, Paris::WINTER);
        let half_past_two =
            |now: DateTime<Paris>, days| local_at(&now, days, 2, 30).map(|at| at.fixed_offset());
        let first = Paris::at(10, 25, 2, 30, summer).fixed_offset();
        let second = Paris::at(10, 25, 2, 30, winter).fixed_offset();
        assert_eq!(second - first, Duration::hours(1));
        // The day before, and that night.
        assert_eq!(
            half_past_two(Paris::at(10, 24, 9, 0, summer), 1),
            Some(first)
        );
        assert_eq!(
            half_past_two(Paris::at(10, 25, 2, 29, summer), 0),
            Some(first)
        );
        // Between the two, then past both.
        assert_eq!(
            half_past_two(Paris::at(10, 25, 2, 30, summer), 0),
            Some(second)
        );
        assert_eq!(
            half_past_two(Paris::at(10, 25, 2, 10, winter), 0),
            Some(second)
        );
        assert_eq!(
            half_past_two(Paris::at(10, 25, 4, 0, winter), 0),
            Some(second)
        );
    }

    #[test]
    fn a_time_that_the_start_of_summer_skips_comes_an_hour_later() {
        let eve = Paris::at(3, 28, 9, 0, Paris::WINTER);
        let half_past_two = local_at(&eve, 1, 2, 30).unwrap();
        assert_eq!(half_past_two, Paris::at(3, 29, 3, 30, Paris::SUMMER));
        assert_eq!(
            half_past_two.naive_local().to_string(),
            "2026-03-29 03:30:00"
        );
        // A date typed for that hour does not exist.
        let typed = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap();
        assert!(occurrence(&typed.and_hms_opt(2, 30, 0).unwrap(), &eve).is_none());
    }

    const AT_NINE: &str = "2026-12-24T09:00:00.000Z";

    /// A thread snoozed at 9:00 without an end.
    fn asleep(change: impl FnOnce(&mut Thread)) -> Thread {
        let mut thread = Thread {
            snoozed_at: Some(AT_NINE.into()),
            snoozed_until: Some(INDEFINITE_UNTIL.into()),
            ..Default::default()
        };
        change(&mut thread);
        thread
    }

    fn noon() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    /// `Some(when)` for a thread that woke, `None` for one that sleeps.
    fn wakes(change: impl FnOnce(&mut Thread)) -> Option<String> {
        let thread = asleep(change);
        let woke = woke_at(&thread, noon());
        assert_eq!(woke.is_none(), effective_snoozed(&thread, noon()));
        woke
    }

    fn run(status: &str, completed_at: Option<&str>) -> Option<RunSummary> {
        Some(RunSummary {
            status: status.into(),
            completed_at: completed_at.map(str::to_owned),
            ..Default::default()
        })
    }

    fn runtime(status: &str, updated_at: &str) -> Option<RuntimeSummary> {
        Some(RuntimeSummary {
            status: status.into(),
            updated_at: updated_at.into(),
            ..Default::default()
        })
    }

    /// The question or approval that waits since `created_at`.
    fn asks(thread: &mut Thread, kind: &str, created_at: &str) {
        thread.has_pending_user_input = kind == "user_input";
        thread.has_pending_approvals = !matches!(kind, "user_input" | "auth_refresh");
        thread.pending_runtime_request = Some(PendingRequestSummary {
            id: "request".into(),
            kind: kind.into(),
            created_at: created_at.into(),
            ..Default::default()
        });
    }

    const TEN: &str = "2026-12-24T10:00:00.000Z";
    const EIGHT: &str = "2026-12-24T08:00:00.000Z";

    #[test]
    fn a_completed_run_never_ends_a_snooze() {
        assert_eq!(wakes(|_| {}), None);
        assert_eq!(
            wakes(|thread| {
                thread.latest_run = run("completed", Some(TEN));
                thread.runtime = runtime("idle", TEN);
            }),
            None
        );
    }

    #[test]
    fn a_failure_since_the_snooze_ends_it() {
        let failed = |status: &'static str, at: &'static str| {
            wakes(move |thread| {
                thread.latest_run = run("failed", Some(at));
                // It changes with more than failures.
                thread.runtime = runtime(status, "2026-12-24T11:00:00.000Z");
            })
        };
        assert_eq!(failed("failed", TEN).as_deref(), Some(TEN));
        assert_eq!(failed("error", TEN).as_deref(), Some(TEN));
        assert_eq!(failed("failed", EIGHT), None, "it had failed already");
        assert_eq!(failed("idle", TEN), None);
        // A runtime that failed without a run tells by its own time.
        let alone = wakes(|thread| thread.runtime = runtime("failed", TEN));
        assert_eq!(alone.as_deref(), Some(TEN));
        assert_eq!(wakes(|t| t.runtime = runtime("failed", EIGHT)), None);
    }

    #[test]
    fn only_a_new_question_ends_a_snooze() {
        let asked = |kind: &'static str, at: &'static str| {
            wakes(move |thread| {
                thread.runtime = runtime("running", EIGHT);
                asks(thread, kind, at);
            })
        };
        assert_eq!(asked("user_input", EIGHT), None, "asked before: later");
        assert_eq!(asked("user_input", AT_NINE), None);
        assert_eq!(asked("user_input", TEN).as_deref(), Some(TEN));
        assert!(asked("user_input", "").is_some(), "no time to tell by");
        // An approval, or a sign-in, blocks the agent whenever it was asked.
        assert!(asked("command_approval", EIGHT).is_some());
        assert!(asked("auth_refresh", EIGHT).is_some());
        assert!(wakes(|t| t.pending_subagent_request = Some("request".into())).is_some());
    }

    /// Such as a sign-in link to open: no request tells when it was asked, its own time does.
    #[test]
    fn work_that_waits_for_the_user_ends_a_snooze_as_a_question_does() {
        let waits = |at: &'static str| {
            move |thread: &mut Thread| {
                thread.has_pending_user_input = true;
                thread.pending_background_tasks = vec![serde_json::json!({"kind": "command",
                    "awaited": true, "needsUserAction": true, "needsUserActionAt": at})];
            }
        };
        assert_eq!(wakes(waits(EIGHT)), None, "it waited already");
        assert_eq!(wakes(waits(TEN)).as_deref(), Some(TEN));
        // The last of the two asks.
        let woke = wakes(|thread| {
            asks(thread, "user_input", EIGHT);
            waits(TEN)(thread);
        });
        assert_eq!(woke.as_deref(), Some(TEN));
    }

    #[test]
    fn pending_input_wakes_a_snoozed_thread() {
        let now = Utc::now();
        let mut thread = Thread {
            snoozed_until: Some(iso(now + Duration::hours(1))),
            snoozed_at: Some(iso(now - Duration::minutes(1))),
            ..Default::default()
        };
        assert!(effective_snoozed(&thread, now));
        // Asked nobody knows when.
        thread.has_pending_user_input = true;
        assert!(!effective_snoozed(&thread, now));
    }

    #[test]
    fn a_thread_with_a_question_can_be_snoozed_and_not_one_with_an_approval() {
        let can = |kind: &str| {
            let mut thread = Thread::default();
            asks(&mut thread, kind, EIGHT);
            can_snooze(&thread, noon())
        };
        assert!(can("user_input"));
        assert!(!can("command_approval"));
        assert!(!can("auth_refresh"));
        let waits = Thread {
            pending_subagent_request: Some("request".into()),
            ..Default::default()
        };
        assert!(!can_snooze(&waits, noon()));
        let queued = Thread {
            runtime: runtime("queued", TEN),
            ..Default::default()
        };
        assert!(!can_snooze(&queued, noon()));
    }
}
