//! The pull request that is open to be read, in a tab of the thread's panel or beside the list of
//! them all: what opens it, what it asks of the server while it shows, and what it asks of the
//! rest of the application.

use std::time::Instant;

use eframe::egui::{self, Id, Rect, Sense, Ui};
use pluto_core::context::format_reference;
use pluto_core::pull_requests::cache::{Offers, Request, Screen as InView};
use pluto_core::pull_requests::changes::Of;
use pluto_core::pull_requests::rights::pins_commits;
use pluto_core::pull_requests::writes::Settled;
use pluto_core::pull_requests::{Reference, Standing, findings};
use serde_json::{Value, json};

use super::actions::Acts;
use super::asking::Question;
use super::code::{Code, Look, Need, Toggle};
use super::keys::Reading;
use super::view::{self, Around, Ask, ForAgent, Ink, View};
use crate::app::{App, Page, PanelTab, Screen};
use crate::protocol::Action;
use crate::ui::composer::caret_at_end;
use crate::ui::forge::Wish;
use crate::ui::in_view;
use crate::ui::settings::SOURCE_CONTROL_PAGE;
use crate::ui::toasts::{Kind, Toast};

/// The streams that tell what changed, open while a pull request or their list is on screen.
const CHANGES: &str = "pull-request-changes";
const LINKS: &str = "pull-request-links";
/// How many pull requests keep how they were being read.
const VIEWS: usize = 16;

/// A pull request that is open to be read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Opened {
    pub reference: Reference,
    /// Its page on the forge.
    pub url: String,
}

impl Opened {
    /// As the panels are saved (T3's `pull-request` surface).
    pub(crate) fn to_json(&self) -> Value {
        let mut saved = self.reference.payload();
        saved["kind"] = json!("pull-request");
        saved["url"] = json!(self.url);
        saved
    }

    pub(crate) fn from_json(saved: &Value) -> Option<Self> {
        Some(Self {
            reference: Reference::of(saved, None)?,
            url: saved["url"].as_str().unwrap_or_default().to_owned(),
        })
    }

    pub(crate) fn label(&self) -> String {
        format!("#{}", self.reference.number)
    }
}

impl App {
    /// Whether this server reads pull requests.
    pub(crate) fn reads_pull_requests(&self) -> bool {
        self.capability("pullRequests")
    }

    /// Opens an address in the browser.
    pub(crate) fn browse(&mut self, address: &str) {
        #[cfg(test)]
        self.prs.browsed.push(address.to_owned());
        #[cfg(not(test))]
        crate::ui::widgets::open_external(address);
    }

    /// The pull request at `url`, when a project of this server's reads it.
    pub(crate) fn pull_request_at(&self, url: &str) -> Option<Opened> {
        if !self.reads_pull_requests() {
            return None;
        }
        let thread = self.current_thread();
        let near = thread.as_ref().map(|thread| thread.project_id.as_str());
        Some(Opened {
            reference: Reference::at(url, near, &self.state.projects)?,
            url: url.to_owned(),
        })
    }

    /// Opens the pull request at `url` in a tab of the open thread's panel; in the browser when
    /// this server cannot read it, beside a chat, or when `outside` asks for its own page.
    pub(crate) fn open_pull_request_at(&mut self, url: &str, outside: bool) {
        let opened = self.pull_request_at(url).filter(|_| !outside);
        match opened {
            Some(opened) if self.main_thread_id().is_some() && self.offers_code_tools() => {
                self.show_pull_request(opened)
            }
            _ => self.browse(url),
        }
    }

    /// The same for the one of a thread of the sidebar, which opens with it.
    pub(crate) fn open_pull_request_of(&mut self, thread: &str, url: &str, outside: bool) {
        if !outside && self.reads_pull_requests() && self.selected.as_deref() != Some(thread) {
            let project = self.listed_thread(thread).map(|t| t.project_id.clone());
            if Reference::at(url, project.as_deref(), &self.state.projects).is_some() {
                self.select_thread(Some(thread.to_owned()));
            }
        }
        self.open_pull_request_at(url, outside);
    }

    fn show_pull_request(&mut self, opened: Opened) {
        self.page = None;
        let Some(panel) = self.panel_mut() else {
            return;
        };
        let reference = opened.reference.clone();
        panel.show(
            PanelTab::PullRequest(opened),
            |tab| matches!(tab, PanelTab::PullRequest(other) if other.reference.same_place(&reference)),
        );
        panel.open = true;
    }

