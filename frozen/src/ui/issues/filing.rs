//! A new issue, in the application: what opens its form (`compose`), what it asks of the server,
//! and what comes of it. It is sent once. Until its answer comes, and after one that was lost,
//! nothing more is sent: an issue is never created twice by a second press.

use std::sync::mpsc::TryRecvError;
use std::time::Instant;

use eframe::egui::{Id, Rect, Sense, Ui};
use pluto_core::issues::cache::Read;
use pluto_core::issues::list::Scope;
use pluto_core::issues::places::Place;
use pluto_core::issues::writes::{Created, Ending, Filed, New};

use super::IssuesState;
use super::compose::{self, Asked, Form, Listed, Writing};
use super::opened::Opened;
use super::writing::OFFLINE;
use crate::app::{App, Page, Screen, save_ui_state_told};
use crate::ui::forge::{Reader, Words};

impl App {
    /// Whether an issue can be created from here, as far as the server said.
    pub(crate) fn writes_issues(&self) -> bool {
        self.reads_issues() && self.prs.may_write()
    }

    /// The form of a new issue, from anywhere.
    pub(crate) fn new_issue(&mut self) {
        self.open_issues();
        self.write_new_issue(None);
    }

    /// Opens the form beside the list, with what was left in it; `from` is what opened it.
    pub(super) fn write_new_issue(&mut self, from: Option<Id>) {
        if self.issues.form.is_none() {
            let page = self.words_of_new_issue();
            let mut words = self.issues.drafts.take(&page);
            if compose::is_blank(&words)
                && let Some(scope) = self.nearest_repository()
            {
                compose::go_to(&mut words, &scope);
            }
            self.keep_issue_words(&page, words);
            self.issues.cache.refresh_templates();
        }
        let form = self.issues.form.get_or_insert_with(Form::default);
        form.from = from.or(form.from);
        form.arrive();
    }

    /// The repository that a new issue is most likely for: the one of the issue beside the list,
    /// else of the open thread's project, else the only one there is.
    fn nearest_repository(&mut self) -> Option<Scope> {
        let places = self.issues.cache.places(&self.state.projects);
        let opened = self.issues.opened.as_ref().filter(|_| self.issues.panel);
        let opened = opened.map(|opened| Scope::of(&opened.reference));
        let project = self
            .current_thread()
            .map(|thread| thread.project_id.clone());
        let of = |is: &dyn Fn(&Scope) -> bool| {
            let mut places = places.iter().map(|place| &place.scope);
            places.find(|scope| is(scope)).cloned()
        };
        let opened = opened.and_then(|opened| of(&|scope| scope.same_place(&opened)));
        let near = opened.or_else(|| project.and_then(|own| of(&|scope| scope.project == own)));
        near.or_else(|| match &places[..] {
            [only] => Some(only.scope.clone()),
            _ => None,
        })
    }

    /// Whether the form is on screen.
    pub(super) fn new_issue_in_view(&self) -> bool {
        self.screen == Screen::Main
            && self.settings_page.is_none()
            && self.page == Some(Page::Issues)
            && self.issues.form.is_some()
    }

    /// Where the new issue on screen goes.
    pub(super) fn new_issue_place(&mut self) -> Option<Place> {
        if !self.new_issue_in_view() {
            return None;
        }
        let places = self.issues.cache.places(&self.state.projects);
        let words = self.issues.drafts.page(&self.words_of_new_issue())?;
        compose::place(words, &places).cloned()
    }

    pub(super) fn new_issue_surface(&mut self, ui: &mut Ui, body: Rect) {
        // In a narrow window the list is under it: no click goes through.
        ui.interact(body, ui.id().with("issue"), Sense::click());
        let Some(mut form) = self.issues.form.take() else {
            return;
        };
        let page = self.words_of_new_issue();
        let mut words = self.issues.drafts.take(&page);
        let connected = self.connected();
        let left = body.left() + 12.0;
        let left = left.max(self.titlebar_left(ui.ctx().content_rect()));
        let places = self.issues.cache.places(&self.state.projects);
        let IssuesState {
            cache,
            writes,
            filed,
            ..
        } = &self.issues;
        let place = compose::place(&words, &places);
        let scope = place.map(|place| &place.scope);
        let filing = writes.filing().is_some();
        let listed = match cache.list_failure() {
            _ if cache.has_list() || cache.filters().hides_all(&self.state.projects) => {
                Listed::Read
            }
            Some(failure) => Listed::Failed(failure.words()),
            None => Listed::Coming,
        };
        let told = match filed {
            _ if filing => None,
            Some(filed) => Some((!filed.ending.is_unknown(), filed.told())),
            // The last run of the client sent it, and never heard of it.
            None => compose::is_sent(&words).then(|| (false, Filed::unheard())),
        };
        let around = Writing {
            id: Id::new("new-issue"),
            left,
            connected,
            allowed: self.prs.may_write(),
            places: &places,
            place,
            listed,
            templates: scope.and_then(|scope| cache.templates_of(scope)),
            candidates: scope.and_then(|scope| cache.candidates_of(scope)),
            withheld: scope.map_or((false, false), |scope| cache.withholds(scope)),
            filing,
            told,
        };
        let origin = form.origin(place);
        let mut reader = Reader {
            highlighter: &mut self.highlighter,
            origin: &origin,
            now: self.now,
            reacts: None,
            wishes: Vec::new(),
        };
        let asks = compose::show(ui, body, &around, &mut form, &mut words, &mut reader);
        let wishes = reader.wishes;
        let scope = scope.cloned();
        self.issues.form = Some(form);
        self.keep_issue_words(&page, words);
        self.hear_of_issues(wishes);
        for ask in asks {
            self.answer_new_issue(ui, &page, scope.as_ref(), ask);
        }
    }

