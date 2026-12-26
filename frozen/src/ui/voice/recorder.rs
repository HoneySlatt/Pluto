//! Records the microphone through a program of the system: `pw-record`, PipeWire's own, or else
//! `ffmpeg` on PulseAudio. No sound library is linked for a button that few press.
//!
//! The program runs only while its [`Recording`] lives. It is killed when that is dropped, at the
//! longest length, when it goes silent, and by the kernel when the client dies. The sound stays in
//! memory.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStderr, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pluto_core::Repaint;
use pluto_core::voice::{LONGEST, SAMPLE_RATE};

/// What records here.
#[derive(Clone)]
pub(super) struct Recorders {
    /// The programs that can, the best first.
    pub(super) programs: Arc<dyn Fn() -> Vec<Command>>,
    pub(super) limits: Limits,
}

/// How long a recorder is trusted, by the clock: its samples do not tell how long the microphone
/// was open when they come slowly, or no more.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    /// Without a sample. A recorder waits for a missing microphone without an error, and one that
    /// hangs never ends by itself.
    pub(super) silence: Duration,
    /// From the first sample.
    pub(super) length: Duration,
}

/// The sound between two levels: a twentieth of a second.
const CHUNK: usize = SAMPLE_RATE * 2 / 20;
/// The time one covers.
pub(super) const TICK: Duration = Duration::from_millis(50);
/// The levels kept for the display.
pub(super) const LEVELS: usize = 24;
/// The most kept of what a recorder has to say.
const COMPLAINT: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Trouble {
    /// None of the programs is installed.
    NoRecorder,
    NoMicrophone,
    /// In the recorder's own words.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Progress {
    /// No sound yet.
    Starting,
    Listening,
    /// The longest recording.
    Full,
    /// The microphone, or its program, stopped or went silent. What was heard before is there.
    Cut,
    Failed(Trouble),
}

/// What was recorded.
pub(super) struct Take {
    pub(super) sound: Vec<u8>,
    /// Not one sample was other than zero: the microphone is muted.
    pub(super) mute: bool,
}

pub(super) struct Recording {
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    sound: Vec<u8>,
    heard: bool,
    /// From 0 to 1, the oldest first.
    levels: VecDeque<f32>,
    child: Option<Child>,
    /// Nobody wants more of it.
    stopped: bool,
    /// Why no more comes.
    ended: Option<Progress>,
}

