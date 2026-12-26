//! What is typeset and drawn, kept while its thread is on screen.
//!
//! A frame typesets short formulas and draws tiles for as long as `BUDGET`. The rest goes to a thread
//! that lives as long as it has some to do: a formula shows as text until its size is known, and its
//! pixels may come a frame or two after its room. Nothing exists before the first formula: a client
//! that shows no mathematics has no store.
//!
//! The size of a formula stays, so that no line moves. What draws it is far heavier: past
//! `MOST_BYTES`, that of the formulas out of sight goes, and is made again when one comes in sight.

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, Galley, TextureHandle, TextureId, TextureOptions};

use super::draw::{Place, without_joiners};
use super::raster::{self, Extent};
use super::typeset::{LONGEST, Size, Typeset, typeset};
use super::{Formula, MOST_LATEX, Owner};
use crate::ui::widgets::CopyCleanup;

/// The longest formula typeset on the interface's thread, in bytes: an ordinary one takes under a
/// tenth of a millisecond, the slowest found (sixty `\TeX`) five.
pub(super) const LIGHT: usize = 300;
/// What a frame spends on typesetting and drawing: past it, it starts neither, and leaves the tile it
/// was drawing.
const BUDGET: Duration = Duration::from_millis(3);
/// How many formulas are kept, of `MOST_LATEX` in all. What the last frame did not show goes first; what
/// more a frame shows than this stays text.
pub(super) const MOST: usize = 2_000;
/// The bytes of what draws them, and as many again at most that wait for the next frame. In sight
/// beyond this, a formula shows as its LaTeX in the room it has.
pub(super) const MOST_BYTES: usize = 32 << 20;
/// How many pixels are kept, beyond what the frame shows: 64 MB.
pub(super) const MOST_PIXELS: usize = 16 << 20;
/// How many pixels that the thread drew a frame takes, before the next one: one tile's.
const MOST_TAKEN: usize = 1 << 20;
/// How soon the thread shows what it has typeset, then after twice as long each time: the text around
/// is laid out again whole for it.
const NEWS: Duration = Duration::from_millis(50);

/// A formula of a thread.
pub(super) type Key = (Owner, Arc<Formula>);

#[derive(Clone, Debug)]
pub(super) enum State {
    Waiting,
    Ready(Size),
    /// In RaTeX's words.
    Refused(Arc<str>),
}

/// What draws a formula whose size is known.
enum List {
    Gone,
    /// The thread makes it again: its bytes are set aside.
    Asked,
    Here(Arc<Typeset>),
}

struct Entry {
    state: State,
    list: List,
    /// The bytes of its list.
    weight: usize,
    /// The pass that last laid it out.
    used: u64,
    /// The pass that last had it in sight.
    seen: u64,
}

impl Entry {
    /// The bytes that count for it.
    fn held(&self) -> usize {
        match self.list {
            List::Gone => 0,
            List::Asked | List::Here(_) => self.weight,
        }
    }

    /// Whether the thread is to typeset it.
    fn waits(&self) -> bool {
        matches!(self.state, State::Waiting) || matches!(self.list, List::Asked)
    }
}

/// A formula typeset: its size, and what draws it unless too much of that waits already.
struct Laid {
    size: Size,
    weight: usize,
    list: Option<Arc<Typeset>>,
}

impl Laid {
    fn held(&self) -> usize {
        match self.list {
            Some(_) => self.weight,
            None => 0,
        }
    }
}

impl From<Typeset> for Laid {
    fn from(typeset: Typeset) -> Self {
        Self {
            size: typeset.size(),
            weight: typeset.weight(),
            list: Some(Arc::new(typeset)),
        }
    }
}

/// One tile of a formula at a scale; its colour only counts where the formula has others.
#[derive(Clone, PartialEq, Eq, Hash)]
struct TileKey {
    formula: Key,
    em: u32,
    ink: Color32,
    tile: (i32, i32),
}

