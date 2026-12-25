//! The lists as they are drawn. What the user does comes back as `Act`s, which the client carries
//! out once the page is drawn.

use std::time::Duration;

use eframe::egui::{
    Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    WidgetType,
    text::{LayoutJob, TextFormat},
};
use pluto_core::access::{
    ACCESS_READ, ACCESS_WRITE, Call, Client, Link, Listing, counted, pairing_url,
};
use pluto_core::peer_links::origin;
use serde_json::Value;
use zeroize::Zeroizing;

use super::dialogs::Dialog;
use super::{AccessSettings, Code, Copied, Scan, Session};
use crate::app::App;
use crate::protocol::UNKNOWN_REQUEST;
use crate::theme::{self, Weight, font};
use crate::ui::qr_code::Symbol;
use crate::ui::settings_parts::{
    BUTTON, Button, Look, PAD, Sheet, Tone, bring, hairline, icon_button, told, wrapped,
};
use crate::ui::widgets;

/// The room from which a row's buttons stand at its end (`sm`).
const WIDE: f32 = 560.0;
/// Before a name: the dot that says whether it is there.
const DOT: f32 = 14.0;
/// How long a button says "Copied".
const COPIED: f64 = 2.0;
/// Drawn in place of a code, of the same length whatever the code's is.
const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
/// The row that a search in the settings leads to.
pub(crate) const CLIENTS_TARGET: &str = "authorized-clients";

enum Act {
    Create,
    AskRevokeOthers,
    Revoke(Call),
    /// Shows a link's code, or hides it.
    Show(String),
    Copy(String, Copied),
    /// Draws a link as a QR code, or hides it.
    Scan(String),
    Follow,
}

/// A link's row, or a client's.
struct Entry<'a> {
    id: Id,
    dot: Color32,
    /// What the dot means.
    state: String,
    name: &'a str,
    current: bool,
    /// Under the name.
    about: String,
    scopes: &'a [String],
    /// The call that ends it, unless the server refuses it always.
    revoke: Option<Call>,
}

/// A link of this page's, as its row lets it be shared.
struct Shared<'a> {
    row: Id,
    link: &'a str,
    code: &'a Code,
    expiry: &'a str,
}

struct Page<'a> {
    access: &'a AccessSettings,
    sheet: Sheet,
    /// Where another device finds the server.
    server: &'a str,
    now: chrono::DateTime<chrono::Utc>,
    connected: bool,
    acts: Vec<Act>,
}

impl App {
    /// The section, from `top`, and the linked machines after it. Returns where the next one
    /// begins.
    pub(crate) fn access_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        let server = shared_address(&self.connect.server, &self.state.config);
        // The server may say meanwhile that it is elsewhere: a phone would look for it in vain.
        for code in self.access.codes.values_mut() {
            code.scan
                .take_if(|scan| Some(&scan.address) != leads_to(server).as_ref());
        }
        let mut page = Page {
            access: &self.access,
            sheet: Sheet::new(left, top, width),
            server,
            now: self.now,
            connected: self.connected(),
            acts: Vec::new(),
        };
        page.heading(ui);
        let card = page.card(ui);
        let (bottom, acts) = (page.sheet.y, page.acts);
        self.settings_target_row(ui, CLIENTS_TARGET, card);
        for act in acts {
            self.do_in_access(ui, act);
        }
        self.links_page(ui, left, bottom, width)
    }

    fn do_in_access(&mut self, ui: &Ui, act: Act) {
        match act {
            Act::Create => self.create_access_link(),
            Act::AskRevokeOthers => self.access.dialog = Some(Dialog::RevokeOthers),
            Act::Revoke(call) => self.change_access(call),
            Act::Show(id) => {
                if let Some(code) = self.access.codes.get_mut(&id) {
                    code.shown = !code.shown;
                }
            }
            Act::Copy(id, what) => {
                let server = shared_address(&self.connect.server, &self.state.config);
                if let Some(code) = self.access.codes.get_mut(&id) {
                    let text = match what {
                        Copied::Code => Some(code.text.clone()),
                        Copied::Link => pairing_url(server, &code.text),
                    };
                    if let Some(mut text) = text {
                        // The clipboard takes it, as the user asked.
                        ui.ctx().copy_text(std::mem::take(&mut *text));
                        code.copied = Some((what, ui.input(|i| i.time)));
                    }
                }
            }
            Act::Scan(id) => {
                let server = shared_address(&self.connect.server, &self.state.config);
                let codes = &mut self.access.codes;
                let asked = codes.get(&id).filter(|code| code.scan.is_none());
                let link = asked.and_then(|code| pairing_url(server, &code.text));
                let address = leads_to(server);
                // One at a time: a phone that sees two would read either.
                for code in codes.values_mut() {
                    code.scan = None;
                }
                if let (Some(link), Some(address), Some(code)) = (link, address, codes.get_mut(&id))
                {
                    let symbol = Symbol::of(&link);
                    code.scan = Some(Scan { address, symbol });
                }
            }
            Act::Follow => self.access.failure = None,
        }
    }
}

