//! `preview.find` (`PreviewFindBar.tsx`): the bar over a browser's page, and what it asks of the
//! page (`crate::preview::Found`). A page that the server draws cannot be searched, as in T3.

use eframe::egui::{self, Id, Key, LayerId, Modifiers, Pos2, Rect, Ui, Vec2};

use crate::app::{App, PanelTab};
use crate::preview::{Found, Outcome, TabState};
use crate::ui::thread_find::{FindField, find_field};
use crate::ui::toasts::{Kind, Toast};

/// `w-[min(22rem,calc(100%-1.5rem))]`, `top-3 right-3`.
const WIDTH: f32 = 352.0;
const HEIGHT: f32 = 36.0;
const MARGIN: f32 = 12.0;

/// The open bar.
pub(super) struct Find {
    tab: u64,
    query: String,
    /// The bar takes the keyboard when it is next drawn, its words selected.
    focus: bool,
    /// The keyboard was in the bar when it was last drawn.
    holds: bool,
    /// The page has not searched for these words yet, or has changed since.
    fresh: bool,
    /// Matches to go by once the page has answered.
    steps: i64,
    /// The last request, which the page answers before it is asked again.
    asked: Option<u64>,
    found: Option<Found>,
    loading: bool,
}

/// Where the browser was last drawn, and what takes the keys of its page.
#[derive(Default)]
pub(super) struct Surface {
    drawn: Option<(Rect, LayerId, u64)>,
    page: Option<Id>,
    /// Where the bar covers the page, while the page is drawn.
    pub(super) bar: Option<Rect>,
}

impl App {
    /// Whether a page drawn here has the keyboard, in the browser, a message or a design: it may
    /// be writing.
    pub(crate) fn web_page_focused(&self, ctx: &egui::Context) -> bool {
        let page = self.preview.focused_page;
        page.is_some_and(|page| ctx.memory(|m| m.has_focus(page)))
    }

    /// `previewFocus`: the browser's page has the keyboard, or its address, its buttons or its find.
    pub(crate) fn browser_focused(&self, ctx: &egui::Context) -> bool {
        let Some((body, layer, pass)) = self.preview.surface.drawn else {
            return false;
        };
        if ctx.cumulative_pass_nr() > pass + 1 {
            return false;
        }
        let focused = ctx.memory(|m| m.focused());
        let widget = focused.and_then(|focused| ctx.read_response(focused));
        widget.is_some_and(|w| w.layer_id == layer && body.contains(w.rect.center()))
    }

    /// Whether the open panel shows the browser (`activeThreadPreviewOpen`).
    pub(crate) fn browser_open(&self) -> bool {
        let panel = self.panel();
        let shown = panel.active_tab().filter(|_| panel.open);
        self.selected.is_some() && matches!(shown, Some(PanelTab::Browser { .. }))
    }

    /// Escape is for the bar: it has the keyboard.
    pub(crate) fn page_find_takes_escape(&self) -> bool {
        self.preview.find.as_ref().is_some_and(|find| find.holds)
    }

    /// The tab whose page can be searched (`canFindInPage`): one that shows a page drawn here.
    fn searchable_tab(&self) -> Option<u64> {
        let panel = self.panel();
        let Some(PanelTab::Browser { id: tab }) = panel.active_tab().filter(|_| panel.open) else {
            return None;
        };
        let state = self.browser_state(*tab)?;
        let page = !state.url.is_empty() && state.url != "about:blank" && state.error.is_none();
        (page && !self.server_browser.owns(*tab)).then_some(*tab)
    }

    /// `preview.find`: opens the bar, or gives it the keyboard again.
    pub(crate) fn find_on_page(&mut self) {
        let Some(tab) = self.searchable_tab() else {
            let title = "Find on page isn't available for this page";
            self.toasts.add(Toast::new(Kind::Info, title));
            return;
        };
        match &mut self.preview.find {
            Some(find) if find.tab == tab => find.focus = true,
            _ => {
                self.close_page_find();
                self.preview.find = Some(Find {
                    tab,
                    query: String::new(),
                    focus: true,
                    // Escape is the bar's before it is drawn too.
                    holds: true,
                    fresh: false,
                    steps: 0,
                    asked: None,
                    found: None,
                    loading: false,
                });
            }
        }
    }

    /// Closes the bar and takes its marks away.
    pub(super) fn close_page_find(&mut self) {
        let Some(find) = self.preview.find.take() else {
            return;
        };
        if (find.asked.is_some() || find.found.is_some())
            && let Some(engine) = &self.preview.engine
        {
            self.preview.asks += 1;
            engine.find(find.tab, self.preview.asks, String::new(), 0, 0);
        }
    }

