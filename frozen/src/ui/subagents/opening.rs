//! A workflow's phases and agents in the thread that opens with its script
//! (`WorkflowOpeningBlock.tsx`). The thread that launched it records them: while a workflow's
//! thread is on screen that one is followed too, as T3 does, and no other thread has its own
//! followed for it.
//!
//! Not ported: these names in the thread's search.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{Pos2, Rect, Sense, Ui, Vec2};

use super::card::Side;
use super::overview::{self, Opening, Phase};
use super::{Pick, ROW, text_before};
use crate::app::App;
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::widgets;

/// A phase's title over its agents (`pb-0.5`).
const TITLE: f32 = 22.0;
/// `gap-3`, between the phases.
const GAP: f32 = 12.0;

impl App {
    /// `workflowOpeningParentThreadId`: the thread whose records say what the workflow in the
    /// thread `id` does, when `id` is one.
    pub(crate) fn workflow_parent(&self, id: &str) -> Option<&Arc<Thread>> {
        let thread = self.listed_thread(id)?;
        if !thread.is_provider_native_subagent() || !self.open_detail(id)?.opens_with_a_workflow() {
            return None;
        }
        self.listed_thread(thread.lineage.parent_thread_id.as_deref()?)
    }

    /// The workflow of the thread being drawn; none until its parent's content came.
    pub(crate) fn workflow_opening(&self) -> Option<Arc<Opening>> {
        let id = self.selected.as_deref()?;
        let parent = &self.workflow_parent(id)?.id;
        let revision = self.detail_revision(parent);
        self.subagents.openings.get(id, revision, || {
            let detail = self.open_detail(parent)?;
            overview::opening(&detail, id).map(Arc::new)
        })
    }

    /// Its phases, then its agents without one. An agent that has a thread opens it.
    pub(crate) fn workflow_agents(&mut self, ui: &mut Ui, opening: &Opening, width: f32) {
        let Some(workflow) = &opening.row.workflow else {
            return;
        };
        let mut picked = None;
        let phases = workflow.phases.iter();
        let groups = phases.map(|phase| (Some(phase), &phase.members));
        let rest = (!workflow.unphased.is_empty()).then_some((None, &workflow.unphased));
        for (phase, members) in groups.chain(rest) {
            if let Some(phase) = phase {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, TITLE), Sense::hover());
                phase_title(ui, rect, phase);
            }
            let size = Vec2::new(width, ROW * members.len() as f32 + GAP);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            for (at, member) in members.iter().enumerate() {
                let top = rect.top() + ROW * at as f32;
                let line = Vec2::new(width, ROW);
                let line = Rect::from_min_size(Pos2::new(rect.left(), top), line);
                if !ui.is_rect_visible(line) {
                    continue;
                }
                let row = &opening.row;
                let pick = self.subagent_member_row(ui, line, row, member, 0, Side::Top);
                picked = pick.or(picked);
                if overview::working(member.status) {
                    // How long it has worked, in seconds.
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
            }
        }
        if let Some(Pick::Open(id, intent)) = picked {
            self.open_related_thread(&id, Some(intent));
        }
    }
}

fn phase_title(ui: &Ui, rect: Rect, phase: &Phase) {
    let muted = theme::muted_foreground();
    let center = rect.top() + 10.0;
    let count = format!("{}/{}", phase.settled(), phase.members.len());
    let small = font(11.0, Weight::Regular);
    let right = rect.right() - 8.0;
    // Beside the title, but never cut for it.
    let room = widgets::text_width(ui, &count, small.clone()).ceil() + 8.0;
    let title = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, center - 10.0),
        Pos2::new(right - room, center + 10.0),
    );
    let medium = font(11.0, Weight::Medium);
    let shown = widgets::text_in(ui, title, &phase.title, medium, muted);
    text_before(
        ui,
        title.left() + shown + room,
        center,
        &count,
        small,
        muted,
    );
}
