//! Finds an agent in the ACP registry and has the server install it (`AcpRegistrySearchStep.tsx`),
//! in the dialog that adds an instance.
//!
//! The server gives the whole registry at once: what is typed is looked for here, where T3 asks
//! again for each word. How an agent is installed stands in its row, before the button that does it.
use eframe::egui::{self, Align, CornerRadius, Layout, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::provider_setup::{RegistryAgent, site};
use serde_json::{Value, json};

use super::acp_agents::told;
use super::add_instance::{Kind, Next, dialog_button_enabled, place, text_input, window};
use super::sign_in::{button_width, paragraph};
use crate::app::App;
use crate::protocol::Action;
use crate::theme::{self, Weight, font};
use crate::ui::widgets;

const KEY: &str = "acp-registry:";
/// `ACP_REGISTRY_MAX_AGENTS`: the registry holds no more.
const ALL: u64 = 512;
const QUERY_MAX: usize = 120;
/// The list, whose agents scroll in it.
const LIST: f32 = 400.0;
const FIELD: &str = "acp-registry-search";
const LOST: &str = "The connection dropped before the server answered.";

/// The registry, as the dialog shows it.
#[derive(Default)]
pub(super) struct Registry {
    query: String,
    /// The request for the agents, on its way.
    asked: Option<String>,
    agents: Option<Vec<Listed>>,
    /// The places in `agents` of those that `query` finds: looked for once for each answer and each
    /// word, not at each frame.
    found: Vec<usize>,
    /// How many times they were looked for.
    #[cfg(test)]
    searches: usize,
    /// The request for an installation, on its way, and the id of its agent.
    installing: Option<(String, String)>,
    failure: Option<String>,
    /// The field had the keyboard given once.
    opened: bool,
}

/// An agent, and what its row says of it.
struct Listed {
    agent: RegistryAgent,
    title: String,
    installation: String,
    /// The site of `RegistryAgent::about`, and what a screen reader calls its button.
    site: Option<(String, String)>,
}

impl From<RegistryAgent> for Listed {
    fn from(agent: RegistryAgent) -> Self {
        let site = agent.about.as_deref().and_then(site);
        Self {
            title: if agent.version.is_empty() {
                agent.name.clone()
            } else {
                format!("{} {}", agent.name, agent.version)
            },
            installation: agent.installation(),
            site: site.map(|site| {
                let label = format!("About {}: {site}", agent.name);
                (site, label)
            }),
            agent,
        }
    }
}

impl Registry {
    /// Looks for `query` among the agents.
    fn search(&mut self) {
        let agents = self.agents.iter().flatten().enumerate();
        let found = agents.filter(|(_, listed)| listed.agent.matches(&self.query));
        self.found = found.map(|(at, _)| at).collect();
        #[cfg(test)]
        {
            self.searches += 1;
        }
    }
}

impl App {
    /// Asks for the agents of the registry.
    pub(super) fn ask_registry(&mut self, registry: &mut Registry) {
        let key = self.registry_key();
        registry.asked = Some(key.clone());
        registry.failure = None;
        self.send_request(
            key,
            "server.searchAcpRegistry",
            json!({"query": "", "limit": ALL}),
        );
    }

    fn registry_key(&self) -> String {
        format!("{KEY}{}", uuid::Uuid::new_v4())
    }

    /// The dialog over `screen`.
    pub(super) fn registry_dialog(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        registry: &mut Registry,
    ) -> Next {
        let server = self.environment_label();
        let instances = &self.state.config["settings"]["providerInstances"];
        let mut next = Next::Stay;
        let mut retry = false;
        let mut install = None;
        let mut page = None;
        let place = place(screen, 157.0 + LIST + 65.0);
        let title = "Add an agent of the ACP registry";
        let about = format!("The server installs it on {server}.");
        let closed = window(ui, screen, place, title, &about, |ui| {
            let inner = place.shrink2(Vec2::new(25.0, 0.0));
            let field = Rect::from_min_size(
                Pos2::new(inner.left(), place.top() + 97.0),
                Vec2::new(inner.width(), 32.0),
            );
            let mut query = registry.query.clone();
            if text_input(ui, field, FIELD, &mut query, "Search agents\u{2026}") {
                registry.query = query.chars().take(QUERY_MAX).collect();
                registry.search();
            }
            if !std::mem::replace(&mut registry.opened, true) {
                ui.memory_mut(|m| m.request_focus(egui::Id::new(FIELD)));
            }
            let mut top = field.bottom() + 12.0;
            if let Some(failure) = &registry.failure {
                let at = Pos2::new(inner.left(), top);
                top += paragraph(ui, failure, theme::error(), at, inner.width()) + 8.0;
            }
            let footer = place.bottom() - 49.0;
            let list = Rect::from_min_max(
                Pos2::new(inner.left(), top),
                Pos2::new(inner.right(), footer - 16.0),
            );
            match &registry.agents {
                None if registry.asked.is_some() => {
                    empty_list(ui, list, "Searching the registry\u{2026}", "");
                }
                None => {}
                Some(agents) => {
                    if registry.found.is_empty() {
                        let none = "No compatible agents found";
                        empty_list(ui, list, none, "Try a broader search.");
                    }
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
                    egui::ScrollArea::vertical()
                        .id_salt("acp-registry-list")
                        .auto_shrink([false, false])
                        .show(&mut child, |ui| {
                            for listed in registry.found.iter().filter_map(|at| agents.get(*at)) {
                                let agent = &listed.agent;
                                let installing = registry.installing.as_ref();
                                let state = match installing {
                                    _ if agent.is_added(instances) => State::Added,
                                    Some((_, of)) if *of == agent.id => State::Installing,
                                    Some(_) => State::Waiting,
                                    None => State::Offered,
                                };
                                match agent_row(ui, listed, state) {
                                    Pressed::Nothing => {}
                                    Pressed::Add => install = Some(agent.clone()),
                                    Pressed::About(address) => page = Some(address),
                                }
                            }
                        });
                }
            }
            let mut x = inner.right();
            let mut button = |ui: &mut Ui, label: &str, enabled| {
                let width = button_width(ui, label);
                let rect =
                    Rect::from_min_size(Pos2::new(x - width, footer), Vec2::new(width, 32.0));
                x = rect.left() - 8.0;
                dialog_button_enabled(ui, rect, label, None, Kind::Outline, enabled)
            };
            if button(ui, "Back", registry.installing.is_none()) {
                next = Next::Back;
            }
            if registry.agents.is_none() && registry.asked.is_none() {
                retry = button(ui, "Try again", true);
            }
        });
        if closed || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            next = Next::Close;
        }
        if retry {
            self.ask_registry(registry);
        }
        if let Some(agent) = install {
            let key = self.registry_key();
            let asked = json!({"agentId": agent.id});
            registry.failure = None;
            registry.installing = Some((key.clone(), agent.id));
            self.send_request(key, "server.prepareAcpRegistryAgent", asked);
        }
        if let Some(address) = page {
            self.open_agent_page(address);
        }
        next
    }

    /// The server's answer about the registry. An agent it installed goes on to its name, in the
    /// dialog that is still open for it; one installed for a dialog closed since stays there, for
    /// the next time.
    pub(crate) fn acp_registry_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        let Some(dialog) = self.add_instance.as_mut() else {
            return true;
        };
        let Some(registry) = dialog.registry_mut() else {
            return true;
        };
        if registry.asked.take_if(|asked| asked == key).is_some() {
            match result {
                Ok(answer) => match RegistryAgent::list(answer) {
                    Some(agents) => {
                        registry.agents = Some(agents.into_iter().map(Listed::from).collect());
                        registry.search();
                    }
                    None => {
                        registry.failure = Some("The registry's list could not be read.".into());
                    }
                },
                Err(error) => registry.failure = Some(told(error)),
            }
        } else if let Some((_, id)) = registry.installing.take_if(|(asked, _)| asked == key) {
            let mut agents = registry.agents.iter().flatten();
            let Some(listed) = agents.find(|listed| listed.agent.id == id) else {
                return true;
            };
            let agent = listed.agent.clone();
            match result {
                Ok(answer) if answer["prepared"] == true => dialog.name_agent(&agent),
                Ok(_) => registry.failure = Some("The agent could not be prepared.".into()),
                Err(error) => {
                    let name = &agent.name;
                    registry.failure = Some(format!("{name} was not installed. {}", told(error)));
                }
            }
        }
        true
    }

    /// The connection dropped before the server answered.
    pub(super) fn registry_lost(&mut self) {
        let dialog = self.add_instance.as_mut();
        if let Some(registry) = dialog.and_then(|dialog| dialog.registry_mut())
            && (registry.asked.take().is_some() | registry.installing.take().is_some())
        {
            registry.failure = Some(LOST.into());
        }
    }

    /// Leaves the registry: an agent that is being installed is the server's to finish.
    pub(super) fn leave_registry(&mut self, registry: &Registry) {
        if let Some(asked) = &registry.asked {
            self.send(Action::StopStream(asked.clone()));
        }
    }
}

