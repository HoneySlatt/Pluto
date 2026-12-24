//! The switch of the workflows, and how many of their skipped runs the server keeps
//! (`LabsSettingsPanel.tsx`). T3 has them on its Labs page, which Pluto does not have: they stand
//! with what the agents do, in Settings → General. Both are the server's, so they do not show for
//! one project, nor for a server without workflows.

use pluto_core::workflows::{ENABLED, SKIPPED_KEPT};
use serde_json::json;

use super::Offer;
use crate::app::App;
use crate::ui::settings::{Control, Row, RowAction, default_server_setting};

const SWITCH: &str = "workflows";
const KEPT: &str = "workflow-skipped-runs";
const MOST_KEPT: i64 = 10_000;

impl App {
    pub(crate) fn workflow_rows(&self) -> Vec<Row> {
        let kept = self.state.config["settings"][SKIPPED_KEPT].as_i64();
        let default = default_server_setting(SKIPPED_KEPT).as_i64();
        let kept = kept.or(default).unwrap_or_default();
        let switch = Row {
            id: SWITCH.into(),
            title: "Workflows".into(),
            description: "Runs multi-step workflows from the files in this server's workflows \
                          folder. A workflow starts agents on its own, for example on a schedule, \
                          and they spend your quota. While off, nothing in that folder runs, and \
                          runs wait until it is on again."
                .into(),
            status: None,
            layers: false,
            reset: false,
            control: Control::Switch(self.has_workflows()),
        };
        let skipped = Row {
            id: KEPT.into(),
            title: "Skipped runs kept".into(),
            description: "How many skipped runs each workflow keeps in its history. Older ones \
                          are deleted; runs that did something are always kept."
                .into(),
            status: None,
            layers: false,
            reset: Some(kept) != default,
            control: Control::Number(kept),
        };
        let mut rows = vec![switch, skipped];
        rows.retain(|row| self.shows_workflow_row(&row.id));
        rows
    }

    pub(crate) fn shows_workflow_row(&self, id: &str) -> bool {
        let offer = self.workflow_offer();
        let shows = match id {
            SWITCH => offer != Offer::Missing,
            KEPT => offer == Offer::On,
            _ => false,
        };
        shows && !self.is_project_scope()
    }

    /// Does `action` on a row of [`Self::workflow_rows`]; false for another row.
    pub(crate) fn apply_workflow_row(&mut self, id: &str, action: &RowAction) -> bool {
        match (id, action) {
            // Workflows due by then start as they are turned on.
            (SWITCH, RowAction::Toggle(on)) => {
                if !on || self.may_start_agents() {
                    self.save_server_setting(ENABLED, json!(on));
                }
            }
            (KEPT, RowAction::Number(kept)) => {
                let kept = (*kept).clamp(0, MOST_KEPT);
                self.save_server_setting(SKIPPED_KEPT, json!(kept));
            }
            (KEPT, RowAction::Reset) => {
                let default = default_server_setting(SKIPPED_KEPT);
                self.save_server_setting(SKIPPED_KEPT, default);
            }
            _ => return matches!(id, SWITCH | KEPT),
        }
        true
    }
}