    /// The address of the pull request that the open thread's branch has
    /// (`resolveThreadCurrentPullRequestLink`, then what the server found for the branch).
    fn branch_pull_request_url(&self) -> Option<String> {
        let thread = self.current_thread()?;
        let links = &thread.pull_requests;
        let linked = crate::ui::thread_pull_requests::current_link(links);
        let url = |entry: &Value| {
            let url = entry["url"].as_str().filter(|url| !url.is_empty());
            url.map(str::to_owned)
        };
        linked
            .and_then(url)
            .or_else(|| thread.linked_pull_request.as_ref().and_then(url))
            .or_else(|| thread.branch_pull_request.as_ref().and_then(url))
            .or_else(|| self.git_pull_request_url(&self.own_place()?))
    }

    /// Whether the open thread's branch has a pull request that this server reads.
    pub(crate) fn has_branch_pull_request(&self) -> bool {
        self.reads_pull_requests()
            && self
                .branch_pull_request_url()
                .is_some_and(|url| self.pull_request_at(&url).is_some())
    }

    pub(crate) fn open_branch_pull_request(&mut self) {
        if let Some(url) = self.branch_pull_request_url() {
            self.open_pull_request_at(&url, false);
        }
    }

    /// Where the pull request of a thread's link stands, by the freshest read of it: the one the
    /// server keeps with the link, or this client's own. `None` when nothing has read it.
    pub(crate) fn link_standing(&self, link: &Value) -> Option<Standing> {
        let snapshot = &link["snapshot"];
        let updated_at = snapshot["updatedAt"].as_str();
        let known = Reference::of(link, Some(""))
            .and_then(|reference| self.prs.cache.standing(&reference, updated_at));
        known.or_else(|| (!snapshot.is_null()).then(|| Standing::of(snapshot)))
    }

    /// Where the pull request of a tab stands.
    pub(crate) fn opened_standing(&self, opened: &Opened) -> Option<Standing> {
        let thread = self.current_thread();
        let links = thread.as_ref().map_or(&[][..], |t| &t.pull_requests);
        let link = links.iter().find(|link| {
            Reference::of(link, Some(""))
                .is_some_and(|reference| reference.same_place(&opened.reference))
        });
        match link {
            Some(link) => self.link_standing(link),
            None => self.prs.cache.standing(&opened.reference, None),
        }
    }

    /// The pull request that shows, and whether it is beside the list of them all.
    pub(super) fn pull_request_in_view(&self) -> Option<(Opened, bool)> {
        if self.screen != Screen::Main || self.settings_page.is_some() {
            return None;
        }
        if self.page == Some(Page::PullRequests) {
            let opened = self.prs.opened.clone().filter(|_| self.prs.panel);
            return opened.map(|opened| (opened, true));
        }
        if !self.panel_on_screen() {
            return None;
        }
        match self.panel().active_tab()? {
            PanelTab::PullRequest(opened) => Some((opened.clone(), false)),
            _ => None,
        }
    }

    /// Asks the server for what shows of pull requests, and follows their changes while it does.
    /// To be called once a frame, before they are drawn.
    pub(crate) fn watch_pull_requests(&mut self, ctx: &egui::Context) {
        let list = self.screen == Screen::Main
            && self.settings_page.is_none()
            && self.page == Some(Page::PullRequests);
        let opened = self.pull_request_in_view();
        let shown = list || opened.is_some();
        let now = Instant::now();
        self.take_changes(now);
        let connected = self.connected();
        let offered = self.reads_pull_requests();
        let links = self.capability("linkedThreadRefreshes");
        if self.prs.following && !shown {
            self.prs.following = false;
            self.send(Action::StopStream(CHANGES.into()));
            if self.prs.following_links {
                self.send(Action::StopStream(LINKS.into()));
            }
        } else if shown && connected && offered && !self.prs.following {
            self.prs.following = true;
            self.prs.following_links = links;
            self.prs.lost = false;
            self.prs.cache.followed(now);
            self.send(Action::Stream {
                key: CHANGES.into(),
                method: "pullRequests.subscribeRefreshes",
                payload: json!({"scoped": true}),
            });
            if links {
                self.send(Action::Stream {
                    key: LINKS.into(),
                    method: "pullRequests.subscribeLinkedThreadRefreshes",
                    payload: json!({}),
                });
            }
        } else if self.prs.following && connected && std::mem::take(&mut self.prs.lost) {
            // The streams opened again with the connection.
            self.prs.cache.followed(now);
        }
        self.save_words(ctx, now);
        // The keys go to a page that shows once it is pressed.
        self.prs.pressed &= opened.is_some();
        let readable = opened.as_ref().filter(|_| connected && offered);
        let readable = readable.map(|(opened, _)| &opened.reference);
        self.read_changes(readable, now);
        if connected && offered {
            self.send_marks(ctx, readable, now);
        }
        if !shown || !connected || !offered {
            return;
        }
        if let Some((opened, _)) = &opened {
            self.read_after_writes(&opened.reference, now);
        }
        let artifacts = readable.and_then(|reference| self.artifacts_in_view(reference));
        let screen = InView {
            list,
            pull_request: opened.as_ref().map(|(opened, _)| &opened.reference),
            threads: opened.as_ref().is_some_and(|(_, beside_list)| *beside_list),
            marks: readable.is_some_and(|reference| self.shows_marks(reference)),
            artifacts: artifacts.as_ref(),
            focused: self.focused,
        };
        let offers = Offers {
            checks: self.capability("pullRequestChecks"),
            linked_signals: links,
        };
        for request in self.prs.cache.look(screen, offers, now) {
            self.ask_of_pull_requests(Some(request));
        }
        // Without the focus nothing is read again: it comes back with a frame of its own.
        if self.focused
            && let Some(next) = self.prs.cache.next()
        {
            ctx.request_repaint_after(next);
        }
    }

