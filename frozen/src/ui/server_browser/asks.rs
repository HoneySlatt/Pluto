//! What a page of the server's browser asks of the owner, over the page: its open list, the files
//! it wants, and what it downloaded (`ServerBrowserSurface.tsx`).

use std::path::PathBuf;

use eframe::egui::{
    self, CornerRadius, Event, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::app::App;
use crate::server_browser::asks::{
    DOWNLOADS_KEPT, Download, Place, SelectMenu, SelectOption, endings,
};
use crate::theme::{self, Weight, font};
use crate::ui::toasts::{Action, Kind, Toast};
use crate::ui::widgets;

const ROW: f32 = 28.0;
const PADDING: f32 = 4.0;
/// The rows of a long list seen at once.
const ROWS: f32 = 10.0;
/// How long the letters typed in a list make one word.
const WORD: f64 = 1.0;

/// Where the owner is in a page's open list.
#[derive(Default)]
pub(crate) struct OpenList {
    menu: String,
    at: Option<usize>,
    typed: String,
    typed_at: f64,
    /// The row the keyboard went to comes into sight.
    reveal: bool,
}

/// What a key does in an open list.
#[derive(Debug, PartialEq)]
enum Step {
    To(Option<usize>),
    Choose,
    Close,
    Nothing,
}

/// The option that `key` leads to from `at`. Those that are disabled are passed over.
fn step(options: &[SelectOption], at: Option<usize>, key: Key) -> Step {
    let open = |index: &usize| !options[*index].disabled;
    let next = |from: usize| (from..options.len()).find(open);
    let before = |to: usize| (0..to.min(options.len())).rev().find(open);
    match key {
        Key::ArrowDown => Step::To(at.map_or_else(|| next(0), |at| next(at + 1)).or(at)),
        Key::ArrowUp => Step::To(at.map_or_else(|| before(options.len()), before).or(at)),
        Key::Home => Step::To(next(0)),
        Key::End => Step::To(before(options.len())),
        Key::PageDown => {
            let last = options.len().saturating_sub(1);
            let to = at.map_or(0, |at| (at + ROWS as usize).min(last));
            Step::To(next(to).or_else(|| before(to)).or(at))
        }
        Key::PageUp => {
            let to = at.map_or(0, |at| at.saturating_sub(ROWS as usize));
            Step::To(before(to + 1).or_else(|| next(to)).or(at))
        }
        Key::Enter | Key::Space | Key::Tab => Step::Choose,
        Key::Escape => Step::Close,
        _ => Step::Nothing,
    }
}

/// The first option that starts with `typed`, from the one after `at` for a first letter: the same
/// letter again goes to the next.
fn starting(options: &[SelectOption], at: Option<usize>, typed: &str) -> Option<usize> {
    let typed = typed.to_lowercase();
    let from = at.map_or(0, |at| at + usize::from(typed.chars().count() == 1));
    let indices = (from..options.len()).chain(0..from.min(options.len()));
    indices.into_iter().find(|index| {
        let option = &options[*index];
        !option.disabled && option.label.trim_start().to_lowercase().starts_with(&typed)
    })
}

impl App {
    /// What the page of the tab `tab`, drawn in `page`, asks. Called before the page reads the
    /// pointer and the keys: an open list has them.
    pub(crate) fn server_page_asks(&mut self, ui: &mut Ui, page: Rect, tab: u64) {
        for download in self.server_browser.take_downloads(tab) {
            self.offer_download(tab, download);
        }
        if !self.server_browser.controlling(tab) {
            return;
        }
        if let Some(menu) = self.server_browser.select_menu(tab) {
            self.page_list(ui, page, tab, &menu);
        }
        self.file_chooser_card(ui, page, tab);
    }

    fn page_list(&mut self, ui: &mut Ui, page: Rect, tab: u64, menu: &SelectMenu) {
        let mut list = std::mem::take(&mut self.preview.list);
        if list.menu != menu.id {
            list = OpenList {
                menu: menu.id.clone(),
                at: menu.selected.filter(|index| *index < menu.options.len()),
                reveal: true,
                ..Default::default()
            };
        }
        let (mut chosen, mut closed) = (None, false);
        let now = ui.input(|i| i.time);
        let page_has_keys = self.web_page_focused(ui.ctx());
        let mut keys = Vec::new();
        if page_has_keys {
            ui.input_mut(|i| {
                i.events.retain(|event| match event {
                    Event::Key { pressed: true, .. } | Event::Text(_) => {
                        keys.push(event.clone());
                        false
                    }
                    _ => true,
                })
            });
        }
        for event in keys {
            match event {
                Event::Key { key, .. } => match step(&menu.options, list.at, key) {
                    // A word may hold a space.
                    Step::Choose if key == Key::Space && now - list.typed_at < WORD => {}
                    Step::To(to) => (list.at, list.reveal) = (to, true),
                    Step::Choose => match list.at {
                        Some(at) => chosen = Some(at),
                        None => closed = true,
                    },
                    Step::Close => closed = true,
                    Step::Nothing => {}
                },
                Event::Text(text) if !text.trim().is_empty() || !list.typed.is_empty() => {
                    if now - list.typed_at > WORD {
                        list.typed.clear();
                    }
                    list.typed.push_str(&text);
                    list.typed_at = now;
                    if let Some(at) = starting(&menu.options, list.at, &list.typed) {
                        (list.at, list.reveal) = (Some(at), true);
                    }
                }
                _ => {}
            }
        }

        let [x, y, width, height] = menu.place;
        let anchor = Rect::from_min_size(page.min + Vec2::new(x, y), Vec2::new(width, height));
        let anchor = anchor.intersect(page);
        let screen = ui.ctx().content_rect().shrink(8.0);
        let widest = menu.options.iter().take(500).map(|option| {
            widgets::text_width(ui, &option.label, font(13.0, Weight::Regular)) + 44.0
        });
        let width = widest
            .fold(width.max(120.0), f32::max)
            .min(480.0)
            .min(screen.width());
        let rows = menu.options.len() as f32 * ROW;
        let below = screen.bottom() - anchor.bottom();
        let above = anchor.top() - screen.top();
        let wanted = rows.min(ROWS * ROW) + 2.0 * PADDING;
        let under = below >= wanted || below >= above;
        let height = wanted.min(if under { below } else { above }).max(ROW);
        let top = if under {
            anchor.bottom()
        } else {
            anchor.top() - height
        };
        let left = anchor.left().min(screen.right() - width).max(screen.left());
        let rect = Rect::from_min_size(Pos2::new(left, top).round(), Vec2::new(width, height));
        // A press on the field itself closes its list, no more.
        self.preview.over.extend([rect, anchor]);
        let outside = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
        });
        egui::Area::new(Id::new(("page-list", tab)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.allocate_rect(rect, Sense::hover());
                widgets::popup_surface(ui, rect);
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(PADDING)));
                let area = egui::ScrollArea::vertical()
                    .id_salt(("page-list", &menu.id))
                    .auto_shrink(false);
                area.show_rows(&mut inner, ROW, menu.options.len(), |ui, shown| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for index in shown {
                        let option = &menu.options[index];
                        let size = Vec2::new(ui.available_width(), ROW);
                        let sense = if option.disabled {
                            Sense::hover()
                        } else {
                            Sense::click()
                        };
                        let (row, response) = ui.allocate_exact_size(size, sense);
                        response.widget_info(|| {
                            let selected = menu.selected == Some(index);
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                !option.disabled,
                                selected,
                                &option.label,
                            )
                        });
                        if response.clicked() {
                            chosen = Some(index);
                        }
                        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                        if response.hovered() && moved && !option.disabled {
                            list.at = Some(index);
                        }
                        if list.at == Some(index) {
                            let corners = CornerRadius::same(6);
                            ui.painter()
                                .rect_filled(row, corners, theme::overlay(0.078));
                        }
                        let color = if option.disabled {
                            theme::muted_foreground()
                        } else {
                            theme::foreground()
                        };
                        let words = Rect::from_min_max(
                            row.min + Vec2::new(8.0, 0.0),
                            row.max - Vec2::new(28.0, 0.0),
                        );
                        widgets::text_in(
                            ui,
                            words,
                            &option.label,
                            font(13.0, Weight::Regular),
                            color,
                        );
                        if menu.selected == Some(index) {
                            let at = Pos2::new(row.right() - 14.0, row.center().y);
                            let tick = Rect::from_center_size(at, Vec2::splat(14.0));
                            theme::paint_icon(ui, "check", tick, 14.0, theme::primary());
                        }
                    }
                });
                // The rows are drawn as they are seen: one far off is reached by its place.
                if std::mem::take(&mut list.reveal)
                    && let Some(at) = list.at
                {
                    let id = inner.make_persistent_id(("page-list", &menu.id));
                    if let Some(mut state) = egui::scroll_area::State::load(ui.ctx(), id) {
                        let (row, seen) = (at as f32 * ROW, rect.height() - 2.0 * PADDING);
                        state.offset.y = state.offset.y.clamp((row + ROW - seen).max(0.0), row);
                        state.store(ui.ctx(), id);
                        ui.ctx().request_repaint();
                    }
                }
            });
        if let Some(index) = chosen {
            self.server_browser.choose(tab, &menu.id, index);
        } else if closed || outside {
            self.server_browser.close_select_menu(tab);
        }
        self.preview.list = list;
    }

    fn file_chooser_card(&mut self, ui: &mut Ui, page: Rect, tab: u64) {
        let Some(chooser) = self.server_browser.file_chooser(tab) else {
            return;
        };
        let (words, choose) = if chooser.multiple {
            ("The page asks for files.", "Choose files")
        } else {
            ("The page asks for a file.", "Choose file")
        };
        let words = if chooser.busy {
            "Sending what you choose…"
        } else {
            words
        };
        let size = Vec2::new((page.width() - 16.0).min(360.0), 88.0);
        let at = Pos2::new(page.center().x - size.x / 2.0, page.top() + 8.0);
        let rect = Rect::from_min_size(at.round(), size);
        self.preview.over.push(rect);
        let (mut cancel, mut open) = (false, false);
        egui::Area::new(Id::new(("page-files", tab)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.allocate_rect(rect, Sense::click());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(12),
                    theme::popover(),
                    Stroke::new(1.0, theme::border()),
                    StrokeKind::Inside,
                );
                let line = Rect::from_min_size(
                    rect.min + Vec2::new(16.0, 14.0),
                    Vec2::new(rect.width() - 32.0, 20.0),
                );
                widgets::text_in(
                    ui,
                    line,
                    words,
                    font(14.0, Weight::Medium),
                    theme::foreground(),
                );
                if chooser.busy {
                    return;
                }
                let button = |right: f32, width: f32| {
                    let at = Pos2::new(right - width, rect.bottom() - 16.0 - 28.0);
                    Rect::from_min_size(at, Vec2::new(width, 28.0))
                };
                let yes = button(rect.right() - 16.0, 104.0);
                let no = widgets::outline_button_width(ui, false, "Cancel");
                let no = button(yes.left() - 8.0, no);
                open =
                    widgets::primary_button(ui, yes, ("page-files", tab), choose, true).clicked();
                let corners = CornerRadius::same(8);
                let id = ("page-files-cancel", tab);
                cancel = widgets::outline_button(ui, no, id, None, "Cancel", corners).clicked();
            });
        let place = self
            .server_browser
            .place(tab, &self.connect.server, &self.connect.token);
        let (Some(place), true) = (place, open || cancel) else {
            return;
        };
        let Some(state) = self.server_browser.busy_chooser(tab) else {
            return;
        };
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let mut paths = Vec::new();
            let mut answered = true;
            if open {
                let mut dialog = rfd::FileDialog::new();
                if let Some(endings) = endings(&chooser.accept) {
                    dialog = dialog
                        .add_filter("Files the page takes", &endings)
                        .add_filter("All files", &["*"]);
                }
                let picked = if chooser.multiple {
                    dialog.pick_files()
                } else {
                    dialog.pick_file().map(|path| vec![path])
                };
                paths = picked.unwrap_or_default();
                // Nothing picked: the card asks again, and its Cancel tells the page.
                answered = !paths.is_empty();
            }
            let sent = answered.then(|| place.send_files(&chooser.id, &paths));
            if let Some(Err(reason)) = &sent
                && open
            {
                let told = format!("Could not give the files to the page: {reason}");
                crate::ui::media::notify(told, &ctx);
            }
            // The files refused, the owner may choose others.
            crate::server_browser::end_chooser(
                &state,
                &chooser.id,
                matches!(sent, Some(Ok(()))) || cancel,
            );
            ctx.request_repaint();
        });
    }

    /// A page downloaded a file: the server holds it until the owner saves it.
    fn offer_download(&mut self, tab: u64, download: Download) {
        let place = self
            .server_browser
            .place(tab, &self.connect.server, &self.connect.token);
        if let Some(place) = place {
            self.offer(Offer {
                tab,
                place,
                download,
                refused: None,
            });
        }
    }

    fn offer(&mut self, offer: Offer) {
        let name = &offer.download.name;
        let mut toast = match &offer.refused {
            Some(reason) => {
                Toast::new(Kind::Error, format!("Could not save {name}")).description(reason)
            }
            None => Toast::new(Kind::Info, format!("Downloaded {name}")),
        };
        let action = Action::SaveDownload(offer.tab, offer.download.id.clone());
        toast.action = Some(("Save".into(), action));
        toast.timeout = None;
        // Those whose toast was closed are given up.
        let toasts = &mut self.toasts;
        let offers = &mut self.preview.downloads;
        offers.retain(|(toast, _)| toasts.holds(*toast));
        // The server has the last ones only, and a page may download without end by itself.
        let of_tab = |(_, other): &&(u64, Offer)| other.tab == offer.tab;
        let count = offers.iter().filter(of_tab).count();
        if count >= DOWNLOADS_KEPT
            && let Some(oldest) = offers.iter().position(|(_, other)| other.tab == offer.tab)
        {
            toasts.close(offers.remove(oldest).0);
        }
        if count > 0 {
            let all = Action::DropDownloads(offer.tab);
            toast.secondary.push(("Dismiss all".into(), all));
        }
        offers.push((toasts.add(toast), offer));
    }

    /// Closes what the tab `tab` offers to save.
    pub(crate) fn drop_downloads(&mut self, tab: u64) {
        for (toast, offer) in &self.preview.downloads {
            if offer.tab == tab {
                self.toasts.close(*toast);
            }
        }
        self.preview.downloads.retain(|(_, offer)| offer.tab != tab);
    }

    /// Offers again what was to be saved and was not.
    pub(crate) fn offer_unsaved(&mut self) {
        let unsaved = self
            .preview
            .unsaved
            .lock()
            .map(|mut u| std::mem::take(&mut *u));
        for offer in unsaved.unwrap_or_default() {
            self.offer(offer);
        }
    }

    /// Asks where the download `id` of the tab `tab` goes, and writes it there.
    pub(crate) fn save_download(&mut self, tab: u64, id: &str, ctx: &egui::Context) {
        let offers = &mut self.preview.downloads;
        let asked = |(_, offer): &(u64, Offer)| offer.tab == tab && offer.download.id == id;
        let Some(index) = offers.iter().position(asked) else {
            return;
        };
        let (toast, offer) = offers.remove(index);
        self.toasts.close(toast);
        self.save_offer(offer, ctx);
    }

    fn save_offer(&mut self, mut offer: Offer, ctx: &egui::Context) {
        let ctx = ctx.clone();
        let unsaved = self.preview.unsaved.clone();
        std::thread::spawn(move || {
            let name = &offer.download.name;
            let chosen = rfd::FileDialog::new().set_file_name(name).save_file();
            offer.refused = match chosen.map(|path| write_to(&offer, path)) {
                Some(Ok(path)) => {
                    let told = format!("Saved to {}", path.display());
                    crate::ui::media::notify(told, &ctx);
                    return;
                }
                Some(Err(reason)) => Some(reason),
                // The dialog was closed.
                None => None,
            };
            if let Ok(mut unsaved) = unsaved.lock() {
                unsaved.push(offer);
            }
            ctx.request_repaint();
        });
    }

    /// The address of a tab led to a file, which the server downloaded instead of showing it. False
    /// for any other failure.
    pub(crate) fn file_instead_of_page(&mut self, ui: &mut Ui, page: Rect, tab: u64) -> bool {
        let Some(download) = self.server_browser.file_instead(tab) else {
            return false;
        };
        let title = "This file can't be shown here";
        let line = |ui: &Ui, y: f32, text: &str, font: egui::FontId, color| {
            let width = widgets::text_width(ui, text, font.clone()).min(page.width() - 32.0);
            let at = Pos2::new(page.center().x, page.center().y + y);
            let rect = Rect::from_center_size(at, Vec2::new(width + 1.0, 24.0));
            widgets::text_in(ui, rect, text, font, color);
        };
        let (strong, plain) = (font(16.0, Weight::SemiBold), font(14.0, Weight::Regular));
        line(ui, -44.0, title, strong, theme::foreground());
        let told = format!("{} was downloaded instead.", download.name);
        line(ui, -14.0, &told, plain, theme::muted_foreground());
        let at = Pos2::new(page.center().x, page.center().y + 28.0);
        let button = Rect::from_center_size(at, Vec2::new(72.0, 28.0));
        if widgets::primary_button(ui, button, ("page-is-a-file", tab), "Save", true).clicked()
            && let Some(place) =
                self.server_browser
                    .place(tab, &self.connect.server, &self.connect.token)
        {
            let offer = Offer {
                tab,
                place,
                download,
                refused: None,
            };
            self.save_offer(offer, ui.ctx());
        }
        true
    }
}

