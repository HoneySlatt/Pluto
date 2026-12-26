use std::cell::RefCell;

use super::super::testing::{FRAME, Machine, PACE, frames, until};
use super::*;

/// Every sample to the last.
const ALL: f64 = f64::INFINITY;

fn whole(mp3: &[u8]) -> Sound {
    let sound = Sound::default();
    assert!(sound.add(mp3));
    sound.end();
    sound
}

fn play(players: &Players, sound: &Sound) -> Result<End, Trouble> {
    let wake = Wake::new().unwrap();
    players.play(sound, 0.0, 1.0, &wake, &mut |_| Some(ALL))
}

fn failed(words: &str) -> Result<End, Trouble> {
    Err(Trouble::Failed(words.into()))
}

/// An output that takes what it is given at once, and plays it for so long.
fn plays(seconds: f64) -> String {
    format!("cat > heard; sleep {seconds}")
}

/// The outputs of `players` may hold so many seconds of samples that they have not played.
fn holding(ahead: f64, mut players: Players) -> Players {
    let outputs = players.outputs;
    players.outputs = Arc::new(move || {
        let outputs = outputs().into_iter();
        outputs.map(|output| Output { ahead, ..output }).collect()
    });
    players
}

#[test]
fn it_is_over_when_the_last_sample_was_heard() {
    let machine = Machine::new("whole");
    let mp3 = frames(20);
    // The loudspeaker still has work after it took the last sample.
    let speaker = "cat > heard; sleep 0.8; echo over > over";
    let players = machine.players_with(|_| "exec cat".into(), &[speaker]);
    assert_eq!(play(&players, &whole(&mp3)), Ok(End::Heard));
    assert!(machine.has("over"));
    assert_eq!(machine.heard(), mp3);
    assert_eq!(machine.programs(), (2, 0));
}

#[test]
fn it_is_heard_from_its_first_bytes() {
    let machine = Machine::new("first");
    let mp3 = frames(30);
    let sound = Sound::default();
    let wake = Wake::new().unwrap();
    // Nine times what the loudspeaker takes at once.
    let (first, rest) = mp3.split_at(10 * FRAME);
    assert!(sound.add(first));
    let players = machine.players();
    let ended = std::thread::scope(|scope| {
        scope.spawn(|| {
            // The rest is made only once all of these were heard.
            until("the first bytes", || machine.heard().len() == first.len());
            assert!(sound.add(rest));
            sound.end();
            wake.notify();
        });
        players.play(&sound, 0.0, 1.0, &wake, &mut |_| Some(ALL))
    });
    assert_eq!(ended, Ok(End::Heard));
    assert_eq!(machine.heard(), mp3);
}

#[test]
fn a_sound_slow_to_come_is_no_program_that_hangs() {
    let machine = Machine::new("slow");
    let sound = Sound::default();
    let wake = Wake::new().unwrap();
    let mp3 = frames(12);
    let mut players = machine.players();
    players.patience = Duration::from_millis(700);
    let ended = std::thread::scope(|scope| {
        scope.spawn(|| {
            for piece in mp3.chunks(6 * FRAME) {
                std::thread::sleep(Duration::from_millis(1500));
                assert!(sound.add(piece));
                wake.notify();
            }
            sound.end();
            wake.notify();
        });
        players.play(&sound, 0.0, 1.0, &wake, &mut |_| Some(ALL))
    });
    assert_eq!(ended, Ok(End::Heard));
    assert_eq!(machine.heard(), mp3);
}

#[test]
fn a_program_that_waited_has_all_its_time_for_what_comes() {
    let machine = Machine::new("waited");
    let mut players = machine.players_with(|_| "exec cat".into(), &["exec cat > heard"]);
    players.patience = Duration::from_secs(3);
    let output = (players.outputs)().remove(0);
    let decoder = (players.decoder)(0.0, 1.0).unwrap();
    let mut playing = Playing::start(&players, decoder, output, 0).unwrap();
    let sound = Sound::default();
    let look = |playing: &mut Playing| {
        playing.feed(&sound);
        playing.pass_on();
        playing.heard();
        assert!(playing.patience_left().is_ok());
    };
    let mp3 = frames(4);
    for (rank, piece) in mp3.chunks(2 * FRAME).enumerate() {
        assert!(sound.add(piece));
        let all = (rank + 1) * 2 * FRAME;
        until("the piece", || {
            look(&mut playing);
            machine.heard().len() == all
        });
        look(&mut playing);
        // Nothing comes for so long, and the next look is late.
        let long_ago = Instant::now().checked_sub(2 * players.patience).unwrap();
        playing.decoder_worked = long_ago;
        playing.output_worked = long_ago;
    }
}

