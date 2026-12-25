//! The API keys pasted into a composer (`PastedSecretChips.tsx`, `pendingKeys.ts`, and
//! `ChatComposer`'s `offerToStorePastedSecret` and `saveKeys`). A key never enters the text: it
//! waits in a chip above it, until `secrets.storePasted` keeps it in a file, whose reference takes
//! its place in the message.
//!
//! The keys are in memory only, wiped when their chip leaves. They are apart from the drafts, which
//! are written to disk and gone through by undo, and nothing that is drawn says one to the
//! accessibility tree, a tip or a title: the popover paints it, once asked to.

use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, CornerRadius, Event, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::pasted_secrets::{self, PastedSecret, Split};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::app::App;
use crate::requests::PendingUserInput;
use crate::theme::{self, Weight, font};
use crate::ui::attachments::Incoming;
use crate::ui::composer::Mode;
use crate::ui::settings_parts::{self, Button, Look};
use crate::ui::toasts::{Kind, Toast};
use crate::ui::{attachments, forge, lucide, prompt_editor, secret_field, widgets};

/// `secrets.storePasted` needs it, and so does the answer to an agent's own request.
const OPERATE: &str = "orchestration:operate";
const METHOD: &str = "secrets.storePasted";
/// The key of a request, before the chip's id.
const REQUEST: &str = "pasted-key:";
/// `App::open_menu` while a chip's popover is open, before the chip's id.
const MENU: &str = "pasted-key:";
/// The name's field: one popover is open at a time.
const NAME_FIELD: &str = "pasted-key-name";

const DUPLICATES: &str = "Resolve duplicate key names before sending.";
const PENDING: &str = "Secure or remove pending keys before sending.";
const NOT_SECURED: &str = "Could not secure all keys. Try again.";
/// `secretRequestPrivacyNote` of a key in a file.
const PRIVACY: &str =
    "Kept out of chat, in a private file this agent's commands can read for 24 hours";
const PLAIN_WARNING: &str =
    "The full key will appear in your draft and chat history if you send it.";

/// The largest paste that the interface's thread searches, in 1.5 ms at worst: every line nearly a
/// key. A larger one is searched beside it.
const SEARCHED_AT_ONCE: usize = 384 * 1024;
// A message counts UTF-16 units, of three bytes at most: what is larger fits in none, and is refused
// where no file can take it.
const _: () = assert!(SEARCHED_AT_ONCE > 3 * super::MAX_PROMPT_CHARS);

/// The keys one field holds at most: a larger paste is refused whole, and stays in the clipboard.
const MOST: usize = 100;

const ROW: f32 = 24.0;
const GAP: f32 = 6.0;
/// The chips' three rows in sight; the others scroll.
const MOST_HEIGHT: f32 = 3.0 * ROW + 2.0 * GAP;
/// Under the strip, as under the attached images (`mb-3`).
const MARGIN: f32 = 12.0;
/// `max-w-[min(55vw,14rem)]`.
const MOST_NAME: f32 = 224.0;
/// The popover's (`w-80`), and its padding.
const POPOVER: f32 = 320.0;
const PAD: f32 = 12.0;

/// Which text of a composer a key was pasted in: it is shown, secured and put back there alone.
#[derive(Clone, PartialEq)]
enum Part {
    Prompt,
    /// The queued message of this run, open in the composer.
    Queued(String),
    Answer {
        request: String,
        question: String,
    },
}

#[derive(Clone, PartialEq)]
struct Field {
    /// The composer and its server (`App::draft_scope`).
    scope: String,
    part: Part,
}

#[derive(PartialEq)]
enum Step {
    Held,
    /// To be stored once those before it are.
    Waiting,
    Asked,
    /// Kept in this file: the reference goes into the text where the field is next drawn.
    Stored(String),
}

struct Chip {
    /// Never another chip's: a late reply finds the key it is about, or none.
    id: u64,
    field: Field,
    secret: PastedSecret,
    step: Step,
}

/// A large paste that is being searched.
struct Search {
    id: u64,
    /// Where its keys go.
    field: Field,
    /// The question on screen asks for options: its keys wait in the prompt.
    aside: bool,
}

/// What it held.
pub(crate) struct Searched {
    id: u64,
    /// Where the rest goes. Held all along: no message leaves without what is read for it.
    into: Incoming,
    split: Split,
}

/// The open popover.
struct Details {
    chip: u64,
    /// As it is being changed.
    name: String,
    revealed: bool,
    /// Asked whether to paste the key as it is.
    confirming: bool,
    /// The keyboard goes to the first control of what it shows now, as soon as that is drawn: given
    /// before, a screen reader would be told of a control that is not there, and accesskit ends the
    /// program for that.
    awaited: bool,
}

impl Details {
    /// `response` is of the first control: takes the keyboard if it is awaited there.
    fn arrive(&mut self, response: &egui::Response) {
        // egui draws a popover once unseen, to measure it, where nothing keeps the keyboard.
        if self.awaited && response.enabled() {
            response.request_focus();
            self.awaited = false;
        }
    }
}

/// Every key that waits, in the order they were pasted. None of this is `Debug`.
#[derive(Default)]
pub(crate) struct PastedKeys {
    chips: Vec<Chip>,
    last_id: u64,
    details: Option<Details>,
    searches: Vec<Search>,
    /// Those whose thread is done.
    searched: Arc<Mutex<Vec<Searched>>>,
}

impl PastedKeys {
    fn of(&self, field: &Field) -> impl Iterator<Item = &Chip> {
        self.chips.iter().filter(move |chip| chip.field == *field)
    }

