//! The check of fuzz/'s targets on the converters, and of the replay of what they found
//! (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md): compiled only with the `fuzzing`
//! feature, which only fuzz/ and the engine crates' tests turn on.

use pluto_log::entry::read_line;

use crate::convert::{Protocol, convert};
use crate::map::Mapper;

/// A recording's bytes converted through `mapper`, as `protocol`: the conversion never panics,
/// and every entry it makes is written as a line that reads back the same entry.
pub fn conversion<M: Mapper>(data: &[u8], protocol: &Protocol, mapper: M) {
    let Ok(converted) = convert(data, protocol, mapper) else {
        return;
    };
    for entry in &converted.entries {
        if let pluto_log::entry::Body::Error(error) = &entry.body {
            assert_ne!(
                error.code,
                crate::ENTRY_INLINE_TOO_LONG.name(),
                "entry {}: a mapper held long content inline",
                entry.seq
            );
        }
        let line = entry.encode().unwrap_or_else(|fault| {
            panic!(
                "entry {} ({}) cannot be written: {fault:?}",
                entry.seq,
                entry.kind()
            )
        });
        assert_eq!(
            read_line(&line.bytes).map(|(back, _)| back),
            Ok(entry.clone()),
            "entry {} reads back the same",
            entry.seq
        );
    }
}
