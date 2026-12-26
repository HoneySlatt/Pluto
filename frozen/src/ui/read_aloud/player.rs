//! Plays an MP3 through programs of the system: `ffmpeg` turns it into samples at the speed wished,
//! and `pw-play`, PipeWire's own, or else `ffmpeg` on PulseAudio, gives them to the speakers. No
//! sound library is linked for it.
//!
//! The samples pass through here, so that the second being heard is known: what the output took,
//! less what it has not played yet. Pausing, moving and changing the speed all stop the programs
//! and start them again from that second, which takes about a tenth of one: nothing runs while
//! nothing is heard, and stopping is immediate. The programs live no longer than the thread that
//! runs them.

use std::io::{ErrorKind, PipeReader, Read, Write};
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pluto_core::read_aloud::{Frame, start_at};
use pluto_core::wake::{Wake, awaited};

use crate::ui::voice::{die_with_this_thread, program};

#[cfg(test)]
mod tests;

/// The most kept of one sound: over an hour at 128 kbit/s, when a request makes half of one.
const LARGEST: usize = 64 * 1024 * 1024;
/// The samples kept here, between the two programs.
const ROOM: usize = 32 * 1024;
/// The most kept of what a program has to say.
const COMPLAINT: usize = 4096;
/// Between two looks at the clock for a word that is about to be said.
const MOMENT: Duration = Duration::from_millis(10);

/// The programs that play here.
#[derive(Clone)]
pub(super) struct Players {
    /// What reads an MP3 and writes 16-bit samples on one channel, from a second of it and at a
    /// speed.
    pub(super) decoder: Arc<dyn Fn(f64, f64) -> Option<Command> + Send + Sync>,
    /// What plays those samples, the best first.
    pub(super) outputs: Arc<dyn Fn() -> Vec<Output> + Send + Sync>,
    /// Samples a second.
    pub(super) rate: usize,
    /// How long a program may do nothing of what it was given.
    pub(super) patience: Duration,
}

pub(super) struct Output {
    pub(super) command: Command,
    /// How much it may have taken and not played yet, in seconds.
    pub(super) ahead: f64,
}

/// Why nothing is heard.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Trouble {
    /// This program, or one of these, must be installed.
    Missing(&'static str),
    /// In a program's own words, when it has any.
    Failed(String),
}

/// An MP3 as it comes.
#[derive(Default)]
pub(super) struct Sound(Mutex<Got>);

#[derive(Default)]
struct Got {
    mp3: Vec<u8>,
    ended: bool,
}

impl Sound {
    fn got(&self) -> MutexGuard<'_, Got> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds what came. Whether it takes more.
    pub(super) fn add(&self, piece: &[u8]) -> bool {
        let mut got = self.got();
        let room = LARGEST - got.mp3.len();
        got.mp3.extend_from_slice(&piece[..piece.len().min(room)]);
        piece.len() <= room
    }

    /// No more will come.
    pub(super) fn end(&self) {
        self.got().ended = true;
    }

    /// Where to start decoding for this second, or whether it will never come.
    fn start_at(&self, seconds: f64) -> Result<Frame, bool> {
        let got = self.got();
        // From its start, whatever it is made of: the decoder is the judge of that.
        let start = match seconds > 0.0 {
            true => start_at(&got.mp3, seconds),
            false => (!got.mp3.is_empty()).then(Frame::default),
        };
        start.ok_or(got.ended)
    }

    /// Shows what came from `byte` on to `take`, which says how much of it it took. Where that
    /// leads, and whether it is the end of all.
    fn give(&self, byte: usize, take: impl FnOnce(&[u8]) -> usize) -> (usize, bool) {
        let got = self.got();
        let rest = got.mp3.get(byte..).unwrap_or_default();
        let byte = byte + if rest.is_empty() { 0 } else { take(rest) };
        (byte, got.ended && byte >= got.mp3.len())
    }

    fn came_after(&self, byte: usize) -> bool {
        self.got().mp3.len() > byte
    }
}

/// How a playing ended.
#[derive(Debug, PartialEq)]
pub(super) enum End {
    /// The last sample was heard.
    Heard,
    /// It was asked to stop, at this second.
    Left(f64),
}

