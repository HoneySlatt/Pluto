//! The reading place of the diff: its first row in view stays where it is when the list's width
//! changes and the lines above it wrap otherwise, as in a pull request's code.

use eframe::egui::{Context, Id, Rect};

use super::find::Spot;
use crate::ui::in_view;

/// How far under the top of the view a row starts, and its height.
#[derive(Clone, Copy)]
struct Place {
    below: f32,
    height: f32,
}

#[derive(Default)]
pub(crate) struct Reading {
    /// What the list shows, how, and how wide.
    drawn: Option<(String, f32)>,
    /// The first row in view.
    read: Option<(Spot, Place)>,
    /// The one to find again at another width, and where it is now.
    wanted: Option<(Spot, Place)>,
    found: Option<Place>,
    /// The top of the view.
    top: f32,
}

impl Reading {
    /// The rows of `list` are about to be placed, `width` wide, in a view that starts at `top`.
    pub(super) fn start(&mut self, list: String, width: f32, top: f32) {
        let read = self.read.take();
        let before = self.drawn.replace((list, width));
        let drawn = self.drawn.as_ref();
        let resized = |(list, before): (String, f32)| {
            drawn.is_some_and(|(now, width)| *now == list && *width != before)
        };
        self.wanted = read.filter(|_| before.is_some_and(resized));
        (self.found, self.top) = (None, top);
    }

    /// A row is at `place`, drawn or not.
    pub(super) fn row(&mut self, spot: Spot, place: Rect) {
        let (below, height) = (place.top() - self.top, place.height());
        let place = Place { below, height };
        if self.wanted.is_some_and(|(wanted, _)| wanted == spot) {
            self.found = Some(place);
        }
        if self.read.is_none() && below + height > 0.0 {
            self.read = Some((spot, place));
        }
    }

    /// Every row is placed: moves the scroll area `area` for the row that was read to stay there.
    pub(super) fn end(&mut self, ctx: &Context, area: Id) {
        let (Some((spot, before)), Some(mut found)) = (self.wanted.take(), self.found) else {
            return;
        };
        // One that the top of the view cuts is cut at the same part of its text.
        let grown = match before.below < 0.0 {
            true => found.height / before.height,
            false => 1.0,
        };
        let away = found.below - before.below * grown;
        if away.abs() >= 0.5 {
            found.below -= away;
            self.read = Some((spot, found));
            in_view::moved(ctx, away);
            in_view::keep_in_place(ctx, area);
        }
    }
}
