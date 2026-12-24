//! The list as it is drawn. What the user does comes back as `Act`s, which the client carries out
//! once the page is drawn.

use eframe::egui::{Color32, Id, Pos2, Rect, Sense, Ui, Vec2};
use pluto_core::access::{ACCESS_READ, ACCESS_WRITE};
use pluto_core::peer_links::{Health, Machine, Machines, Named, access_label, offered};

use super::{Dialog, Listing, PeerLinks};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{BUTTON, Button, Look, PAD, Sheet, Tone, told, wrapped};

/// The room from which a row's buttons stand at its end (`sm`).
const WIDE: f32 = 560.0;
/// Before a name: the dot that says how the link stands.
const DOT: f32 = 14.0;
/// The row that a search in the settings leads to.
pub(crate) const LINKS_TARGET: &str = "linked-environments";

enum Act {
    Link(Option<Named>),
    AskForget(Named),
    ReadAgain,
}

struct Page<'a> {
    links: &'a PeerLinks,
    now: chrono::DateTime<chrono::Utc>,
    connected: bool,
    may_read: bool,
    may_write: bool,
    acts: Vec<Act>,
}

impl App {
    /// The section, from `top`, where the server links machines. Returns where the next one
    /// begins.
    pub(crate) fn links_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        if !offered(&self.state.config) {
            return top;
        }
        let mut page = Page {
            links: &self.links,
            now: self.now,
            connected: self.connected(),
            may_read: self.access.may(ACCESS_READ),
            may_write: self.access.may(ACCESS_WRITE),
            acts: Vec::new(),
        };
        let mut sheet = Sheet::new(left, top, width);
        page.heading(&mut sheet, ui);
        let card = sheet.card(ui, |sheet, ui| page.card(sheet, ui));
        let acts = page.acts;
        self.settings_target_row(ui, LINKS_TARGET, card);
        for act in acts {
            match act {
                Act::Link(machine) => self.link_machine(machine),
                Act::AskForget(machine) => self.links.dialog = Some(Dialog::Forget(machine)),
                Act::ReadAgain => {
                    self.links.failure = None;
                    self.links.listing = Listing::Wanted;
                }
            }
        }
        sheet.y
    }
}