    pub(super) fn ask_of_pull_requests(&mut self, request: Option<Request>) {
        if let Some(request) = request {
            self.send_request(request.key, request.method, request.payload);
        }
    }

    /// The answer to a request about pull requests, or a signal of their streams; whether it was
    /// one.
    pub(crate) fn pull_request_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        match (key, result) {
            (CHANGES, Ok(signal)) => self.prs.cache.changed(signal),
            (LINKS, Ok(signal)) => self.prs.cache.linked(signal),
            // Without them, what shows is still read again at its own pace.
            (CHANGES | LINKS, Err(_)) => {}
            _ if self.write_result(key, result) => {}
            _ => return self.prs.cache.answer(key, result, Instant::now()),
        }
        true
    }

    /// The connection is gone: what was read stays, and is said to be old. Nobody knows any more
    /// what became of the writes on their way.
    pub(crate) fn pull_requests_lost(&mut self) {
        self.prs.lost = true;
        for settled in self.prs.writes.lost(Instant::now()) {
            self.write_settled(&settled, true);
        }
        self.prs.cache.lost();
    }

    /// Another server: nothing the last one said stays. The words that were not sent are kept for
    /// it.
    pub(crate) fn forget_pull_requests(&mut self) {
        for settled in self.prs.writes.forget(Instant::now()) {
            self.write_settled(&settled, false);
        }
        self.prs.asking = None;
        self.prs.grants = None;
        self.prs.cache.forget();
        self.forget_changes();
        self.prs.views.clear();
        self.prs.opened = None;
        self.prs.panel = false;
        self.prs.grouped = None;
        self.prs.following = false;
    }

    pub(crate) fn pull_request_surface(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        opened: &Opened,
        beside_list: bool,
    ) {
        // In a narrow window the chat, or the list, is under it: no click goes through.
        ui.interact(body, ui.id().with("pull-request"), Sense::click());
        let press = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()));
        if let Some(Some(at)) = press {
            self.prs.pressed = body.contains(at);
        }
        let (layer, from) = (ui.layer_id(), in_view::count_drawn(ui.ctx(), ui.layer_id()));
        let reference = &opened.reference;
        let connected = self.connected();
        let mut left = body.left() + 12.0;
        if beside_list {
            left = left.max(self.titlebar_left(ui.ctx().content_rect()));
        }
        let page = self.words_of(reference);
        let mut words = self.prs.drafts.take(&page);
        let own_method = self.wished_method(&reference.project);
        let writes = &self.prs.writes;
        let told = writes.told(reference);
        let unread = writes.unread(reference).is_some();
        let acts = Acts {
            allowed: self.prs.may_write(),
            pins: pins_commits(&self.state.config),
            waits: writes.busy(reference).is_some() || unread,
            busy: writes.busy(reference),
            told,
            doubt: unread && told.is_some_and(Settled::in_doubt),
            methods: [own_method.as_ref(), self.prs.method.as_ref()],
        };
        let views = &mut self.prs.views;
        let place = views.iter().position(|(of, _)| of == reference);
        // The one seen the longest ago is the last.
        let mut own = match place {
            Some(place) => views.remove(place),
            None => (reference.clone(), View::default()),
        };
        views.truncate(VIEWS - 1);
        let changes = Of {
            reference: reference.clone(),
            commit: own.1.code.commit.clone(),
        };
        let shown = self.prs.changes.get(&changes);
        let all = Of {
            commit: None,
            ..changes
        };
        let code = Code {
            changes: shown,
            whole: self.prs.changes.get(&all),
            look: Look {
                split: self.diff_split,
                wrap: self.diff_wrap,
                whitespace: !self.diff_ignore_whitespace,
                folded: self.client_setting("diffFilesCollapsed") == true,
                tree: self.prs.tree,
                hide_tests: self.prs.hide_tests,
            },
        };
        let around = Around {
            code,
            id: Id::new((
                "pull-request",
                beside_list,
                &reference.project,
                &reference.host,
                reference.repository.to_lowercase(),
                reference.number,
            )),
            address: &opened.url,
            repository: &reference.repository,
            number: reference.number,
            connected,
            offered: !connected || self.reads_pull_requests(),
            now: self.now,
            clock: Instant::now(),
            beside_list,
            left,
            acts,
        };
        let known = self.prs.cache.known(reference);
        let ink = Ink {
            highlighter: &mut self.highlighter,
            heights: &mut self.diff_rows,
        };
        let state = &mut own.1;
        state.remarks.goes_along = false;
        let (asks, wishes) = view::show(ui, body, known, around, state, &mut words, ink);
        let goes_along = state.remarks.goes_along;
        self.prs.views.insert(0, own);
        self.keep_words(&page, words);
        let focused = ui.memory(|memory| memory.focused());
        let holds = |control| in_view::controls(ui.ctx(), layer, from).contains(&control);
        self.prs.reading = Some(Reading {
            reference: reference.clone(),
            alone: beside_list || self.is_read_alone(body, ui.ctx().content_rect()),
            holds: focused.is_some_and(holds),
            goes_along,
        });
        for wish in wishes {
            match wish {
                Wish::Open(address) => self.browse(&address),
                Wish::Show(source, image) => {
                    self.markdown_media(Vec::new(), Some((source, image)), None);
                }
                Wish::ImageMenu(source, at) => {
                    self.markdown_media(Vec::new(), None, Some((source, at)));
                }
                // The page has made writes of them.
                Wish::React { .. } | Wish::Feelings(_) => {}
            }
        }
        for ask in asks {
            self.answer_ask(ui, reference, ask);
        }
    }

    fn answer_ask(&mut self, ui: &Ui, reference: &Reference, ask: Ask) {
        let now = Instant::now();
        match ask {
            Ask::Refresh if self.connected() => {
                let request = self.prs.cache.refresh(reference, now);
                self.ask_of_pull_requests(request);
                self.need_changes(&Need::Again);
            }
            Ask::Changes(need) => {
                if self.need_changes(&need) {
                    ui.ctx().request_repaint();
                }
            }
            Ask::Show(toggle) => self.show_changes_as(ui.ctx(), toggle),
            Ask::Viewed(files) => {
                // `send_marks` sends them.
                self.prs.cache.press(reference, files, now);
                ui.ctx().request_repaint();
            }
            Ask::Breakdown if self.connected() => {
                let request = self.prs.cache.ask_breakdown(reference, now);
                self.ask_of_pull_requests(request);
            }
            Ask::Look(pick, query) if self.connected() => {
                self.look_for(reference, pick, &query);
            }
            Ask::Stack if self.connected() => {
                let request = self.prs.cache.ask_stack(reference, now);
                self.ask_of_pull_requests(request);
            }
            Ask::Source(artifact) if self.connected() => {
                let request = self.prs.cache.ask_source(reference, &artifact, now);
                self.ask_of_pull_requests(request);
                ui.ctx().request_repaint();
            }
            Ask::Refresh | Ask::Breakdown | Ask::Look(..) | Ask::Stack | Ask::Source(_) => {}
            Ask::Artifacts => {
                // The next look at what shows asks for them.
                self.prs.cache.artifacts_again(reference);
                ui.ctx().request_repaint();
            }
            Ask::Layer(number) => self.open_layer(reference, number),
            Ask::LoadCommits => {
                // `read_after_writes` asks for them.
                self.prs.views[0].1.loading = Some(now);
                ui.ctx().request_repaint();
            }
            Ask::Write(write) => self.write_to_forge(reference, write),
            Ask::Merge { sha, auto } => self.ask_to_merge(ui, reference, sha, auto),
            Ask::Rebase => self.ask_to_rebase(ui, reference),
            Ask::Restack => self.ask_to_restack(ui, reference),
            Ask::DeleteBranch => self.ask_first(ui, reference, Question::DeleteBranch),
            Ask::Dismiss => self.prs.writes.dismiss(reference),
            Ask::Settings => {
                self.open_settings();
                self.open_settings_page(SOURCE_CONTROL_PAGE);
            }
            Ask::Fill(asked) => self.fill_composer(ui.ctx(), reference, asked),
            Ask::OpenThread(thread) => {
                self.page = None;
                self.select_thread(Some(thread));
            }
            Ask::Close => self.prs.panel = false,
        }
    }

    /// Opens another pull request of the stack that `reference` is in, where that one shows.
    fn open_layer(&mut self, reference: &Reference, number: u64) {
        let detail = self.prs.cache.known(reference);
        let Some(detail) = detail.and_then(|known| known.detail.value()) else {
            return;
        };
        let other = Reference {
            number,
            ..reference.clone()
        };
        let opened = Opened {
            // Its page gives its own once it is read.
            url: detail.address_of(&other),
            reference: other,
        };
        match self.page {
            Some(_) => self.prs.opened = Some(opened),
            None => self.show_pull_request(opened),
        }
    }

    /// How a diff is shown is one choice for the application: the diff panel's too.
    fn show_changes_as(&mut self, ctx: &egui::Context, toggle: Toggle) {
        match toggle {
            Toggle::Split(split) => self.set_diff_layout(split),
            Toggle::Wrap => self.diff_wrap = !self.diff_wrap,
            Toggle::Whitespace => self.diff_ignore_whitespace = !self.diff_ignore_whitespace,
            Toggle::Tree => self.prs.tree = !self.prs.tree,
            Toggle::Tests => self.prs.hide_tests = !self.prs.hide_tests,
        }
        ctx.request_repaint();
    }

    /// Writes in the composer what an agent is asked about a pull request. It is never sent from
    /// here (`startAsk`).
    fn fill_composer(&mut self, ctx: &egui::Context, reference: &Reference, asked: ForAgent) {
        let known = self.prs.cache.known(reference);
        let Some((known, detail)) = known.and_then(|known| Some((known, known.detail.value()?)))
        else {
            return;
        };
        let detail = detail.clone();
        // The reader's own words are written whatever is there: they are about other lines.
        let (own, fixes) = (
            matches!(asked, ForAgent::Lines { .. }),
            matches!(asked, ForAgent::Fix),
        );
        let (prompt, records) = match asked {
            ForAgent::About(handoff) => {
                let (prompt, record) = handoff.write(&detail);
                (prompt, vec![record])
            }
            ForAgent::Fix => {
                let Some(activity) = known.activity.value() else {
                    return;
                };
                findings::fix(&detail, activity, known.checks_old())
            }
            ForAgent::Lines { words, lines } => (words, findings::about_lines(&detail, lines)),
        };
        let term = detail.terms().singular;
        let title = match self.page {
            // Beside the list there is no thread: the question starts one.
            Some(_) => {
                let project = match detail.project.is_empty() {
                    true => reference.project.clone(),
                    false => detail.project.clone(),
                };
                self.page = None;
                self.start_draft(Some(project));
                "Asked in a thread"
            }
            None => "Added to the composer",
        };
        // It goes after all that is written: words about some lines stay with those (`appendHandoff`).
        let end = |app: &Self| {
            if let Some(field) = app.cite.prompt_field() {
                caret_at_end(ctx, field, &app.composer);
            }
        };
        end(self);
        for mut record in records {
            let id = record["contextId"].as_str().unwrap_or_default().to_owned();
            // Asked before, it is named already: what goes with its name is the last one asked.
            let held = self.composer_contexts.iter();
            let held = held.enumerate().find(|(_, one)| one["contextId"] == id);
            if let Some((at, held)) = held {
                let kept = findings::stays(held, &record);
                let held = self.composer_contexts.remove(at);
                if kept {
                    record = held;
                }
            }
            let of = |key: &str| record[key].as_str().unwrap_or_default();
            let link = format_reference(of("kind"), &id, of("label"));
            match self.composer.contains(&link) {
                true => self.composer_contexts.push(record),
                false => self.add_composer_context(ctx, record),
            }
        }
        if !prompt.is_empty() && (own || !self.composer.contains(&prompt)) {
            if !self.composer.ends_with(char::is_whitespace) {
                self.composer.push(' ');
            }
            self.composer.push_str(&prompt);
            end(self);
        }
        let description = match prompt.is_empty() {
            true => {
                format!("The {term} is in the composer. Type your question, then send.")
            }
            false => {
                let what = if fixes { "task" } else { "question" };
                format!("The {what} is in the composer. Read it over, then send.")
            }
        };
        let toast = Toast::new(Kind::Success, title).description(description);
        self.toasts.add(toast);
    }
}
