//! The part of a tall page that is drawn.
//!
//! A page in the chat is laid out at its whole height, up to 20,000 pixels, but the browser draws a
//! window of it only: what the owner sees and a margin on each side. The window follows the scroll,
//! and the page never learns of it.

/// Up to this height, in CSS pixels, a page is drawn whole.
const WHOLE: f32 = 2000.0;
/// Two windows that follow each other differ in height by a multiple of this: a frame says its
/// height, not its place, so the height tells which window it shows. A frame's height is known to
/// a pixel.
const STEP: f32 = 2.0;
/// How many windows are told apart, and remembered.
const KINDS: usize = 8;

/// A part of a page, in CSS pixels from its top.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Window {
    pub(super) top: f32,
    pub(super) height: f32,
}

impl Window {
    fn bottom(self) -> f32 {
        self.top + self.height
    }

    /// The tallest of the windows that differ from it by their mark only.
    pub(super) fn tallest(self) -> f32 {
        self.height + STEP * KINDS as f32
    }

    /// Whether `next` is as tall but for its mark: it is cast at the same size.
    pub(super) fn near(self, next: Self) -> bool {
        (self.height - next.height).abs() < STEP * KINDS as f32
    }

    /// Whether a page of `page` pixels is drawn whole in it.
    pub(super) fn whole(self, page: f32) -> bool {
        self.top == 0.0 && self.height == page
    }
}

/// The windows a page went through, the current one last.
#[derive(Default)]
pub(super) struct Windows {
    recent: Vec<Window>,
    /// The height of the current window without its mark.
    base: f32,
    next: usize,
}

impl Windows {
    pub(super) fn current(&self) -> Option<Window> {
        self.recent.last().copied()
    }

    /// Follows a view from `top` to `bottom` of a page of `page` pixels, drawn at `scale` pixels per
    /// CSS pixel. Whether the window moved. A page that `scrolled` under it has another one, even in
    /// the same place: a frame from before is told from the next ones.
    pub(super) fn follow(
        &mut self,
        page: f32,
        (top, bottom): (f32, f32),
        scale: f32,
        scrolled: bool,
    ) -> bool {
        let view = (bottom - top).clamp(1.0, page);
        let margin = view / 2.0;
        let base = (view + 2.0 * margin).ceil();
        let marks = STEP * KINDS as f32;
        if page <= WHOLE || base + marks >= page {
            let whole = Window {
                top: 0.0,
                height: page,
            };
            if self.current() == Some(whole) {
                return false;
            }
            self.recent = vec![whole];
            self.base = page;
            return true;
        }
        let near = (
            (top - margin / 4.0).clamp(0.0, page),
            (bottom + margin / 4.0).clamp(0.0, page),
        );
        if let Some(now) = self.current()
            && !scrolled
            && self.base == base
            && now.bottom() <= page
            && now.top <= near.0
            && now.bottom() >= near.1
        {
            return false;
        }
        let height = base + STEP * self.next as f32;
        self.next = (self.next + 1) % KINDS;
        // On a whole pixel of the screen, or the text is drawn between two.
        let top = (top - margin).clamp(0.0, page - height);
        let top = (top * scale).floor() / scale;
        if self.base != base {
            self.recent.clear();
        } else if self.recent.len() == KINDS {
            self.recent.remove(0);
        }
        self.base = base;
        self.recent.push(Window { top, height });
        true
    }

    /// The window a frame of `height` CSS pixels shows, when it is one of the last ones.
    pub(super) fn shown(&self, height: f32) -> Option<Window> {
        let far = |window: &Window| (window.height - height).abs();
        let nearest = self.recent.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
        nearest.filter(|window| far(window) < STEP).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_an_ordinary_height_is_drawn_whole() {
        let mut windows = Windows::default();
        assert!(windows.follow(1800.0, (300.0, 1000.0), 1.5, false));
        let whole = windows.current().expect("a window");
        assert!(whole.whole(1800.0));
        assert!(!windows.follow(1800.0, (900.0, 1600.0), 1.5, false));
        // One that grows with its content is drawn whole again, at its new height.
        assert!(windows.follow(1900.0, (900.0, 1600.0), 1.5, false));
        assert_eq!(windows.current().expect("a window").height, 1900.0);
    }

    #[test]
    fn a_tall_page_is_drawn_around_what_is_seen() {
        let mut windows = Windows::default();
        let page = 20_000.0;
        assert!(windows.follow(page, (0.0, 1000.0), 1.5, false));
        let first = windows.current().expect("a window");
        assert_eq!(first.top, 0.0);
        assert!(first.height < 2100.0);
        // A small scroll stays inside; a longer one moves it.
        assert!(!windows.follow(page, (400.0, 1400.0), 1.5, false));
        assert!(windows.follow(page, (5000.0, 6000.0), 1.5, false));
        let second = windows.current().expect("a window");
        assert!(second.top <= 4500.0 && second.bottom() >= 6500.0);
        // The end of the page: nothing is asked for past it.
        assert!(windows.follow(page, (19_500.0, 20_500.0), 1.5, false));
        assert!(windows.current().expect("a window").bottom() <= page);
        assert!(!windows.follow(page, (19_600.0, 20_600.0), 1.5, false));
    }

    #[test]
    fn a_frame_tells_its_window_by_its_height() {
        let mut windows = Windows::default();
        let mut went = Vec::new();
        for at in 0..KINDS {
            let top = at as f32 * 2000.0;
            assert!(windows.follow(20_000.0, (top, top + 900.0), 1.5, false));
            went.push(windows.current().expect("a window"));
        }
        for window in went {
            assert_eq!(windows.shown(window.height + 0.4), Some(window));
        }
        assert_eq!(windows.shown(500.0), None);
    }

    #[test]
    fn a_window_under_which_the_page_scrolled_has_another_height() {
        for view in [(5000.0, 6000.0), (19_500.0, 20_500.0)] {
            let mut windows = Windows::default();
            assert!(windows.follow(20_000.0, view, 1.5, false));
            for _ in 0..3 * KINDS {
                let before = windows.current().expect("a window");
                assert!(windows.follow(20_000.0, view, 1.5, true));
                let now = windows.current().expect("a window");
                assert_ne!(windows.shown(before.height), Some(now));
                assert!(now.near(before) && now.bottom() <= 20_000.0);
                assert!(!windows.follow(20_000.0, view, 1.5, false));
            }
        }
        let mut whole = Windows::default();
        assert!(whole.follow(1800.0, (0.0, 900.0), 1.5, false));
        assert!(!whole.follow(1800.0, (0.0, 900.0), 1.5, true));
    }

    #[test]
    fn a_window_starts_on_a_pixel_of_the_screen() {
        let mut windows = Windows::default();
        windows.follow(20_000.0, (5000.3, 6000.3), 1.5, false);
        let top = windows.current().expect("a window").top * 1.5;
        assert!((top - top.round()).abs() < 0.01, "{top}");
    }

    /// A page that is out of view, or whose view has no height, still has a window.
    #[test]
    fn a_view_beside_the_page_gives_a_window_on_it() {
        for view in [(-900.0, -100.0), (30_000.0, 31_000.0), (10.0, 10.0)] {
            let mut windows = Windows::default();
            windows.follow(20_000.0, view, 2.0, false);
            let window = windows.current().expect("a window");
            assert!(window.top >= 0.0 && window.height >= 1.0 && window.bottom() <= 20_000.0);
        }
    }
}
