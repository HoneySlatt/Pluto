//! The list that a person works through (`workflowInbox.logic.ts`): the questions that wait, or
//! every run, each decided where it stands.

use std::collections::HashSet;
use std::sync::Arc;

use super::{Listing, Node, Question, QuestionKey, Run, Tree};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Question(QuestionKey),
    Run(String),
}

/// A question with its run, or a whole piece of work with the first question open in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: RowKey,
    /// The run that asks, or the piece of work.
    pub run_id: String,
    /// None while the server lists a question without its run.
    pub run: Option<Arc<Run>>,
    pub ask: Option<Arc<Question>>,
}

impl Row {
    pub fn title(&self) -> &str {
        let run = self.run.as_ref().map(|run| run.title.as_str());
        let ask = self.ask.as_ref().map(|ask| ask.title.as_str());
        run.or(ask).unwrap_or(&self.run_id)
    }

    /// The question's row, whichever list it is in.
    pub fn of_question(listing: &Listing, question: &Arc<Question>) -> Self {
        Self {
            key: RowKey::Question(question.key()),
            run_id: question.run.clone(),
            run: listing.run(&question.run).cloned(),
            ask: Some(question.clone()),
        }
    }

    pub fn of_run(node: &Node) -> Self {
        Self {
            key: RowKey::Run(node.run.id.clone()),
            run_id: node.run.id.clone(),
            run: Some(node.run.clone()),
            ask: node.question().cloned(),
        }
    }

    pub fn asks(&self) -> Option<QuestionKey> {
        self.ask.as_ref().map(|ask| ask.key())
    }

    fn has(&self, text: &str) -> bool {
        let mut said = vec![self.title()];
        said.extend(self.ask.as_ref().map(|ask| ask.title.as_str()));
        if let Some(run) = &self.run {
            said.push(&run.workflow);
            said.extend(run.tags.iter().map(String::as_str));
        }
        let said = said.join(" ").to_lowercase();
        let text = text.to_lowercase();
        text.split_whitespace().all(|word| said.contains(word))
    }
}

/// What the list is narrowed to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub text: String,
    /// The questions of this kind alone; an empty one is that of the questions asked without any.
    pub kind: Option<String>,
    pub newest_first: bool,
    /// The runs of this workflow alone, or that invoked one.
    pub workflow: Option<String>,
    /// With the runs that their workflow skipped.
    pub skipped: bool,
}

/// The kind a question is listed under.
fn kind(question: &Question) -> &str {
    question.kind.as_deref().unwrap_or_default()
}

impl Filter {
    /// The questions as shown: the open ones, and those that `kept` has from this session, which
    /// keep their place so that nothing moves when one is answered (`workflowInboxQueue`).
    pub fn questions(&self, listing: &Listing, kept: &[Row]) -> Vec<Row> {
        let open = listing.questions.iter();
        let mut rows: Vec<Row> = open.map(|ask| Row::of_question(listing, ask)).collect();
        let keys: HashSet<RowKey> = rows.iter().map(|row| row.key.clone()).collect();
        rows.extend(kept.iter().filter(|row| !keys.contains(&row.key)).cloned());
        rows.retain(|row| {
            let ask = row.ask.as_deref();
            let wanted = self.kind.as_deref();
            wanted.is_none_or(|wanted| ask.is_some_and(|ask| kind(ask) == wanted))
                && row.has(&self.text)
        });
        rows.sort_by(|left, right| {
            let asked = |row: &Row| row.ask.as_ref().map(|ask| ask.asked_at.clone());
            let order = asked(left).cmp(&asked(right));
            let order = if self.newest_first {
                order.reverse()
            } else {
                order
            };
            order.then_with(|| left.asks().cmp(&right.asks()))
        });
        rows
    }

    /// The runs as shown. The one that was picked stays, though its workflow skipped it. So does the
    /// question that it was picked with: no other takes its place in the row, and the server may
    /// list the run no more.
    pub fn runs(&self, tree: &Tree, picked: Option<&Row>) -> Vec<Row> {
        let work = picked.and_then(|row| tree.root_of(&row.run_id));
        let work = work.map(|node| node.run.id.as_str());
        let roots = tree.roots.iter().filter(|node| {
            let skipped = node.run.status == super::Status::Skipped;
            let workflow = self.workflow.as_deref();
            workflow.is_none_or(|name| node.involves(name))
                && (self.skipped || !skipped || work == Some(&node.run.id))
        });
        let mut rows: Vec<Row> = roots.map(Row::of_run).collect();
        if let Some(picked) = picked.filter(|row| row.ask.is_some()) {
            match rows.iter_mut().find(|row| Some(&*row.run_id) == work) {
                Some(row) => row.ask.clone_from(&picked.ask),
                None if work.is_none() => rows.insert(0, picked.clone()),
                // The filter leaves it out.
                None => {}
            }
        }
        rows.retain(|row| row.has(&self.text));
        rows
    }

    /// The kinds of the open questions with how many there are of each, in the order they first
    /// appear. The one picked stays, so that it can be undone.
    pub fn kinds(
        &self,
        listing: &Listing,
        answered: impl Fn(&QuestionKey) -> bool,
    ) -> Vec<(String, usize)> {
        let mut kinds: Vec<(String, usize)> = Vec::new();
        let open = listing.questions.iter().filter(|ask| !answered(&ask.key()));
        for ask in open {
            match kinds.iter_mut().find(|(known, _)| known == kind(ask)) {
                Some((_, count)) => *count += 1,
                None => kinds.push((kind(ask).to_owned(), 1)),
            }
        }
        if let Some(picked) = &self.kind
            && !kinds.iter().any(|(known, _)| known == picked)
        {
            kinds.push((picked.clone(), 0));
        }
        kinds
    }
}

impl Row {
    /// Where the list goes once `from` is answered: the next one open after it, else the nearest
    /// before it, else nowhere (`workflowInboxNext`).
    pub fn next(rows: &[Self], from: &RowKey, open: impl Fn(&Self) -> bool) -> Option<RowKey> {
        let at = rows.iter().position(|row| row.key == *from);
        let (before, after) = match at {
            Some(at) => (&rows[..at], &rows[at + 1..]),
            None => (&rows[..0], rows),
        };
        let next = after.iter().find(|row| open(row));
        let next = next.or_else(|| before.iter().rev().find(|row| open(row)));
        next.map(|row| row.key.clone())
    }

    /// The open row after `from`, or before it when `back`, which stays put at either end
    /// (`workflowInboxStep`).
    pub fn step(
        rows: &[Self],
        from: Option<&RowKey>,
        back: bool,
        open: impl Fn(&Self) -> bool,
    ) -> Option<RowKey> {
        let stops = rows
            .iter()
            .filter(|row| open(row) || Some(&row.key) == from);
        let stops: Vec<&Self> = stops.collect();
        let at = stops.iter().position(|row| Some(&row.key) == from);
        let row = match (at, back) {
            (Some(at), false) => stops.get(at + 1).or(stops.last()),
            (Some(at), true) => stops.get(at.saturating_sub(1)),
            (None, false) => stops.first(),
            (None, true) => stops.last(),
        };
        row.map(|row| row.key.clone())
    }
}