    fn answer_new_issue(&mut self, ui: &Ui, page: &str, scope: Option<&Scope>, ask: Asked) {
        match ask {
            Asked::Close => {
                let form = self.issues.form.take();
                self.issues.returns = form.and_then(|form| form.from);
            }
            Asked::List => self.refresh_issues(),
            Asked::Templates => self.issues.cache.refresh_templates(),
            Asked::Look => {
                if let Some(scope) = scope {
                    self.issues.cache.refresh_candidates(scope);
                }
            }
            Asked::Browse(address) => self.browse(&address),
            Asked::Dismiss => {
                self.issues.filed = None;
                let mut words = self.issues.drafts.take(page);
                compose::comes_back(&mut words);
                self.keep_issue_words(page, words);
            }
            Asked::Create(new) => self.file_issue(page, new),
        }
        ui.ctx().request_repaint();
    }

    /// Sends the new issue, once.
    fn file_issue(&mut self, page: &str, new: New) {
        let connected = self.connected();
        let allowed = self.prs.may_write();
        let IssuesState { cache, writes, .. } = &mut self.issues;
        let known = cache.candidates_of(&new.scope);
        let known = known.and_then(Read::value).map(|known| &**known);
        let request = match connected && allowed {
            true => writes.file(new, known),
            false => Err(OFFLINE.to_owned()),
        };
        let request = match request {
            Ok(request) => request,
            Err(why) => return self.not_sent(&why),
        };
        self.issues.filed = None;
        self.issues.filed_from = page.to_owned();
        let mut words = self.issues.drafts.take(page);
        compose::leaves(&mut words);
        self.keep_issue_words(page, words);
        // A client that stops before the answer must know that it sent it: it leaves once the file
        // says so.
        match save_ui_state_told(self) {
            Some(written) => self.issues.leaving = Some((request, written)),
            None => self.ask_of_issues(Some(request)),
        }
    }

    /// Sends the new issue that waits for its file, once that is written; when it cannot be, the
    /// issue stays. The writer asks for the frame that hears of it.
    pub(super) fn let_new_issue_leave(&mut self) {
        let Some((request, written)) = self.issues.leaving.take() else {
            return;
        };
        match written.try_recv() {
            Ok(Ok(())) => self.ask_of_issues(Some(request)),
            Err(TryRecvError::Empty) => self.issues.leaving = Some((request, written)),
            Ok(Err(why)) => self.new_issue_stays(&format!(
                "What you wrote is kept in a file before it leaves, which failed: {why}"
            )),
            Err(TryRecvError::Disconnected) => {
                self.new_issue_stays("What you wrote could not be kept in a file.");
            }
        }
    }

    /// A new issue that never left is as it was before it was sent, and this is why.
    fn new_issue_stays(&mut self, why: &str) {
        self.issues.leaving = None;
        self.issues.writes.withdraw();
        let page = std::mem::take(&mut self.issues.filed_from);
        let mut words = self.issues.drafts.take(&page);
        compose::comes_back(&mut words);
        self.keep_issue_words(&page, words);
        if self.new_issue_in_view()
            && let Some(form) = &mut self.issues.form
        {
            form.arrive();
        }
        self.not_sent(why);
    }

    /// The connection is gone: a new issue that waits for its file has not left.
    pub(super) fn new_issue_lost(&mut self) {
        if self.issues.leaving.is_some() {
            self.new_issue_stays(OFFLINE);
        }
    }

    /// The new issue is over, however it ended. `stays` is whether its form may still say it.
    pub(super) fn issue_filed(&mut self, filed: Filed, stays: bool) {
        let page = std::mem::take(&mut self.issues.filed_from);
        let mut words = self.issues.drafts.take(&page);
        match filed.ending {
            Ending::Done => words = emptied(words),
            Ending::Refused(_) => compose::comes_back(&mut words),
            Ending::Unknown(_) => {}
        }
        self.keep_issue_words(&page, words);
        if !matches!(filed.ending, Ending::Refused(_)) {
            self.issues.cache.filed();
        }
        let shown = stays && self.new_issue_in_view();
        let done = filed.ending == Ending::Done;
        if done {
            // It has nothing left in it.
            self.issues.form = None;
        }
        match filed.created.clone().filter(|_| shown) {
            Some(created) => return self.show_created(created),
            None if shown && !done => {
                if let Some(form) = &mut self.issues.form {
                    form.arrive();
                }
            }
            None => {
                let place = filed.new.scope.scope.clone();
                self.tell_of_issue(&filed.ending, filed.told(), &place);
            }
        }
        self.issues.filed = (stays && !done).then_some(filed);
    }

    /// Opens an issue that was just created, where its form was.
    fn show_created(&mut self, created: Created) {
        let Created { reference, url, .. } = created;
        let now = Instant::now();
        self.issues.cache.open(&reference, None, now);
        self.issues.opened = Some(Opened { reference, url });
        self.issues.panel = true;
        self.issues.reading.arrive();
    }
}

fn emptied(mut words: Words) -> Words {
    words.clear();
    words
}
