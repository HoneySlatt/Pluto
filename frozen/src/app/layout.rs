//! How the window is shared: the sidebar, the main view, and the right panel beside it or over it.
//! It is known before anything is drawn, since the keys go to the thread that will be in sight.

use eframe::egui::{Pos2, Rect, Vec2};

use super::App;

/// The least width of a thread's column, and of the panel (`PreviewPanelShell`).
const COLUMN: f32 = 360.0;

/// Where the right panel goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    #[default]
    Closed,
    Beside,
    /// Beside a design project's thread, which keeps only a narrow chat.
    Studio,
    /// Too narrow for both: it covers the main view's right side, like a sheet.
    Over,
    /// Maximized, or as wide as what the sidebar leaves: nothing of the main view is in sight.
    Alone,
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    /// The sidebar's column, which it takes only while it is docked.
    pub sidebar: Rect,
    pub docked: bool,
    /// What the sidebar leaves.
    pub workspace: Rect,
    /// The main view, some of which is under the panel when that one is over it.
    pub main: Rect,
    pub place: Place,
}

impl App {
    pub(super) fn layout(&mut self, window: Rect) -> Layout {
        // Below `md` the sidebar leaves the layout and opens as a sheet.
        self.mobile = window.width() < 768.0;
        if !self.mobile {
            self.sidebar_sheet_open = false;
        }
        let docked = self.sidebar_docked();
        let sidebar =
            Rect::from_min_size(window.min, Vec2::new(self.sidebar_width(), window.height()));
        let workspace = if docked {
            Rect::from_min_max(Pos2::new(sidebar.right(), window.top()), window.max)
        } else {
            window
        };
        let width = workspace.width();
        let mut place = if self.panel_on_screen() {
            self.panel_place(width)
        } else {
            Place::Closed
        };
        match place {
            Place::Studio => self.panel_width = self.studio_panel_width(width),
            Place::Over => self.panel_width = self.panel_width.clamp(COLUMN.min(width), width),
            Place::Beside => {
                let most = (window.width() * 0.7).min(width - COLUMN);
                self.panel_width = self.panel_width.clamp(COLUMN, most.max(COLUMN));
            }
            Place::Closed | Place::Alone => {}
        }
        if matches!(place, Place::Studio | Place::Over) && self.panel_width >= width {
            place = Place::Alone;
        }
        let right = match place {
            Place::Closed | Place::Over => workspace.right(),
            Place::Beside | Place::Studio => workspace.right() - self.panel_width,
            Place::Alone => workspace.left(),
        };
        Layout {
            sidebar,
            docked,
            workspace,
            main: Rect::from_min_max(workspace.min, Pos2::new(right, workspace.bottom())),
            place,
        }
    }

    /// Where the panel goes, once open, in a workspace this wide.
    pub(super) fn panel_place(&mut self, width: f32) -> Place {
        if self.panel().maximized {
            Place::Alone
        } else if self.studio_active() {
            Place::Studio
        } else if width < 2.0 * COLUMN {
            Place::Over
        } else {
            Place::Beside
        }
    }
}