/// What a link to `server` says of where it leads, for another device.
fn leads_to(server: &str) -> Option<String> {
    origin(&pairing_url(server, "")?)
}

/// Where another device finds the server: the address this client uses, or, when that one means
/// this machine alone, one that the server says it answers at (`directEndpoints` of its `config`),
/// its local network's first, where a phone that sees this screen most likely is.
fn shared_address<'a>(server: &'a str, config: &'a Value) -> &'a str {
    let shareable = |address: &str| pairing_url(address, "").is_some();
    if shareable(server) {
        return server;
    }
    let listed = config["directEndpoints"].as_array();
    let listed = listed.into_iter().flatten().filter_map(|endpoint| {
        let address = endpoint["httpBaseUrl"].as_str()?;
        shareable(address).then_some((endpoint["kind"] != "lan", address))
    });
    let nearest = listed.min_by_key(|(farther, _)| *farther);
    nearest.map_or(server, |(_, address)| address)
}

impl Page<'_> {
    fn may(&self, scope: &str) -> bool {
        self.access.may(scope)
    }

    /// Why nothing can be changed now, whoever asks.
    fn stopped(&self) -> Option<&'static str> {
        self.access.stopped(self.connected)
    }

    /// The server said who is there.
    fn listed(&self) -> bool {
        self.access
            .listing
            .as_ref()
            .is_some_and(|listing| listing.listed)
    }

    /// The title with its count, and what applies to all.
    fn heading(&mut self, ui: &mut Ui) {
        let title = match &self.access.listing {
            Some(listing) if listing.listed && self.may(ACCESS_READ) => {
                format!("Authorized clients \u{b7} {}", listing.summary(self.now))
            }
            _ => "Authorized clients".into(),
        };
        if !self.may(ACCESS_WRITE) {
            self.sheet.heading(ui, &title, 0.0);
            return;
        }
        let revoking = self.running(&Call::RevokeOthers);
        let label = if revoking {
            "Revoking\u{2026}"
        } else {
            "Revoke others"
        };
        // Without the list, there may be others.
        let listing = self.access.listing.as_ref();
        let listing = listing.filter(|listing| listing.listed && self.may(ACCESS_READ));
        let others = listing.is_none_or(|listing| {
            let mut clients = listing.clients().iter();
            clients.any(|client| !client.current)
        });
        let free = self.stopped().is_none() && self.access.job.is_none();
        let revoke = Button::new(label, Look::Danger).enabled(free && others);
        let known = matches!(self.access.session, Session::Known(_));
        let create = Button::new("Create link", Look::Primary)
            .icon("plus")
            .enabled(self.connected && known);
        let width = revoke.width(ui) + 8.0 + create.width(ui);
        let end = self.sheet.heading(ui, &title, width);
        let mut at = Pos2::new(end.x - width, end.y + 2.0);
        if revoke
            .show(ui, at, Id::new("access-revoke-others"))
            .clicked()
        {
            self.acts.push(Act::AskRevokeOthers);
        }
        at.x += revoke.width(ui) + 8.0;
        let response = create.show(ui, at, Id::new("access-create"));
        if response.clicked() {
            self.acts.push(Act::Create);
        }
        if self.connected && !known {
            // Nobody can give more than they have, so what they have comes first.
            response.on_hover_text(match self.access.session {
                Session::Failed => "Could not verify your permissions. Reconnect to try again.",
                _ => "Checking permissions\u{2026}",
            });
        }
    }

    fn card(&mut self, ui: &mut Ui) -> Rect {
        let mut sheet = std::mem::replace(&mut self.sheet, Sheet::new(0.0, 0.0, 0.0));
        let card = sheet.card(ui, |sheet, ui| {
            if !self.may(ACCESS_READ) {
                let words = if self.may(ACCESS_WRITE) {
                    "This connection can create access links but cannot view authorized clients."
                } else {
                    "Pairing links and client-session management require the access:write scope \
                     for this backend."
                };
                sheet.say(ui, Tone::Quiet, words);
            }
            self.troubles(sheet, ui);
            if let Some(listing) = &self.access.listing {
                self.entries(sheet, ui, listing);
            }
        });
        self.sheet = sheet;
        card
    }

    /// Why the list is not there, or not whole.
    fn troubles(&mut self, sheet: &mut Sheet, ui: &mut Ui) {
        let listed = self.listed();
        if let Some(failure) = &self.access.failure {
            if failure == UNKNOWN_REQUEST {
                let words = "This server does not say who may use it: it is older than this \
                             version of Pluto. Update it to see them.";
                sheet.say(ui, Tone::Quiet, words);
                return;
            }
            sheet.say(ui, Tone::Error, failure);
            let again = Button::new("Try again", Look::Outline).enabled(self.connected);
            let at = Pos2::new(sheet.left + PAD + 22.0, sheet.y - 4.0);
            if again.show(ui, at, Id::new("access-again")).clicked() {
                self.acts.push(Act::Follow);
            }
            sheet.y += BUTTON + 8.0;
        } else if !self.connected {
            let words = if listed {
                "Not connected to the server: this list may have changed since."
            } else {
                "Connect to the server to see who may use it."
            };
            sheet.say(ui, Tone::Quiet, words);
        } else if !listed && self.may(ACCESS_READ) {
            sheet.say(ui, Tone::Quiet, "Loading authorized clients\u{2026}");
        }
    }

    fn entries(&mut self, sheet: &mut Sheet, ui: &mut Ui, listing: &Listing) {
        let mut next: Option<Duration> = None;
        let mut empty = listing.clients().is_empty();
        for link in listing.links(self.now) {
            empty = false;
            let (expiry, changes) = link.expiry(self.now);
            next = next.into_iter().chain(changes).min();
            self.link(sheet, ui, link, expiry);
        }
        // What a link says of its end stays true.
        if let Some(next) = next {
            ui.ctx().request_repaint_after(next);
        }
        for client in listing.clients() {
            self.client(sheet, ui, client);
        }
        if empty && listing.listed && self.may(ACCESS_READ) {
            sheet.say(ui, Tone::Quiet, "No pairing links or client sessions.");
        }
        match listing.waiting_devices(self.now) {
            0 => {}
            count => {
                let devices = counted(count, "T3 Connect device");
                let words = format!("Waiting for an approval: {devices}. Pluto has no T3 Connect.");
                sheet.say(ui, Tone::Quiet, &words);
            }
        }
        if listing.unread {
            let words = "Some entries are in a form that this version of Pluto cannot read.";
            sheet.say(ui, Tone::Warning, words);
        }
    }

    fn link(&mut self, sheet: &mut Sheet, ui: &mut Ui, link: &Link, expiry: String) {
        let created = widgets::timestamp_tooltip(&link.created_at);
        let entry = Entry {
            id: Id::new(("access-link", &link.id)),
            dot: theme::warning(),
            state: if created.is_empty() {
                "Pairing link".into()
            } else {
                format!("Link created at {created}")
            },
            name: link.label.as_deref().unwrap_or("Pairing link"),
            current: false,
            about: expiry.clone(),
            scopes: &link.scopes,
            revoke: Some(Call::RevokeLink {
                id: link.id.clone(),
            }),
        };
        let id = entry.id;
        self.entry(sheet, ui, entry);
        let (left, right) = (sheet.left + PAD + DOT, sheet.left + sheet.width - PAD);
        match self.access.codes.get(&link.id) {
            Some(code) => {
                hairline(ui, left, right, sheet.y);
                sheet.y += 12.0;
                let shared = Shared {
                    row: id,
                    link: &link.id,
                    code,
                    expiry: &expiry,
                };
                self.share(sheet, ui, &shared, [left, right]);
                sheet.y += 12.0;
            }
            None => {
                let words = "Create a new link to share from this client.";
                let muted = theme::alpha(theme::muted_foreground(), 0.8);
                // Close to what it is about, or under the button that is between them.
                let above = if sheet.width >= WIDE { 10.0 } else { 2.0 };
                let at = Pos2::new(left, sheet.y - above);
                sheet.y += wrapped(ui, at, words, 11.0, muted, right - left) + 10.0 - above;
            }
        }
    }

    /// A new link's address and code, masked until asked.
    fn share(&mut self, sheet: &mut Sheet, ui: &mut Ui, shared: &Shared, [left, right]: [f32; 2]) {
        let (id, link, code) = (shared.row, shared.link, shared.code);
        let muted = theme::muted_foreground();
        let shown: &str = if code.shown { &code.text } else { MASK };
        let url = pairing_url(self.server, shown);
        let text = match (&url, code.shown) {
            (Some(url), true) => url.clone(),
            // The mask is not a code, to be escaped as one.
            (Some(url), false) => {
                let start = url.split_once('=').map_or("", |(start, _)| start);
                Zeroizing::new(format!("{start}={MASK}"))
            }
            (None, _) => Zeroizing::new(shown.to_owned()),
        };
        // Laid out here rather than by `widgets::galley`, which keeps the texts it laid out after
        // they are gone from the screen.
        let mut job = LayoutJob::simple(String::new(), theme::mono(12.0), muted, 0.0);
        let format = TextFormat {
            line_height: Some(18.0),
            ..TextFormat::simple(theme::mono(12.0), theme::foreground())
        };
        job.append(&text, 0.0, format);
        job.wrap.max_width = (right - left - 20.0 - BUTTON - 4.0).max(1.0);
        job.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let size = Vec2::new(right - left, galley.size().y + 14.0);
        let frame = Rect::from_min_size(Pos2::new(left, sheet.y), size);
        let edge = Stroke::new(1.0, theme::border());
        let fill = theme::overlay(0.03);
        ui.painter()
            .rect(frame, CornerRadius::same(8), fill, edge, StrokeKind::Inside);
        ui.painter()
            .galley(frame.min + Vec2::new(10.0, 7.0), galley, muted);
        let eye = Rect::from_min_size(
            Pos2::new(right - BUTTON - 4.0, frame.top() + 4.0),
            Vec2::splat(BUTTON),
        );
        let (icon, name) = if code.shown {
            ("eye-off", "Hide the code")
        } else {
            ("eye", "Show the code")
        };
        if icon_button(ui, eye, id.with("eye"), icon, name, true).clicked() {
            self.acts.push(Act::Show(link.to_owned()));
        }
        sheet.y = frame.bottom() + 8.0;

        let time = ui.input(|i| i.time);
        let copied = code.copied.filter(|(_, at)| time - at < COPIED);
        if let Some((_, at)) = copied {
            let left = Duration::from_secs_f64((COPIED - (time - at)).max(0.0));
            ui.ctx().request_repaint_after(left);
        }
        let copied = copied.map(|(what, _)| what);
        let mut at = Pos2::new(left, sheet.y);
        let labels: &[_] = match url {
            Some(_) => &[
                (Copied::Link, "Copy link", Look::Outline),
                (Copied::Code, "Copy code only", Look::Plain),
            ],
            None => &[(Copied::Code, "Copy code", Look::Outline)],
        };
        for (what, label, look) in labels {
            let done = copied == Some(*what);
            let button = if done {
                Button::new("Copied", *look).icon("check")
            } else {
                Button::new(label, *look)
            };
            if button.show(ui, at, id.with(label)).clicked() {
                self.acts.push(Act::Copy(link.to_owned(), *what));
            }
            at.x += button.width(ui) + 4.0;
        }
        if url.is_some() {
            let label = if code.scan.is_some() {
                "Hide QR code"
            } else {
                "Show QR code"
            };
            let button = Button::new(label, Look::Outline);
            if at.x + button.width(ui) > right {
                at = Pos2::new(left, at.y + BUTTON + 4.0);
                sheet.y = at.y;
            }
            // The same button by both names, which keeps the keyboard.
            if button.show(ui, at, id.with("scan")).clicked() {
                self.acts.push(Act::Scan(link.to_owned()));
            }
        }
        sheet.y += BUTTON + 8.0;
        if let Some(scan) = &code.scan {
            scan_code(sheet, ui, shared, scan, [left, right]);
        }
        let words = if url.is_some() {
            "Anyone with this link can pair until it expires. It is shown here only until you \
             leave this page."
        } else {
            "Copy the token and pair from another client using this backend's reachable host. It \
             is shown here only until you leave this page."
        };
        let at = Pos2::new(left, sheet.y);
        sheet.y += wrapped(ui, at, words, 11.0, muted, right - left);
    }

    fn client(&mut self, sheet: &mut Sheet, ui: &mut Ui, client: &Client) {
        let last = client.last_connected_at.as_deref();
        let when = last.map(widgets::timestamp_tooltip).unwrap_or_default();
        let state = if client.is_live() {
            let since = last.map(|last| widgets::relative_time(last, self.now));
            match since.as_deref() {
                None | Some("") => "Connected".into(),
                Some("now") => "Connected just now".into(),
                Some(since) => format!("Connected for {since}"),
            }
        } else if when.is_empty() {
            "Not connected yet.".into()
        } else {
            format!("Last connected at {when}")
        };
        let mut about = client.device.clone();
        // The dot's tip says it too, to those who can point at it.
        about.push(match (client.is_live(), when.is_empty()) {
            (true, _) => "Connected".into(),
            (false, true) => "Not connected yet".into(),
            (false, false) => state.clone(),
        });
        self.entry(
            sheet,
            ui,
            Entry {
                id: Id::new(("access-client", &client.id)),
                dot: if client.is_live() {
                    theme::EMERALD_500
                } else {
                    theme::alpha(theme::muted_foreground(), 0.4)
                },
                state,
                name: &client.name,
                current: client.current,
                about: about.join(" \u{b7} "),
                scopes: &client.scopes,
                // The server refuses to revoke the session that asks.
                revoke: (!client.current).then(|| Call::RevokeClient {
                    id: client.id.clone(),
                }),
            },
        );
    }

    fn running(&self, call: &Call) -> bool {
        self.access
            .job
            .as_ref()
            .is_some_and(|job| job.call == *call)
    }

    /// A row: a dot, a name, what it is, and the button that ends it. The button stands under the
    /// rest in a narrow page.
    fn entry(&mut self, sheet: &mut Sheet, ui: &mut Ui, entry: Entry) {
        sheet.divide(ui);
        let id = entry.id;
        let running = entry.revoke.as_ref().is_some_and(|call| self.running(call));
        let label = if running {
            "Revoking\u{2026}"
        } else {
            "Revoke"
        };
        let name = format!("Revoke {}", entry.name);
        let stopped = self.stopped();
        let button = Button::new(label, Look::Danger)
            .named(&name)
            .enabled(stopped.is_none() && self.access.job.is_none());
        let wide = sheet.width >= WIDE;
        let beside = match entry.revoke {
            Some(_) if wide => button.width(ui) + 16.0,
            _ => 0.0,
        };
        let top = sheet.y;
        let left = sheet.left + PAD;
        let right = sheet.left + sheet.width - PAD - beside;

        let dot = Rect::from_min_size(Pos2::new(left, top + 12.0), Vec2::new(DOT, 20.0));
        let center = Pos2::new(left + 3.0, dot.center().y);
        ui.painter().circle_filled(center, 3.0, entry.dot);
        ui.interact(dot, id.with("dot"), Sense::hover())
            .on_hover_text(&entry.state);
        let badge = "This device";
        let badge_font = font(10.0, Weight::Regular);
        let badge_width = if entry.current {
            widgets::text_width(ui, badge, badge_font.clone()) + 8.0
        } else {
            0.0
        };
        let mut line = Rect::from_min_max(
            Pos2::new(left + DOT, dot.top()),
            Pos2::new(right - badge_width - 6.0, dot.bottom()),
        );
        let medium = font(14.0, Weight::Medium);
        let color = theme::foreground();
        let width = told(ui, line, id.with("name"), entry.name, medium, color, None);
        if entry.current {
            line.min.x += width + 6.0;
            let size = Vec2::new(badge_width, 16.0);
            let frame = Rect::from_min_size(Pos2::new(line.left(), dot.top() + 2.0), size);
            let edge = Stroke::new(1.0, theme::border());
            let fill = theme::overlay(0.04);
            ui.painter()
                .rect(frame, CornerRadius::same(5), fill, edge, StrokeKind::Inside);
            let words = frame.shrink2(Vec2::new(4.0, 0.0));
            widgets::text_in(ui, words, badge, badge_font, theme::muted_foreground());
        }
        let at = Pos2::new(left + DOT, dot.bottom() + 4.0);
        let about = about_line(ui, id, at, &entry, right - left - DOT);
        let mut height = 12.0 + 20.0 + 4.0 + about + 12.0;
        if let Some(call) = entry.revoke {
            let at = if wide {
                Pos2::new(right + 16.0, top + (height - BUTTON) / 2.0)
            } else {
                height += BUTTON + 4.0;
                Pos2::new(left + DOT, top + height - BUTTON - 8.0)
            };
            let response = button.show(ui, at, id.with("revoke"));
            if response.clicked() {
                self.acts.push(Act::Revoke(call));
            }
            if let Some(why) = stopped {
                response.on_hover_text(why);
            }
        }
        sheet.y = top + height;
    }
}

