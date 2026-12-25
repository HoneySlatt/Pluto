//! How often the window is drawn while an agent works and nothing comes from the server: what
//! moves sets the pace, never the screen's own rate.

use super::side_by_side::list;
use super::*;

/// The frames the window asks for in two seconds, on a 240 Hz screen. The clock goes straight to
/// each one, as eframe's loop does.
fn frames(desk: &mut Desk) -> usize {
    let ctx = desk.harness.ctx.clone();
    let mut frame = eframe::Frame::_new_kittest();
    let start = ctx.input(|i| i.time) + 1.0;
    // The text cursor blinks for a while after the last key.
    let counted = start + crate::ui::composer_focus::BLINK_FOR + 1.0;
    let (mut time, mut frames) = (start, 0);
    while time < counted + 2.0 {
        let input = egui::RawInput {
            screen_rect: Some(ctx.content_rect()),
            time: Some(time),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            eframe::App::ui(desk.harness.state_mut(), ui, &mut frame)
        });
        output.textures_delta.clear();
        let wait = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        frames += usize::from(time >= counted);
        time += wait.as_secs_f64().max(1.0 / 240.0);
    }
    frames
}

/// The label moves 30 times in 2.2 s, and the seconds of its timers tick.
const LABEL: std::ops::RangeInclusive<usize> = 24..=34;
/// A spinner turns by 60 steps a second.
const SPINNER: std::ops::RangeInclusive<usize> = 110..=150;

fn working() -> Desk {
    let mut desk = Desk::new();
    let run = json!({"status": "running", "latestRunId": "r", "activeRunId": "r",
        "activityRunStatus": "running", "activityRunStartedAt": AT});
    let mut thread = row("a");
    let fields = run.as_object().expect("fields").clone();
    thread.as_object_mut().expect("a row").extend(fields);
    list(&mut desk, thread);
    let run = json!({"id": "r", "threadId": "a", "ordinal": 1, "status": "running",
        "startedAt": AT, "requestedAt": AT});
    desk.update("run.updated", run);
    desk
}

#[test]
fn a_thinking_agent_is_drawn_as_its_label_moves() {
    let mut desk = working();
    assert!(desk.shows("Thinking"), "{:?}", desk.texts());
    let frames = frames(&mut desk);
    assert!(LABEL.contains(&frames), "{frames} frames in two seconds");
}

#[test]
fn a_worktree_being_made_is_drawn_as_its_spinner_turns() {
    let mut desk = working();
    let setup = json!({"threadId": "a", "phase": "running", "startedAt": AT, "sequence": 1,
        "stages": [{"id": "setup-script", "status": "running", "startedAt": AT}]});
    desk.app()
        .worktree_setups
        .insert("a".into(), serde_json::from_value(setup).expect("a setup"));
    desk.steps(3);
    assert!(desk.shows("Setting up worktree…"), "{:?}", desk.texts());
    let frames = frames(&mut desk);
    assert!(SPINNER.contains(&frames), "{frames} frames in two seconds");
}