impl Players {
    /// Plays `sound` from `seconds` at `speed`, until its last sample is heard or `follow` wants no
    /// more. `follow` is told the second being heard, or none before the first sample, each time
    /// this thread wakes. It answers in how many seconds of the sound it has something to do, or
    /// none to leave. `wake` is notified when more of the sound came, or for `follow`.
    pub(super) fn play(
        &self,
        sound: &Sound,
        seconds: f64,
        speed: f64,
        wake: &Wake,
        follow: &mut dyn FnMut(Option<f64>) -> Option<f64>,
    ) -> Result<End, Trouble> {
        let start = loop {
            if follow(None).is_none() {
                return Ok(End::Left(seconds));
            }
            match sound.start_at(seconds) {
                Ok(start) => break start,
                Err(true) => return Ok(End::Heard),
                Err(false) => wake.watch(&mut [], None),
            };
        };
        let mut trouble = Trouble::Missing("pw-play (PipeWire) or ffmpeg");
        for output in (self.outputs)() {
            let decoder = (self.decoder)(seconds - start.seconds, speed);
            let decoder = decoder.ok_or(Trouble::Missing("ffmpeg"))?;
            let playing = Playing::start(self, decoder, output, start.byte);
            let mut playing = playing.map_err(|error| Trouble::Failed(error.to_string()))?;
            match playing.run(sound, seconds, speed, wake, follow) {
                Ok(end) => return Ok(end),
                // Another may do better than one of which nothing was heard.
                Err(Fault::Output(words)) if playing.unheard() => trouble = Trouble::Failed(words),
                Err(Fault::Output(words) | Fault::Decoder(words)) => {
                    return Err(Trouble::Failed(words));
                }
            }
        }
        Err(trouble)
    }

    /// What must be installed for anything to be heard.
    pub(super) fn missing(&self) -> Option<&'static str> {
        if (self.decoder)(0.0, 1.0).is_none() {
            return Some("ffmpeg");
        }
        (self.outputs)()
            .is_empty()
            .then_some("pw-play (PipeWire) or ffmpeg")
    }
}

/// Which program failed, and its words.
enum Fault {
    Decoder(String),
    Output(String),
}

/// A program that ends with this.
struct Running {
    child: Child,
    /// Its warnings and errors, read as they come: a program waits when this pipe is full.
    words: Option<ChildStderr>,
    said: Vec<u8>,
}

impl Running {
    fn start(command: &mut Command) -> std::io::Result<Self> {
        command.stderr(Stdio::piped());
        die_with_this_thread(command);
        let mut running = Self {
            child: command.spawn()?,
            words: None,
            said: Vec::new(),
        };
        running.words = running.child.stderr.take();
        if let Some(words) = &running.words {
            never_wait(words)?;
        }
        Ok(running)
    }

    fn overhear(&mut self) {
        let mut more = [0; COMPLAINT];
        while let Some(words) = &mut self.words {
            match now(words.read(&mut more)) {
                Now::Done(read) if read > 0 => {
                    self.said.extend_from_slice(&more[..read]);
                    let old = self.said.len().saturating_sub(COMPLAINT);
                    self.said.drain(..old);
                }
                Now::Later => return,
                _ => self.words = None,
            }
        }
    }

    fn last_words(&mut self) -> String {
        self.overhear();
        let words = String::from_utf8_lossy(&self.said);
        let last = words.lines().map(str::trim).rfind(|line| !line.is_empty());
        last.unwrap_or_default().to_owned()
    }

