//! The section as it is drawn. What the user does comes back as `Act`s, which the client carries
//! out once the section is drawn.

use eframe::egui::{Color32, Id, Pos2, Rect, Ui, Vec2};
use pluto_core::repositories::{FOLDERS_MAX, Folder, FolderState, Named, shown_path, suggested};
use pluto_core::undrawn::named;

use super::{FILES_READ, Listing, REPOSITORIES_TARGET};
use crate::app::App;
use crate::model::Project;
use crate::theme::{self, Weight, font};
use crate::ui::forge::{badge, badge_width};
use crate::ui::settings_parts::{BUTTON, Button, Look, PAD, Sheet, Tone, told};

/// The room from which a row's button stands at its end (`sm`).
const WIDE: f32 = 440.0;
const OPERATE: &str = "orchestration:operate";

/// What a row says.
struct Words<'a> {
    title: &'a str,
    color: Color32,
    path: &'a str,
    state: Option<&'a (String, bool)>,
}

enum Act {
    Browse,
    Change(Named, bool),
    ReadAgain,
}

/// One folder's line.
struct Line<'a> {
    folder: Named,
    /// What stands there, and whether that is a warning.
    state: Option<(String, bool)>,
    /// What can be done with it: "Remove" or "Add".
    offers: Option<&'a str>,
}

struct Section<'a> {
    project: &'a Project,
    listing: Option<&'a Listing>,
    /// The folder on its way in or out, by its path.
    changing: Option<(&'a str, bool)>,
    connected: bool,
    may_read: bool,
    may_change: bool,
    acts: Vec<Act>,
}

fn state_badge(folder: &Folder) -> (String, bool) {
    match &folder.state {
        FolderState::Git => ("Git repository".into(), false),
        FolderState::Plain => ("Folder".into(), false),
        FolderState::Missing => ("Missing".into(), true),
        FolderState::Unknown(state) if state.is_empty() => ("Unknown state".into(), true),
        FolderState::Unknown(state) => (format!("Unknown state: {}", named(state)), true),
    }
}

impl App {
    /// The section of `project` from `top`, where its server lists the folders of a project.
    /// Returns where it ends.
    pub(crate) fn repositories_section(
        &mut self,
        ui: &mut Ui,
        project: &Project,
        (left, width): (f32, f32),
        top: f32,
    ) -> f32 {
        if self.is_scratch(project) || self.is_chats(project) {
            return top;
        }
        self.follow_folders(&project.id);
        if !self.lists_folders(project) {
            return top;
        }
        self.scan_folders(project);
        // The list the project came with, until the server has read the folders.
        let mut known: Vec<Folder> = Vec::new();
        let listing = self.folders.of(&project.id);
        let read = listing.and_then(Listing::folders);
        if read.is_none() {
            let sent = serde_json::json!({"folders": project.tracked_folders});
            known = pluto_core::repositories::folders(&sent).unwrap_or_default();
        }
        let folders = read.unwrap_or(&known);
        let scan = self.folders.scan.as_ref();
        let scan = scan.filter(|scan| scan.project == project.id);
        let offered = scan.map_or(Vec::new(), |scan| suggested(folders, &scan.answer));
        let mut section = Section {
            project,
            listing,
            changing: self.folder_changing(&project.id),
            connected: self.connected(),
            may_read: self.access.may(FILES_READ),
            may_change: self.access.may(OPERATE),
            acts: Vec::new(),
        };
        let mut sheet = Sheet::new(left, top, width);
        sheet.heading(ui, "Repositories", 0.0);
        let environment = self.state.config["environment"]["label"].as_str();
        let card = sheet.card(ui, |sheet, ui| {
            section.place(sheet, ui, environment.unwrap_or("Environment"), folders);
            section.folders(sheet, ui, folders, read.is_some());
            section.offered(sheet, ui, &offered);
            section.notes(sheet, ui, folders);
        });
        for act in section.acts {
            match act {
                Act::Browse => self.choose_project_folder(&project.id),
                Act::Change(folder, added) => {
                    self.change_folders(&project.id, &folder, added);
                }
                Act::ReadAgain => self.folders.again(&project.id),
            }
        }
        self.settings_target_row(ui, REPOSITORIES_TARGET, card);
        card.bottom()
    }
}

