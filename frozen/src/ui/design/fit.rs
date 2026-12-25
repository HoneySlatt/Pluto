//! How a page wider than the studio's panel is shown whole: laid out at the width it needs, and
//! drawn smaller.

/// A page is given no more than this many times the width that was asked for it: past that it is
/// unreadable, and scrolls.
const WIDEST: f32 = 4.0;

/// The width that the shown page needs, once it was laid out at the one asked for it.
#[derive(Default)]
pub(super) struct Fit {
    /// The document it was measured for.
    page: u64,
    asked: f32,
    needs: Option<f32>,
}

impl Fit {
    /// The width to lay the page out at, in CSS pixels, and the points a CSS pixel takes, for
    /// `asked` CSS pixels in a frame that has `room` points. `measured` is the width the page was
    /// laid out at and the one its content takes, none until `page`, the document shown, tells. While the panel's
    /// edge is `held` the page keeps its layout, and is measured again once it is let go.
    pub(super) fn layout(
        &mut self,
        page: u64,
        asked: f32,
        room: f32,
        measured: Option<(f32, f32)>,
        held: bool,
    ) -> (f32, f32) {
        let same = (self.asked - asked).abs() < 1.0;
        let kept = held && self.needs.is_some_and(|needs| needs > asked);
        if self.page != page || (!same && !kept) {
            let needs = None;
            *self = Self { page, asked, needs };
        }
        if let Some((laid, needs)) = measured
            && self.needs.is_none()
            && (laid - asked).abs() < 1.0
            && needs > asked + 1.0
        {
            self.needs = Some(needs.min(asked * WIDEST));
        }
        let width = self.needs.unwrap_or(asked);
        (width, (room / width).min(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_fits_is_drawn_as_it_is() {
        let mut fit = Fit::default();
        assert_eq!(fit.layout(1, 800.0, 800.0, None, false), (800.0, 1.0));
        let measured = Some((800.0, 800.0));
        assert_eq!(fit.layout(1, 800.0, 800.0, measured, false), (800.0, 1.0));
    }

    #[test]
    fn a_wide_page_is_drawn_whole_and_smaller() {
        let mut fit = Fit::default();
        fit.layout(1, 720.0, 720.0, None, false);
        let measured = Some((720.0, 1440.0));
        assert_eq!(fit.layout(1, 720.0, 720.0, measured, false), (1440.0, 0.5));
        // Laid out at that width, it needs no more: it stays so.
        let measured = Some((1440.0, 1440.0));
        assert_eq!(fit.layout(1, 720.0, 720.0, measured, false), (1440.0, 0.5));
        // Another page starts anew.
        assert_eq!(fit.layout(2, 720.0, 720.0, None, false), (720.0, 1.0));
        // Even one that tells its width before the surface is drawn again.
        let measured = Some((1440.0, 1440.0));
        assert_eq!(fit.layout(3, 720.0, 720.0, measured, false), (720.0, 1.0));
    }

    #[test]
    fn a_panel_made_wider_measures_the_page_again() {
        let mut fit = Fit::default();
        fit.layout(1, 720.0, 720.0, None, false);
        fit.layout(1, 720.0, 720.0, Some((720.0, 1440.0)), false);
        // Its edge held: the page follows without another layout.
        let laid = Some((1440.0, 1440.0));
        assert_eq!(fit.layout(1, 900.0, 900.0, laid, true), (1440.0, 0.625));
        assert_eq!(fit.layout(1, 900.0, 900.0, laid, false), (900.0, 1.0));
        let measured = Some((900.0, 900.0));
        assert_eq!(fit.layout(1, 900.0, 900.0, measured, false), (900.0, 1.0));
    }

    #[test]
    fn a_screen_wider_than_its_panel_is_drawn_smaller() {
        // A tablet's 768 pixels in a panel of 384 points.
        let mut fit = Fit::default();
        assert_eq!(fit.layout(1, 768.0, 384.0, None, false), (768.0, 0.5));
    }

    #[test]
    fn a_page_without_end_stays_readable() {
        let mut fit = Fit::default();
        fit.layout(1, 500.0, 500.0, None, false);
        let measured = Some((500.0, 90_000.0));
        assert_eq!(fit.layout(1, 500.0, 500.0, measured, false), (2000.0, 0.25));
    }
}