    /// Whether keys of `field` are being stored.
    fn busy(&self, field: &Field) -> bool {
        self.of(field).any(|chip| chip.step != Step::Held)
    }

    /// Whether a key waits in any text of the composer `scope`.
    pub(crate) fn wait_in(&self, scope: &str) -> bool {
        self.chips.iter().any(|chip| chip.field.scope == scope)
    }

    /// The composers that hold keys.
    pub(crate) fn scopes(&self) -> impl Iterator<Item = &str> {
        self.chips.iter().map(|chip| chip.field.scope.as_str())
    }

    /// Where each key is, or will be once it is found.
    fn fields(&mut self) -> impl Iterator<Item = &mut Field> {
        let searches = self.searches.iter_mut().map(|search| &mut search.field);
        let chips = self.chips.iter_mut().map(|chip| &mut chip.field);
        chips.chain(searches)
    }

    /// The composer `scope` goes, and its keys with it.
    pub(crate) fn forget(&mut self, scope: &str) {
        self.chips.retain(|chip| chip.field.scope != scope);
        self.searches.retain(|search| search.field.scope != scope);
    }

    /// What was written in the composer `from` goes to the prompt of `to`.
    pub(crate) fn move_to(&mut self, from: &str, to: &str) {
        for field in self.fields().filter(|field| field.scope == from) {
            *field = Field {
                scope: to.to_owned(),
                part: Part::Prompt,
            };
        }
    }

    /// The parts of the composer `scope` that `ended` tells are gone leave their keys to its
    /// prompt.
    fn join_prompt(&mut self, scope: &str, ended: impl Fn(&Part) -> bool) {
        for field in self.fields() {
            if field.scope == scope && ended(&field.part) {
                field.part = Part::Prompt;
            }
        }
    }

    /// The queued message of `run` is no longer open in the composer `scope`.
    pub(crate) fn edit_closed(&mut self, scope: &str, run: &str) {
        self.join_prompt(scope, |part| matches!(part, Part::Queued(id) if id == run));
    }

    /// Of the requests of the thread `scope`, only those that are `pending` still take an answer.
    pub(crate) fn answers_ended(&mut self, scope: &str, pending: impl Fn(&String) -> bool) {
        self.join_prompt(
            scope,
            |part| matches!(part, Part::Answer { request, .. } if !pending(request)),
        );
    }

    /// The keys on their way that `those` picks stay in their chips, to be stored again. Whether
    /// there were any.
    fn hold_again(&mut self, those: impl Fn(&Chip) -> bool) -> bool {
        let mut any = false;
        for chip in &mut self.chips {
            if matches!(chip.step, Step::Waiting | Step::Asked) && those(chip) {
                chip.step = Step::Held;
                any = true;
            }
        }
        any
    }

    /// No reply will come for the keys on their way.
    pub(crate) fn replies_lost(&mut self) -> bool {
        self.hold_again(|_| true)
    }

    #[cfg(test)]
    pub(crate) fn names(&self) -> Vec<&str> {
        let chips = self.chips.iter();
        chips.map(|chip| chip.secret.name.as_str()).collect()
    }

    /// How many large pastes are being searched.
    #[cfg(test)]
    pub(crate) fn searching(&self) -> usize {
        self.searches.len()
    }

    /// Locked, it holds back what the searches find.
    #[cfg(test)]
    pub(crate) fn searched(&self) -> Arc<Mutex<Vec<Searched>>> {
        self.searched.clone()
    }
}

/// What the strip shows of a chip.
struct Shown {
    id: u64,
    name: String,
    /// Another key of the message, before this one, has the same name.
    duplicate: bool,
}

/// Where the strip draws, from its corner.
struct Strip {
    chips: Vec<Rect>,
    /// "Secure key".
    secure: Rect,
    /// The height of the chips in sight.
    shown: f32,
}

fn secure_label(keys: usize) -> String {
    if keys == 1 {
        "Secure key".into()
    } else {
        format!("Secure all ({keys})")
    }
}

/// Lays the chips out in rows, then the button after them, or under them when they scroll.
fn lay_out(ui: &Ui, names: &[&str], width: f32) -> Strip {
    let medium = font(12.0, Weight::Medium);
    let mut at = Pos2::ZERO;
    let mut place = |wide: f32| {
        if at.x > 0.0 && at.x + wide > width {
            at = Pos2::new(0.0, at.y + ROW + GAP);
        }
        let rect = Rect::from_min_size(at, Vec2::new(wide, ROW));
        at.x = rect.right() + GAP;
        rect
    };
    let chip = |name: &&str| {
        let words = widgets::text_width(ui, name, medium.clone()).min(MOST_NAME);
        (7.0 + 14.0 + 4.0 + words + 4.0 + 14.0 + 7.0)
            .ceil()
            .min(width)
    };
    let chips: Vec<Rect> = names.iter().map(|name| place(chip(name))).collect();
    let bottom = chips.last().map_or(0.0, |last| last.bottom());
    let label = secure_label(names.len());
    let words = widgets::text_width(ui, &label, medium.clone());
    let mut secure = place((words + 16.0).ceil());
    let shown = bottom.min(MOST_HEIGHT);
    if bottom > shown {
        secure = Rect::from_min_size(Pos2::new(0.0, shown + GAP), secure.size());
    }
    Strip {
        chips,
        secure,
        shown,
    }
}

fn chip_id(chip: u64) -> Id {
    Id::new(("pasted-key", chip))
}

