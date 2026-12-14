//! The checks of fuzz/'s targets on the log's readers, and of the replay of what they found
//! (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md): compiled only with the `fuzzing`
//! feature, which only fuzz/ and this crate's tests turn on.

use crate::entry::{EncodeFault, read_line};
use crate::line;
use crate::scan::{End, Tail, scan};

/// One line, as it may come from a disk: read as given, then, when it is a JSON object, sealed
/// with its own checksum first, so that the fuzzer reaches the envelope and the bodies rather than
/// stopping at the checksum. An entry read is written again and reads back the same.
pub fn line(data: &[u8]) {
    round_trip(data);
    if data.first() == Some(&b'{')
        && data.last() == Some(&b'}')
        && let Ok((sealed, _)) = line::seal(data.to_vec())
    {
        round_trip(&sealed);
    }
}

fn round_trip(data: &[u8]) {
    if let Ok((entry, _)) = read_line(data) {
        match entry.encode() {
            Ok(written) => assert_eq!(read_line(&written.bytes).map(|(again, _)| again), Ok(entry)),
            // A line read may hold more than this version writes: past a line's length once made
            // compact, or text past the blob threshold that only a blob may hold.
            Err(fault) => assert!(
                matches!(fault, EncodeFault::TooLong | EncodeFault::InlineTooLong),
                "{fault:?}"
            ),
        }
    }
}

/// A segment's bytes: the scan never panics, a torn tail lies inside the bytes, and the bytes
/// before it scan whole.
pub fn segment(data: &[u8]) {
    let read = scan(data, End::Whole);
    if let Tail::Torn { valid_bytes } = read.tail {
        let valid = usize::try_from(valid_bytes).unwrap_or(usize::MAX);
        assert!(valid <= data.len());
        if read.header.is_ok() {
            assert!(matches!(
                scan(&data[..valid], End::Whole).tail,
                Tail::Clean { .. }
            ));
        }
    }
}
