//! One answer being read: a thread asks the server for the sound, plays it (`player`), and says
//! which word is heard. The interface looks at it, and asks it to pause, to move or to stop, without
//! ever waiting for it.
//!
//! Two more threads live as long as a sound is needed: one takes the sound as it is made, the other
//! the time of its words. The sound stays in memory, so that moving in it, or a long pause, asks the
//! server for nothing. All of it stops when the [`Reading`] is dropped.

use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pluto_core::Repaint;
use pluto_core::http::{Cancel, Cut};
use pluto_core::read_aloud::{
    Answer, Block, Call, Catalog, Chunk, Formula, Request, Settings, Speech, Timings, Token,
    formulas, listen, send,
};
use pluto_core::voice::{Failure, Reason};
use pluto_core::wake::Wake;
use zeroize::Zeroizing;

use super::player::{End, Players, Sound, Trouble};

#[cfg(test)]
mod tests;

/// T3's words when the sound does not come to its end, or cannot be played.
const UNPLAYED: &str = "Could not play the generated speech.";

/// What to read, and who makes the sound.
pub(super) struct Plan {
    pub(super) server: Server,
    pub(super) settings: Settings,
    pub(super) blocks: Vec<Block>,
    /// The place shown to start from: a piece, one of its parts, a character of it.
    pub(super) from: Option<(u64, usize, usize)>,
    /// The formulas are put into words of this language.
    pub(super) language: String,
}

/// Where the server is, and the client's token for it.
#[derive(Clone)]
pub(super) struct Server {
    pub(super) address: String,
    pub(super) token: Zeroizing<String>,
}