/// Draws the chip of a key at `rect`; its response is the button's that opens the popover.
fn chip_button(ui: &Ui, rect: Rect, chip: &Shown, open: bool, busy: bool) -> egui::Response {
    let sense = if busy { Sense::hover() } else { Sense::click() };
    let response = ui.interact(rect, chip_id(chip.id), sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, !busy, chip.name.as_str())
    });
    let lit = open || response.hovered() && !busy;
    let faded = |color| theme::alpha(color, if busy { 0.5 } else { 1.0 });
    let warning = theme::warning_foreground();
    let edge = if chip.duplicate {
        theme::alpha(warning, 0.4)
    } else {
        theme::input()
    };
    let fill = if lit {
        theme::overlay(0.06)
    } else {
        theme::control_surface()
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::CONTROL_RADIUS),
        faded(fill),
        Stroke::new(1.0, faded(edge)),
        StrokeKind::Inside,
    );
    let icon =
        |left: f32| Rect::from_min_size(Pos2::new(left, rect.center().y - 7.0), Vec2::splat(14.0));
    let mark = icon(rect.left() + 7.0);
    if chip.duplicate {
        theme::paint_icon(ui, "triangle-alert", mark, 14.0, faded(warning));
    } else {
        lucide::paint(ui, mark, "key-round", faded(warning));
    }
    let arrow = icon(rect.right() - 21.0);
    let color = if chip.duplicate {
        warning
    } else {
        theme::foreground()
    };
    let words = Rect::from_min_max(
        Pos2::new(mark.right() + 4.0, rect.top()),
        Pos2::new(arrow.left() - 4.0, rect.bottom()),
    );
    let medium = font(12.0, Weight::Medium);
    let cut = widgets::text_width(ui, &chip.name, medium.clone()) > words.width() + 1.0;
    widgets::text_in(ui, words, &chip.name, medium, faded(color));
    theme::paint_icon(ui, "chevron-down", arrow, 14.0, faded(color));
    settings_parts::show_focus(ui, &response, rect, theme::CONTROL_RADIUS);
    match (chip.duplicate, cut) {
        (true, true) => response.on_hover_text(format!("{} · Duplicate key name", chip.name)),
        (true, false) => response.on_hover_text("Duplicate key name"),
        (false, true) => response.on_hover_text(chip.name.as_str()),
        (false, false) => response,
    }
}

/// What the popover asked for.
enum Act {
    Rename(String),
    Replace,
    Remove,
    Plain,
}

/// What the popover is about.
struct Subject<'a> {
    key: &'a PastedSecret,
    duplicate: bool,
    /// The names that a new one may not be.
    taken: &'a [&'a str],
}

/// The popover's height around rows `width` wide.
fn details_height(ui: &Ui, width: f32, subject: &Subject, details: &Details) -> f32 {
    let words = |text: &str| words_height(ui, text, width);
    let content = if details.confirming {
        words(PLAIN_WARNING) + 8.0 + ROW
    } else {
        let key = key_galley(ui, &subject.key.value, details.revealed, width);
        let duplicate = if subject.duplicate { ROW + 8.0 } else { 0.0 };
        28.0 + 8.0 + key.size().y.max(ROW) + 8.0 + duplicate + words(PRIVACY) + 8.0 + ROW
    };
    content + 2.0 * PAD
}

fn words_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let color = theme::foreground();
    let line = widgets::line_height_for(12.0);
    let laid = widgets::galley(ui, text, font(12.0, Weight::Regular), color, line, width);
    laid.size().y
}

/// The key, or its last four characters, broken anywhere. It is painted and never told: no
/// accessibility node, no selection, no copy.
fn key_galley(ui: &Ui, key: &str, revealed: bool, width: f32) -> std::sync::Arc<egui::Galley> {
    let hidden;
    let text = if revealed {
        key
    } else {
        // A known key is ASCII.
        let last = key.len().saturating_sub(4);
        hidden = format!(
            "\u{2022}\u{2022}\u{2022}\u{2022} \u{2022}\u{2022}\u{2022}\u{2022} {}",
            key.get(last..).unwrap_or_default()
        );
        &hidden
    };
    let format = widgets::format(theme::mono(12.0), theme::foreground(), 16.0);
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
    job.wrap = egui::text::TextWrapping {
        max_width: (width - ROW - 8.0).max(1.0),
        break_anywhere: true,
        ..Default::default()
    };
    widgets::center_rows(ui.fonts_mut(|fonts| fonts.layout_job(job)))
}

