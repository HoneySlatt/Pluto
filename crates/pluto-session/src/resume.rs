//! What a resume needs, kept up to date entry by entry: the seq the context runs from, the seqs
//! still open, and the commands of the last 24 hours (docs/adr/0076-the-session-logs-format.md,
//! docs/adr/0078-commands-recognised-for-24-hours.md). Each new segment's header records it.

use std::collections::BTreeSet;

use pluto_base::time::UnixMillis;
use pluto_log::entry::{Body, Entry};
use pluto_log::header::{RecentCommand, ResumePoint};

/// How long a command's id is recognised, in milliseconds
/// (docs/adr/0078-commands-recognised-for-24-hours.md).
pub const COMMANDS_KEPT_MS: i64 = 24 * 60 * 60 * 1000;

/// The resume point, as the entries written so far make it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tracker {
    context_from: u64,
    /// The `model.call`, `action.intent`, `approval.request` and `question.asked` without their
    /// outcome, answer or `interrupted`.
    open: BTreeSet<u64>,
    /// The `command` entries, oldest first, those older than 24 hours before the newest one
    /// dropped.
    commands: Vec<RecentCommand>,
    /// The engine's own id for the session, from the last `engine.session`.
    engine_session: Option<String>,
}

impl Tracker {
    /// The resume point a segment's header recorded.
    pub(crate) fn from_point(point: &ResumePoint) -> Self {
        Self {
            context_from: point.context_from.max(1),
            open: point.open.iter().copied().collect(),
            commands: point.commands.clone(),
            engine_session: point.engine_session.clone(),
        }
    }

    /// Takes `entry`, just written or read, into account.
    pub(crate) fn apply(&mut self, entry: &Entry) {
        let closes = |name: &str| entry.refs.get(name).copied();
        let closed = match &entry.body {
            Body::ModelCall(_)
            | Body::ActionIntent(_)
            | Body::ApprovalRequest(_)
            | Body::QuestionAsked(_) => {
                self.open.insert(entry.seq);
                None
            }
            Body::ModelOutcome(_) | Body::ActionOutcome(_) | Body::Interrupted(_) => {
                closes("intent")
            }
            Body::EngineSession(engine) => {
                self.engine_session = Some(engine.id.clone());
                None
            }
            Body::ApprovalAnswer(_) => closes("request"),
            Body::QuestionAnswered(_) => closes("question"),
            Body::Command(command) => {
                self.forget_commands_before(entry.at);
                self.commands.push(RecentCommand {
                    id: command.id,
                    digest: command.digest,
                    seq: entry.seq,
                    at: entry.at.0,
                });
                None
            }
            _ => None,
        };
        if let Some(seq) = closed {
            self.open.remove(&seq);
        }
    }

    /// The seqs still open.
    pub(crate) fn open(&self) -> &BTreeSet<u64> {
        &self.open
    }

    /// The seq the context runs from.
    pub(crate) fn context_from(&self) -> u64 {
        self.context_from
    }

    /// The engine's own id for the session, if an `engine.session` gave one.
    pub(crate) fn engine_session(&self) -> Option<&str> {
        self.engine_session.as_deref()
    }

    /// Takes `commands`, oldest first, as those before the entries still to be applied: for a
    /// header that held only the most recent of them.
    pub(crate) fn restore_commands(&mut self, commands: Vec<RecentCommand>) {
        self.commands = commands;
    }

    /// The commands of the 24 hours before `now`.
    pub(crate) fn recent_commands(&mut self, now: UnixMillis) -> Vec<RecentCommand> {
        self.forget_commands_before(now);
        self.commands.clone()
    }

    /// The resume point at `now`, for a new segment's header.
    pub(crate) fn point(&mut self, now: UnixMillis) -> ResumePoint {
        ResumePoint {
            context_from: self.context_from,
            open: self.open.iter().copied().collect(),
            commands: self.recent_commands(now),
            commands_cut: false,
            engine_session: self.engine_session.clone(),
        }
    }

    fn forget_commands_before(&mut self, now: UnixMillis) {
        let oldest = now.plus(-COMMANDS_KEPT_MS).0;
        self.commands.retain(|command| command.at >= oldest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluto_base::id::CommandId;
    use pluto_log::content::Digest;
    use pluto_log::kinds::{
        Answerer, ApprovalAnswer, ApprovalRequest, Command, Interrupted, ModelCall,
    };

    fn entry(seq: u64, at: i64, body: Body) -> Entry {
        Entry::new(seq, UnixMillis(at), body)
    }

    #[test]
    fn intents_and_requests_stay_open_until_their_answer_names_them() {
        let mut tracker = Tracker::from_point(&ResumePoint {
            context_from: 1,
            open: vec![3],
            commands: Vec::new(),
            commands_cut: false,
            engine_session: None,
        });
        let call = ModelCall {
            provider: "p".into(),
            model: "m".into(),
            digests: None,
            context: [1, 4],
        };
        tracker.apply(&entry(5, 0, Body::ModelCall(call)));
        tracker.apply(&entry(
            6,
            0,
            Body::ApprovalRequest(ApprovalRequest {
                request: "command".into(),
                action: None,
                detail: None,
            }),
        ));
        assert_eq!(
            tracker.open().iter().copied().collect::<Vec<_>>(),
            [3, 5, 6]
        );
        tracker.apply(&entry(7, 0, Body::Interrupted(Interrupted {})).with_ref("intent", 3));
        tracker.apply(
            &entry(
                8,
                0,
                Body::ApprovalAnswer(ApprovalAnswer {
                    decision: "accept".into(),
                    by: Answerer::Person,
                }),
            )
            .with_ref("request", 6),
        );
        assert_eq!(tracker.open().iter().copied().collect::<Vec<_>>(), [5]);
    }

    #[test]
    fn commands_are_kept_for_24_hours() {
        let mut tracker = Tracker::from_point(&ResumePoint::default());
        assert_eq!(tracker.context_from(), 1);
        let command = |seq: u64, at: i64| {
            entry(
                seq,
                at,
                Body::Command(Command {
                    id: CommandId::from_parts(at as u64, [seq as u8; 10]),
                    digest: Digest::of(&seq.to_le_bytes()),
                }),
            )
        };
        tracker.apply(&command(1, 1_000));
        tracker.apply(&command(2, 1_000 + COMMANDS_KEPT_MS));
        let seqs = |commands: Vec<RecentCommand>| {
            commands
                .into_iter()
                .map(|command| command.seq)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            seqs(tracker.recent_commands(UnixMillis(1_000 + COMMANDS_KEPT_MS))),
            [1, 2],
            "exactly 24 hours old is still recognised"
        );
        assert_eq!(
            seqs(tracker.point(UnixMillis(1_001 + COMMANDS_KEPT_MS)).commands),
            [2]
        );
    }
}