/// A tile to draw.
struct Sketch {
    key: TileKey,
    typeset: Arc<Typeset>,
    extent: Extent,
}

/// Why a tile has no pixels.
enum Undrawn {
    /// Its time was up.
    Late,
    /// What fills the paths panicked.
    Fault,
}

impl Sketch {
    /// Its pixels, by `until` when a frame waits for them. What fills the paths is not ours: a panic of
    /// it costs the formula, never the client. Nothing outlives the call that it could leave half done.
    fn draw(&self, until: Option<Instant>) -> Result<ColorImage, Undrawn> {
        let Self {
            key,
            typeset,
            extent,
        } = self;
        let draw = || raster::draw(typeset, extent, key.tile, key.ink, until);
        let drawn = catch_unwind(AssertUnwindSafe(draw)).map_err(|_| Undrawn::Fault)?;
        drawn.ok_or(Undrawn::Late)
    }
}

struct Tile {
    texture: TextureHandle,
    used: u64,
}

/// A text whose rows made room for its formulas.
pub(super) struct Settled {
    /// The galley it comes from, held so that its address stays its own.
    pub(super) _input: Arc<Galley>,
    pub(super) galley: Arc<Galley>,
    pub(super) places: Arc<[Place]>,
    pub(super) used: u64,
}

/// What the interface's thread and the other one share.
#[derive(Default)]
struct Work {
    /// The tiles that the last pass lacked, and no others: they come first.
    sketches: VecDeque<Sketch>,
    /// The one being drawn.
    in_hand: Option<TileKey>,
    drawn: VecDeque<(TileKey, Option<ColorImage>)>,
    /// The formulas to typeset, those in sight first.
    queue: VecDeque<Key>,
    laid: Vec<(Key, Result<Laid, String>)>,
    /// It is time to show `laid`.
    news: bool,
    /// The bytes of the lists in `laid`.
    held: usize,
    /// The thread is there, and will look for more to do.
    running: bool,
}

impl Work {
    /// Starts the thread, unless it is there. False when there is none to be had.
    fn start(&mut self, shared: &Arc<Mutex<Work>>, ctx: &egui::Context) -> bool {
        if !self.running {
            let (shared, ctx) = (shared.clone(), ctx.clone());
            // Room for RaTeX's own recursion limit, whatever the system gives a thread.
            let thread = std::thread::Builder::new()
                .name("mathematics".into())
                .stack_size(8 << 20)
                .spawn(move || work_through(&shared, &ctx));
            self.running = thread.is_ok();
        }
        self.running
    }

    /// Whether a tile is drawn, or about to be.
    fn has(&self, tile: &TileKey) -> bool {
        self.in_hand.as_ref() == Some(tile) || self.drawn.iter().any(|(drawn, _)| drawn == tile)
    }
}

#[derive(Default)]
pub(super) struct Store {
    entries: HashMap<Key, Entry>,
    /// The LaTeX of the entries, in bytes.
    latex: usize,
    /// What the entries hold, or set aside.
    bytes: usize,
    tiles: HashMap<TileKey, Tile>,
    pub(super) pixels: usize,
    pub(super) settled: HashMap<usize, Settled>,
    /// The threads on screen in this pass, and in the last.
    shown: HashSet<Owner>,
    before: HashSet<Owner>,
    pub(super) pass: u64,
    /// The last pass that made room for more formulas, and for more bytes.
    swept: Option<u64>,
    let_go: Option<u64>,
    /// In this pass, a formula laid out found no room; and what draws one in sight found none.
    full: bool,
    crowded: bool,
    /// What this frame spent typesetting and drawing, whichever its passes.
    spent: Duration,
    work: Arc<Mutex<Work>>,
    /// The formulas asked of the thread and not yet back.
    waiting: usize,
    /// The tiles this pass lacks, those the last one did, and whether the thread has some left.
    lacking: Vec<Sketch>,
    awaited: HashSet<TileKey>,
    drawing: bool,
    #[cfg(test)]
    pub(super) asked: usize,
}