/// Draws the popover in `rect`; what was asked, if anything.
fn draw_details(ui: &mut Ui, rect: Rect, subject: &Subject, details: &mut Details) -> Option<Act> {
    let id = Id::new(("pasted-key-details", details.chip));
    // The key that opened it, or that asked to paste the value, does not answer it.
    widgets::fresh_answers(ui.ctx(), id, details.confirming);
    let inner = rect.shrink(PAD);
    let mut act = None;
    if details.confirming {
        let color = theme::foreground();
        let said =
            settings_parts::wrapped(ui, inner.min, PLAIN_WARNING, 12.0, color, inner.width());
        let plain = Button::new("Paste as is", Look::Danger);
        let cancel = Button::new("Cancel", Look::Plain);
        let right = Pos2::new(inner.right() - plain.width(ui), inner.top() + said + 8.0);
        let left = right - Vec2::new(cancel.width(ui) + 4.0, 0.0);
        // The choice that changes nothing has the keyboard.
        let cancel = cancel.show(ui, left, id.with("cancel"));
        details.arrive(&cancel);
        if cancel.clicked() {
            details.confirming = false;
            details.awaited = true;
        }
        // It lies where "Paste as is" asked: the second press of a double click does not answer.
        let plain = plain.show(ui, right, id.with("plain"));
        if plain.clicked() && !forge::clicked_again(ui) {
            act = Some(Act::Plain);
        }
        return act;
    }
    let key = subject.key;
    let mut at = inner.min;

    // The name.
    let changed = details.name != key.name;
    let can_rename = changed
        && pasted_secrets::is_name(&details.name)
        && pasted_secrets::detect(&details.name).is_none()
        && !subject.taken.contains(&details.name.as_str());
    let rename = Button::new("Rename", Look::Primary).enabled(can_rename);
    let room = if changed { rename.width(ui) + 4.0 } else { 0.0 };
    let field = Rect::from_min_size(at, Vec2::new(inner.width() - room, 28.0));
    if name_field(ui, field, details) && can_rename {
        act = Some(Act::Rename(details.name.clone()));
    }
    if changed {
        let place = Pos2::new(field.right() + 4.0, field.center().y - ROW / 2.0);
        if rename.show(ui, place, id.with("rename")).clicked() {
            act = Some(Act::Rename(details.name.clone()));
        }
    }
    at.y = field.bottom() + 8.0;

    // The value.
    let value = key_galley(ui, &key.value, details.revealed, inner.width());
    let height = value.size().y.max(ROW);
    let top = at.y + (height - value.size().y) / 2.0;
    ui.painter()
        .galley(Pos2::new(at.x, top), value, theme::foreground());
    let eye = Rect::from_min_size(
        Pos2::new(inner.right() - ROW, at.y + (height - ROW) / 2.0),
        Vec2::splat(ROW),
    );
    let icon = if details.revealed { "eye-off" } else { "eye" };
    let label = format!("Show {}", key.name);
    let show = settings_parts::icon_button(ui, eye, id.with("show"), icon, &label, true);
    show.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, details.revealed, &label)
    });
    if show.clicked() {
        details.revealed = !details.revealed;
    }
    at.y += height + 8.0;

    if subject.duplicate {
        let replace = Button::new("Replace existing", Look::Outline);
        let left = inner.right() - replace.width(ui);
        let line = Rect::from_min_max(at, Pos2::new(left - 4.0, at.y + ROW));
        let warning = theme::warning_foreground();
        widgets::text_in(
            ui,
            line,
            "Duplicate key name",
            font(12.0, Weight::Regular),
            warning,
        );
        let place = Pos2::new(left, at.y);
        if replace.show(ui, place, id.with("replace")).clicked() {
            act = Some(Act::Replace);
        }
        at.y += ROW + 8.0;
    }

    let muted = theme::muted_foreground();
    at.y += settings_parts::wrapped(ui, at, PRIVACY, 12.0, muted, inner.width()) + 8.0;
    let remove = Button::new("Remove", Look::Danger);
    if remove.show(ui, at, id.with("remove")).clicked() {
        act = Some(Act::Remove);
    }
    let plain = Button::new("Paste as is", Look::Outline);
    let place = Pos2::new(inner.right() - plain.width(ui), at.y);
    if plain.show(ui, place, id.with("ask-plain")).clicked() {
        details.confirming = true;
        details.awaited = true;
    }
    act
}

