//! The snooze times the user chose (`snoozePresets` in `contracts/settings.ts`): what the server
//! keeps, and what may be added. The clients name them and give them a date.

use chrono::Weekday;
use serde_json::{Value, json};

/// The most the server keeps (`MAX_SNOOZE_PRESETS`).
pub const LIMIT: usize = 8;
/// The longest duration, 30 days (`MAX_SNOOZE_PRESET_MINUTES`).
pub const MAX_MINUTES: u32 = 30 * 24 * 60;
/// A wake that never comes: the thread sleeps until it is woken by hand
/// (`INDEFINITE_SNOOZE_UNTIL`).
pub const INDEFINITE_UNTIL: &str = "9999-12-31T23:59:59.000Z";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Today,
    Tomorrow,
    /// The next one after today.
    Next(Weekday),
}

impl Day {
    pub const ALL: [Day; 9] = [
        Day::Today,
        Day::Tomorrow,
        Day::Next(Weekday::Mon),
        Day::Next(Weekday::Tue),
        Day::Next(Weekday::Wed),
        Day::Next(Weekday::Thu),
        Day::Next(Weekday::Fri),
        Day::Next(Weekday::Sat),
        Day::Next(Weekday::Sun),
    ];

    /// `SnoozePresetDay`.
    pub fn wire(self) -> &'static str {
        match self {
            Day::Today => "today",
            Day::Tomorrow => "tomorrow",
            Day::Next(Weekday::Mon) => "monday",
            Day::Next(Weekday::Tue) => "tuesday",
            Day::Next(Weekday::Wed) => "wednesday",
            Day::Next(Weekday::Thu) => "thursday",
            Day::Next(Weekday::Fri) => "friday",
            Day::Next(Weekday::Sat) => "saturday",
            Day::Next(Weekday::Sun) => "sunday",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// That many minutes after the choice.
    After(u32),
    At {
        day: Day,
        hour: u32,
        minute: u32,
    },
    /// Something a later server added.
    Unknown,
}

/// One option, kept whole as the server sent it.
#[derive(Clone, Debug, PartialEq)]
pub struct SnoozePreset {
    pub when: When,
    raw: Value,
}

/// `HH:MM`, as the server writes it.
fn time(text: &str) -> Option<(u32, u32)> {
    let (hour, minute) = text.split_once(':')?;
    let two_digits = |part: &str| {
        let digits = part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse().ok()).flatten()
    };
    let (hour, minute): (u32, u32) = (two_digits(hour)?, two_digits(minute)?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

fn when(raw: &Value) -> Option<When> {
    match raw["kind"].as_str()? {
        "after" => {
            let minutes = u32::try_from(raw["minutes"].as_u64()?).ok()?;
            (1..=MAX_MINUTES)
                .contains(&minutes)
                .then_some(When::After(minutes))
        }
        "at" => {
            let name = raw["day"].as_str()?;
            let day = Day::ALL.into_iter().find(|day| day.wire() == name)?;
            let (hour, minute) = time(raw["time"].as_str()?)?;
            Some(When::At { day, hour, minute })
        }
        _ => None,
    }
}

impl From<Value> for SnoozePreset {
    fn from(raw: Value) -> Self {
        Self {
            when: when(&raw).unwrap_or(When::Unknown),
            raw,
        }
    }
}

impl SnoozePreset {
    pub fn new(when: When) -> Self {
        Self {
            raw: json!({}),
            when: When::Unknown,
        }
        .at(when)
    }

    /// The same option at another time. What else it carries stays, unless it becomes another
    /// kind of option.
    pub fn at(&self, when: When) -> Self {
        let kind = match when {
            When::After(_) => "after",
            When::At { .. } => "at",
            When::Unknown => return self.clone(),
        };
        let mut raw = if self.raw["kind"] == kind {
            self.raw.clone()
        } else {
            json!({"kind": kind})
        };
        match when {
            When::After(minutes) => raw["minutes"] = json!(minutes),
            When::At { day, hour, minute } => {
                raw["day"] = json!(day.wire());
                raw["time"] = json!(format!("{hour:02}:{minute:02}"));
            }
            When::Unknown => {}
        }
        Self { when, raw }
    }

    pub fn to_value(&self) -> Value {
        self.raw.clone()
    }

    /// `snoozePresetId`: two options with the same one say the same thing.
    pub fn id(&self) -> String {
        match self.when {
            When::After(minutes) => format!("after:{minutes}"),
            When::At { day, hour, minute } => format!("at:{}:{hour:02}:{minute:02}", day.wire()),
            When::Unknown => format!("unknown:{}", self.raw),
        }
    }
}

const fn at(day: Day, hour: u32) -> When {
    When::At {
        day,
        hour,
        minute: 0,
    }
}

/// `DEFAULT_SNOOZE_PRESETS`.
const DEFAULTS: [When; 5] = [
    When::After(60),
    When::After(180),
    at(Day::Today, 18),
    at(Day::Tomorrow, 9),
    at(Day::Next(Weekday::Mon), 9),
];

/// What "Add option" offers once the defaults are there.
const MORE: [When; 3] = [
    When::After(30),
    at(Day::Next(Weekday::Sat), 9),
    When::After(24 * 60),
];

pub fn defaults() -> Vec<SnoozePreset> {
    DEFAULTS.map(SnoozePreset::new).to_vec()
}

/// Whether this server keeps the user's own times: one that does always sends them.
pub fn supported(config: &Value) -> bool {
    config["settings"]["snoozePresets"].is_array()
}

/// The saved times, or the defaults on a server that keeps none.
pub fn saved(config: &Value) -> Vec<SnoozePreset> {
    match config["settings"]["snoozePresets"].as_array() {
        Some(presets) => presets.iter().cloned().map(SnoozePreset::from).collect(),
        None => defaults(),
    }
}

/// `sameSnoozePresets`: the order of the options is display only.
pub fn same(left: &[SnoozePreset], right: &[SnoozePreset]) -> bool {
    let ids = |presets: &[SnoozePreset]| {
        let mut ids: Vec<String> = presets.iter().map(SnoozePreset::id).collect();
        ids.sort_unstable();
        ids
    };
    ids(left) == ids(right)
}

/// `nextCandidate`: the option "Add option" adds.
pub fn candidate(presets: &[SnoozePreset]) -> SnoozePreset {
    DEFAULTS
        .into_iter()
        .chain(MORE)
        .find(|when| !presets.iter().any(|preset| preset.when == *when))
        .map_or_else(|| SnoozePreset::new(When::After(60)), SnoozePreset::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(raw: Value) -> SnoozePreset {
        SnoozePreset::from(raw)
    }

    #[test]
    fn saved_times_are_read_as_the_server_writes_them() {
        assert_eq!(
            preset(json!({"kind": "after", "minutes": 90})).when,
            When::After(90)
        );
        assert_eq!(
            preset(json!({"kind": "at", "day": "friday", "time": "07:45"})).when,
            When::At {
                day: Day::Next(Weekday::Fri),
                hour: 7,
                minute: 45
            }
        );
        for day in Day::ALL {
            let raw = json!({"kind": "at", "day": day.wire(), "time": "09:00"});
            let read = preset(raw.clone());
            assert_eq!(read.when, at(day, 9));
            assert_eq!(read.to_value(), raw);
            assert_eq!(SnoozePreset::new(read.when).to_value(), raw);
        }
    }

    #[test]
    fn what_cannot_be_read_is_unknown_and_goes_back_as_it_was() {
        for raw in [
            json!({"kind": "after"}),
            json!({"kind": "after", "minutes": 0}),
            json!({"kind": "after", "minutes": 43_201}),
            json!({"kind": "after", "minutes": 1.5}),
            json!({"kind": "after", "minutes": 4_294_967_297_u64}),
            json!({"kind": "at", "day": "today", "time": "24:00"}),
            json!({"kind": "at", "day": "today", "time": "9:00"}),
            json!({"kind": "at", "day": "today", "time": "+9:00"}),
            json!({"kind": "at", "day": "someday", "time": "09:00"}),
            json!({"kind": "sunrise", "city": "Oslo"}),
            json!("soon"),
            json!(null),
        ] {
            let read = preset(raw.clone());
            assert_eq!(read.when, When::Unknown, "{raw}");
            assert_eq!(read.to_value(), raw);
            assert_eq!(read.at(When::Unknown).to_value(), raw);
        }
    }

    #[test]
    fn a_change_keeps_what_else_the_option_carries() {
        let read = preset(json!({"kind": "after", "minutes": 60, "sound": "bell"}));
        assert_eq!(
            read.at(When::After(90)).to_value(),
            json!({"kind": "after", "minutes": 90, "sound": "bell"})
        );
        assert_eq!(
            read.at(at(Day::Today, 9)).to_value(),
            json!({"kind": "at", "day": "today", "time": "09:00"})
        );
    }

    #[test]
    fn a_server_that_keeps_none_leaves_the_defaults() {
        assert!(!supported(&json!({"settings": {}})));
        assert_eq!(saved(&json!({})), defaults());
        let empty = json!({"settings": {"snoozePresets": []}});
        assert!(supported(&empty) && saved(&empty).is_empty());
        assert_eq!(
            defaults().iter().map(SnoozePreset::id).collect::<Vec<_>>(),
            [
                "after:60",
                "after:180",
                "at:today:18:00",
                "at:tomorrow:09:00",
                "at:monday:09:00"
            ]
        );
    }

    #[test]
    fn the_order_of_the_options_is_no_difference() {
        let mut turned = defaults();
        turned.reverse();
        assert!(same(&turned, &defaults()));
        turned.pop();
        assert!(!same(&turned, &defaults()));
        let twice = [turned.clone(), vec![turned[0].clone()]].concat();
        assert!(!same(&twice, &defaults()), "as many options, not the same");
    }

    #[test]
    fn an_added_option_is_the_first_one_missing() {
        let mut presets = defaults();
        assert_eq!(candidate(&presets).id(), "after:30");
        presets.remove(1);
        assert_eq!(candidate(&presets).id(), "after:180");
        let all: Vec<SnoozePreset> = DEFAULTS
            .into_iter()
            .chain(MORE)
            .map(SnoozePreset::new)
            .collect();
        assert_eq!(all.len(), LIMIT);
        assert_eq!(candidate(&all).id(), "after:60");
    }
}