fn lock(work: &Mutex<Work>) -> MutexGuard<'_, Work> {
    work.lock().unwrap_or_else(|error| error.into_inner())
}

impl Store {
    pub(super) fn show(&mut self, owner: Owner) {
        self.shown.insert(owner);
    }

    /// `formula`'s size, or what stands for it. Asked in every frame that lays it out.
    pub(super) fn state(
        &mut self,
        ctx: &egui::Context,
        owner: Owner,
        formula: &Arc<Formula>,
    ) -> State {
        self.show(owner);
        let key = (owner, formula.clone());
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.used = self.pass;
            return entry.state.clone();
        }
        // No room, or no thread to be had: asked again in the next frame that shows it.
        if !self.has_room(formula.latex()) {
            self.full = true;
            return State::Waiting;
        }
        // One too long is refused before any work.
        let here = self.typesets_here(formula) || formula.tex.len() > LONGEST;
        if !here && !self.ask(ctx, &key, false) {
            return State::Waiting;
        }
        #[cfg(test)]
        {
            self.asked += 1;
        }
        let entry = Entry {
            state: State::Waiting,
            list: List::Gone,
            weight: 0,
            used: self.pass,
            seen: 0,
        };
        self.entries.insert(key.clone(), entry);
        self.latex += formula.latex();
        if here {
            self.typeset_here(&key);
        }
        let entry = self.entries.get(&key);
        entry.map_or(State::Waiting, |entry| entry.state.clone())
    }

    /// What draws a formula that is in sight. None while it is made again, or when the others in
    /// sight leave no room for it.
    pub(super) fn list(&mut self, ctx: &egui::Context, key: &Key) -> Option<Arc<Typeset>> {
        let entry = self.entries.get_mut(key)?;
        entry.seen = self.pass;
        match &entry.list {
            List::Here(typeset) => return Some(typeset.clone()),
            List::Asked => return None,
            List::Gone => {}
        }
        if !matches!(entry.state, State::Ready(_)) {
            return None;
        }
        let weight = entry.weight;
        if self.bytes + weight > MOST_BYTES {
            self.let_go();
        }
        if self.bytes + weight > MOST_BYTES {
            self.crowded = true;
            return None;
        }
        if self.typesets_here(&key.1) {
            self.typeset_here(key);
        } else if self.ask(ctx, key, true) {
            self.bytes += weight;
            if let Some(entry) = self.entries.get_mut(key) {
                entry.list = List::Asked;
            }
        }
        match &self.entries.get(key)?.list {
            List::Here(typeset) => Some(typeset.clone()),
            _ => None,
        }
    }

    /// Whether this frame can bear to typeset `formula`.
    fn typesets_here(&self, formula: &Formula) -> bool {
        formula.tex.len() <= LIGHT && self.spent < BUDGET
    }

    fn typeset_here(&mut self, key: &Key) {
        let begin = Instant::now();
        let laid = typeset(&key.1).map(Laid::from);
        self.keep(key, laid);
        self.spent += begin.elapsed();
    }

    /// Takes what came of typesetting a formula: what draws it too, where there is room.
    fn keep(&mut self, key: &Key, laid: Result<Laid, String>) {
        // Its thread may have left the screen meanwhile.
        let Some(entry) = self.entries.get_mut(key) else {
            return;
        };
        self.bytes -= entry.held();
        entry.list = List::Gone;
        match laid {
            // What could not be drawn stays refused.
            _ if matches!(entry.state, State::Refused(_)) => {}
            Ok(laid) => {
                entry.state = State::Ready(laid.size);
                entry.weight = laid.weight;
                if let Some(list) = laid.list
                    && self.bytes + entry.weight <= MOST_BYTES
                {
                    entry.list = List::Here(list);
                }
            }
            Err(refusal) => entry.state = State::Refused(refusal.into()),
        }
        self.bytes += entry.held();
    }

    /// A formula that cannot be drawn is its LaTeX from now on.
    pub(super) fn refuse(&mut self, ctx: &egui::Context, key: &Key) {
        self.keep(key, Err("This formula could not be drawn".into()));
        ctx.request_repaint();
    }

    /// Whether one more fits, of so much LaTeX, once what the last frames did not show is gone.
    fn has_room(&mut self, latex: usize) -> bool {
        let fits = |store: &Self| store.entries.len() < MOST && store.latex + latex <= MOST_LATEX;
        if !fits(self) && self.swept != Some(self.pass) {
            self.swept = Some(self.pass);
            let last = self.pass.saturating_sub(1);
            self.keep_formulas(|_, entry| entry.used >= last);
        }
        fits(self)
    }

    /// Lets go of what draws the formulas that the last pass did not have in sight.
    fn let_go(&mut self) {
        if self.let_go == Some(self.pass) {
            return;
        }
        self.let_go = Some(self.pass);
        let last = self.pass.saturating_sub(1);
        for entry in self.entries.values_mut() {
            if entry.seen < last {
                self.bytes -= entry.held();
                entry.list = List::Gone;
            }
        }
        self.forget_queued();
    }

    /// Drops the other formulas.
    fn keep_formulas(&mut self, keep: impl Fn(&Key, &Entry) -> bool) {
        self.entries.retain(|key, entry| keep(key, entry));
        self.latex = self
            .entries
            .keys()
            .map(|(_, formula)| formula.latex())
            .sum();
        self.bytes = self.entries.values().map(Entry::held).sum();
        self.forget_queued();
    }

    /// Takes back from the thread the formulas that wait no more, and what it made of them.
    fn forget_queued(&mut self) {
        if self.waiting > 0 {
            let waits = |key: &Key| self.entries.get(key).is_some_and(Entry::waits);
            let mut work = lock(&self.work);
            let before = work.queue.len() + work.laid.len();
            work.queue.retain(waits);
            work.laid.retain(|(key, _)| waits(key));
            self.waiting -= before - work.queue.len() - work.laid.len();
            let laid = work.laid.iter().filter_map(|(_, laid)| laid.as_ref().ok());
            work.held = laid.map(Laid::held).sum();
        }
    }

    /// Hands a formula to the thread: `first` when it is in sight.
    fn ask(&mut self, ctx: &egui::Context, key: &Key, first: bool) -> bool {
        let mut work = lock(&self.work);
        if !work.start(&self.work, ctx) {
            return false;
        }
        match first {
            true => work.queue.push_front(key.clone()),
            false => work.queue.push_back(key.clone()),
        }
        self.waiting += 1;
        true
    }

    /// Hands the thread the tiles that this pass lacked, in place of those that an earlier one did.
    fn ask_tiles(&mut self, ctx: &egui::Context) {
        let mut lacking = std::mem::take(&mut self.lacking);
        self.awaited.clear();
        if lacking.is_empty() && !self.drawing {
            return;
        }
        let mut work = lock(&self.work);
        if !lacking.is_empty() && work.start(&self.work, ctx) {
            self.drawing = true;
            self.awaited
                .extend(lacking.iter().map(|sketch| sketch.key.clone()));
        }
        lacking.retain(|sketch| !work.has(&sketch.key));
        work.sketches = lacking.into();
    }

    /// Takes what the thread has done since.
    fn collect(&mut self, ctx: &egui::Context) {
        if self.waiting == 0 && !self.drawing {
            return;
        }
        let mut drawn = Vec::new();
        let mut work = lock(&self.work);
        let mut laid = Vec::new();
        if std::mem::take(&mut work.news) {
            laid = std::mem::take(&mut work.laid);
            work.held = 0;
        }
        // Each goes to the graphics card in this frame.
        let mut pixels = 0;
        while pixels < MOST_TAKEN
            && let Some((key, image)) = work.drawn.pop_front()
        {
            pixels += image.as_ref().map_or(0, |image| image.pixels.len());
            drawn.push((key, image));
        }
        let more = !work.drawn.is_empty();
        self.drawing = more || work.in_hand.is_some() || !work.sketches.is_empty();
        drop(work);
        if more {
            ctx.request_repaint();
        }
        self.waiting = self.waiting.saturating_sub(laid.len());
        for (key, laid) in laid {
            self.keep(&key, laid);
        }
        for (key, image) in drawn {
            // Its thread may have left the screen meanwhile.
            if self.entries.contains_key(&key.formula) {
                self.place(ctx, key, image);
            }
        }
    }

    /// One tile of a formula in sight. None while it is drawn.
    pub(super) fn tile(
        &mut self,
        ctx: &egui::Context,
        formula: &Key,
        typeset: &Arc<Typeset>,
        extent: &Extent,
        tile: (i32, i32),
        ink: Color32,
    ) -> Option<TextureId> {
        let key = TileKey {
            formula: formula.clone(),
            em: extent.em.to_bits(),
            ink,
            tile,
        };
        if let Some(tile) = self.tiles.get_mut(&key) {
            tile.used = self.pass;
            return Some(tile.texture.id());
        }
        let sketch = Sketch {
            key,
            typeset: typeset.clone(),
            extent: *extent,
        };
        // What the thread has begun, no frame begins again.
        if self.spent >= BUDGET || self.awaited.contains(&sketch.key) {
            self.lacking.push(sketch);
            return None;
        }
        let begin = Instant::now();
        let texture = match sketch.draw(Some(begin + (BUDGET - self.spent))) {
            Err(Undrawn::Late) => {
                self.lacking.push(sketch);
                None
            }
            image => self.place(ctx, sketch.key, image.ok()),
        };
        self.spent += begin.elapsed();
        texture
    }

    /// Keeps a tile that was drawn, or refuses the formula that could not be.
    fn place(
        &mut self,
        ctx: &egui::Context,
        key: TileKey,
        image: Option<ColorImage>,
    ) -> Option<TextureId> {
        let Some(image) = image else {
            self.refuse(ctx, &key.formula);
            return None;
        };
        if self.pixels >= MOST_PIXELS {
            let last = self.pass.saturating_sub(1);
            self.tiles.retain(|_, tile| tile.used >= last);
            self.pixels = self.tiles.values().map(Tile::pixels).sum();
        }
        let texture = ctx.load_texture("mathematics", image, TextureOptions::LINEAR);
        let id = texture.id();
        let tile = Tile {
            texture,
            used: self.pass,
        };
        self.pixels += tile.pixels();
        if let Some(before) = self.tiles.insert(key, tile) {
            self.pixels -= before.pixels();
        }
        Some(id)
    }
}

