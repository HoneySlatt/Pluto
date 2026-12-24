//! The glyph, the color and the word of what a pull request says of itself, the same wherever it
//! shows (`pullRequestPresentation.tsx`).

use eframe::egui::Color32;
use pluto_core::forge::Outcome;
use pluto_core::pull_requests::{CheckStatus, ChecksState, Decision, Standing};

use crate::theme;
use crate::ui::forge::AMBER;

const VIOLET: Color32 = Color32::from_rgb(0xc4, 0xb4, 0xff); // violet-300
const ZINC: Color32 = Color32::from_rgb(0x9f, 0x9f, 0xa9); // zinc-400

pub(crate) type Glyph = (&'static str, Color32);

/// `PULL_REQUEST_STATE_PRESENTATION`; a state from a later server has none of these colors.
pub(crate) fn state_glyph(standing: &Standing) -> Glyph {
    match standing {
        Standing::Open => (
            "git-pull-request-arrow",
            theme::alpha(theme::EMERALD_300, 0.9),
        ),
        Standing::Draft => ("git-pull-request-draft", theme::alpha(ZINC, 0.8)),
        Standing::Closed => ("git-pull-request-closed", theme::alpha(theme::RED_300, 0.9)),
        Standing::Merged => ("git-merge", theme::alpha(VIOLET, 0.9)),
        Standing::Unknown(_) => ("git-pull-request-arrow", theme::muted_foreground()),
    }
}

pub(super) fn check_glyph(status: &CheckStatus) -> Glyph {
    let muted = theme::muted_foreground();
    match status {
        CheckStatus::Pending => ("loader-circle", theme::alpha(AMBER, 0.9)),
        CheckStatus::ActionRequired => ("circle-dot", theme::alpha(AMBER, 0.9)),
        CheckStatus::Success => ("circle-check", theme::alpha(theme::EMERALD_300, 0.9)),
        CheckStatus::Failure => ("circle-x", theme::error()),
        CheckStatus::Cancelled => ("octagon-x", muted),
        CheckStatus::Skipped => ("circle-slash", muted),
        CheckStatus::Neutral | CheckStatus::Unknown(_) => ("circle-dashed", muted),
    }
}

pub(super) fn checks_glyph(state: ChecksState) -> Glyph {
    match state {
        ChecksState::None => ("circle-dot", theme::muted_foreground()),
        ChecksState::Passing => ("circle-check", theme::alpha(theme::EMERALD_300, 0.9)),
        ChecksState::Pending => ("circle-dot", theme::alpha(AMBER, 0.9)),
        ChecksState::Failing => ("circle-x", theme::error()),
    }
}

/// What a review said (`REVIEW_OUTCOME_PRESENTATION`), and what it is called once commits came after
/// it.
pub(super) fn outcome_glyph(outcome: Outcome) -> (Glyph, &'static str, &'static str) {
    match outcome {
        Outcome::Approved => (
            ("circle-check", theme::alpha(theme::EMERALD_300, 0.9)),
            "Approved",
            "Approved earlier changes",
        ),
        Outcome::ChangesRequested => (
            ("circle-x", theme::error_foreground()),
            "Changes requested",
            "Changes requested earlier changes",
        ),
        Outcome::Dismissed => (
            (
                "circle-dashed",
                theme::alpha(theme::muted_foreground(), 0.7),
            ),
            "Review dismissed",
            "Review dismissed earlier changes",
        ),
    }
}

/// What the reviews come to (`reviewDecisionPresentation`).
pub(super) fn decision_glyph(decision: &Decision) -> (Glyph, String) {
    let muted = theme::muted_foreground();
    let (icon, color, words) = match decision {
        Decision::Approved => (
            "user-check",
            theme::alpha(theme::EMERALD_300, 0.9),
            "Approved",
        ),
        Decision::ChangesRequested => (
            "user-round-x",
            theme::alpha(AMBER, 0.8),
            "Changes requested",
        ),
        Decision::Required => ("user-round", theme::alpha(muted, 0.6), "Awaiting review"),
        Decision::Unknown(word) => {
            return (("user-round", muted), pluto_core::forge::humanized(word));
        }
    };
    ((icon, color), words.to_owned())
}