impl Page<'_> {
    fn heading(&mut self, sheet: &mut Sheet, ui: &Ui) {
        let title = "Linked environments";
        if !self.may_write {
            sheet.heading(ui, title, 0.0);
            return;
        }
        let link = Button::new("Link", Look::Primary)
            .icon("plus")
            .named("Link an environment")
            .enabled(self.connected);
        let width = link.width(ui);
        let end = sheet.heading(ui, title, width);
        let at = Pos2::new(end.x - width, end.y + 2.0);
        if link.show(ui, at, Id::new("peer-link-new")).clicked() {
            self.acts.push(Act::Link(None));
        }
    }

    fn card(&mut self, sheet: &mut Sheet, ui: &mut Ui) {
        let listed = self.links.machines.as_ref();
        if !self.may_read {
            let words = "This connection cannot view the linked environments: it does not have \
                         the access:read scope.";
            sheet.say(ui, Tone::Quiet, words);
            return;
        }
        if let Some(failure) = &self.links.failure {
            let words = format!("Could not load linked environments. {failure}");
            sheet.say(ui, Tone::Error, &words);
            let again = Button::new("Try again", Look::Outline).enabled(self.connected);
            let at = Pos2::new(sheet.left + PAD + 22.0, sheet.y - 4.0);
            if again.show(ui, at, Id::new("peer-links-again")).clicked() {
                self.acts.push(Act::ReadAgain);
            }
            sheet.y += BUTTON + 8.0;
            return;
        }
        if !self.connected {
            let words = if listed.is_some() {
                "Not connected to the server: this list may have changed since."
            } else {
                "Connect to the server to see its linked environments."
            };
            sheet.say(ui, Tone::Quiet, words);
        } else if listed.is_none() {
            sheet.say(ui, Tone::Quiet, "Loading linked environments\u{2026}");
        }
        if let Some(listed) = listed {
            self.machines(sheet, ui, listed);
        }
    }

    fn machines(&mut self, sheet: &mut Sheet, ui: &mut Ui, listed: &Machines) {
        if listed.list.is_empty() && listed.unread == 0 {
            let words = "No linked environments. Link another machine running T3 Code, such as a \
                         VPS, so agents here can launch and drive threads there.";
            sheet.say(ui, Tone::Quiet, words);
        }
        for machine in &listed.list {
            self.machine(sheet, ui, machine);
        }
        if listed.unread > 0 {
            let words = "Some links are in a form that this version of Pluto cannot read.";
            sheet.say(ui, Tone::Warning, words);
        }
    }

    /// A row: a dot, the machine's name, what may be done there and how the link stands, its
    /// addresses, and the buttons, which stand under the rest in a narrow page.
    fn machine(&mut self, sheet: &mut Sheet, ui: &mut Ui, machine: &Machine) {
        sheet.divide(ui);
        let id = Id::new(("peer-link", &machine.id));
        let health = machine.health(self.now);
        let status = health.text();
        let label = &machine.label;
        let forgetting = self.links.is_forgetting(&machine.id);
        let free = self.connected && !forgetting;
        let names = [format!("Link {label} again"), format!("Forget {label}")];
        let forget = if forgetting {
            "Forgetting\u{2026}"
        } else {
            "Forget"
        };
        let again = Button::new("Link again", Look::Outline);
        let buttons = [
            again.named(&names[0]).enabled(free),
            Button::new(forget, Look::Danger)
                .named(&names[1])
                .enabled(free),
        ];
        let taken = buttons[0].width(ui) + 8.0 + buttons[1].width(ui);
        let wide = sheet.width >= WIDE;
        let beside = if wide && self.may_write {
            taken + 16.0
        } else {
            0.0
        };
        let top = sheet.y;
        let left = sheet.left + PAD;
        let right = sheet.left + sheet.width - PAD - beside;

        let dot = Rect::from_min_size(Pos2::new(left, top + 12.0), Vec2::new(DOT, 20.0));
        let center = Pos2::new(left + 3.0, dot.center().y);
        ui.painter().circle_filled(center, 3.0, dot_color(&health));
        ui.interact(dot, id.with("dot"), Sense::hover())
            .on_hover_text(&status);
        let line = Rect::from_min_max(
            Pos2::new(left + DOT, dot.top()),
            Pos2::new(right, dot.bottom()),
        );
        let medium = font(14.0, Weight::Medium);
        let (color, muted) = (theme::foreground(), theme::muted_foreground());
        told(ui, line, id.with("name"), label, medium, color, None);
        let mut at = Pos2::new(left + DOT, dot.bottom() + 4.0);
        let width = right - at.x;
        let about = format!("{} \u{b7} {status}", access_label(&machine.access));
        at.y += wrapped(ui, at, &about, 12.0, muted, width);
        let urls = machine.urls.join(", ");
        if !urls.is_empty() {
            let faint = theme::alpha(muted, 0.8);
            at.y += 2.0 + wrapped(ui, at + Vec2::new(0.0, 2.0), &urls, 12.0, faint, width);
        }
        let mut height = at.y + 12.0 - top;
        if self.may_write {
            let mut at = if wide {
                Pos2::new(right + 16.0, top + (height - BUTTON) / 2.0)
            } else {
                height += BUTTON + 4.0;
                Pos2::new(left + DOT, top + height - BUTTON - 8.0)
            };
            for (index, button) in buttons.iter().enumerate() {
                if button.show(ui, at, id.with(index)).clicked() {
                    self.acts.push(match index {
                        0 => Act::Link(Some(machine.into())),
                        _ => Act::AskForget(machine.into()),
                    });
                }
                at.x += button.width(ui) + 8.0;
            }
        }
        sheet.y = top + height;
    }
}

fn dot_color(health: &Health) -> Color32 {
    match health {
        Health::Reachable { expires_in: None } => theme::EMERALD_500,
        Health::Reachable {
            expires_in: Some(_),
        } => theme::warning(),
        Health::Expired | Health::Failing(_) => theme::error(),
        Health::Unreachable(_) | Health::Unknown(_) => theme::alpha(theme::muted_foreground(), 0.4),
    }
}
