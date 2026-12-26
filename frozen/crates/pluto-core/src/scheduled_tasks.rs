//! Scheduled tasks as T3 v0.1.17 tells them (`scheduledTask.ts`).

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
}
