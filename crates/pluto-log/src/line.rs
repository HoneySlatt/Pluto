//! One line of a segment, and its checksum (docs/adr/0076-the-session-logs-format.md).
//!
//! Every line, the header's included, is a JSON object written by this crate, which ends it with
//! its checksum: `…,"crc":"xxxxxxxx"}` and a line feed, where `xxxxxxxx` is the lowercase hex
//! CRC-32C of every byte before `,"crc"`. The line stays valid JSON for `jq` and `grep`; a reader
//! checks the fixed suffix and the CRC before it parses anything.

use crate::crc::crc32c;

/// The longest line, its line feed included.
pub const MAX_LINE: usize = 1024 * 1024;

/// What follows a line's checked bytes, before the eight hex digits.
const SUFFIX_HEAD: &[u8] = b",\"crc\":\"";
/// What ends a line after the eight hex digits.
const SUFFIX_TAIL: &[u8] = b"\"}\n";
/// The suffix's whole length: head, eight digits, tail.
const SUFFIX: usize = SUFFIX_HEAD.len() + 8 + SUFFIX_TAIL.len();

/// Why a line's bytes are not a whole line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineFault {
    /// No line feed ends it: it was cut.
    Unterminated,
    /// Longer than [`MAX_LINE`].
    TooLong,
    /// Its suffix is not the checksum's, or its checksum does not match its bytes.
    Checksum,
    /// It holds, before its end, a line feed, a carriage return, or U+2028, U+2029 or U+0085 raw:
    /// characters that end a line for some readers, which the writer always escapes.
    Break,
}

/// A whole line: its bytes without the line feed, and its checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckedLine<'a> {
    /// The JSON object, the `crc` field included, without the line feed.
    pub json: &'a [u8],
    /// The line's CRC-32C.
    pub crc: u32,
}

/// Ends `object`, a compact JSON object whose last byte is `}`, with its checksum, and returns the
/// line. Refused, as `TooLong`, when the line would pass [`MAX_LINE`].
pub(crate) fn seal(mut object: Vec<u8>) -> Result<(Vec<u8>, u32), LineFault> {
    debug_assert_eq!(object.last(), Some(&b'}'), "a line is a JSON object");
    object.pop();
    if object.len() + SUFFIX > MAX_LINE {
        return Err(LineFault::TooLong);
    }
    let crc = crc32c(&object);
    object.extend_from_slice(SUFFIX_HEAD);
    object.extend_from_slice(format!("{crc:08x}").as_bytes());
    object.extend_from_slice(SUFFIX_TAIL);
    Ok((object, crc))
}

/// Checks `line`, one line with its line feed, as [`seal`] writes it.
pub fn check(line: &[u8]) -> Result<CheckedLine<'_>, LineFault> {
    if line.len() > MAX_LINE {
        return Err(LineFault::TooLong);
    }
    if line.last() != Some(&b'\n') {
        return Err(LineFault::Unterminated);
    }
    if line.len() < SUFFIX + 1 {
        return Err(LineFault::Checksum);
    }
    if holds_a_break(&line[..line.len() - 1]) {
        return Err(LineFault::Break);
    }
    let checked = line.len() - SUFFIX;
    let (body, suffix) = line.split_at(checked);
    let (head, rest) = suffix.split_at(SUFFIX_HEAD.len());
    let (digits, tail) = rest.split_at(8);
    if head != SUFFIX_HEAD || tail != SUFFIX_TAIL || body.first() != Some(&b'{') {
        return Err(LineFault::Checksum);
    }
    let mut crc = 0u32;
    for &digit in digits {
        let value = match digit {
            b'0'..=b'9' => digit - b'0',
            b'a'..=b'f' => digit - b'a' + 10,
            _ => return Err(LineFault::Checksum),
        };
        crc = (crc << 4) | u32::from(value);
    }
    if crc32c(body) != crc {
        return Err(LineFault::Checksum);
    }
    Ok(CheckedLine {
        json: &line[..line.len() - 1],
        crc,
    })
}