/// A download that the owner may save: its tab, where it is, and why it could not be saved last.
pub(crate) struct Offer {
    tab: u64,
    place: Place,
    download: Download,
    refused: Option<String>,
}

fn write_to(offer: &Offer, path: PathBuf) -> Result<PathBuf, String> {
    let bytes = offer.place.fetch(&offer.download)?;
    pluto_core::durable::save(&path, &bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

/// A page under this client's control, without a server.
#[cfg(test)]
pub(super) mod testing {
    use std::sync::mpsc::Receiver;

    use eframe::egui;
    use serde_json::{Value, json};

    use crate::app::PanelTab;
    use crate::ui::settings_parts::testing::Client;

    /// A page of the server's browser, under this client's control; what is sent to it.
    pub fn on_a_page() -> (Client, u64, Receiver<String>) {
        let mut client = Client::new("preview-", egui::vec2(1440.0, 900.0), None);
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [
            {"id": "p", "title": "App", "workspaceRoot": "/srv/app",
                "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z"}],
            "threads": [{"id": "a", "projectId": "p", "title": "Fix the build",
                "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
                "modelSelection": {"instanceId": "codex", "model": "gpt-6"}}]}});
        let app = client.app();
        app.state.shell(&shell).expect("the shell loads");
        app.select_thread(Some("a".into()));
        app.server_browser.epoch = Some("e1".into());
        let snapshot = json!({"threadId": "a", "tabId": "tab", "runtime": "server",
            "navStatus": {"_tag": "Success", "url": "http://localhost:5173/", "title": "Vite"}});
        let id = app
            .server_browser
            .upsert(&snapshot, &mut app.preview.next_tab)
            .expect("a tab");
        let sent = app.server_browser.overhear(id);
        let panel = app.panel_mut().expect("the panel");
        panel.open = true;
        panel.show(PanelTab::Browser { id }, |_| false);
        hear(
            &mut client,
            id,
            &json!({"type": "control", "canOperate": true, "controller": "you", "generation": 1}),
        );
        sent.try_iter().count();
        (client, id, sent)
    }

    pub fn hear(client: &mut Client, id: u64, message: &Value) {
        let ctx = client.harness.ctx.clone();
        client.app().server_browser.hear(id, message, &ctx);
        client.steps(3);
    }

    pub fn told(sent: &Receiver<String>, kind: &str) -> Vec<Value> {
        let sent = sent
            .try_iter()
            .filter_map(|text| serde_json::from_str(&text).ok());
        sent.filter(|message: &Value| message["type"] == kind)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use std::sync::mpsc::Receiver;

    use super::testing::{hear, on_a_page, told};
    use super::*;
    use crate::ui::settings_parts::testing::Client;

    fn options(labels: &[&str]) -> Vec<SelectOption> {
        let option = |label: &&str| SelectOption {
            label: label.trim_start_matches('-').to_owned(),
            disabled: label.starts_with('-'),
        };
        labels.iter().map(option).collect()
    }

    #[test]
    fn keys_go_over_what_is_disabled() {
        let some = options(&["-Choose", "Paris", "-Rome", "Prague"]);
        let to = |at, key| step(&some, at, key);
        assert_eq!(to(None, Key::ArrowDown), Step::To(Some(1)));
        assert_eq!(to(Some(1), Key::ArrowDown), Step::To(Some(3)));
        assert_eq!(to(Some(3), Key::ArrowDown), Step::To(Some(3)));
        assert_eq!(to(Some(3), Key::ArrowUp), Step::To(Some(1)));
        assert_eq!(to(Some(1), Key::ArrowUp), Step::To(Some(1)));
        assert_eq!(to(Some(3), Key::Home), Step::To(Some(1)));
        assert_eq!(to(Some(1), Key::PageDown), Step::To(Some(3)));
        assert_eq!(to(Some(3), Key::PageUp), Step::To(Some(1)));
        for key in [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::Home,
            Key::End,
            Key::PageDown,
            Key::PageUp,
        ] {
            assert_eq!(step(&[], None, key), Step::To(None), "{key:?}");
        }
    }

    #[test]
    fn letters_find_a_label() {
        let some = options(&["Paris", "Rome", "-Pisa", "Prague"]);
        assert_eq!(starting(&some, None, "p"), Some(0));
        assert_eq!(starting(&some, Some(0), "p"), Some(3));
        assert_eq!(starting(&some, Some(3), "p"), Some(0));
        assert_eq!(starting(&some, Some(0), "PR"), Some(3));
        assert_eq!(starting(&some, Some(3), "pr"), Some(3));
        assert_eq!(starting(&some, Some(0), "x"), None);
        assert_eq!(starting(&[], Some(4), "x"), None);
    }

    fn list(id: &str) -> Value {
        json!({"type": "selectMenu", "id": id, "selectedIndex": 1, "x": 40, "y": 40, "width": 160,
            "height": 24, "options": [{"label": "Choose", "disabled": true},
            {"label": "Paris", "disabled": false}, {"label": "Rome", "disabled": false}]})
    }

    #[test]
    fn a_pages_list_is_chosen_from() {
        let (mut client, id, sent) = on_a_page();
        hear(&mut client, id, &list("m1"));
        client.click("Rome");
        assert_eq!(
            told(&sent, "selectMenu"),
            [json!({"type": "selectMenu", "id": "m1", "index": 2})]
        );
        assert!(!client.shows("Rome"), "the list closes");

        // With the keyboard, which the page does not see meanwhile.
        client.click_at(egui::Pos2::new(1300.0, 700.0));
        sent.try_iter().count();
        hear(&mut client, id, &list("m2"));
        client.press(Key::ArrowDown);
        client.press(Key::Enter);
        let all: Vec<Value> = sent
            .try_iter()
            .filter_map(|text| serde_json::from_str(&text).ok())
            .collect();
        assert_eq!(
            all.iter().find(|message| message["type"] == "selectMenu"),
            Some(&json!({"type": "selectMenu", "id": "m2", "index": 2}))
        );
        assert!(
            !all.iter().any(|message| message["type"] == "key"),
            "{all:?}"
        );

        // Withdrawn by the page, or closed by the owner: nothing is chosen.
        hear(&mut client, id, &list("m3"));
        hear(
            &mut client,
            id,
            &json!({"type": "selectMenuClosed", "id": "m3"}),
        );
        assert!(!client.shows("Rome"));
        hear(&mut client, id, &list("m4"));
        client.press(Key::Escape);
        assert!(!client.shows("Rome"));
        assert_eq!(told(&sent, "selectMenu"), [] as [Value; 0]);
    }

    #[test]
    fn a_page_asks_for_files_until_it_is_answered() {
        let (mut client, id, _sent) = on_a_page();
        let asked = json!({"type": "fileChooser", "id": "c1", "multiple": true, "accept": ".csv"});
        hear(&mut client, id, &asked);
        assert!(client.shows("The page asks for files."));
        let state = client
            .app()
            .server_browser
            .busy_chooser(id)
            .expect("a chooser");
        client.steps(2);
        assert!(!client.shows("Choose files"), "while they are chosen");
        crate::server_browser::end_chooser(&state, "c1", false);
        client.steps(2);
        assert!(client.shows("Choose files"), "none was given");
        crate::server_browser::end_chooser(&state, "c0", true);
        client.steps(2);
        assert!(client.shows("Choose files"), "another was answered");
        hear(
            &mut client,
            id,
            &json!({"type": "fileChooserClosed", "id": "c1"}),
        );
        assert!(!client.shows("The page asks for files."));
    }

    #[test]
    fn each_download_is_offered() {
        let (mut client, id, _sent) = on_a_page();
        for name in ["one.csv", "two.csv"] {
            let done = json!({"type": "download", "id": name, "fileName": name, "sizeBytes": 3});
            hear(&mut client, id, &done);
        }
        assert_eq!(
            client.app().toasts.titles(),
            ["Downloaded one.csv", "Downloaded two.csv"]
        );
        client.read();
        client.click("Dismiss all");
        assert_eq!(client.app().toasts.titles(), [""; 0]);
    }

    fn point(client: &mut Client, pos: Pos2, pressed: Option<(egui::PointerButton, bool)>) {
        client.harness.event(match pressed {
            None => Event::PointerMoved(pos),
            Some((button, pressed)) => Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        });
        client.steps(1);
    }

    /// What the pointer did on the page: the action, the button and those down.
    fn pointer(sent: &Receiver<String>) -> Vec<String> {
        let told = told(sent, "mouse").into_iter();
        told.map(|m| format!("{} {} {}", m["action"], m["button"], m["buttons"]).replace('"', ""))
            .collect()
    }

    /// A pointer that moves with a button down drags: it selects words, or moves a slider.
    #[test]
    fn the_pointer_drags_on_a_page() {
        use egui::PointerButton::{Primary, Secondary};
        let (mut client, _, sent) = on_a_page();
        let at = Pos2::new(1200.0, 500.0);
        point(&mut client, at, None);
        point(&mut client, at, None);
        sent.try_iter().count();
        point(&mut client, at, Some((Primary, true)));
        let to = at + Vec2::new(40.0, 0.0);
        point(&mut client, to, None);
        point(&mut client, to, Some((Secondary, true)));
        point(&mut client, to, Some((Primary, false)));
        point(&mut client, to, Some((Secondary, false)));
        point(&mut client, at, None);
        assert_eq!(
            pointer(&sent),
            [
                "down left 1",
                "move left 1",
                "down right 3",
                "up left 2",
                "up right 0",
                "move none 0"
            ]
        );
    }

    /// What Pluto draws over a page keeps its own presses.
    #[test]
    fn a_press_on_what_covers_a_page_is_not_the_pages() {
        let (mut client, id, sent) = on_a_page();
        let done = json!({"type": "download", "id": "d", "fileName": "a.csv", "sizeBytes": 3});
        hear(&mut client, id, &done);
        let notice = Pos2::new(1380.0, 122.0);
        client.click_at(notice);
        assert_eq!(pointer(&sent), [] as [&str; 0], "a notice");
        client.app().drop_downloads(id);
        client.steps(2);
        client.click_at(notice);
        assert!(pointer(&sent).contains(&"down left 1".to_owned()));
        client.read();
        client.click("Hand to agents");
        let all: Vec<String> = sent.try_iter().collect();
        let release = json!({"type": "releaseControl"}).to_string();
        assert!(all.contains(&release), "{all:?}");
        assert!(!all.iter().any(|m| m.contains("mouse")), "{all:?}");
        client.app().toggle_palette(crate::ui::palette::View::Root);
        client.steps(3);
        sent.try_iter().count();
        client.click_at(Pos2::new(1300.0, 700.0));
        client.steps(3);
        assert_eq!(pointer(&sent), [] as [&str; 0], "the palette");
        client.click_at(Pos2::new(1300.0, 700.0));
        assert!(pointer(&sent).contains(&"down left 1".to_owned()));
    }

    /// The owner's own tab has their log-ins: the client says so where they hand it over.
    #[test]
    fn a_tab_handed_to_the_agents_says_so() {
        let (mut client, id, sent) = on_a_page();
        assert!(client.shows("You have control"));
        client.read();
        sent.try_iter().count();
        client.click("Hand to agents");
        let all: Vec<String> = sent.try_iter().collect();
        assert!(all.contains(&json!({"type": "releaseControl"}).to_string()));
        let left = |handed: Value| {
            json!({"type": "control", "canOperate": true, "controller": "unclaimed",
                "handed": handed})
        };
        hear(&mut client, id, &left(json!(true)));
        assert!(client.shows(super::super::profile::HANDED));
        assert!(client.shows("Take control"));
        // Another client had it, and went away.
        hear(&mut client, id, &left(json!(false)));
        assert!(client.shows("Watching"));
    }

    /// The button changes by itself, under the second click of a double click.
    #[test]
    fn a_page_is_not_handed_over_by_the_click_that_took_it() {
        let (mut client, id, sent) = on_a_page();
        let control = |by: &str| json!({"type": "control", "canOperate": true, "controller": by});
        hear(&mut client, id, &control("agent"));
        client.read();
        client.click("Take control");
        sent.try_iter().count();
        hear(&mut client, id, &control("you"));
        client.click("Hand to agents");
        assert_eq!(told(&sent, "releaseControl"), [] as [Value; 0]);
        client.read();
        client.click("Hand to agents");
        assert_eq!(told(&sent, "releaseControl").len(), 1);
    }

    /// A page that one only watches hears no key: Pluto keeps its shortcuts.
    #[test]
    fn a_page_without_control_leaves_the_keyboard() {
        let (mut client, id, _sent) = on_a_page();
        let at = Pos2::new(1300.0, 700.0);
        client.click_at(at);
        let ctx = client.harness.ctx.clone();
        assert!(client.app().web_page_focused(&ctx));
        let watching = json!({"type": "control", "canOperate": true, "controller": "agent"});
        hear(&mut client, id, &watching);
        assert!(!client.app().web_page_focused(&ctx));
        client.click_at(at);
        assert!(!client.app().web_page_focused(&ctx));
    }

    /// What is typed in the address bar and leads nowhere stays there, with the reason.
    #[test]
    fn an_address_that_opens_nothing_is_not_lost() {
        let (mut client, id, sent) = on_a_page();
        client.click("http://localhost:5173/");
        client.type_text("foo://bar");
        client.press(Key::Enter);
        assert!(client.shows("foo://bar"));
        assert!(client.shows("Only addresses of sites open here: http:// or https://."));
        assert_eq!(told(&sent, "navigate"), [] as [Value; 0]);
        // Nor is one that only who controls the page may open.
        let watching = json!({"type": "control", "canOperate": true, "controller": "agent"});
        hear(&mut client, id, &watching);
        for _ in 0.."foo://bar".len() {
            client.press(Key::Backspace);
        }
        client.type_text("docs.rs");
        client.press(Key::Enter);
        assert!(client.shows("docs.rs"));
        assert!(client.shows("Take control of the page to go elsewhere."));
        let mine = json!({"type": "control", "canOperate": true, "controller": "you"});
        hear(&mut client, id, &mine);
        client.press(Key::Enter);
        let went = told(&sent, "navigate");
        assert_eq!(
            went,
            [json!({"type": "navigate", "url": "https://docs.rs/"})]
        );
    }

    /// A page that hears the keyboard has the input method too, and says once how to leave it.
    #[test]
    fn a_page_with_the_keyboard_is_a_place_to_write() {
        let (mut client, _, sent) = on_a_page();
        // The composer's is on the left.
        let ime = |client: &Client| {
            let ime = client.harness.output().platform_output.ime;
            ime.is_some_and(|ime| ime.rect.left() > 700.0)
        };
        assert!(!ime(&client));
        client.click_at(Pos2::new(1300.0, 700.0));
        assert!(ime(&client));
        sent.try_iter().count();
        let commit = Event::Ime(egui::ImeEvent::Commit("日本".into()));
        client.harness.event(commit);
        client.steps(2);
        let words = json!({"type": "text", "text": "日本"});
        assert_eq!(told(&sent, "text"), [words]);
    }

    /// Behind another tab or another thread, a page is not drawn for nobody.
    #[test]
    fn a_page_out_of_sight_is_paused() {
        let (mut client, id, sent) = on_a_page();
        client.app().panel_mut().expect("the panel").open = false;
        client.steps(3);
        assert_eq!(told(&sent, "pause").len(), 1);
        client.app().panel_mut().expect("the panel").open = true;
        client.steps(3);
        assert_eq!(told(&sent, "resume").len(), 1);
        assert!(client.app().server_browser.owns(id));
    }

    /// A page may download by itself, without end: what the server still holds is offered.
    #[test]
    fn a_page_offers_no_more_than_the_server_keeps() {
        let (mut client, id, _sent) = on_a_page();
        for number in 0..25 {
            let name = format!("{number}.csv");
            let done = json!({"type": "download", "id": name, "fileName": name, "sizeBytes": 3});
            hear(&mut client, id, &done);
        }
        let titles = client.app().toasts.titles();
        assert_eq!(titles.len(), 20);
        assert_eq!(titles[0], "Downloaded 5.csv");
    }

    #[test]
    fn a_download_that_was_not_saved_is_offered_again() {
        let (mut client, id, _sent) = on_a_page();
        let done = json!({"type": "download", "id": "d", "fileName": "a.csv", "sizeBytes": 3});
        hear(&mut client, id, &done);
        for (refused, title) in [
            (None, "Downloaded a.csv"),
            (Some("No space left".to_owned()), "Could not save a.csv"),
        ] {
            let app = client.app();
            let (toast, mut offer) = app.preview.downloads.pop().expect("an offer");
            app.toasts.close(toast);
            offer.refused = refused;
            app.preview.unsaved.lock().unwrap().push(offer);
            client.steps(3);
            assert_eq!(client.app().toasts.titles(), [title]);
            assert_eq!(client.app().preview.downloads.len(), 1);
        }
        assert!(client.shows("Save"));
    }

    /// An address typed in a tab may lead to a file that the browser does not show.
    #[test]
    fn an_address_that_is_a_file_offers_it() {
        let (mut client, id, _sent) = on_a_page();
        let event = json!({"type": "failed", "threadId": "a", "tabId": "tab", "serverEpoch": "e1",
            "revision": 9, "createdAt": "2026-01-01T00:00:01Z", "code": -3, "title": "",
            "url": "http://localhost:5173/a.zip", "description": "ERR_ABORTED",
            "download": {"id": "d", "fileName": "a.zip"}});
        client
            .app()
            .server_preview_result("preview-events", &Ok(event));
        client.steps(3);
        assert!(client.shows("a.zip was downloaded instead."));
        assert!(client.shows("Save") && !client.shows("ERR_ABORTED"));
        let file = client.app().server_browser.file_instead(id);
        assert_eq!(file.expect("a file").bytes, None);
    }
}