/// The field of a key's name; true when Enter was pressed in it.
fn name_field(ui: &mut Ui, rect: Rect, details: &mut Details) -> bool {
    // The name shows, and is told to screen readers: a key pasted here is dropped.
    let holds_key = |text: &str| pasted_secrets::split(text).is_some();
    secret_field::take_pasted(ui, &[NAME_FIELD], holds_key);
    let id = Id::new(NAME_FIELD);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let edge = if focused {
        theme::primary()
    } else {
        theme::input()
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::CONTROL_RADIUS),
        theme::background(),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let line = rect.shrink2(Vec2::new(8.0, 5.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(line));
    let edit = inner.add(
        egui::TextEdit::singleline(&mut details.name)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(theme::mono(12.0))
            .text_color(theme::foreground())
            .desired_width(line.width()),
    );
    widgets::name_field(&edit, "Key name");
    details.arrive(&edit);
    let entered = edit.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    if entered {
        edit.request_focus();
    }
    entered
}

/// Whether what this frame reads was pasted by Ctrl+Shift+V, which asks for it as it is. Shift
/// alone does not: Shift+Insert pastes on Windows. `KeyOrder` ends the frame of a paste before what
/// is held changes.
pub(super) fn is_pasted_plain(input: &egui::InputState) -> bool {
    input.modifiers.command && input.modifiers.shift
}

/// Takes what was pasted `at` out of the frame, to be wiped: first what the frame reads, then every
/// paste as the window sent it, which egui keeps beside it and nobody reads.
fn take_paste(input: &mut egui::InputState, at: usize) -> Vec<Zeroizing<String>> {
    let read = input.events.get_mut(at).into_iter();
    let pastes = read.chain(&mut input.raw.events);
    let taken = pastes.filter_map(|event| match event {
        Event::Paste(text) => Some(Zeroizing::new(std::mem::take(text))),
        _ => None,
    });
    taken.collect()
}

/// Puts `rest` in the place of the paste `at`, or the deletion of what it would have replaced.
fn replace_paste(input: &mut egui::InputState, at: usize, rest: String, selection: bool) {
    drop(take_paste(input, at));
    if !rest.is_empty() {
        input.events[at] = Event::Paste(rest);
    } else if selection {
        input.events[at] = Event::Key {
            key: Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
    } else {
        input.events.remove(at);
    }
}

impl App {
    /// The field of the prompt, or of the queued message that has its place.
    fn prompt_keys_field(&self) -> Field {
        let edited = self.queue.editing.as_ref();
        Field {
            scope: self.draft_scope(&self.composer_key(false)),
            part: edited.map_or(Part::Prompt, |edit| Part::Queued(edit.run_id.clone())),
        }
    }

    fn answer_keys_field(&self, input: &PendingUserInput) -> Option<Field> {
        let question = input.questions.get(self.question_index)?;
        Some(Field {
            scope: self.draft_scope(&self.composer_key(false)),
            part: Part::Answer {
                request: input.request_id.clone(),
                question: question.id.clone(),
            },
        })
    }

    /// The text that `mode` gives the composer.
    fn keys_field(&self, mode: &Mode) -> Field {
        let answer = match mode {
            // A request without a question to show leaves the field to the prompt.
            Mode::Question(input) => self.answer_keys_field(input),
            // Over an approval, the prompt is the message that declines it.
            Mode::Normal | Mode::Plan(_) | Mode::Approval(..) => None,
        };
        answer.unwrap_or_else(|| self.prompt_keys_field())
    }

    /// Whether this server keeps pasted keys, for this connection. It says so beside its
    /// environment, not in its capabilities.
    fn stores_pasted_keys(&self) -> bool {
        self.state.config["pastedSecretFiles"] == true && self.access.may(OPERATE)
    }

    /// The chips of `field`, whose text is `text`.
    fn shown_keys(&self, field: &Field, text: &str) -> Vec<Shown> {
        let saved = pasted_secrets::references(text);
        let mut names: Vec<&str> = saved.into_iter().map(|(name, _)| name).collect();
        let mut shown = Vec::new();
        for chip in self.pasted_keys.of(field) {
            let name = chip.secret.name.as_str();
            shown.push(Shown {
                id: chip.id,
                name: name.to_owned(),
                duplicate: names.contains(&name),
            });
            names.push(name);
        }
        shown
    }

    /// Why `field`, whose text is `text`, cannot leave.
    fn keys_reason(&self, field: &Field, text: &str) -> Option<&'static str> {
        let keys = self.shown_keys(field, text);
        if keys.is_empty() {
            return None;
        }
        let duplicate = keys.iter().any(|key| key.duplicate);
        Some(if duplicate { DUPLICATES } else { PENDING })
    }

    /// Why the prompt, or the queued message being edited, cannot leave.
    pub(crate) fn keys_block(&self) -> Option<&'static str> {
        if self.pasted_keys.chips.is_empty() {
            return None;
        }
        self.keys_reason(&self.prompt_keys_field(), &self.composer)
    }

    /// Why the answer to the shown question of `input` cannot be given.
    pub(crate) fn answer_keys_block(&self, input: &PendingUserInput) -> Option<&'static str> {
        if self.pasted_keys.chips.is_empty() {
            return None;
        }
        let question = input.questions.get(self.question_index)?;
        let answer = self.question_draft(question).custom;
        self.keys_reason(&self.answer_keys_field(input)?, &answer)
    }

    /// Whether keys wait in the composer `composer` of this server.
    pub(crate) fn keys_wait_in(&self, composer: &str) -> bool {
        !self.pasted_keys.chips.is_empty() && self.pasted_keys.wait_in(&self.draft_scope(composer))
    }

    /// The height of the chips' strip, none without chips.
    pub(super) fn keys_height(&self, ui: &Ui, width: f32, mode: &Mode) -> f32 {
        if self.pasted_keys.chips.is_empty() {
            return 0.0;
        }
        let field = self.keys_field(mode);
        let chips = self.pasted_keys.of(&field);
        let names: Vec<&str> = chips.map(|chip| chip.secret.name.as_str()).collect();
        if names.is_empty() {
            return 0.0;
        }
        lay_out(ui, &names, width - 34.0).secure.bottom() + MARGIN
    }

    /// Draws the chips of what has the composer, `width` wide at `at`, while `self.composer` is its
    /// text.
    pub(super) fn keys_strip(&mut self, ui: &mut Ui, at: Pos2, width: f32, mode: &Mode) {
        let field = self.keys_field(mode);
        let shown = if self.pasted_keys.chips.is_empty() {
            Vec::new()
        } else {
            self.shown_keys(&field, &self.composer)
        };
        let busy = self.pasted_keys.busy(&field);
        // The popover goes with its chip, and with the thread that showed it.
        let menu = self.open_menu.as_deref();
        if let Some(open) = menu.and_then(|menu| menu.strip_prefix(MENU))
            && (busy || !shown.iter().any(|chip| chip.id.to_string() == open))
        {
            self.open_menu = None;
        }
        if shown.is_empty() {
            return;
        }
        let names: Vec<&str> = shown.iter().map(|chip| chip.name.as_str()).collect();
        let strip = lay_out(ui, &names, width);
        let view = Rect::from_min_size(at, Vec2::new(width, strip.shown));
        let all = strip.chips.last().map_or(0.0, |last| last.bottom());
        let mut pressed = None;
        if all > strip.shown {
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(view));
            egui::ScrollArea::vertical()
                .id_salt(("pasted-keys", self.in_panel()))
                .max_height(strip.shown)
                .show(&mut inner, |ui| {
                    let (area, _) = ui.allocate_exact_size(Vec2::new(width, all), Sense::hover());
                    settings_parts::follow_keyboard(ui, view, |ui| {
                        pressed = self.key_chips(ui, area.min, &strip, &shown, busy);
                    });
                });
        } else {
            pressed = self.key_chips(ui, at, &strip, &shown, busy);
        }
        if let Some(chip) = pressed {
            self.toggle_key_details(ui, chip, &shown);
        }
        let refusal = if shown.iter().any(|chip| chip.duplicate) {
            Some(DUPLICATES)
        } else if !self.stores_pasted_keys() {
            Some("This server does not take pasted keys.")
        } else {
            None
        };
        let secure = strip.secure.translate(at.to_vec2());
        let label = secure_label(shown.len());
        let enabled = refusal.is_none() && !busy;
        let id = ("secure-pasted-keys", self.in_panel());
        let button = widgets::primary_button(ui, secure, id, &label, enabled);
        settings_parts::show_focus(ui, &button, secure, theme::CONTROL_RADIUS);
        if button.clicked() && enabled {
            self.secure_keys(&field);
        } else if let Some(refusal) = refusal {
            button.on_hover_text(refusal);
        }
    }

    /// Draws the chips from `at`; the one that was pressed.
    fn key_chips(
        &self,
        ui: &Ui,
        at: Pos2,
        strip: &Strip,
        shown: &[Shown],
        busy: bool,
    ) -> Option<u64> {
        let mut pressed = None;
        for (chip, rect) in shown.iter().zip(&strip.chips) {
            let open = self.open_menu.as_deref() == Some(&format!("{MENU}{}", chip.id));
            let rect = rect.translate(at.to_vec2());
            if chip_button(ui, rect, chip, open, busy).clicked() {
                pressed = Some(chip.id);
            }
        }
        pressed
    }

    fn toggle_key_details(&mut self, ui: &Ui, chip: u64, shown: &[Shown]) {
        let menu = format!("{MENU}{chip}");
        if self.open_menu.as_deref() == Some(&menu) {
            self.open_menu = None;
            return;
        }
        self.open_menu = Some(menu);
        let name = shown.iter().find(|it| it.id == chip);
        self.pasted_keys.details = Some(Details {
            chip,
            name: name.map(|it| it.name.clone()).unwrap_or_default(),
            revealed: false,
            confirming: false,
            awaited: true,
        });
        // What another chip's name was is not to be undone to.
        secret_field::forget_undo(ui.ctx(), Id::new(NAME_FIELD));
    }

    /// Whether a chip's popover is open.
    pub(super) fn key_details_open(&self) -> bool {
        let menu = self.open_menu.as_deref();
        menu.is_some_and(|menu| menu.starts_with(MENU))
    }

    /// The open chip's popover, over it, while `self.composer` is the text of `mode`. Called once
    /// the text's field was offered the keyboard: egui takes it back from a field that receives it
    /// in the frame of a press elsewhere, such as the popover's own.
    pub(super) fn key_details(&mut self, ui: &mut Ui, mode: &Mode) {
        let Some(menu) = self.open_menu.clone().filter(|_| self.key_details_open()) else {
            return;
        };
        let field = self.keys_field(mode);
        let shown = self.shown_keys(&field, &self.composer);
        let keys = &mut self.pasted_keys;
        let details = keys.details.as_mut();
        let Some(details) = details.filter(|it| menu == format!("{MENU}{}", it.chip)) else {
            return;
        };
        let id = details.chip;
        let seen = shown.iter().find(|chip| chip.id == id);
        let chip = keys.chips.iter().find(|chip| chip.id == id);
        let (Some(seen), Some(chip)) = (seen, chip) else {
            return;
        };
        let saved = pasted_secrets::references(&self.composer).into_iter();
        let saved = saved.map(|(name, _)| name);
        let taken: Vec<&str> = saved
            .chain(shown.iter().map(|it| it.name.as_str()))
            .collect();
        let subject = Subject {
            key: &chip.secret,
            duplicate: seen.duplicate,
            taken: &taken,
        };
        // Where it was drawn: the chips may scroll.
        let Some(anchor) = ui.ctx().read_response(chip_id(id)) else {
            return;
        };
        let anchor = anchor.rect;
        let screen = ui.ctx().content_rect().shrink(8.0);
        let width = POPOVER.min(screen.width());
        let height = details_height(ui, width - 2.0 * PAD, &subject, details);
        let left = anchor.left().min(screen.right() - width).max(screen.left());
        let above = anchor.top() - 5.0 - height;
        let top = if above >= screen.top() {
            above
        } else {
            anchor.bottom() + 5.0
        };
        let rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height));
        let escaped = ui.input(|input| input.key_pressed(Key::Escape));
        let mut act = None;
        widgets::popup(ui, &mut self.open_menu, &menu, rect, anchor, |ui, inner| {
            act = draw_details(ui, inner, &subject, details);
        });
        if self.open_menu.is_none() && escaped {
            ui.memory_mut(|memory| memory.request_focus(chip_id(id)));
        }
        if let Some(act) = act {
            self.change_key(ui.ctx(), id, act, &field);
            ui.ctx().request_repaint();
        }
    }

    /// Does what the popover of the chip `id` asked, while `self.composer` is the text of its
    /// `field`.
    fn change_key(&mut self, ctx: &egui::Context, id: u64, act: Act, field: &Field) {
        let chips = &mut self.pasted_keys.chips;
        let Some(at) = chips.iter().position(|chip| chip.id == id) else {
            return;
        };
        match act {
            Act::Rename(name) => chips[at].secret.name = name,
            Act::Replace => {
                let name = chips[at].secret.name.as_str();
                let saved = pasted_secrets::references(&self.composer).into_iter();
                let saved = saved.filter(|(saved, _)| *saved == name).map(|(_, at)| at);
                if let Some(place) = saved.min_by_key(|place| place.start) {
                    self.composer.replace_range(place, "");
                    return;
                }
                let same = |chip: &Chip| chip.field == *field && chip.secret.name == name;
                if let Some(first) = chips.iter().position(same).filter(|first| *first != at) {
                    chips.remove(first);
                }
            }
            Act::Remove => {
                chips.remove(at);
                self.open_menu = None;
                self.composer_focus.opened();
            }
            Act::Plain => {
                let chip = chips.remove(at);
                self.open_menu = None;
                attachments::separate(&mut self.composer);
                self.composer.push_str(&chip.secret.line);
                self.write_on(ctx);
            }
        }
    }

    /// Something was added to the end of the text: the caret goes after it, and the field takes the
    /// keyboard from what has just left it.
    fn write_on(&mut self, ctx: &egui::Context) {
        if let Some(editor) = self.cite.editor_id {
            let end = self.composer.len();
            prompt_editor::caret(ctx, editor, &self.composer, end..end);
        }
        self.composer_focus.opened();
    }

    /// Takes the keys out of what is pasted in the text of `mode`, which has the keyboard
    /// (`offerToStorePastedSecret`): the field, and what makes a file of a large paste, find the
    /// other lines alone. Ctrl+Shift+V pastes everything as it is, and so does a server that keeps
    /// no pasted key.
    pub(super) fn take_pasted_keys(&mut self, ui: &Ui, mode: &Mode) {
        let pastes: Vec<(usize, usize)> = ui.input(|input| {
            if is_pasted_plain(input) {
                return Vec::new();
            }
            let events = input.events.iter().enumerate();
            let pasted = events.filter_map(|(at, event)| match event {
                Event::Paste(text) => Some((at, text.len())),
                _ => None,
            });
            pasted.collect()
        });
        if pastes.is_empty() {
            return;
        }
        let stores = self.stores_pasted_keys();
        if !stores && self.empty_secret_field(ui.ctx()).is_none() {
            return;
        }
        let mut field = self.keys_field(mode);
        // Text cannot stand in for the options that such a question asks for.
        let question = self.active_question(mode);
        let aside = question.is_some_and(|question| question.selections_required());
        if aside {
            field = self.prompt_keys_field();
        }
        let mut left = Vec::new();
        for (at, length) in pastes {
            if length > SEARCHED_AT_ONCE {
                if stores {
                    self.search_beside(ui, mode, at, &field, aside);
                    left.push((at, String::new(), false));
                }
                continue;
            }
            let split = ui.input(|input| match &input.events[at] {
                Event::Paste(text) => pasted_secrets::split(text),
                _ => None,
            });
            let Some(Split { secrets, text }) = split else {
                continue;
            };
            if let [secret] = &secrets[..]
                && text.is_empty()
                && self.fill_secret_request(ui.ctx(), &secret.value)
            {
                left.push((at, text, false));
            } else if stores {
                let held = self.hold_keys(&field, aside, secrets);
                let text = if held { text } else { String::new() };
                left.push((at, text, held && self.has_selection_at(ui, at)));
            }
        }
        ui.input_mut(|input| {
            // From the last one, or their places would change.
            for (at, text, selection) in left.into_iter().rev() {
                replace_paste(input, at, text, selection);
            }
        });
        // Their chips are above the text, whose place is known already.
        ui.ctx().request_repaint();
    }

    /// Whether the text's field has a selection when it comes to the event `at`: that of the frame
    /// before, unless something typed, pasted or pressed since has replaced it or moved the caret.
    fn has_selection_at(&self, ui: &Ui, at: usize) -> bool {
        let state = self.cite.editor_id;
        let state = state.and_then(|id| egui::TextEdit::load_state(ui.ctx(), id));
        let range = state.and_then(|state| state.cursor.char_range());
        let moves = |event: &Event| {
            matches!(
                event,
                Event::Text(_)
                    | Event::Paste(_)
                    | Event::Cut
                    | Event::Ime(_)
                    | Event::Key { pressed: true, .. }
                    | Event::PointerButton { pressed: true, .. }
            )
        };
        range.is_some_and(|range| !range.is_empty())
            && !ui.input(|input| input.events[..at].iter().any(moves))
    }

    /// Searches the paste `at` in a thread of its own, and keeps it out of the draft until
    /// `take_searched_pastes` has its keys. It is larger than any message, so that it goes as a
    /// file, and is refused where none can go.
    fn search_beside(&mut self, ui: &Ui, mode: &Mode, at: usize, field: &Field, aside: bool) {
        let mut copies = ui.input_mut(|input| take_paste(input, at));
        let Some(pasted) = copies.first_mut() else {
            return;
        };
        let too_large = attachments::size_refusal(attachments::PASTED_NAME, pasted.len() as u64);
        let refusal = self.no_files_here(mode).map(str::to_owned).or(too_large);
        if let Some(reason) = refusal {
            let refused = Toast::new(Kind::Error, attachments::PASTE_TOO_LARGE);
            self.toasts.add(refused.description(reason));
            // Wiping megabytes takes longer than a frame has.
            std::thread::spawn(move || drop(copies));
            return;
        }
        let into = self.attach_here(mode);
        let keys = &mut self.pasted_keys;
        keys.last_id += 1;
        let id = keys.last_id;
        keys.searches.push(Search {
            id,
            field: field.clone(),
            aside,
        });
        let mut pasted = std::mem::take(pasted);
        let searched = keys.searched.clone();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let split = pasted_secrets::split(&pasted).unwrap_or_else(|| Split {
                secrets: Vec::new(),
                text: std::mem::take(&mut *pasted),
            });
            if let Ok(mut searched) = searched.lock() {
                searched.push(Searched { id, into, split });
            }
            ctx.request_repaint();
            // Wiped here, as above.
            drop((pasted, copies));
        });
    }

    /// What the large pastes held, for the composers they were pasted in, on screen or not.
    pub(crate) fn take_searched_pastes(&mut self) {
        // Not waited for: the thread that has it asks for a frame once it let go.
        let searched = match self.pasted_keys.searched.try_lock() {
            Ok(mut searched) => std::mem::take(&mut *searched),
            Err(_) => return,
        };
        for Searched { id, into, split } in searched {
            let searches = &mut self.pasted_keys.searches;
            // Its composer went meanwhile, with all that was written there: so do its keys.
            let Some(at) = searches.iter().position(|search| search.id == id) else {
                continue;
            };
            let Search { field, aside, .. } = searches.remove(at);
            let held = split.secrets.is_empty() || self.hold_keys(&field, aside, split.secrets);
            if held && !split.text.is_empty() {
                self.attach_large_paste(split.text, &into);
            }
        }
    }

    /// Makes chips of `secrets` in `field`, and says so when they stay `aside` of the answer.
    /// Whether there was room for them.
    fn hold_keys(&mut self, field: &Field, aside: bool, secrets: Vec<PastedSecret>) -> bool {
        let keys = &mut self.pasted_keys;
        if keys.of(field).count() + secrets.len() > MOST {
            self.toasts.add(
                Toast::new(Kind::Warning, "Too many keys, so nothing was pasted").description(
                    format!(
                        "A message holds {MOST} of them. Secure or remove some, then paste again."
                    ),
                ),
            );
            return false;
        }
        for secret in secrets {
            keys.last_id += 1;
            keys.chips.push(Chip {
                id: keys.last_id,
                field: field.clone(),
                secret,
                step: Step::Held,
            });
        }
        if aside {
            self.toasts.add(Toast::new(
                Kind::Info,
                "This answer requires a selection. Review the pasted keys in your draft after answering.",
            ));
        }
        true
    }

    /// "Secure key": the keys of `field` go to the server, one after the other.
    fn secure_keys(&mut self, field: &Field) {
        for chip in &mut self.pasted_keys.chips {
            if chip.field == *field && chip.step == Step::Held {
                chip.step = Step::Waiting;
            }
        }
        self.store_next_key(field);
    }

    fn store_next_key(&mut self, field: &Field) {
        let mut chips = self.pasted_keys.chips.iter_mut();
        let Some(chip) = chips.find(|chip| chip.field == *field && chip.step == Step::Waiting)
        else {
            return;
        };
        // Written for another server, it waits there.
        let server = format!("{}\n", self.connect.server.trim());
        let Some(composer) = field.scope.strip_prefix(&server) else {
            self.pasted_keys.replies_lost();
            return;
        };
        // The server names the file after the thread, which a new one does not have yet.
        let new = || uuid::Uuid::new_v4().to_string();
        let thread = if composer.starts_with("draft") {
            new()
        } else {
            composer.to_owned()
        };
        chip.step = Step::Asked;
        let payload = pasted_secrets::store_payload(&thread, &chip.secret.value);
        let key = format!("{REQUEST}{}", chip.id);
        self.send_request(key, METHOD, payload);
    }

    /// The server kept a key, or did not; false for other requests. The key that was not kept stays
    /// in its chip, with those after it.
    pub(crate) fn pasted_key_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some(id) = key.strip_prefix(REQUEST) else {
            return false;
        };
        let mut chips = self.pasted_keys.chips.iter_mut();
        let asked = |chip: &&mut Chip| chip.step == Step::Asked && chip.id.to_string() == id;
        // One removed meanwhile, or given up with the connection.
        let Some(chip) = chips.find(asked) else {
            return true;
        };
        let field = chip.field.clone();
        let answer = result.as_ref().ok();
        if let Some(file) = answer.and_then(pasted_secrets::stored_file) {
            chip.step = Step::Stored(file.to_owned());
            self.store_next_key(&field);
        } else {
            self.pasted_keys.hold_again(|chip| chip.field == field);
            // Never the server's words: they could repeat what they are about.
            self.refused(NOT_SECURED.into(), false);
        }
        true
    }

    /// The connection dropped: no reply will come for the keys on their way.
    pub(crate) fn pasted_keys_lost(&mut self) {
        if self.pasted_keys.replies_lost() {
            self.toasts.notice(Kind::Error, NOT_SECURED.into());
        }
    }

    /// Puts the references of the keys that the server kept at the end of the text of `mode`, which
    /// the composer holds, once none is on its way.
    pub(super) fn write_stored_keys(&mut self, ui: &Ui, mode: &Mode) {
        if self.pasted_keys.chips.is_empty() {
            return;
        }
        let field = self.keys_field(mode);
        let on_its_way = |chip: &Chip| matches!(chip.step, Step::Waiting | Step::Asked);
        if self.pasted_keys.of(&field).any(on_its_way) {
            return;
        }
        let saved = pasted_secrets::references(&self.composer).into_iter();
        let mut names: Vec<String> = saved.map(|(name, _)| name.to_owned()).collect();
        let mut references = String::new();
        self.pasted_keys.chips.retain_mut(|chip| {
            let Step::Stored(file) = &chip.step else {
                return true;
            };
            if chip.field != field {
                return true;
            }
            let name = &chip.secret.name;
            if names.contains(name) {
                // Written meanwhile: the owner tells which of the two it is.
                chip.step = Step::Held;
                return true;
            }
            references.push_str(&pasted_secrets::reference(name, file));
            references.push(' ');
            names.push(name.clone());
            false
        });
        if references.is_empty() {
            return;
        }
        attachments::separate(&mut self.composer);
        self.composer.push_str(&references);
        self.write_on(ui.ctx());
        ui.ctx().request_repaint();
    }
}
