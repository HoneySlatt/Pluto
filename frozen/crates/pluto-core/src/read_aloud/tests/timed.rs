//! Which word is said when, and where in the sound.

use super::super::mp3::{Frame, start_at};
use super::*;

fn report(answer: Value) -> Report {
    Report::read(&answer).expect("a report")
}

fn word(start: usize, end: usize, from: f64) -> Value {
    json!({"start": start, "end": end, "startSeconds": from, "endSeconds": from + 0.2})
}

#[test]
fn the_word_said_is_the_last_one_started() {
    let speech = read(&[paragraph(1, vec![text("One 𝒳wo three")])]);
    let mut timings = Timings::default();
    assert_eq!((timings.at(3.0), timings.next(None)), (None, None));
    // They come some at a time, counted in UTF-16 units.
    let first = json!({"words": [word(0, 3, 0.1), word(4, 8, 0.5)], "done": false});
    timings.add(&report(first), &speech, 0..speech.len());
    assert_eq!(timings.listed(), 2);
    let last = json!({"words": [word(9, 14, 1.0)], "done": true, "durationSeconds": 1.4});
    timings.add(&report(last), &speech, 0..speech.len());
    let said = |seconds: f64| {
        let word = timings.at(seconds).and_then(|rank| timings.word(rank));
        word.map(|word| speech.text(word.text.clone()))
    };
    assert_eq!(said(0.0), None);
    // A sound that starts at a word starts up to a frame before it.
    assert_eq!(said(0.05).as_deref(), Some("One"));
    assert_eq!(said(0.43).as_deref(), Some("One"));
    assert_eq!(said(0.45).as_deref(), Some("𝒳wo"));
    assert_eq!(said(60.0).as_deref(), Some("three"));
    let close = |time: Option<f64>, wished: f64| (time.unwrap() - wished).abs() < 1e-9;
    assert!(close(timings.next(None), 0.04) && close(timings.next(Some(1)), 0.94));
    assert_eq!(timings.next(Some(2)), None);
    assert_eq!(timings.start_of(5, &speech), Some(0.5));
    assert_eq!(timings.start_of(speech.len(), &speech), None);
}

#[test]
fn a_part_of_an_answer_is_timed_from_its_own_start() {
    let speech = read(&[
        paragraph(1, vec![text("🎉 Before.")]),
        paragraph(2, vec![text("Then this")]),
    ]);
    let span = find(&said(&speech), "Then")..speech.len();
    let mut timings = Timings::default();
    let answer = json!({"words": [word(0, 4, 0.0), word(5, 99, 0.4)], "done": true});
    timings.add(&report(answer), &speech, span);
    let word = timings.word(1).unwrap();
    assert_eq!(speech.text(word.text.clone()), "this.");
}

#[test]
fn a_word_timed_with_the_sentence_before_it_has_no_time_of_its_own() {
    let speech = read(&[paragraph(1, vec![text("完了。次に進みます。 最後")])]);
    let mut timings = Timings::default();
    let answer = json!({"words": [word(0, 10, 0.0), word(11, 14, 2.0)], "done": true});
    timings.add(&report(answer), &speech, 0..speech.len());
    assert_eq!(timings.start_of(0, &speech), Some(0.0));
    assert_eq!(timings.start_of(4, &speech), None);
    assert_eq!(timings.start_of(12, &speech), Some(2.0));
}