/// A link for a phone to scan, with where it leads and until when.
fn scan_code(sheet: &mut Sheet, ui: &Ui, shared: &Shared, scan: &Scan, [left, right]: [f32; 2]) {
    let muted = theme::muted_foreground();
    let id = shared.row.with("qr-code");
    let start = Pos2::new(left, sheet.y + 4.0);
    let Some(symbol) = &scan.symbol else {
        let words = "This link is too long for a QR code that a phone can read. Copy the link \
                     instead.";
        let color = theme::warning_foreground();
        sheet.y += 4.0 + wrapped(ui, start, words, 12.0, color, right - left) + 12.0;
        return;
    };
    let place = symbol.paint(ui, start, right - left);
    let response = ui.interact(place, id, Sense::hover());
    response.widget_info(|| {
        let name = "Pairing link. Scan to open on another device";
        WidgetInfo::labeled(WidgetType::Image, true, name)
    });
    let mut at = Pos2::new(left, place.bottom() + 8.0);
    at.y += wrapped(
        ui,
        at,
        &scan.address,
        12.0,
        theme::foreground(),
        right - left,
    ) + 2.0;
    let words = format!("{}. Scan it with Pluto on your phone.", shared.expiry);
    at.y += wrapped(ui, at, &words, 12.0, muted, right - left);
    // The button that shows it may be the last thing on screen: it scrolls into view as it appears,
    // and only then.
    let pass = ui.ctx().cumulative_pass_nr();
    let last: Option<u64> = ui.data(|data| data.get_temp(id));
    ui.data_mut(|data| data.insert_temp(id, pass));
    if last.is_none_or(|last| last + 1 < pass) {
        bring(
            ui,
            Rect::from_min_max(place.min, Pos2::new(place.right(), at.y)),
        );
    }
    sheet.y = at.y + 12.0;
}