/// Where the installation of an agent is.
#[derive(Clone, Copy, PartialEq)]
enum State {
    Offered,
    Installing,
    /// Another one is being installed.
    Waiting,
    Added,
}

enum Pressed {
    Nothing,
    Add,
    About(String),
}

/// An agent: what it is, how it is installed, its site and its button.
fn agent_row(ui: &mut Ui, listed: &Listed, state: State) -> Pressed {
    let agent = &listed.agent;
    let width = ui.available_width() - 12.0;
    let label = match state {
        State::Added => "Added",
        State::Installing => "Installing\u{2026}",
        State::Offered | State::Waiting => "Add",
    };
    let button = Vec2::new(button_width(ui, label), 28.0);
    let text = (width - button.x - 16.0).max(1.0);
    let min = ui.cursor().min + Vec2::new(0.0, 10.0);
    let muted = theme::muted_foreground();
    let title_rect = Rect::from_min_size(min, Vec2::new(text, 20.0));
    let strong = font(14.0, Weight::Medium);
    widgets::text_in(ui, title_rect, &listed.title, strong, theme::foreground());
    let mut y = min.y + 20.0;
    if !agent.description.is_empty() {
        y += paragraph(ui, &agent.description, muted, Pos2::new(min.x, y), text);
    }
    let faint = theme::alpha(muted, 0.8);
    y += paragraph(ui, &listed.installation, faint, Pos2::new(min.x, y), text);
    let mut pressed = Pressed::Nothing;
    if let Some(address) = &agent.about
        && let Some((site, label)) = &listed.site
    {
        let small = font(12.0, Weight::Regular);
        let shown = widgets::text_width(ui, site, small.clone()).min(text - 18.0);
        let link = Rect::from_min_size(Pos2::new(min.x, y), Vec2::new(shown + 18.0, 18.0));
        let id = ui.id().with(("acp-about", &agent.id));
        let response = ui.interact(link, id, egui::Sense::click());
        widgets::name_button(&response, label);
        let color = if response.hovered() || response.has_focus() {
            theme::foreground()
        } else {
            muted
        };
        let words = Rect::from_min_size(link.min, Vec2::new(shown + 1.0, 18.0));
        widgets::text_in(ui, words, site, small, color);
        let icon = Pos2::new(link.right() - 14.0, link.top() + 3.0);
        let icon = Rect::from_min_size(icon, Vec2::splat(12.0));
        theme::paint_icon(ui, "external-link", icon, 12.0, color);
        if response.on_hover_text(address).clicked() {
            pressed = Pressed::About(address.clone());
        }
        y += 18.0;
    }
    let bottom = y + 10.0;
    let at = Pos2::new(min.x + width - button.x, min.y);
    let add = Rect::from_min_size(at, button);
    ui.push_id(("acp-add", &agent.id), |ui| {
        let enabled = state == State::Offered;
        if dialog_button_enabled(ui, add, label, None, Kind::Outline, enabled) {
            pressed = Pressed::Add;
        }
    });
    let row = Rect::from_min_max(ui.cursor().min, Pos2::new(min.x + width, bottom));
    let line = Stroke::new(1.0, theme::overlay(0.05));
    ui.painter().hline(row.x_range(), row.bottom(), line);
    ui.allocate_rect(row, egui::Sense::hover());
    pressed
}

/// The list without an agent: why, and what may help.
fn empty_list(ui: &mut Ui, list: Rect, why: &str, help: &str) {
    let frame = Rect::from_min_size(list.min, Vec2::new(list.width(), 112.0));
    ui.painter().rect_stroke(
        frame,
        CornerRadius::same(14),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(frame)
            .layout(Layout::top_down(Align::Center)),
    );
    child.add_space(36.0);
    let say = |ui: &mut Ui, text: &str, size, weight, color| {
        let text = egui::RichText::new(text).font(font(size, weight));
        ui.label(text.color(color));
    };
    say(&mut child, why, 14.0, Weight::Medium, theme::foreground());
    if !help.is_empty() {
        let muted = theme::muted_foreground();
        say(&mut child, help, 12.0, Weight::Regular, muted);
    }
}

#[cfg(test)]
mod tests;