#[test]
fn it_starts_at_the_second_wished() {
    let machine = Machine::new("middle");
    let mp3 = frames(100);
    let wake = Wake::new().unwrap();
    let mut first = None;
    let ended = machine
        .players()
        .play(&whole(&mp3), 3.0, 1.0, &wake, &mut |second| {
            first = first.or(second);
            Some(ALL)
        });
    assert_eq!(ended, Ok(End::Heard));
    let first = first.unwrap();
    assert!((3.0..3.2).contains(&first), "{first}");
    assert!(machine.heard() == mp3[(3.0 * PACE) as usize..]);
}

#[test]
fn a_second_that_never_comes_is_past_the_end() {
    let machine = Machine::new("past");
    let wake = Wake::new().unwrap();
    let players = machine.players();
    let ended = players.play(&whole(&frames(10)), 60.0, 1.0, &wake, &mut |_| Some(ALL));
    assert_eq!(ended, Ok(End::Heard));
    assert_eq!(play(&players, &whole(&[])), Ok(End::Heard));
    assert_eq!(machine.programs(), (0, 0));
}

#[test]
fn the_second_heard_is_known_within_a_tenth() {
    for speed in [1.0, 1.5] {
        let machine = Machine::new("position");
        let wake = Wake::new().unwrap();
        let seen = RefCell::new(Vec::new());
        let ended = machine
            .players()
            .play(&whole(&frames(50)), 0.0, speed, &wake, &mut |second| {
                let asked = Instant::now();
                let taken = machine.heard().len() as f64 / PACE * speed;
                // The program goes on while its file is read, which is long on a busy machine.
                let late = asked.elapsed().as_secs_f64() * speed;
                seen.borrow_mut()
                    .extend(second.map(|second| (second, taken, late)));
                // As if words followed each other closely.
                Some(0.05)
            });
        assert_eq!(ended, Ok(End::Heard));
        let seen = seen.into_inner();
        assert!(seen.len() > 10, "{} looks", seen.len());
        assert!(seen.is_sorted_by(|(a, ..), (b, ..)| a <= b), "{seen:?}");
        // What was just taken is not heard yet.
        let (second, taken, _) = seen[0];
        assert!(second == 0.0 || second < taken, "{second} of {taken}");
        for (second, taken, late) in &seen {
            // The program holds up to 0.1 s, and notes 40 ms at a time.
            let most = 0.15 * speed;
            let near = (-most - late..=most).contains(&(second - taken));
            assert!(near, "{second} when it had taken {taken}, read in {late}");
        }
        assert!(seen.last().unwrap().0 > 1.6 * speed);
    }
}

#[test]
fn it_stops_at_once_and_says_where() {
    let machine = Machine::new("stop");
    let wake = Wake::new().unwrap();
    let players = machine.players();
    let ended = players.play(&whole(&frames(200)), 0.0, 1.0, &wake, &mut |second| {
        second.unwrap_or_default().lt(&0.5).then_some(0.1)
    });
    let Ok(End::Left(second)) = ended else {
        panic!("{ended:?}");
    };
    assert!((0.5..1.0).contains(&second), "{second}");
    // Nothing goes on out of sight.
    assert_eq!(machine.programs(), (2, 0));
    // From there on, nothing is heard twice nor missed.
    let machine = Machine::new("again");
    let again = machine
        .players()
        .play(&whole(&frames(200)), second, 1.0, &wake, &mut |_| {
            // Until the loudspeaker noted some of it.
            machine.heard().is_empty().then_some(0.05)
        });
    assert!(matches!(again, Ok(End::Left(again)) if again >= second));
    let (heard, mp3) = (machine.heard(), frames(200));
    assert!(!heard.is_empty() && mp3[(second * PACE).round() as usize..].starts_with(&heard));
}