impl Recording {
    /// Starts the first program that gives sound. `repaint` is asked for a frame when the first
    /// sound comes, and at the end.
    pub(super) fn start(recorders: &Recorders, repaint: Repaint) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let (programs, limits) = ((recorders.programs)(), recorders.limits);
        let spawned = std::thread::Builder::new()
            .name("dictation".into())
            .spawn(move || {
                record(&shared, programs, limits, &repaint);
                repaint.now();
            });
        if let Err(error) = spawned {
            lock(&state).ended = Some(Progress::Failed(Trouble::Failed(error.to_string())));
        }
        Self { state }
    }

    pub(super) fn progress(&self) -> Progress {
        let state = lock(&self.state);
        match &state.ended {
            Some(ended) => ended.clone(),
            None if state.sound.is_empty() => Progress::Starting,
            None => Progress::Listening,
        }
    }

    /// The last levels heard, the newest last.
    pub(super) fn levels(&self) -> [f32; LEVELS] {
        let state = lock(&self.state);
        let mut levels = [0.0; LEVELS];
        let first = LEVELS - state.levels.len();
        for (level, heard) in levels[first..].iter_mut().zip(&state.levels) {
            *level = *heard;
        }
        levels
    }

    /// How much was recorded.
    pub(super) fn length(&self) -> Duration {
        let samples = lock(&self.state).sound.len() / 2;
        Duration::from_millis((samples * 1000 / SAMPLE_RATE) as u64)
    }

    /// Stops, and hands over what was heard.
    pub(super) fn finish(self) -> Take {
        self.stop();
        let mut state = lock(&self.state);
        Take {
            sound: std::mem::take(&mut state.sound),
            mute: !state.heard,
        }
    }

    fn stop(&self) {
        let mut state = lock(&self.state);
        state.stopped = true;
        // Its thread waits for the end of the process.
        if let Some(child) = &mut state.child {
            let _ = child.kill();
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Records with the first program that gives sound, until it is stopped or ends.
fn record(state: &Mutex<State>, programs: Vec<Command>, limits: Limits, repaint: &Repaint) {
    let mut ended = Progress::Failed(Trouble::NoRecorder);
    for program in programs {
        ended = listen(state, program, limits, repaint);
        // Another program may do better than one that failed, unless nobody listens any more.
        let failed = matches!(ended, Progress::Failed(Trouble::Failed(_)));
        if !failed || lock(state).stopped {
            break;
        }
    }
    lock(state).ended = Some(ended);
}

/// Runs `program` until it is stopped or ends: how it did.
fn listen(
    state: &Mutex<State>,
    mut program: Command,
    limits: Limits,
    repaint: &Repaint,
) -> Progress {
    program
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    die_with_this_thread(&mut program);
    let name = program.get_program().to_string_lossy().into_owned();
    let mut child = match program.spawn() {
        Ok(child) => child,
        Err(error) => return Progress::Failed(Trouble::Failed(format!("{name}: {error}"))),
    };
    let mut pipes = Pipes {
        sound: child.stdout.take(),
        words: child.stderr.take(),
        said: Vec::new(),
    };
    {
        let mut state = lock(state);
        if state.stopped {
            let _ = child.kill();
        }
        state.child = Some(child);
    }
    let ended = hear(state, &mut pipes, limits, repaint);
    // Its sound is over: nothing else is wanted of it.
    let child = lock(state).child.take();
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
    ended.unwrap_or_else(|| {
        let words = String::from_utf8_lossy(&pipes.said);
        let last = words.lines().map(str::trim).rfind(|line| !line.is_empty());
        let words = last.map_or_else(|| format!("{name} gave no sound."), str::to_owned);
        Progress::Failed(Trouble::Failed(words))
    })
}

/// What a program writes: each pipe until it closes.
struct Pipes {
    sound: Option<ChildStdout>,
    /// Its warnings and its errors. They are read as they come: a program waits when this pipe is
    /// full, and records nothing meanwhile.
    words: Option<ChildStderr>,
    /// The last of them.
    said: Vec<u8>,
}

impl Pipes {
    /// Waits until something can be read or `patience` runs out, and keeps what the program says.
    /// Whether its sound can be read.
    fn wait(&mut self, patience: Duration) -> bool {
        let sound = self.sound.as_ref().map_or(-1, AsRawFd::as_raw_fd);
        let words = self.words.as_ref().map_or(-1, AsRawFd::as_raw_fd);
        let mut watched = [sound, words].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // Rounded up: a wait of no time at all would turn round until the end of the patience.
        let patience = patience.as_millis().saturating_add(1);
        let patience = patience.try_into().unwrap_or(libc::c_int::MAX);
        // SAFETY: the pointer and the length are those of `watched`, an array of this stack that
        // nothing else uses during the call, which writes inside it alone. Its descriptors are open
        // as long as `self` owns them; the kernel passes over one below zero.
        let ready = unsafe {
            libc::poll(
                watched.as_mut_ptr(),
                watched.len() as libc::nfds_t,
                patience,
            )
        };
        if ready < 0 {
            let interrupted = std::io::Error::last_os_error().kind() == ErrorKind::Interrupted;
            if !interrupted {
                // The system refuses to watch: what is left is a read that waits for the sound.
                self.words = None;
            }
            return !interrupted;
        }
        // An end and an error are read too: that is where they are told.
        let [sounds, speaks] = watched.map(|pipe| pipe.revents != 0);
        if speaks {
            self.overhear();
        }
        sounds
    }

    fn overhear(&mut self) {
        let mut more = [0; COMPLAINT];
        let read = self.words.as_mut().map(|words| words.read(&mut more));
        match read {
            Some(Ok(read)) if read > 0 => {
                self.said.extend_from_slice(&more[..read]);
                let old = self.said.len().saturating_sub(COMPLAINT);
                self.said.drain(..old);
            }
            Some(Err(error)) if error.kind() == ErrorKind::Interrupted => {}
            _ => self.words = None,
        }
    }
}

/// Takes the samples as they come. How the recording ended, or none when the program gave no sound
/// and has nothing more to say.
fn hear(
    state: &Mutex<State>,
    pipes: &mut Pipes,
    limits: Limits,
    repaint: &Repaint,
) -> Option<Progress> {
    // A level is made of a whole chunk, however little comes at a time.
    let mut chunk = [0; CHUNK];
    let mut filled = 0;
    let mut first: Option<Instant> = None;
    let mut last = Instant::now();
    let mut shown = false;
    let ended = loop {
        if pipes.sound.is_none() && pipes.words.is_none() {
            break None;
        }
        let silence = limits.silence.saturating_sub(last.elapsed());
        let heard = first.map_or(Duration::ZERO, |first| first.elapsed());
        let length = limits.length.saturating_sub(heard);
        if length.is_zero() {
            break Some(Progress::Full);
        }
        if silence.is_zero() {
            break Some(match first {
                Some(_) => Progress::Cut,
                None => Progress::Failed(Trouble::NoMicrophone),
            });
        }
        if !pipes.wait(silence.min(length)) {
            continue;
        }
        let read = pipes
            .sound
            .as_mut()
            .map(|sound| sound.read(&mut chunk[filled..]));
        match read {
            Some(Ok(read)) if read > 0 => filled += read,
            Some(Err(error)) if error.kind() == ErrorKind::Interrupted => continue,
            _ if first.is_some() => break Some(Progress::Cut),
            // It failed: what it says of it may still come.
            _ => {
                pipes.sound = None;
                continue;
            }
        }
        last = Instant::now();
        first.get_or_insert(last);
        if filled < CHUNK {
            continue;
        }
        filled = 0;
        if !keep(state, &chunk) {
            break Some(Progress::Full);
        }
        if !shown {
            repaint.now();
            shown = true;
        }
    };
    // Whole samples alone.
    keep(state, &chunk[..filled - filled % 2]);
    ended
}

/// Adds what was heard to the recording. Whether it takes more.
fn keep(state: &Mutex<State>, heard: &[u8]) -> bool {
    let mut state = lock(state);
    if state.stopped {
        return false;
    }
    let room = LONGEST - state.sound.len();
    let new = &heard[..heard.len().min(room)];
    state.heard |= new.iter().any(|byte| *byte != 0);
    state.sound.extend_from_slice(new);
    if new.len() == CHUNK {
        if state.levels.len() == LEVELS {
            state.levels.pop_front();
        }
        state.levels.push_back(level(new));
    }
    state.sound.len() < LONGEST
}

/// How loud the samples are, from 0 to 1, as T3 draws it: speech fills most of the height.
fn level(sound: &[u8]) -> f32 {
    let (samples, _) = sound.as_chunks::<2>();
    let count = samples.len().max(1) as f32;
    let power: f32 = samples
        .iter()
        .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32768.0)
        .map(|sample| sample * sample)
        .sum();
    ((power / count).sqrt() * 2.5).min(1.0).powf(0.75)
}

/// Has the kernel kill `program` when the thread that starts it ends. That thread reads its sound
/// to the end, so it ends first only when the client dies: a crash leaves no microphone open.
pub(in crate::ui) fn die_with_this_thread(program: &mut Command) {
    let client = std::process::id();
    // SAFETY: the closure runs in the child between fork and exec, where only async-signal-safe
    // calls are allowed: `prctl` and `getppid` are bare system calls, the errors are made of a
    // number, and nothing is allocated or locked. It captures one integer, by value.
    unsafe {
        program.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // The client died before the line above: no signal will come any more.
            if libc::getppid() as u32 != client {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
}

/// The programs of this system. None in the tests, which give their own: no test may listen to
/// the microphone of the machine it runs on.
pub(super) fn system() -> Recorders {
    Recorders {
        programs: if cfg!(test) {
            Arc::new(Vec::new)
        } else {
            Arc::new(installed)
        },
        limits: Limits {
            silence: Duration::from_secs(4),
            length: Duration::from_secs((LONGEST / SAMPLE_RATE / 2) as u64),
        },
    }
}

fn installed() -> Vec<Command> {
    let rate = SAMPLE_RATE.to_string();
    let latency = CHUNK.to_string();
    // An older `pw-record` has no `--raw`: it ends at once, and `ffmpeg` is tried.
    let pipewire = [
        "--raw",
        "--rate",
        &rate,
        "--channels",
        "1",
        "--format",
        "s16",
        "--latency",
        "50ms",
        "-",
    ];
    let pulse = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-f",
        "pulse",
        "-sample_rate",
        &rate,
        "-channels",
        "1",
        "-fragment_size",
        &latency,
        "-i",
        "default",
        "-f",
        "s16le",
        "-",
    ];
    let found = [program("pw-record", &pipewire), program("ffmpeg", &pulse)];
    found.into_iter().flatten().collect()
}

/// `name` with its `arguments`, when it is installed.
pub(in crate::ui) fn program(name: &str, arguments: &[&str]) -> Option<Command> {
    let folders = std::env::var_os("PATH")?;
    let mut paths = std::env::split_paths(&folders).map(|folder| folder.join(name));
    let mut command = Command::new(paths.find(|path| path.is_file())?);
    command.args(arguments);
    Some(command)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A shell script in place of a recorder.
    pub(in crate::ui::voice) fn script(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    /// Longer than any test, however loaded its machine is.
    pub(in crate::ui::voice) const PATIENT: Limits = Limits {
        silence: Duration::from_secs(60),
        length: Duration::from_secs(600),
    };
    /// For what runs into one of them.
    pub(in crate::ui::voice) const SHORT: Duration = Duration::from_secs(1);

    fn started(programs: Vec<Command>) -> Recording {
        within(PATIENT, programs)
    }

    fn within(limits: Limits, programs: Vec<Command>) -> Recording {
        drawn(limits, programs, Repaint::new(|_| ()))
    }

    fn drawn(limits: Limits, programs: Vec<Command>, repaint: Repaint) -> Recording {
        let programs = Mutex::new(programs);
        let recorders = Recorders {
            programs: Arc::new(move || std::mem::take(&mut *programs.lock().unwrap())),
            limits,
        };
        Recording::start(&recorders, repaint)
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "{what} never came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn alive(pid: u32) -> bool {
        // A process that was killed and waited for is gone from there.
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }

    pub(in crate::ui::voice) fn pid(recording: &Recording) -> Option<u32> {
        lock(&recording.state).child.as_ref().map(Child::id)
    }

    #[test]
    fn the_sound_and_its_levels_are_those_of_the_program() {
        // A loud chunk, then silence, then half a chunk.
        let recording = started(vec![script(
            "printf '\\377\\077%.0s' $(seq 800); head -c 1600 /dev/zero; printf ab; exec sleep 60",
        )]);
        until("the sound", || {
            recording.length() >= Duration::from_millis(100)
        });
        assert_eq!(recording.progress(), Progress::Listening);
        let levels = recording.levels();
        assert!(levels[LEVELS - 2] > 0.9 && levels[LEVELS - 1] == 0.0);
        assert_eq!(levels[0], 0.0);
        let take = recording.finish();
        assert_eq!(take.sound.len(), 3200);
        assert!(!take.mute);
    }

    #[test]
    fn a_frame_is_asked_for_when_the_sound_begins_and_when_it_ends() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let frames = Arc::new(AtomicUsize::new(0));
        let asked = frames.clone();
        let repaint = Repaint::new(move |_| {
            asked.fetch_add(1, Relaxed);
        });
        let sound = "head -c 1600 /dev/zero";
        let programs = vec![script(&format!("{sound}; {sound}; {sound}; exec sleep 60"))];
        let recording = drawn(PATIENT, programs, repaint);
        until("the sound", || {
            recording.length() >= Duration::from_millis(150)
        });
        until("its frame", || frames.load(Relaxed) > 0);
        // What draws the levels asks for the others.
        assert_eq!(frames.load(Relaxed), 1);
        drop(recording);
        until("the last frame", || frames.load(Relaxed) == 2);
    }

    #[test]
    fn the_program_stops_with_the_recording() {
        for finish in [true, false] {
            let recording = started(vec![script("head -c 3200 /dev/zero; exec sleep 60")]);
            until("the sound", || recording.progress() == Progress::Listening);
            let pid = pid(&recording).unwrap();
            assert!(alive(pid));
            if finish {
                assert!(recording.finish().mute);
            } else {
                drop(recording);
            }
            until("the end of the program", || !alive(pid));
        }
    }

    #[test]
    fn a_program_that_gives_nothing_makes_room_for_the_next() {
        let programs = vec![
            Command::new("/nonexistent/recorder"),
            script("echo 'unrecognized option' >&2; exit 1"),
            script("head -c 1600 /dev/zero; exec sleep 60"),
        ];
        let recording = started(programs);
        until("the sound", || recording.progress() == Progress::Listening);
    }

    #[test]
    fn what_went_wrong_is_said_in_the_programs_words() {
        let ended = |programs: Vec<Command>| {
            let recording = started(programs);
            until("the end", || recording.progress() != Progress::Starting);
            recording.progress()
        };
        assert_eq!(ended(Vec::new()), Progress::Failed(Trouble::NoRecorder));
        let refused = vec![
            script("echo first >&2; exit 1"),
            script("printf 'a line\\n default: Input/output error \\n\\n' >&2; exit 1"),
        ];
        let words = "default: Input/output error".to_owned();
        assert_eq!(ended(refused), Progress::Failed(Trouble::Failed(words)));
        let Progress::Failed(Trouble::Failed(words)) = ended(vec![script("exit 0")]) else {
            panic!("no trouble");
        };
        assert_eq!(words, "sh gave no sound.");
    }

    #[test]
    fn a_recorder_that_complains_a_lot_is_heard() {
        // More than a pipe holds, before the first sound and between two.
        let complain = "yes 'a warning' | head -c 300000 >&2";
        let sound = "head -c 1600 /dev/zero";
        let recording = started(vec![script(&format!(
            "{complain}; {sound}; {complain}; {sound}; exec sleep 60"
        ))]);
        until("the sound", || {
            recording.length() >= Duration::from_millis(100)
        });
        // Its last words are kept, however much it said before.
        let recording = started(vec![script(&format!(
            "{complain}; echo 'No such device' >&2; exit 1"
        ))]);
        let words = Progress::Failed(Trouble::Failed("No such device".into()));
        until("the end", || recording.progress() == words);
    }

    #[test]
    fn a_microphone_unplugged_leaves_what_was_heard() {
        // Whole samples: it ended in the middle of one.
        let recording = started(vec![script("head -c 4001 /dev/zero")]);
        until("the end", || recording.progress() == Progress::Cut);
        assert_eq!(recording.finish().sound.len(), 4000);
    }

    #[test]
    fn a_microphone_that_says_nothing_is_missing() {
        let limits = Limits {
            silence: SHORT,
            ..PATIENT
        };
        // The next program would wait for the same one.
        let recording = within(limits, vec![script("exec sleep 60"), script("exit 1")]);
        let start = Instant::now();
        assert_eq!(recording.progress(), Progress::Starting);
        let missing = Progress::Failed(Trouble::NoMicrophone);
        until("the end", || recording.progress() == missing);
        assert!(start.elapsed() >= SHORT);
        assert!(pid(&recording).is_none());
    }

    #[test]
    fn a_recorder_that_goes_silent_is_stopped() {
        let limits = Limits {
            silence: SHORT,
            ..PATIENT
        };
        // It lives, says nothing, and never ends: two whole chunks and a half were heard.
        let hung = "head -c 4000 /dev/zero; exec sleep 60";
        let recording = within(limits, vec![script(hung)]);
        until("the sound", || recording.progress() != Progress::Starting);
        let program = pid(&recording);
        until("the end", || recording.progress() == Progress::Cut);
        assert!(program.is_none_or(|program| !alive(program)));
        assert_eq!(recording.finish().sound.len(), 4000);
    }

    #[test]
    fn a_recording_ends_by_the_clock_too() {
        let limits = Limits {
            length: SHORT,
            ..PATIENT
        };
        // Its samples come at a quarter of their pace: they would last for four times as long.
        let slow = "while :; do head -c 400 /dev/zero; sleep 0.05; done";
        let recording = within(limits, vec![script(slow)]);
        until("the end", || recording.progress() == Progress::Full);
        assert!(pid(&recording).is_none());
        let heard = recording.length();
        assert!(!heard.is_zero() && heard < SHORT, "{heard:?}");
    }

    #[test]
    fn a_recording_ends_at_its_longest() {
        let recording = started(vec![script("exec cat /dev/zero")]);
        until("the end", || recording.progress() == Progress::Full);
        assert_eq!(recording.length(), Duration::from_secs(300));
        until("the end of the program", || pid(&recording).is_none());
        assert_eq!(recording.finish().sound.len(), LONGEST);
    }

    #[test]
    fn the_program_dies_with_the_thread_that_reads_it() {
        // As in a crash: the thread ends without a word to the program, which writes nothing and
        // so would never learn that nobody listens.
        let (sender, pid) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let mut program = script("exec sleep 60");
            die_with_this_thread(&mut program);
            let child = program.spawn().unwrap();
            sender.send(child.id()).unwrap();
            child
        });
        let pid = pid.recv().unwrap();
        let mut child = thread.join().unwrap();
        assert_eq!(child.id(), pid);
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "it outlived its reader");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn no_test_finds_the_recorders_of_the_system() {
        assert!((system().programs)().is_empty());
        assert_eq!(system().limits.length, Duration::from_secs(300));
    }
}
