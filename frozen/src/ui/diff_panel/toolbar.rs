//! How the panel's toolbar shares its width (`headerRow` of `DiffPanel.tsx`): the pickers on the
//! left (the scope and its commit, the repository, the refs compared), the controls on the right.
//! What does not fit gives way in a fixed order, and the last resort is a second row: a picker is
//! never drawn over another part, nor left out.

/// The room of a picker around its label, with its chevron.
pub(super) const PICKER: f32 = 31.0;
/// The least and the most a repository's picker takes on its own (`min-w-14 max-w-48`).
pub(super) const PICKER_MIN: f32 = 56.0;
pub(super) const PICKER_MAX: f32 = 192.0;
/// Below this a label is cut to a letter or two, which names nothing.
const READABLE: f32 = 96.0;
pub(super) const GAP: f32 = 12.0;
/// The two halves of the layout's switch.
pub(super) const LAYOUT_TOGGLE: f32 = 70.0;
/// `@max-[30rem]`: a split view cannot fit a panel this narrow anyway.
const NARROW: f32 = 480.0;

/// The width a picker wants, and the least it may be cut to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Picker {
    own: f32,
    least: f32,
}

impl Picker {
    /// One whose few words always show.
    pub(super) fn whole(own: f32) -> Self {
        Self { own, least: own }
    }

    pub(super) fn cut(own: f32) -> Self {
        Self {
            own,
            least: own.min(READABLE),
        }
    }
}

/// The widths of `pickers` in `room`: their own, or each cut by the same share of what it takes
/// beyond its least.
fn share<const N: usize>(pickers: [Picker; N], room: f32) -> [f32; N] {
    let least: f32 = pickers.iter().map(|picker| picker.least).sum();
    let spare: f32 = pickers.iter().map(|picker| picker.own - picker.least).sum();
    let kept = ((room - least) / spare.max(1.0)).clamp(0.0, 1.0);
    pickers.map(|picker| (picker.least + (picker.own - picker.least) * kept).floor())
}

/// The toolbar's pickers.
#[derive(Default)]
pub(super) struct Pickers {
    pub(super) scope: Picker,
    /// What the commit's sha takes beside the scope, 0 without one.
    pub(super) sha: f32,
    pub(super) repository: Option<Picker>,
    pub(super) base: Option<Picker>,
    /// The least that stands before the base for the head: "vs".
    pub(super) versus: f32,
}

/// What the toolbar shows of what may give way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Arrangement {
    /// The added and removed lines, which each file repeats for itself.
    pub(super) statistics: bool,
    pub(super) layout: bool,
    /// The repository and the refs are on a row of their own, below the scope.
    pub(super) second_row: bool,
}

impl Pickers {
    /// What the repository and the refs take besides their pickers.
    fn around_others(&self) -> f32 {
        let repository = self.repository.map_or(0.0, |_| GAP);
        repository + self.base.map_or(0.0, |_| GAP + self.versus)
    }

    /// Arranges a toolbar of `width`, whose other controls leave `room`; `statistics` is what the
    /// counts take.
    pub(super) fn arrange(&self, width: f32, room: f32, statistics: f32) -> Arrangement {
        let least = |picker: Option<Picker>| picker.map_or(0.0, |picker| picker.least);
        let scope = self.scope.least + self.sha;
        let others = self.around_others() + least(self.repository) + least(self.base);
        // `narrowHeaderHidden`, only as far as the pickers ask for it.
        let shown = [(true, true), (false, true), (false, false)];
        let shown = &shown[..if width < NARROW { 3 } else { 2 }];
        let fitting = |needed: f32| {
            shown.iter().copied().find(|&(counts, layout)| {
                let counts = if counts { statistics } else { 0.0 };
                let layout = if layout { LAYOUT_TOGGLE + 4.0 } else { 0.0 };
                needed + counts + layout <= room
            })
        };
        let one_row = fitting(scope + others);
        let (statistics, layout) = one_row
            .or_else(|| fitting(scope))
            .unwrap_or(shown[shown.len() - 1]);
        Arrangement {
            statistics,
            layout,
            second_row: one_row.is_none() && others > 0.0,
        }
    }

    /// The widths of the scope's, the repository's and the base's pickers: all in the `first`
    /// row's room, or the last two in the `second`'s.
    pub(super) fn widths(&self, first: f32, second: Option<f32>) -> [f32; 3] {
        let repository = self.repository.unwrap_or_default();
        let base = self.base.unwrap_or_default();
        let first = first - self.sha;
        match second {
            None => share([self.scope, repository, base], first - self.around_others()),
            Some(second) => {
                let [scope] = share([self.scope], first);
                let [repository, base] = share([repository, base], second - self.around_others());
                [scope, repository, base]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Changes" beside a repository and a base of these widths.
    fn changes(repository: f32, base: f32) -> Pickers {
        Pickers {
            scope: Picker::whole(77.0),
            repository: Some(Picker::cut(repository)),
            base: Some(Picker::cut(base)),
            versus: 20.0,
            ..Pickers::default()
        }
    }

    #[test]
    fn the_counts_give_way_then_the_layout_then_the_row() {
        // Five controls beside the counts and the layout's switch.
        let arranged = |pickers: &Pickers, width: f32| {
            let shown = pickers.arrange(width, width - 21.0 - 160.0, 50.0);
            (shown.statistics, shown.layout, shown.second_row)
        };
        let short = changes(59.0, 59.0);
        assert_eq!(arranged(&short, 600.0), (true, true, false));
        assert_eq!(arranged(&short, 540.0), (false, true, false));
        assert_eq!(arranged(&short, 450.0), (false, false, false));
        // The counts are back beside the scope alone.
        assert_eq!(arranged(&short, 400.0), (true, true, true));
        assert_eq!(arranged(&short, 360.0), (false, true, true));
        // A wide panel keeps its layout's switch, whatever the names' lengths.
        assert_eq!(arranged(&changes(192.0, 192.0), 480.0), (true, true, true));
        let commit = Pickers {
            scope: Picker::cut(300.0),
            sha: 66.0,
            ..Pickers::default()
        };
        assert_eq!(arranged(&commit, 540.0), (true, true, false));
        assert_eq!(arranged(&commit, 360.0), (false, false, false));
        // Alone, the scope leaves nothing for a second row.
        assert_eq!(arranged(&commit, 300.0), (false, false, false));
    }

    #[test]
    fn pickers_share_what_they_lack() {
        let pickers = changes(59.0, 192.0);
        // 44 around the repository and the base.
        assert_eq!(pickers.widths(1000.0, None), [77.0, 59.0, 192.0]);
        assert_eq!(pickers.widths(324.0, None), [77.0, 59.0, 144.0]);
        assert_eq!(pickers.widths(90.0, Some(300.0)), [77.0, 59.0, 192.0]);
        assert_eq!(pickers.widths(0.0, None), [77.0, 59.0, 96.0]);
        assert_eq!(
            changes(192.0, 192.0).widths(77.0, Some(332.0)),
            [77.0, 144.0, 144.0]
        );
        assert_eq!(Pickers::default().widths(50.0, None), [0.0; 3]);
    }
}