/// What a row says under its name, on as many lines as it needs, then how many permissions it
/// has, whose tip names them. Returns its height.
fn about_line(ui: &Ui, id: Id, at: Pos2, entry: &Entry, width: f32) -> f32 {
    let muted = theme::muted_foreground();
    let small = font(12.0, Weight::Regular);
    let scopes = counted(entry.scopes.len(), "scope");
    let words = format!("{} \u{b7}", entry.about);
    let galley = widgets::galley(ui, &words, small.clone(), muted, 16.0, width);
    let mut height = galley.size().y;
    let last = galley.rows.last().map_or(0.0, |row| row.rect().width()) + 4.0;
    let scopes_width = widgets::text_width(ui, &scopes, small.clone());
    ui.painter().galley(at, galley, muted);
    let mut place = Pos2::new(at.x + last, at.y + height - 16.0);
    if last + scopes_width > width {
        place = Pos2::new(at.x, at.y + height);
        height += 16.0;
    }
    let place = Rect::from_min_size(place, Vec2::new(scopes_width, 16.0));
    let response = ui.interact(place, id.with("scopes"), Sense::hover());
    let color = if response.hovered() {
        theme::foreground()
    } else {
        muted
    };
    let room = Rect::from_min_max(place.min, place.max + Vec2::new(1.0, 0.0));
    widgets::text_in(ui, room, &scopes, small, color);
    let under = place.bottom() + 0.5;
    ui.painter().add(Shape::line_segment(
        [
            Pos2::new(place.left(), under),
            Pos2::new(place.right(), under),
        ],
        Stroke::new(1.0, theme::border()),
    ));
    let names = if entry.scopes.is_empty() {
        "None".into()
    } else {
        entry.scopes.join("\n")
    };
    response.on_hover_text(format!("Granted scopes\n{names}"));
    height
}