/// Whether `bytes` hold a line feed, a carriage return, or U+2028, U+2029 or U+0085 in UTF-8.
pub(crate) fn holds_a_break(bytes: &[u8]) -> bool {
    bytes.iter().enumerate().any(|(index, &byte)| match byte {
        b'\n' | b'\r' => true,
        0xc2 => bytes.get(index + 1) == Some(&0x85),
        0xe2 => {
            bytes.get(index + 1) == Some(&0x80)
                && matches!(bytes.get(index + 2), Some(&0xa8 | &0xa9))
        }
        _ => false,
    })
}

/// Formats a checksum as a line writes it.
pub fn crc_text(crc: u32) -> String {
    format!("{crc:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealed(object: &str) -> Vec<u8> {
        seal(object.as_bytes().to_vec()).unwrap().0
    }

    #[test]
    fn a_sealed_line_is_json_and_checks() {
        let line = sealed(r#"{"seq":1,"body":{}}"#);
        let text = std::str::from_utf8(&line).unwrap();
        assert!(text.starts_with(r#"{"seq":1,"body":{},"crc":""#), "{text}");
        assert!(text.ends_with("\"}\n"));
        let value: serde_json::Value = serde_json::from_str(text.trim_end()).unwrap();
        assert!(value["crc"].as_str().is_some_and(|crc| crc.len() == 8));
        let checked = check(&line).unwrap();
        assert_eq!(checked.json, &line[..line.len() - 1]);
    }

    #[test]
    fn every_single_flipped_bit_is_found() {
        let line = sealed(r#"{"seq":12,"kind":"model.block","body":{"text":"hello"}}"#);
        for index in 0..line.len() {
            for bit in 0..8 {
                let mut damaged = line.clone();
                damaged[index] ^= 1 << bit;
                assert!(check(&damaged).is_err(), "byte {index} bit {bit}");
            }
        }
    }

    #[test]
    fn a_cut_line_is_unterminated_and_a_spliced_one_fails() {
        let line = sealed(r#"{"seq":1,"body":{}}"#);
        for end in 0..line.len() {
            assert!(check(&line[..end]).is_err());
        }
        assert_eq!(check(&line[..line.len() - 1]), Err(LineFault::Unterminated));
        let mut spliced = line[..10].to_vec();
        spliced.extend_from_slice(&sealed(r#"{"seq":2,"body":{}}"#));
        assert_eq!(check(&spliced), Err(LineFault::Checksum));
    }

    #[test]
    fn a_line_holding_a_break_before_its_end_is_refused() {
        for inside in ["\n", "\r", "\u{2028}", "\u{2029}", "\u{85}"] {
            let object = format!("{{\"a\":1,{inside}\"b\":2}}");
            let (line, _) = seal(object.into_bytes()).unwrap();
            assert_eq!(check(&line), Err(LineFault::Break), "{inside:?}");
        }
        let (escaped, _) = seal(br#"{"a":"\u2028\n"}"#.to_vec()).unwrap();
        assert!(check(&escaped).is_ok(), "escaped, they are only text");
    }

    #[test]
    fn uppercase_digits_and_lines_past_the_limit_are_refused() {
        let line = sealed(r#"{"a":"b"}"#);
        let upper = String::from_utf8(line.clone()).unwrap().replace(
            &crc_text(check(&line).unwrap().crc),
            &crc_text(check(&line).unwrap().crc).to_uppercase(),
        );
        if upper.as_bytes() != line.as_slice() {
            assert_eq!(check(upper.as_bytes()), Err(LineFault::Checksum));
        }
        let big = format!(r#"{{"a":"{}"}}"#, "x".repeat(MAX_LINE));
        assert_eq!(seal(big.into_bytes()), Err(LineFault::TooLong));
        let mut huge = vec![b'{'; MAX_LINE + 1];
        huge.push(b'\n');
        assert_eq!(check(&huge), Err(LineFault::TooLong));
    }
}