#[cfg(test)]
impl Store {
    /// How many formulas and tiles are kept.
    pub(super) fn kept(&self) -> (usize, usize) {
        (self.entries.len(), self.tiles.len())
    }

    /// What is asked of the thread and not yet back.
    pub(super) fn waiting(&self) -> usize {
        let work = lock(&self.work);
        let drawing = work.sketches.len() + work.drawn.len() + usize::from(work.in_hand.is_some());
        self.waiting + self.lacking.len() + drawing
    }

    /// The bytes counted for what draws the formulas, those it really holds, and those of what waits
    /// for the next frame.
    pub(super) fn bytes(&self) -> (usize, usize, usize) {
        let weight = |entry: &Entry| match &entry.list {
            List::Here(typeset) => typeset.weight(),
            _ => 0,
        };
        let here = self.entries.values().map(weight).sum();
        let laid = &lock(&self.work).laid;
        let lists = laid
            .iter()
            .filter_map(|(_, laid)| laid.as_ref().ok()?.list.as_ref());
        (self.bytes, here, lists.map(|list| list.weight()).sum())
    }

    /// Whether the thread has some to do, or is about to end.
    pub(super) fn at_work(&self) -> bool {
        lock(&self.work).running
    }

    /// What this frame spent so far.
    pub(super) fn spent(&self) -> Duration {
        self.spent
    }

