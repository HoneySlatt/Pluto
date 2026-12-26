//! How the thread follows the word being said (`readAloudHighlight.ts`): it keeps it in the middle
//! of the view, lets the reader scroll away, and never pulls them back before they return to it.

use std::ops::Range;

use eframe::egui::Rect;

/// After the reader scrolls, the thread waits this long, and for the word to be back in view.
const PAUSE: f64 = 3.0;
/// It holds still this long after the pointer comes to a word, so that a press hits that word.
const HOLD: f64 = 1.5;
/// The word stays between these heights of the view; past them it goes to the last one.
const BAND: (f32, f32) = (0.2, 0.8);
const TARGET: f32 = 0.4;
/// How fast the thread gets there: what is left of the way shrinks e times in this long.
const EASE: f32 = 0.07;

/// Which way the word being said left the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Away {
    Above,
    Below,
}

#[derive(Debug, Default)]
pub(super) struct Follow {
    /// The word it was brought to last.
    word: Option<Range<usize>>,
    /// Whether the answer was drawn in this frame, and where its word is.
    drawn: bool,
    place: Option<Rect>,
    scrolled_at: Option<f64>,
    pointed_at: Option<f64>,
    /// The reader asked to go back to the word.
    returning: bool,
    /// The thread is on its way.
    moving: bool,
    away: Option<Away>,
}

impl Follow {
    /// The answer was drawn, with its word at `place` if it shows, and the pointer just `pointed` at
    /// one of its words.
    pub(super) fn drawn(&mut self, place: Option<Rect>, pointed: bool, now: f64) {
        self.drawn = true;
        self.place = place;
        if pointed {
            self.pointed_at = Some(now);
        }
    }

    pub(super) fn away(&self) -> Option<Away> {
        self.away
    }

    pub(super) fn returning(&self) -> bool {
        self.returning
    }

    /// Goes back to the word, and follows it again.
    pub(super) fn go_back(&mut self) {
        self.returning = true;
        self.scrolled_at = None;
    }

    /// The reader went elsewhere in the thread, at `now`.
    pub(super) fn left(&mut self, now: f64) {
        self.scrolled_at = Some(now);
        self.arrived();
    }

    /// The thread is where it was going, or as near as it can.
    pub(super) fn arrived(&mut self) {
        self.returning = false;
        self.moving = false;
    }

    /// How far the thread scrolls in this frame, `passed` seconds after the last one. Called once a
    /// frame, after the thread was drawn.
    pub(super) fn step(
        &mut self,
        word: Option<Range<usize>>,
        view: Rect,
        now: f64,
        scrolled: bool,
        passed: f32,
    ) -> Option<f32> {
        let drawn = std::mem::take(&mut self.drawn);
        if scrolled {
            self.left(now);
        }
        let place = match (drawn, self.place) {
            (true, Some(place)) => place,
            // Hidden in a part that is closed, there is no way to it.
            (true, None) => {
                self.away = None;
                self.arrived();
                return None;
            }
            // Too far to be drawn: it went the way it was last seen going.
            (false, _) => {
                self.away = word.map(|_| self.away.unwrap_or(Away::Below));
                return None;
            }
        };
        self.away = if place.bottom() < view.top() {
            Some(Away::Above)
        } else if place.top() > view.bottom() {
            Some(Away::Below)
        } else {
            None
        };
        // Only another word moves the thread, or the reader's wish: not a frame drawn for something
        // else, such as while the reading is paused.
        if self.word != word && word.is_some() {
            self.word = word;
            self.moving |= self.follows(place, view, now);
        }
        if self.returning {
            self.moving = true;
        }
        if !self.moving {
            return None;
        }
        let left = place.top() - (view.top() + view.height() * TARGET);
        let step = left * (1.0 - (-passed / EASE).exp());
        // The last of it at once: no frame is spent on less than a pixel.
        let step = if (left - step).abs() < 1.0 {
            left
        } else {
            step
        };
        if step == left {
            self.arrived();
        }
        Some(step)
    }

    /// Whether the thread goes to the word at `place`.
    fn follows(&mut self, place: Rect, view: Rect, now: f64) -> bool {
        if self.pointed_at.is_some_and(|at| now - at < HOLD) {
            return false;
        }
        if let Some(at) = self.scrolled_at {
            if now - at < PAUSE || self.away.is_some() {
                return false;
            }
            self.scrolled_at = None;
        }
        let height = |share: f32| view.top() + view.height() * share;
        place.top() < height(BAND.0) || place.bottom() > height(BAND.1)
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Vec2};

    use super::*;

