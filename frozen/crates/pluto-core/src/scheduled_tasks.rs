//! Scheduled tasks as T3 v0.1.17 tells them (`scheduledTask.ts`), and what their form reads the
//! same way in both clients.

use serde_json::Value;

/// `reportedScheduledRunStatus`: how the last run of `task` stands: `never`, `running`, `succeeded`,
/// `failed`, or `queued`, which the server does not say itself. It says that a run succeeded as soon
/// as its message left: the agent may be yet to read it, or at work. The older server says no more.
pub fn reported_run_status(task: &Value) -> Option<&str> {
    let status = task["lastRunStatus"].as_str()?;
    Some(match status {
        "succeeded" if task["lastRunQueued"] == true => "queued",
        "succeeded" if task["lastRunInProgress"] == true => "running",
        _ => status,
    })
}

/// A time of day as the server keeps one, `HH:MM`; none for another text. Its contract takes an
/// hour of one digit too, which an agent may have saved, so the forms do
/// (`contracts/scheduledTask.ts`).
pub fn time_of_day(text: &str) -> Option<String> {
    let (hour, minute) = text.trim().split_once(':')?;
    let number = |text: &str, digits: std::ops::RangeInclusive<usize>, most: u8| {
        let digits = digits.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        let number: u8 = digits.then(|| text.parse().ok())??;
        (number <= most).then_some(number)
    };
    let hour = number(hour, 1..=2, 23)?;
    let minute = number(minute, 2..=2, 59)?;
    Some(format!("{hour:02}:{minute:02}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_run_succeeded_only_once_its_agent_is_done() {
        for (task, said) in [
            (json!({"lastRunStatus": "succeeded"}), Some("succeeded")),
            (
                json!({"lastRunStatus": "succeeded", "lastRunQueued": true}),
                Some("queued"),
            ),
            (
                json!({"lastRunStatus": "succeeded", "lastRunInProgress": true}),
                Some("running"),
            ),
            // Its message still waits: it is not the run that goes.
            (
                json!({"lastRunStatus": "succeeded", "lastRunQueued": true, "lastRunInProgress": true}),
                Some("queued"),
            ),
            (
                json!({"lastRunStatus": "failed", "lastRunInProgress": true}),
                Some("failed"),
            ),
            (
                json!({"lastRunStatus": "never", "lastRunQueued": true}),
                Some("never"),
            ),
            (
                json!({"lastRunStatus": "paused by a later server"}),
                Some("paused by a later server"),
            ),
            (json!({"lastRunStatus": 3}), None),
            (json!({}), None),
        ] {
            assert_eq!(reported_run_status(&task), said, "{task}");
        }
    }

    #[test]
    fn a_time_of_day_is_read_as_the_contract_has_it() {
        for (text, read) in [
            ("9:30", Some("09:30")),
            (" 09:30 ", Some("09:30")),
            ("0:00", Some("00:00")),
            ("23:59", Some("23:59")),
            ("24:00", None),
            ("9:5", None),
            ("9:60", None),
            ("009:30", None),
            ("+9:30", None),
            ("9h30", None),
            ("é:30", None),
            (":30", None),
            ("", None),
        ] {
            assert_eq!(time_of_day(text).as_deref(), read, "{text}");
        }
    }
}