#[test]
fn without_times_the_words_are_spread_over_the_sound() {
    let speech = read(&[paragraph(1, vec![text("One, two three. Four")])]);
    let mut timings = Timings::default();
    // Not before the server has said that it times nothing.
    let waits = json!({"words": [], "done": false});
    timings.add(&report(waits), &speech, 0..speech.len());
    assert_eq!(timings.at(9.0), None);
    let done = json!({"words": [], "done": true, "durationSeconds": 33.0});
    timings.add(&report(done), &speech, 0..speech.len());
    // Their length and one, two more after a comma, four more after a full stop: 7, 4, 11 and 10.
    let from = |rank: usize| timings.word(rank).unwrap().from;
    assert_eq!(speech.text(timings.word(2).unwrap().text.clone()), "three.");
    let expected = [0.0, 7.0, 11.0, 22.0].map(|before| before / 32.0 * 33.0);
    for (rank, expected) in expected.into_iter().enumerate() {
        assert!((from(rank) - expected).abs() < 1e-9);
    }
    // Never to move to: they may be early or late.
    assert_eq!(timings.start_of(0, &speech), None);
    // A sound that failed, or expired, has no length.
    let mut timings = Timings::default();
    let expired = json!({"words": [], "done": true});
    timings.add(&report(expired), &speech, 0..speech.len());
    assert_eq!(timings, Timings::default());
}

#[test]
fn times_that_make_no_sense_are_left_out() {
    let speech = read(&[paragraph(1, vec![text("One two three")])]);
    let mut timings = Timings::default();
    let answer = json!({"words": [
        word(0, 3, 1.0),
        word(4, 7, 0.2),
        word(7, 4, 1.1),
        word(900, 950, 1.2),
        {"start": "a", "end": 3, "startSeconds": 1},
        {"start": -1, "end": 3, "startSeconds": 1},
        {"start": 0, "end": 3, "startSeconds": -1},
        null,
        word(8, 13, 1.3),
    ], "done": true, "durationSeconds": 3});
    timings.add(&report(answer), &speech, 0..speech.len());
    // The next question starts after all of them.
    assert_eq!(timings.listed(), 9);
    let kept: Vec<_> = (0..).map_while(|rank| timings.word(rank)).collect();
    let kept: Vec<String> = kept
        .iter()
        .map(|word| speech.text(word.text.clone()))
        .collect();
    assert_eq!(kept, ["One", "three"]);
    for malformed in [
        json!(null),
        json!({"words": 3, "done": true}),
        json!({"words": []}),
    ] {
        assert_eq!(Report::read(&malformed), None);
    }
}

/// Frames of MPEG-2 layer III at 64 kbit/s and 24 kHz: 192 bytes for 24 ms.
fn sound(frames: usize) -> Vec<u8> {
    let mut frame = vec![0xff, 0xf3, 0x84, 0xc4];
    frame.resize(192, 0);
    frame.repeat(frames)
}

#[test]
fn a_sound_is_entered_a_few_frames_before_the_second_wished() {
    let sound = sound(1000);
    assert_eq!(start_at(&sound, 0.0), Some(Frame::default()));
    let frame = start_at(&sound, 12.0).unwrap();
    assert_eq!(frame.byte % 192, 0);
    let before = 12.0 - frame.seconds;
    assert!((0.2..0.25).contains(&before), "{before}");
    assert!((frame.byte as f64 / 192.0 * 0.024 - frame.seconds).abs() < 1e-6);
    // Not come yet, whether at the end or in the middle of the frame.
    assert_eq!(start_at(&sound, 24.1), None);
    assert_eq!(start_at(&sound[..192 * 10 + 50], 0.24), None);
    assert!(start_at(&sound[..192 * 11], 0.24).is_some());
}

#[test]
fn what_is_no_sound_is_passed_over() {
    let mut tagged = b"ID3\x04\0\0\0\0\x02\x05".to_vec();
    // A tag that holds the bytes of a frame.
    tagged.extend(self::sound(2)[..261].iter());
    let start = tagged.len();
    tagged.extend([0xff, 0x00, 0x12]);
    tagged.extend(self::sound(50));
    let first = start_at(&tagged, 0.0).unwrap();
    assert_eq!(
        first,
        Frame {
            byte: start + 3,
            seconds: 0.0
        }
    );
    for noise in [&b""[..], b"ID3", b"not a sound at all", &[0xff; 4000]] {
        assert_eq!(start_at(noise, 0.0), None);
    }
}