impl Server {
    pub(super) fn ask(&self, call: &Call, cancel: &Cancel) -> Result<Answer, Failure> {
        send(&self.address, &self.token, call, cancel)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stage {
    /// The sound is being made, or nothing of it was heard yet.
    Making,
    Reading,
    Paused,
}

pub(super) struct Reading {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    wake: Wake,
    repaint: Repaint,
}

struct State {
    stopped: bool,
    paused: bool,
    speed: f64,
    /// A character of the speech to go on from.
    jump: Option<usize>,
    /// Gives up what the server is being asked, when it must answer something else.
    asking: Cancel,
    speech: Option<Arc<Speech>>,
    heard: bool,
    word: Option<Range<usize>>,
    ended: Option<Result<(), Failure>>,
}

/// Why the thread leaves what it was doing.
enum Stop {
    /// It was asked to: to stop, or to go elsewhere.
    Asked,
    Failed(Failure),
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

fn failed(message: impl Into<String>) -> Failure {
    Failure {
        reason: Reason::Failed,
        message: message.into(),
    }
}

impl Reading {
    /// Starts to read. `repaint` is asked for a frame when the stage or the word changes, and at
    /// the end.
    pub(super) fn start(
        plan: Plan,
        players: Players,
        repaint: Repaint,
    ) -> Result<Self, std::io::Error> {
        let state = State {
            stopped: false,
            paused: false,
            speed: plan.settings.speed,
            jump: None,
            asking: Cancel::default(),
            speech: None,
            heard: false,
            word: None,
            ended: None,
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            wake: Wake::new()?,
            repaint,
        });
        let own = shared.clone();
        std::thread::Builder::new()
            .name("read-aloud".into())
            .spawn(move || {
                let ended = read(&own, &plan, &players);
                own.state().ended = Some(ended);
                own.repaint.now();
            })?;
        Ok(Self { shared })
    }

    pub(super) fn stage(&self) -> Stage {
        let state = self.shared.state();
        match (state.paused, state.heard) {
            (true, _) => Stage::Paused,
            (false, true) => Stage::Reading,
            (false, false) => Stage::Making,
        }
    }

    /// The word being heard, in the speech.
    pub(super) fn word(&self) -> Option<(Arc<Speech>, Range<usize>)> {
        let state = self.shared.state();
        Some((state.speech.clone()?, state.word.clone()?))
    }

    /// What is said, once the words of its formulas are known.
    pub(super) fn speech(&self) -> Option<Arc<Speech>> {
        self.shared.state().speech.clone()
    }

    /// Whether it is over, and why when the end is not that of the answer.
    pub(super) fn ended(&self) -> Option<Result<(), Failure>> {
        self.shared.state().ended.clone()
    }

    pub(super) fn pause(&self) {
        self.change(|state| state.paused = true);
    }

    pub(super) fn resume(&self) {
        self.change(|state| state.paused = false);
    }

    pub(super) fn set_speed(&self, speed: f64) {
        self.change(|state| state.speed = speed);
    }

    /// Goes on from the word at `at` in the speech, or shows it and waits there while paused.
    pub(super) fn jump(&self, at: usize) {
        self.change(|state| {
            state.jump = Some(at);
            state.asking.cancel();
        });
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.shared.state());
        self.shared.wake.notify();
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.change(|state| {
            state.stopped = true;
            state.asking.cancel();
        });
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks the server, unless the reading must leave.
    fn ask(&self, server: &Server, call: &Call) -> Result<Answer, Stop> {
        let cancel = Cancel::default();
        let leaving = |state: &State| state.stopped || state.jump.is_some();
        {
            let mut state = self.state();
            if leaving(&state) {
                return Err(Stop::Asked);
            }
            state.asking = cancel.clone();
        }
        let answer = server.ask(call, &cancel);
        if leaving(&self.state()) {
            return Err(Stop::Asked);
        }
        Ok(answer?)
    }

    /// Nothing of the sound is heard for now.
    fn quiet(&self) {
        let mut state = self.state();
        let shown = std::mem::take(&mut state.heard) | state.word.take().is_some();
        drop(state);
        if shown {
            self.repaint.now();
        }
    }

    /// Sleeps while the reading is paused. Whether it must leave.
    fn paused(&self) -> bool {
        loop {
            let state = self.state();
            if state.stopped || state.jump.is_some() {
                return true;
            }
            if !state.paused {
                return false;
            }
            drop(state);
            self.wake.watch(&mut [], None);
        }
    }

    /// The word that was picked to go on from, once the reading is not paused: until then it is
    /// shown, and nothing is asked for it. None to stop.
    fn picked(&self, speech: &Speech) -> Option<usize> {
        let mut picked = None;
        loop {
            let mut state = self.state();
            if state.stopped {
                return None;
            }
            picked = state.jump.take().or(picked);
            let at = picked?;
            if !state.paused {
                return picked;
            }
            state.word = Some(speech.word_at(at));
            drop(state);
            self.repaint.now();
            self.paused();
        }
    }

    /// What the word at `second` is, for the interface. In how many seconds it changes, or none
    /// when this playing must end.
    fn follow(&self, take: &Take, second: Option<f64>, speed: f64) -> Option<f64> {
        let mut state = self.state();
        if state.stopped || state.paused || state.jump.is_some() || state.speed != speed {
            return None;
        }
        let Some(second) = second else {
            return Some(f64::INFINITY);
        };
        let timings = take.timings();
        let rank = timings.at(second);
        let word = rank.and_then(|rank| timings.word(rank));
        let word = word.map(|word| word.text.clone());
        let changes = !state.heard || state.word != word;
        state.heard = true;
        state.word = word;
        drop(state);
        if changes {
            self.repaint.now();
        }
        Some(
            timings
                .next(rank)
                .map_or(f64::INFINITY, |next| next - second),
        )
    }
}

/// Reads all of it, from one request's sound to the next.
fn read(shared: &Arc<Shared>, plan: &Plan, players: &Players) -> Result<(), Failure> {
    if let Some(missing) = players.missing() {
        return Err(failed(install(missing)));
    }
    let words = spoken_formulas(shared, plan);
    let speech = Arc::new(Speech::new(&plan.blocks, |tex, display| {
        let known = words.iter().find(|((t, d), _)| t == tex && *d == display);
        known.and_then(|(_, words)| words.clone())
    }));
    if speech.is_empty() {
        return Err(failed(if plan.settings.skip_code {
            "This answer holds nothing to say: its code is skipped, as Settings → Voice asks."
        } else {
            "This answer holds nothing to say."
        }));
    }
    let mut at = match plan.from {
        None => 0,
        Some((piece, part, at)) => speech
            .said_from(piece, part, at)
            .ok_or_else(|| failed("Nothing is read after this place."))?,
    };
    shared.state().speech = Some(speech.clone());
    let mut catalog = None;
    loop {
        match hear_from(shared, plan, players, &speech, at, &mut catalog) {
            Ok(()) => return Ok(()),
            Err(Stop::Failed(failure)) => return Err(failure),
            Err(Stop::Asked) => {}
        }
        match shared.picked(&speech) {
            Some(picked) => at = picked,
            None => return Ok(()),
        }
    }
}

/// What to do about programs that are not there.
pub(in crate::ui) fn install(missing: &str) -> String {
    format!("Install {missing} on this computer to hear answers.")
}

/// The words of each formula: the server knows how a person says them. Without them, their LaTeX
/// is read.
fn spoken_formulas(shared: &Shared, plan: &Plan) -> Vec<(Formula, Option<String>)> {
    let formulas = formulas(&plan.blocks);
    if formulas.is_empty() {
        return Vec::new();
    }
    let call = Call::Math {
        formulas: formulas.clone(),
        language: plan.language.clone(),
    };
    match shared.ask(&plan.server, &call) {
        Ok(Answer::Words(words)) => formulas.into_iter().zip(words).collect(),
        _ => Vec::new(),
    }
}

fn hear_from(
    shared: &Arc<Shared>,
    plan: &Plan,
    players: &Players,
    speech: &Arc<Speech>,
    at: usize,
    known: &mut Option<Catalog>,
) -> Result<(), Stop> {
    let service = &plan.settings.service;
    let unreadable = || Stop::Failed(failed("The server's answer could not be read."));
    let catalog = match known {
        Some(catalog) => catalog,
        None => {
            shared.quiet();
            match shared.ask(&plan.server, &Call::Catalog(service.clone()))? {
                Answer::Catalog(catalog) => known.insert(catalog),
                _ => return Err(unreadable()),
            }
        }
    };
    if let Some(error) = &catalog.error {
        return Err(failed(error.clone()).into());
    }
    let model = catalog.model(&plan.settings.model);
    for chunk in speech.chunks(at) {
        shared.quiet();
        // One chosen meanwhile holds for the rest.
        let speed = shared.state().speed;
        let request = Request {
            text: speech.text(chunk.text.clone()),
            model: model.to_owned(),
            voice: plan.settings.voice.clone(),
            speed,
            language: plan.settings.language.clone(),
            from: speech.units(chunk.text.start..chunk.from),
        };
        let Answer::Sound(token) =
            shared.ask(&plan.server, &Call::Start(service.clone(), request))?
        else {
            return Err(unreadable());
        };
        // A sound that comes at the speed asked for is not sped up twice.
        let made_at = if catalog.speeds_up(model) { speed } else { 1.0 };
        let take = Held::fetch(&plan.server, token, speech, &chunk, shared)?;
        hear(shared, players, &take.0, speech, &chunk, made_at)?;
    }
    Ok(())
}

/// Plays one sound to its end, through its pauses and the moves inside it.
fn hear(
    shared: &Shared,
    players: &Players,
    take: &Take,
    speech: &Speech,
    chunk: &Chunk,
    made_at: f64,
) -> Result<(), Stop> {
    let mut second = 0.0;
    loop {
        if shared.paused() {
            let mut state = shared.state();
            let jump = state.jump.filter(|_| !state.stopped).ok_or(Stop::Asked)?;
            // In this sound, if its word was timed. Else another is made, from that word.
            let inside = (chunk.from..chunk.text.end).contains(&jump);
            let start = take.timings().start_of(jump, speech);
            second = start.filter(|_| inside).ok_or(Stop::Asked)?;
            state.jump = None;
            state.word = Some(speech.word_at(jump));
            drop(state);
            shared.repaint.now();
            continue;
        }
        let speed = shared.state().speed;
        let mut follow = |second| shared.follow(take, second, speed);
        let rate = speed / made_at;
        match players.play(&take.sound, second, rate, &shared.wake, &mut follow) {
            Ok(End::Left(left)) => second = left,
            Ok(End::Heard) => {
                return match *take.cut.lock().unwrap_or_else(PoisonError::into_inner) {
                    // What came was heard; the rest never came.
                    Some(_) => Err(failed(UNPLAYED).into()),
                    None => Ok(()),
                };
            }
            Err(Trouble::Missing(programs)) => return Err(failed(install(programs)).into()),
            Err(Trouble::Failed(words)) if words.is_empty() => return Err(failed(UNPLAYED).into()),
            Err(Trouble::Failed(words)) => {
                return Err(failed(format!("{UNPLAYED} {words}")).into());
            }
        }
    }
}

/// The sound of one request as it comes, and the time of its words.
struct Take {
    sound: Sound,
    timings: Mutex<Timings>,
    /// Why the sound stopped before its end.
    cut: Mutex<Option<Cut>>,
    listening: Cancel,
    timing: Cancel,
}

impl Take {
    fn timings(&self) -> MutexGuard<'_, Timings> {
        self.timings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Stops asking for the sound once nobody plays it.
struct Held(Arc<Take>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.listening.cancel();
        self.0.timing.cancel();
    }
}

impl Held {
    fn fetch(
        server: &Server,
        token: Token,
        speech: &Arc<Speech>,
        chunk: &Chunk,
        shared: &Arc<Shared>,
    ) -> Result<Self, Failure> {
        let take = Arc::new(Take {
            sound: Sound::default(),
            timings: Mutex::default(),
            cut: Mutex::default(),
            listening: Cancel::default(),
            timing: Cancel::default(),
        });
        let held = Self(take.clone());
        let spawn = |name: &str, work: Box<dyn FnOnce() + Send>| {
            let thread = std::thread::Builder::new().name(name.into());
            let spawned = thread.spawn(work);
            spawned.map_err(|error| failed(format!("{UNPLAYED} {error}")))
        };
        let (address, sound) = (server.address.clone(), token.clone());
        let (own, woken) = (take.clone(), shared.clone());
        let listener = move || {
            let ended = listen(&address, &sound, &own.listening, &mut |piece| {
                let more = own.sound.add(piece);
                woken.wake.notify();
                more
            });
            *own.cut.lock().unwrap_or_else(PoisonError::into_inner) = ended.err();
            own.sound.end();
            woken.wake.notify();
        };
        spawn("read-aloud-sound", Box::new(listener))?;
        let (server, speech, text) = (server.clone(), speech.clone(), chunk.text.clone());
        let woken = shared.clone();
        let timer = move || {
            follow_words(&server, &token, &take, &speech, &text, &woken.wake);
        };
        spawn("read-aloud-words", Box::new(timer))?;
        Ok(held)
    }
}

/// Asks for the time of the words until the server has said all of them. The sound is heard
/// without them: a failure is told to nobody.
fn follow_words(
    server: &Server,
    token: &Token,
    take: &Take,
    speech: &Speech,
    text: &Range<usize>,
    wake: &Wake,
) {
    /// The server waits by itself until it has something to say. One that does not is not asked
    /// over and over.
    const LEAST: Duration = Duration::from_secs(1);
    while !take.timing.cancelled() {
        let asked = Instant::now();
        let after = take.timings().listed();
        let sound = token.clone();
        let call = Call::Timings { sound, after };
        let Ok(Answer::Timings(report)) = server.ask(&call, &take.timing) else {
            return;
        };
        let done = report.done;
        let mut timings = take.timings();
        timings.add(&report, speech, text.clone());
        let more = timings.listed() > after;
        drop(timings);
        wake.notify();
        if done {
            return;
        }
        if !more {
            std::thread::sleep(LEAST.saturating_sub(asked.elapsed()));
        }
    }
}
