//! What came of the last thing that the reader did, on the page it was done to, and what waits for
//! it.

use eframe::egui::{Id, Ui};

use super::{AMBER, Notice};
use crate::theme;

/// What was not done, or may have been.
pub(crate) struct Outcome {
    /// What is said of it, and why.
    pub told: (String, Option<String>),
    /// The forge said no.
    pub refused: bool,
    /// Nobody knows yet what was done: the page is read again first.
    pub doubt: bool,
    /// Nothing more can be done yet.
    pub waits: bool,
    pub connected: bool,
    /// The page could not be read again.
    pub unreadable: bool,
}

/// What the reader does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Dismiss,
    Refresh,
}

impl Outcome {
    pub(crate) fn show(&self, ui: &mut Ui, id: Id, width: f32) -> Option<Next> {
        let (title, why) = &self.told;
        let mut text = format!("{title}.");
        if let Some(why) = why {
            text.push(' ');
            text.push_str(why);
        }
        text.push_str(match self.connected {
            _ if !self.doubt => "",
            false => " The page is read again once the server is back.",
            true if self.unreadable => " The page could not be read again.",
            true => " The page is being read again.",
        });
        let (icon, color) = match self.refused {
            true => ("circle-x", theme::error()),
            false => ("triangle-alert", AMBER),
        };
        let button = match self.connected {
            _ if !self.waits => Some(("Dismiss", Next::Dismiss)),
            true if self.unreadable => Some(("Refresh", Next::Refresh)),
            _ => None,
        };
        let notice = Notice {
            icon,
            color,
            text: &text,
            button: button.map(|(label, _)| label),
        };
        ui.add_space(12.0);
        let pressed = notice.show(ui, id, width);
        button.map(|(_, next)| next).filter(|_| pressed)
    }
}

/// What something that was picked waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Until {
    Back,
    Dismissed,
    Over,
    /// The page is read again: what was picked is a change of what it says.
    Read,
}

/// Says that what was picked, `names`, is not sent yet, and until when; whether it is given up.
pub(crate) fn picks_wait(ui: &mut Ui, id: Id, width: f32, names: &[&str], until: Until) -> bool {
    if names.is_empty() {
        return false;
    }
    let until = match until {
        Until::Back => "the server is back",
        Until::Dismissed => "you dismiss what came of the last change",
        Until::Over => "the last change is over",
        Until::Read => "the page is read again",
    };
    let text = format!(
        "The {} you picked are sent once {until}.",
        names.join(" and ")
    );
    let notice = Notice {
        icon: "clock",
        color: theme::muted_foreground(),
        text: &text,
        button: Some("Cancel"),
    };
    ui.add_space(12.0);
    notice.show(ui, id, width)
}