    /// Notes the browser drawn in `body`, whose bar closes with the tab it searched.
    pub(super) fn browser_drawn(&mut self, ui: &Ui, body: Rect, tab: u64) {
        let pass = ui.ctx().cumulative_pass_nr();
        self.preview.surface = Surface {
            drawn: Some((body, ui.layer_id(), pass)),
            page: Some(super::page_id(ui, tab)),
            bar: None,
        };
        if self.preview.find.as_ref().is_some_and(|f| f.tab != tab) {
            self.close_page_find();
        }
        // Before the page or the panel reads the key.
        if self.page_find_takes_escape()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.leave_page_find(ui.ctx());
        }
    }

    /// Closes the bar for the page to have the keyboard: the next Ctrl+F is still the page's.
    fn leave_page_find(&mut self, ctx: &egui::Context) {
        self.close_page_find();
        if let Some(page) = self.preview.surface.page {
            ctx.memory_mut(|m| m.request_focus(page));
        }
    }

    /// Where the open bar stands over `page`, which has no press there.
    pub(super) fn page_find_room(&mut self, page: Rect) {
        self.preview.surface.bar = self.preview.find.as_ref().map(|_| {
            let width = WIDTH.min(page.width() - 2.0 * MARGIN);
            Rect::from_min_size(
                Pos2::new(page.right() - MARGIN - width, page.top() + MARGIN),
                Vec2::new(width, HEIGHT),
            )
        });
    }

    /// The bar over the page, which is asked for one search at a time.
    pub(super) fn page_find_bar(&mut self, ui: &mut Ui, state: &TabState) {
        let Some(bar) = self.preview.surface.bar.take() else {
            return;
        };
        let Some(find) = &mut self.preview.find else {
            return;
        };
        // Another page came: what was found went with the last one.
        if find.loading && !state.loading {
            find.fresh = !find.query.trim().is_empty();
        }
        find.loading = state.loading;
        if state
            .found
            .is_some_and(|found| Some(found.asked) == find.asked)
        {
            find.asked = None;
            find.found = state.found;
        }

        let searched = !find.query.trim().is_empty();
        let outcome = find.found.filter(|_| searched).map(|found| found.outcome);
        let (label, matches) = match outcome {
            Some(Outcome::Matches { active, matches }) => {
                (format!("{active}/{matches}"), Some(matches))
            }
            Some(Outcome::Late) => ("Took too long".into(), None),
            Some(Outcome::Failed) => ("Search failed".into(), None),
            None => (String::new(), None),
        };
        let missed = outcome.is_some() && matches.is_none();
        let mut query = find.query.clone();
        let done = find_field(
            &mut ui.new_child(egui::UiBuilder::new().max_rect(bar)),
            bar,
            FindField {
                id: "page-find",
                hint: "Find in page",
                query: &mut query,
                label: &label,
                no_results: matches == Some(0),
                can_step: matches.is_some_and(|matches| matches > 0),
                retry: missed,
                match_case: None,
                focus: std::mem::take(&mut find.focus),
            },
        );
        if query != find.query {
            find.query = query;
            find.fresh = true;
            find.steps = 0;
        }
        // Without an answer there is no match to go by: Enter searches again, as "Retry" does.
        let again = missed && done.step != 0;
        find.fresh |= done.retry || again;
        find.steps += if again { 0 } else { done.step };
        let focused = ui.memory(|m| m.focused());
        let widget = focused.and_then(|focused| ui.ctx().read_response(focused));
        find.holds = focused == Some(done.field)
            || widget.is_some_and(|w| w.layer_id == ui.layer_id() && bar.contains_rect(w.rect));
        if done.close {
            self.leave_page_find(ui.ctx());
            return;
        }

        let waits = find.asked.is_some() || state.loading;
        if waits || !(find.fresh || find.steps != 0) {
            return;
        }
        let Some(engine) = &self.preview.engine else {
            return;
        };
        self.preview.asks += 1;
        let from = match outcome {
            Some(Outcome::Matches { active, .. }) if !find.fresh => active,
            _ => 0,
        };
        let step = if find.fresh { 0 } else { find.steps };
        engine.find(find.tab, self.preview.asks, find.query.clone(), from, step);
        find.asked = Some(self.preview.asks);
        if !std::mem::take(&mut find.fresh) {
            find.steps = 0;
        }
        if find.query.trim().is_empty() {
            find.found = None;
            find.steps = 0;
        }
    }
}