    /// How it ended, if it did.
    fn ended(&mut self) -> Option<bool> {
        let status = self.child.try_wait().ok().flatten()?;
        Some(status.success())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What a read or a write that does not wait gave.
enum Now {
    /// How many bytes; none at the end.
    Done(usize),
    Later,
    Broken,
}

fn now(result: std::io::Result<usize>) -> Now {
    match result {
        Ok(bytes) => Now::Done(bytes),
        // An interruption comes again at the next look.
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
            Now::Later
        }
        Err(_) => Now::Broken,
    }
}

/// Has the reads and the writes on this end of a pipe return at once.
fn never_wait(pipe: &impl AsRawFd) -> std::io::Result<()> {
    let pipe = pipe.as_raw_fd();
    // SAFETY: `fcntl` with these commands takes and gives integers alone, and touches no memory of
    // ours. The descriptor is open, borrowed from its owner for the call; its flags are not those
    // of the program, which has the other end.
    let done = unsafe {
        let flags = libc::fcntl(pipe, libc::F_GETFL);
        flags >= 0 && libc::fcntl(pipe, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0
    };
    if done {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// The bytes written to a pipe and not read.
fn unread(pipe: &impl AsRawFd) -> usize {
    let mut unread: libc::c_int = 0;
    // SAFETY: `FIONREAD` writes one `int` where the pointer says, which is `unread`, alive for the
    // call; the descriptor is open, borrowed from its owner.
    let known = unsafe { libc::ioctl(pipe.as_raw_fd(), libc::FIONREAD, &raw mut unread) };
    if known == 0 { unread as usize } else { 0 }
}

/// The two programs at work, and what is between them.
struct Playing {
    decoder: Running,
    /// Closed once the whole sound was given, or when the decoder reads no more.
    mp3: Option<ChildStdin>,
    /// The next byte of the sound for the decoder, and whether that is its end.
    fed: (usize, bool),
    decoded: Option<ChildStdout>,
    /// Decoded, and not given yet.
    samples: Vec<u8>,
    output: Running,
    /// Closed once the last sample was given.
    speaker: Option<std::io::PipeWriter>,
    /// The output's own end: it tells what is left to take, even once the other is closed.
    waiting: PipeReader,
    given: usize,
    taken: usize,
    clock: Option<Clock>,
    /// The most that can have been heard, in seconds of samples, and when that was so: what the
    /// output was given, at the pace of a sound card. The clock above believes the output, which may
    /// take samples and never play them.
    most: (f64, Instant),
    /// When each last did something, or had nothing to do.
    decoder_worked: Instant,
    output_worked: Instant,
    patience: Duration,
    ahead: f64,
    /// Bytes of samples a second.
    pace: f64,
}

/// How much was heard at an instant, in seconds of samples.
struct Clock {
    at: Instant,
    heard: f64,
}

impl Playing {
    fn start(
        players: &Players,
        mut decoder: Command,
        mut output: Output,
        byte: usize,
    ) -> std::io::Result<Self> {
        decoder.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut decoder = Running::start(&mut decoder)?;
        let (mp3, decoded) = (decoder.child.stdin.take(), decoder.child.stdout.take());
        mp3.as_ref().map_or(Ok(()), never_wait)?;
        decoded.as_ref().map_or(Ok(()), never_wait)?;
        let (waiting, speaker) = std::io::pipe()?;
        never_wait(&speaker)?;
        output.command.stdin(waiting.try_clone()?);
        output.command.stdout(Stdio::null());
        let now = Instant::now();
        Ok(Self {
            decoder,
            mp3,
            fed: (byte, false),
            decoded,
            samples: Vec::with_capacity(ROOM),
            output: Running::start(&mut output.command)?,
            speaker: Some(speaker),
            waiting,
            given: 0,
            taken: 0,
            clock: None,
            most: (0.0, now),
            decoder_worked: now,
            output_worked: now,
            patience: players.patience,
            ahead: output.ahead,
            pace: (players.rate * 2) as f64,
        })
    }

    fn run(
        &mut self,
        sound: &Sound,
        seconds: f64,
        speed: f64,
        wake: &Wake,
        follow: &mut dyn FnMut(Option<f64>) -> Option<f64>,
    ) -> Result<End, Fault> {
        loop {
            self.feed(sound);
            self.pass_on();
            let heard = self.heard();
            let second = heard.map(|heard| seconds + heard * speed);
            let Some(next) = follow(second) else {
                return Ok(End::Left(second.unwrap_or(seconds)));
            };
            if self.ended()? {
                return Ok(End::Heard);
            }
            // Nothing wakes this thread when the output takes its first sample.
            let starts = heard.is_none() && self.given > 0;
            let heard = heard.unwrap_or_default();
            // What was given and is still to be heard.
            let held = (self.length() - heard).max(0.0);
            let Some(patience) = self.patience_left()? else {
                // It took all of it long ago, and does not end by itself.
                return Ok(End::Heard);
            };
            let mut wait = patience.as_secs_f64();
            if starts || self.output.words.is_none() {
                // Nor for its end, which comes once it says no more.
                wait = 0.0;
            }
            // Past it, more samples will wake this thread before the word does.
            if next / speed <= held {
                wait = wait.min(next / speed);
            }
            if !self.samples.is_empty() {
                // The output's pipe is full: half of it leaves the programs the time to go on.
                wait = wait.min(held / 2.0);
            }
            let wait = Duration::try_from_secs_f64(wait).unwrap_or(self.patience);
            self.rest(sound, wake, wait.max(MOMENT));
        }
    }

    fn feed(&mut self, sound: &Sound) {
        let Some(mp3) = &mut self.mp3 else {
            return;
        };
        if unread(mp3) == 0 {
            // It had nothing to do, for longer than the last look at it says.
            self.decoder_worked = Instant::now();
        }
        let mut broken = false;
        self.fed = sound.give(self.fed.0, |bytes| match now(mp3.write(bytes)) {
            Now::Done(taken) => taken,
            Now::Later => 0,
            Now::Broken => {
                broken = true;
                0
            }
        });
        if broken || self.fed.1 {
            self.mp3 = None;
        }
    }

    /// Takes the samples that are ready, and gives the output what it has room for.
    fn pass_on(&mut self) {
        self.decoder.overhear();
        self.output.overhear();
        let start = self.samples.len();
        self.samples.resize(ROOM, 0);
        let mut filled = start;
        while let Some(decoded) = &mut self.decoded
            && filled < ROOM
        {
            match now(decoded.read(&mut self.samples[filled..])) {
                Now::Done(read) if read > 0 => filled += read,
                Now::Later => break,
                _ => self.decoded = None,
            }
        }
        self.samples.truncate(filled);
        let has_work = self.mp3.as_ref().is_none_or(|mp3| unread(mp3) > 0);
        if filled > start || !self.samples.is_empty() || !has_work {
            self.decoder_worked = Instant::now();
        }
        // The instant first: what goes by between the two is counted twice rather than lost.
        let at = Instant::now();
        self.most = (self.most_heard(), at);
        if !self.samples.is_empty() && unread(&self.waiting) == 0 {
            // As for the decoder: it is not late with what it is only given now.
            self.output_worked = at;
        }
        let mut given = 0;
        while let Some(speaker) = &mut self.speaker
            && given < filled
        {
            match now(speaker.write(&self.samples[given..])) {
                Now::Done(more) => given += more,
                Now::Later => break,
                Now::Broken => self.speaker = None,
            }
        }
        self.samples.drain(..given);
        self.given += given;
        if self.decoded.is_none() && self.samples.is_empty() {
            self.speaker = None;
        }
    }

    /// How much is heard now. None until the output takes its first samples.
    fn heard(&mut self) -> Option<f64> {
        let waiting = unread(&self.waiting);
        let taken = self.given.saturating_sub(waiting);
        let now = Instant::now();
        // Nothing is asked of one that waits for more.
        if taken > self.taken || waiting == 0 && self.speaker.is_some() {
            self.output_worked = now;
        }
        self.taken = self.taken.max(taken);
        if self.taken == 0 {
            return None;
        }
        // The first samples are not heard at once.
        let start = -self.ahead / 2.0;
        let clock = self.clock.get_or_insert(Clock {
            at: now,
            heard: start,
        });
        let heard = clock.heard + (now - clock.at).as_secs_f64();
        // This clock is not the sound card's: what the output took is the judge.
        let taken = self.taken as f64 / self.pace;
        let true_one = heard.clamp(taken - self.ahead, taken);
        if true_one != heard {
            *clock = Clock {
                at: now,
                heard: true_one,
            };
        }
        Some(true_one.max(0.0))
    }

    /// The seconds of samples given so far.
    fn length(&self) -> f64 {
        self.given as f64 / self.pace
    }

    fn most_heard(&self) -> f64 {
        let (most, at) = self.most;
        (most + at.elapsed().as_secs_f64()).min(self.length())
    }

    /// Whether what the output took, or the time it had, is no more than what it may hold and not
    /// play.
    fn unheard(&self) -> bool {
        let taken = self.taken as f64 / self.pace;
        taken.min(self.most_heard()) <= self.ahead
    }

    /// How long before the last sample given can have been heard. None once it can: an output may
    /// end with what it holds, and its clock is not this one.
    fn due(&self) -> Option<Duration> {
        let left = self.length() * 0.99 - self.ahead - self.most_heard();
        (left > 0.0).then(|| Duration::from_secs_f64(left))
    }

    /// Whether the last sample was heard, or a program gave up before that.
    fn ended(&mut self) -> Result<bool, Fault> {
        let Some(well) = self.output.ended() else {
            return Ok(false);
        };
        // All that was decoded was given: was that the whole sound?
        let whole = self.fed.1 && self.decoder.ended() != Some(false);
        if self.speaker.is_none() && !whole {
            return Err(Fault::Decoder(self.decoder.last_words()));
        }
        // What an output says of itself is not enough: its samples may still be in the pipe, or
        // were taken faster than they can be played.
        let played = well && unread(&self.waiting) == 0 && self.due().is_none();
        if self.speaker.is_some() || self.given > 0 && !played {
            return Err(Fault::Output(self.output.last_words()));
        }
        Ok(true)
    }

    /// How long a program that has work may still do nothing, or none for an output that has
    /// nothing left to take nor to play.
    fn patience_left(&mut self) -> Result<Option<Duration>, Fault> {
        let left = |worked: Instant| self.patience.checked_sub(worked.elapsed());
        let output = left(self.output_worked);
        let decoder = match self.decoded {
            Some(_) => left(self.decoder_worked),
            None => Some(self.patience),
        };
        match (decoder, output) {
            (Some(decoder), Some(output)) => Ok(Some(decoder.min(output))),
            (None, _) => Err(Fault::Decoder(self.decoder.last_words())),
            (_, None) if self.speaker.is_none() && unread(&self.waiting) == 0 => Ok(self.due()),
            (_, None) => Err(Fault::Output(self.output.last_words())),
        }
    }

    /// Sleeps until there is something to do, or for `wait`.
    fn rest(&self, sound: &Sound, wake: &Wake, wait: Duration) {
        let mut pipes = Vec::with_capacity(4);
        if let Some(mp3) = &self.mp3
            && sound.came_after(self.fed.0)
        {
            pipes.push(awaited(mp3, libc::POLLOUT));
        }
        if let Some(decoded) = &self.decoded
            && self.samples.len() < ROOM
        {
            pipes.push(awaited(decoded, libc::POLLIN));
        }
        let words = [&self.decoder.words, &self.output.words];
        pipes.extend(
            words
                .into_iter()
                .flatten()
                .map(|words| awaited(words, libc::POLLIN)),
        );
        if !wake.watch(&mut pipes, Some(wait)) {
            // The system refuses to watch: a short sleep in its place.
            std::thread::sleep(wait.min(MOMENT));
        }
    }
}

/// The programs of this system. None in the tests, which give their own: no test may be heard on
/// the machine it runs on.
pub(super) fn system() -> Players {
    /// Samples a second, and what the arguments call it.
    const RATE: (usize, &str) = (48_000, "48000");
    const QUIET: [&str; 4] = ["-hide_banner", "-loglevel", "error", "-nostats"];
    // It starts with the first frame that comes, and not once it has half a second of them.
    const AT_ONCE: [&str; 4] = ["-probesize", "32", "-analyzeduration", "0"];
    let decoder = |skipped: f64, speed: f64| {
        let filter = filter(skipped, speed);
        let from = ["-f", "mp3", "-i", "pipe:0", "-af", &filter];
        let to = ["-ac", "1", "-ar", RATE.1, "-f", "s16le", "pipe:1"];
        program("ffmpeg", &[&QUIET[..], &AT_ONCE, &from, &to].concat())
    };
    let outputs = || {
        // An older `pw-play` has no `--raw`: it ends at once, and `ffmpeg` is tried.
        let pipewire = [
            "--raw",
            "--rate",
            RATE.1,
            "--channels",
            "1",
            "--format",
            "s16",
            "--latency",
            "40ms",
            "-",
        ];
        let from = ["-f", "s16le", "-ar", RATE.1, "-ac", "1", "-i", "pipe:0"];
        let to = ["-f", "pulse", "-buffer_duration", "100", "-name", "Pluto"];
        let pulse = [&QUIET[..], &AT_ONCE, &from, &to, &["Read aloud"]].concat();
        let found = [
            (program("pw-play", &pipewire), 0.15),
            (program("ffmpeg", &pulse), 0.6),
        ];
        let found = found.into_iter();
        found
            .filter_map(|(command, ahead)| {
                Some(Output {
                    command: command?,
                    ahead,
                })
            })
            .collect()
    };
    Players {
        decoder: if cfg!(test) {
            Arc::new(|_, _| None)
        } else {
            Arc::new(decoder)
        },
        outputs: if cfg!(test) {
            Arc::new(Vec::new)
        } else {
            Arc::new(outputs)
        },
        rate: RATE.0,
        patience: Duration::from_secs(5),
    }
}

/// What `ffmpeg` does to the samples: the first ones are passed over, and the rest is said faster
/// or slower in the same voice.
fn filter(skipped: f64, speed: f64) -> String {
    let skip = format!("atrim=start={skipped:.4},asetpts=PTS-STARTPTS");
    if (speed - 1.0).abs() < 0.005 {
        return skip;
    }
    if speed >= 0.5 {
        return format!("{skip},atempo={speed:.4}");
    }
    // The least it does at once.
    let half = speed.sqrt();
    format!("{skip},atempo={half:.4},atempo={half:.4}")
}