    /// Puts `typeset` in the place of what RaTeX gave.
    pub(super) fn swap(&mut self, key: &Key, typeset: Typeset) {
        self.keep(key, Ok(typeset.into()));
    }
}

impl Tile {
    fn pixels(&self) -> usize {
        let [width, height] = self.texture.size();
        width * height
    }
}

/// What the thread does: the tiles in sight, then the formulas, until none is left.
fn work_through(shared: &Mutex<Work>, ctx: &egui::Context) {
    let begin = Instant::now();
    let mut next = NEWS;
    loop {
        let mut work = lock(shared);
        if begin.elapsed() > next {
            next = begin.elapsed() * 2;
            work.news = true;
            ctx.request_repaint();
        }
        if let Some(sketch) = work.sketches.pop_front() {
            work.in_hand = Some(sketch.key.clone());
            drop(work);
            let image = sketch.draw(None).ok();
            let mut work = lock(shared);
            work.in_hand = None;
            work.drawn.push_back((sketch.key, image));
            // All that a frame lacks shows at once.
            if work.sketches.is_empty() {
                ctx.request_repaint();
            }
        } else if let Some(key) = work.queue.pop_front() {
            drop(work);
            let mut laid = typeset(&key.1).map(Laid::from);
            let mut work = lock(shared);
            if let Ok(laid) = &mut laid {
                // No frame may come for long: what draws it can be made again.
                if work.held >= MOST_BYTES {
                    laid.list = None;
                }
                work.held += laid.held();
            }
            work.laid.push((key, laid));
        } else {
            work.news = true;
            // Before it says that it is done: no frame is asked for after that.
            ctx.request_repaint();
            work.running = false;
            return;
        }
    }
}