impl Section<'_> {
    /// Whether the list can be changed now. One change at a time, each once the list says what
    /// became of the last.
    fn free(&self) -> bool {
        let reading = self.may_read && self.listing.is_some_and(Listing::waits);
        self.connected && self.may_change && self.changing.is_none() && !reading
    }

    /// The project's own folder, and the button that adds another.
    fn place(&mut self, sheet: &mut Sheet, ui: &mut Ui, environment: &str, folders: &[Folder]) {
        let full = folders.len() >= FOLDERS_MAX;
        let add = Button::new("Add folder", Look::Outline)
            .icon("plus")
            .enabled(self.free() && !full);
        let root = named(&self.project.workspace_root);
        let id = Id::new(("project-folders", &self.project.id));
        let words = Words {
            title: &named(environment),
            color: theme::foreground(),
            path: &root,
            state: None,
        };
        if Self::row(sheet, ui, id, &words, Some(add)) {
            self.acts.push(Act::Browse);
        }
        if full {
            let words = format!("A project has at most {FOLDERS_MAX} folders beside its own.");
            sheet.say(ui, Tone::Quiet, &words);
        }
    }

    fn folders(&mut self, sheet: &mut Sheet, ui: &mut Ui, folders: &[Folder], read: bool) {
        if folders.is_empty() {
            let words = "Repositories inside this folder are part of the project as soon as they \
                         are there. Add a folder to bring in one from somewhere else.";
            sheet.say(ui, Tone::Quiet, words);
        }
        for folder in folders {
            let line = Line {
                folder: Named {
                    path: folder.path.clone(),
                    name: folder.name.clone(),
                },
                state: read.then(|| state_badge(folder)),
                // One inside the project's folder is there for as long as it is on the disk.
                offers: (!folder.discovered).then_some("Remove"),
            };
            self.line(sheet, ui, line);
        }
    }

    /// What the project's `.code-workspace` file names and the project does not have.
    fn offered(&mut self, sheet: &mut Sheet, ui: &mut Ui, folders: &[Named]) {
        for folder in folders {
            let line = Line {
                folder: folder.clone(),
                state: Some(("In workspace file".into(), false)),
                offers: Some("Add"),
            };
            self.line(sheet, ui, line);
        }
    }

    fn line(&mut self, sheet: &mut Sheet, ui: &mut Ui, line: Line) {
        let (folder, adds) = (line.folder, line.offers == Some("Add"));
        let id = Id::new(("project-folder", &self.project.id, &folder.path));
        let name = named(&folder.name);
        let moving = self.changing.filter(|(path, _)| *path == folder.path);
        let label = match (moving, line.offers) {
            (Some((_, true)), Some(_)) => Some("Adding\u{2026}"),
            (Some((_, false)), Some(_)) => Some("Removing\u{2026}"),
            (None, offers) => offers,
            (Some(_), None) => None,
        };
        let spoken = if adds {
            format!("Add {name} to the project")
        } else {
            format!("Remove {name} from the project")
        };
        let full = adds && {
            let listed = self.listing.and_then(Listing::folders);
            listed.is_some_and(|folders| folders.len() >= FOLDERS_MAX)
        };
        let button = label.map(|label| {
            let button = Button::new(label, Look::Plain).named(&spoken);
            button.enabled(self.free() && !full)
        });
        let words = Words {
            title: &name,
            color: if adds {
                theme::muted_foreground()
            } else {
                theme::foreground()
            },
            path: &named(&shown_path(&folder.path, &self.project.workspace_root)),
            state: line.state.as_ref(),
        };
        if Self::row(sheet, ui, id, &words, button) {
            self.acts.push(Act::Change(folder, adds));
        }
    }

    /// A title with its badge, a path under it, and a button at the end, or under them in a narrow
    /// page. Whether the button was pressed.
    fn row(sheet: &mut Sheet, ui: &mut Ui, id: Id, words: &Words, button: Option<Button>) -> bool {
        let Words {
            title,
            color,
            path,
            state,
        } = *words;
        sheet.divide(ui);
        let (top, left) = (sheet.y, sheet.left + PAD);
        let wide = sheet.width >= WIDE;
        let taken = button.as_ref().map_or(0.0, |button| button.width(ui));
        let beside = if wide && taken > 0.0 {
            taken + 12.0
        } else {
            0.0
        };
        let right = sheet.left + sheet.width - PAD - beside;
        // The badge keeps a part of the line whatever the length of the name.
        let state_width = state.map_or(0.0, |(word, _)| badge_width(ui, word) + 8.0);
        let state_width = state_width.min((right - left) * 0.6);
        let line = Rect::from_min_max(
            Pos2::new(left, top + 10.0),
            Pos2::new(right - state_width, top + 30.0),
        );
        let medium = font(14.0, Weight::Medium);
        let end = line.left() + told(ui, line, id.with("name"), title, medium, color, None);
        if let Some((word, warns)) = state {
            let at = Rect::from_min_size(
                Pos2::new(end + 8.0, top + 12.0),
                Vec2::new(state_width - 8.0, 16.0),
            );
            let tone = if *warns {
                theme::warning_foreground()
            } else {
                theme::muted_foreground()
            };
            badge(ui, at, word, tone);
        }
        let line = Rect::from_min_max(Pos2::new(left, top + 32.0), Pos2::new(right, top + 48.0));
        let (mono, muted) = (theme::mono(12.0), theme::muted_foreground());
        told(ui, line, id.with("path"), path, mono, muted, None);
        let mut height = 58.0;
        let mut pressed = false;
        if let Some(button) = button {
            let at = if wide {
                Pos2::new(right + 12.0, top + (height - BUTTON) / 2.0)
            } else {
                height += BUTTON + 4.0;
                // A button without a frame starts where the text does.
                let inset = if button.look == Look::Plain { 8.0 } else { 0.0 };
                Pos2::new(left - inset, top + height - BUTTON - 8.0)
            };
            pressed = button.show(ui, at, id.with("button")).clicked();
        }
        sheet.y = top + height;
        pressed
    }

    /// What holds for the whole list.
    fn notes(&mut self, sheet: &mut Sheet, ui: &mut Ui, folders: &[Folder]) {
        if folders.iter().any(|folder| !folder.discovered) {
            let words =
                "Removing a folder takes it out of the project. Its files stay on the disk.";
            sheet.say(ui, Tone::Quiet, words);
        }
        if !self.may_change {
            let words = "This connection cannot change projects: it does not have the \
                         orchestration:operate scope.";
            sheet.say(ui, Tone::Quiet, words);
        }
        if !self.connected {
            let words = "Not connected to the server: this list may have changed since.";
            sheet.say(ui, Tone::Quiet, words);
        } else if let Some(failure) = self.listing.and_then(Listing::failure) {
            let words = format!("Could not read the project's folders. {}", named(failure));
            sheet.say(ui, Tone::Warning, &words);
            let again = Button::new("Try again", Look::Outline);
            let at = Pos2::new(sheet.left + PAD + 22.0, sheet.y - 4.0);
            let id = Id::new(("project-folders-again", &self.project.id));
            if again.show(ui, at, id).clicked() {
                self.acts.push(Act::ReadAgain);
            }
            sheet.y += BUTTON + 8.0;
        }
    }
}