#[test]
fn a_program_that_hangs_is_not_waited_for() {
    let hung = "exec sleep 60";
    let machine = Machine::new("hung");
    for (decoder, output) in [("exec cat", hung), (hung, "exec cat")] {
        let mut players = machine.players_with(|_| decoder.into(), &[output]);
        players.patience = Duration::from_millis(500);
        // More than the pipes hold: neither can say that it took everything.
        assert_eq!(play(&players, &whole(&frames(200))), failed(""));
    }
    assert_eq!(machine.programs(), (4, 0));
    // One that took all of the sound and does not end by itself has played it.
    let mut players = machine.players_with(|_| "exec cat".into(), &["cat > heard; exec sleep 60"]);
    // Enough for it to start on a busy machine.
    players.patience = Duration::from_secs(3);
    assert_eq!(play(&players, &whole(&frames(5))), Ok(End::Heard));
    assert_eq!(machine.heard(), frames(5));
    assert_eq!(machine.programs(), (6, 0));
    // Not before it had the time to.
    players.patience = Duration::from_millis(300);
    let start = Instant::now();
    assert_eq!(play(&players, &whole(&frames(60))), Ok(End::Heard));
    let passed = start.elapsed();
    assert!(passed > Duration::from_secs(2), "{passed:?}");
}

#[test]
fn a_program_that_dies_is_heard_in_its_own_words() {
    let machine = Machine::new("dies");
    let refuses = "echo first >&2; printf 'pipe:0: Invalid data \\n\\n' >&2; exit 1";
    let players = machine.players_with(move |_| refuses.into(), &["exec cat > heard"]);
    assert_eq!(
        play(&players, &whole(&frames(5))),
        failed("pipe:0: Invalid data")
    );
    // The loudspeaker is unplugged in the middle.
    let unplugged = "head -c 8000 > heard; sleep 0.5; echo 'No such device' >&2; exit 1";
    let other = "exec cat > other";
    let players = machine.players_with(|_| "exec cat".into(), &[unplugged, other]);
    assert_eq!(
        play(&players, &whole(&frames(200))),
        failed("No such device")
    );
    // Nothing is said again from the start by another program.
    assert!(!machine.has("other"));
    // A decoder that says nothing of what it lacked.
    let half = "head -c 2000; exit 1";
    let players = machine.players_with(|_| half.into(), &["exec cat > heard"]);
    assert_eq!(play(&players, &whole(&frames(200))), failed(""));
}

#[test]
fn a_killed_client_leaves_no_player() {
    const FOLDER: &str = "PLUTO_TEST_CLIENT_TO_KILL";
    if let Some(folder) = std::env::var_os(FOLDER) {
        // The client below. Its programs do not end with their input.
        let machine = Machine::at(folder.into());
        let output = "cat > heard; exec sleep 60";
        let players = machine.players_with(|_| "cat; exec sleep 60".into(), &[output]);
        let _ = play(&players, &whole(&frames(5)));
        return;
    }
    let machine = Machine::new("killed");
    let test = std::thread::current()
        .name()
        .expect("its test's name")
        .to_owned();
    let mut client = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test])
        .env(FOLDER, machine.folder())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until("the sound", || machine.heard() == frames(5));
    assert_eq!(machine.programs(), (2, 2));
    client.kill().unwrap();
    client.wait().unwrap();
    until("the end of the programs", || machine.programs().1 == 0);
}

#[test]
fn an_output_that_takes_nothing_makes_room_for_the_next() {
    let machine = Machine::new("next");
    let old = "echo \"pw-play: unrecognized option '--raw'\" >&2; exit 1";
    // More than the pipes hold.
    let mp3 = frames(75);
    let players = machine.players_with(|_| "exec cat".into(), &[old, &plays(2.7)]);
    assert_eq!(play(&players, &whole(&mp3)), Ok(End::Heard));
    assert_eq!(machine.heard(), mp3);
    let players = machine.players_with(|_| "exec cat".into(), &[old, old]);
    let words = "pw-play: unrecognized option '--raw'";
    assert_eq!(play(&players, &whole(&mp3)), failed(words));
}