impl egui::Plugin for Store {
    fn debug_name(&self) -> &'static str {
        "Mathematics"
    }

    /// Formulas come between two frames, never between the passes of one: the timeline has a second
    /// pass to put the line read back where it was, and none after that.
    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().current_pass_index() == 0 {
            self.spent = Duration::ZERO;
            self.collect(ui.ctx());
        }
    }

    /// What is copied leaves the formulas' room behind, and what no thread on screen holds any more
    /// goes. The plugins that copy a selection end their pass before this one, made after them.
    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        // "Select All" takes the formulas as they were written: it has nothing of their room.
        let cleanup = ui.ctx().plugin_opt::<CopyCleanup>();
        if cleanup.is_none_or(|cleanup| !cleanup.lock().select_all) {
            ui.output_mut(|output| {
                for command in &mut output.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        *text = without_joiners(text);
                    }
                }
            });
        }
        let shown = std::mem::take(&mut self.shown);
        if shown != self.before {
            self.keep_formulas(|(owner, _), _| shown.contains(owner));
            self.tiles.retain(|key, _| shown.contains(&key.formula.0));
            self.pixels = self.tiles.values().map(Tile::pixels).sum();
            self.lacking
                .retain(|sketch| shown.contains(&sketch.key.formula.0));
            self.before = shown;
        }
        self.ask_tiles(ui.ctx());
        let pass = self.pass;
        // What this pass did not show leaves its room, in the next frames, to who lacked some.
        let full = std::mem::take(&mut self.full);
        let crowded = std::mem::take(&mut self.crowded);
        let leaves = |entry: &Entry| {
            full && entry.used < pass || crowded && entry.held() > 0 && entry.seen < pass
        };
        if (full || crowded) && self.entries.values().any(leaves) {
            ui.ctx().request_repaint();
        }
        self.settled.retain(|_, settled| settled.used == pass);
        self.pass += 1;
    }
}