    /// A view 1000 high, and a word 20 high.
    fn view() -> Rect {
        Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(500.0, 1000.0))
    }

    fn at(y: f32) -> Option<Rect> {
        Some(Rect::from_min_size(
            Pos2::new(10.0, 100.0 + y),
            Vec2::new(40.0, 20.0),
        ))
    }

    /// One frame: the word `rank` at the height `y`, at `now`. With no motion to wait for.
    fn frame(follow: &mut Follow, rank: usize, y: f32, now: f64, scrolled: bool) -> Option<f32> {
        follow.drawn(at(y), false, now);
        follow.step(Some(rank..rank + 1), view(), now, scrolled, f32::INFINITY)
    }

    #[test]
    fn a_word_that_leaves_the_middle_is_brought_back() {
        let mut follow = Follow::default();
        assert_eq!(frame(&mut follow, 0, 500.0, 0.0, false), None);
        assert_eq!(frame(&mut follow, 1, 790.0, 0.3, false), Some(390.0));
        assert_eq!(frame(&mut follow, 1, 400.0, 0.3, false), None);
        assert_eq!(frame(&mut follow, 2, 100.0, 0.6, false), Some(-300.0));
        // The same word, wherever a frame drawn for something else finds it, moves nothing.
        assert_eq!(frame(&mut follow, 2, 990.0, 60.0, false), None);
    }

    #[test]
    fn the_reader_who_scrolls_is_left_alone() {
        let mut follow = Follow::default();
        frame(&mut follow, 0, 500.0, 0.0, false);
        assert_eq!(frame(&mut follow, 1, 900.0, 1.0, true), None);
        assert_eq!(frame(&mut follow, 2, 900.0, 3.9, false), None);
        // Past the pause, not while the word is out of view.
        assert_eq!(frame(&mut follow, 3, 1400.0, 5.0, false), None);
        assert_eq!(follow.away(), Some(Away::Below));
        assert_eq!(frame(&mut follow, 4, -300.0, 9.0, false), None);
        assert_eq!(follow.away(), Some(Away::Above));
        // They came back to it.
        assert_eq!(frame(&mut follow, 5, 900.0, 9.5, false), Some(500.0));
        assert_eq!(follow.away(), None);
    }

    #[test]
    fn the_way_back_goes_to_the_word_wherever_it_is() {
        let mut follow = Follow::default();
        frame(&mut follow, 0, 500.0, 0.0, false);
        frame(&mut follow, 1, -500.0, 1.0, true);
        follow.go_back();
        assert!(follow.returning());
        assert_eq!(frame(&mut follow, 1, -500.0, 1.1, false), Some(-900.0));
        assert!(!follow.returning());
        assert_eq!(frame(&mut follow, 2, 900.0, 1.4, false), Some(500.0));
        // Its row is so far that it is not drawn: it is asked for, and the way is known then.
        frame(&mut follow, 3, -900.0, 2.0, true);
        assert_eq!(follow.step(Some(3..4), view(), 2.1, false, 0.1), None);
        assert_eq!(follow.away(), Some(Away::Above));
        follow.go_back();
        assert_eq!(follow.step(Some(3..4), view(), 2.2, false, 0.1), None);
        assert!(follow.returning());
        // A word in a part that is closed has no place to go back to.
        follow.drawn(None, false, 2.3);
        assert_eq!(follow.step(Some(3..4), view(), 2.3, false, 0.1), None);
        assert_eq!((follow.returning(), follow.away()), (false, None));
    }

    #[test]
    fn a_word_under_the_pointer_holds_still() {
        let mut follow = Follow::default();
        follow.drawn(at(900.0), true, 1.0);
        let step = |follow: &mut Follow, rank: usize, now| {
            follow.step(Some(rank..rank + 1), view(), now, false, f32::INFINITY)
        };
        assert_eq!(step(&mut follow, 0, 1.0), None);
        assert_eq!(frame(&mut follow, 1, 900.0, 2.4, false), None);
        assert_eq!(frame(&mut follow, 2, 900.0, 2.6, false), Some(500.0));
    }

    #[test]
    fn the_thread_gets_there_in_a_moment() {
        let mut follow = Follow::default();
        let (mut y, mut now, mut frames) = (900.0, 0.0, 0);
        loop {
            follow.drawn(at(y), false, now);
            let Some(step) = follow.step(Some(0..1), view(), now, false, 1.0 / 240.0) else {
                break;
            };
            assert!(step > 0.0 && step <= y - 400.0);
            y -= step;
            now += 1.0 / 240.0;
            frames += 1;
        }
        assert_eq!(y, 400.0);
        assert!((60..=120).contains(&frames), "{frames}");
        // The reader takes over in the middle of it.
        let mut follow = Follow::default();
        follow.drawn(at(900.0), false, 0.0);
        assert!(follow.step(Some(0..1), view(), 0.0, false, 0.01).is_some());
        assert_eq!(frame(&mut follow, 0, 800.0, 0.1, true), None);
        assert_eq!(frame(&mut follow, 0, 800.0, 0.2, false), None);
    }
}