/// All of it is in the output's pipe before that one ends.
#[test]
fn a_short_sound_that_no_output_took_was_not_heard() {
    let mp3 = frames(10);
    for (gone, words) in [
        (
            "sleep 0.2; echo 'pw-play: no server' >&2; exit 1",
            "pw-play: no server",
        ),
        // For long enough to have played it.
        ("sleep 0.5", ""),
    ] {
        let machine = Machine::new("untaken");
        let players = machine.players_with(|_| "exec cat".into(), &[gone, &plays(0.4)]);
        assert_eq!(play(&players, &whole(&mp3)), Ok(End::Heard), "{gone}");
        assert!(machine.heard() == mp3, "{} bytes", machine.heard().len());
        let players = machine.players_with(|_| "exec cat".into(), &[gone]);
        assert_eq!(play(&players, &whole(&mp3)), failed(words));
    }
    // One that took all of it, and says once it is over that it could not play it.
    let machine = Machine::new("denied");
    let denied = "cat > taken; sleep 0.6; echo 'No such device' >&2; exit 1";
    let players = machine.players_with(|_| "exec cat".into(), &[denied]);
    assert_eq!(play(&players, &whole(&mp3)), failed("No such device"));
}

#[test]
fn an_output_that_ends_before_its_last_sample_is_due_did_not_play_it() {
    for (end, words) in [("echo gone >&2; exit 1", "gone"), ("exit 0", "")] {
        // It took all of it and ended at once: nothing of it can have been heard.
        let machine = Machine::new("swallowed");
        let mp3 = frames(60);
        let swallows = format!("cat > taken; {end}");
        let outputs = [&*swallows, &plays(2.2)];
        let players = holding(1.0, machine.players_with(|_| "exec cat".into(), &outputs));
        assert_eq!(play(&players, &whole(&mp3)), Ok(End::Heard), "{end}");
        assert!(machine.has("taken"));
        assert!(machine.heard() == mp3, "{} bytes", machine.heard().len());
        let players = holding(
            1.0,
            machine.players_with(|_| "exec cat".into(), &[&swallows]),
        );
        assert_eq!(play(&players, &whole(&mp3)), failed(words));
        // Its start was heard: no other says it again.
        let machine = Machine::new("interrupted");
        let stops = format!("cat > taken; sleep 0.5; {end}");
        let players = machine.players_with(|_| "exec cat".into(), &[&stops, &plays(8.0)]);
        assert_eq!(play(&players, &whole(&frames(200))), failed(words));
        assert_eq!(machine.programs(), (2, 0));
    }
}

#[test]
fn a_program_that_complains_a_lot_goes_on() {
    let machine = Machine::new("complains");
    // More than a pipe holds.
    let complain = "yes 'a warning' | head -c 300000 >&2";
    let decoder = format!("{complain}; exec cat");
    let output = format!("{complain}; {}", plays(2.7));
    let players = machine.players_with(move |_| decoder.clone(), &[&output]);
    let mp3 = frames(75);
    assert_eq!(play(&players, &whole(&mp3)), Ok(End::Heard));
    assert_eq!(machine.heard(), mp3);
}

#[test]
fn a_missing_program_is_named() {
    let machine = Machine::new("missing");
    let mut players = machine.players_with(|_| "exec cat".into(), &[]);
    let outputs = "pw-play (PipeWire) or ffmpeg";
    assert_eq!(players.missing(), Some(outputs));
    let sound = whole(&frames(5));
    assert_eq!(play(&players, &sound), Err(Trouble::Missing(outputs)));
    players.outputs = machine.players().outputs;
    assert_eq!(players.missing(), None);
    players.decoder = Arc::new(|_, _| None);
    assert_eq!(players.missing(), Some("ffmpeg"));
    assert_eq!(play(&players, &sound), Err(Trouble::Missing("ffmpeg")));
    // No test finds those of the system.
    assert!((system().outputs)().is_empty() && (system().decoder)(0.0, 1.0).is_none());
}

#[test]
fn a_sound_keeps_to_its_bound() {
    let sound = Sound::default();
    let half = vec![0; LARGEST / 2];
    assert!(sound.add(&half) && sound.add(&half));
    assert!(!sound.add(&[1]));
    assert_eq!(sound.got().mp3.len(), LARGEST);
}

#[test]
fn a_voice_is_sped_up_without_a_change_of_its_pitch() {
    assert_eq!(filter(0.5, 1.0), "atrim=start=0.5000,asetpts=PTS-STARTPTS");
    assert!(filter(0.0, 1.5).ends_with(",atempo=1.5000"));
    assert!(filter(0.0, 0.25).ends_with(",atempo=0.5000,atempo=0.5000"));
}
