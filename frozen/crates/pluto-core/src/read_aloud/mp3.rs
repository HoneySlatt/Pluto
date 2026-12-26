//! The frames of an MP3 stream: which byte plays at which second. A decoder started at a frame
//! gives the sound from there on (`synthesisTimings.ts`).

const MPEG1_KBPS: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const MPEG2_KBPS: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
const MPEG1_RATES: [u32; 3] = [44_100, 48_000, 32_000];

/// The frames a decoder needs before the one wished: a frame may take its data from those before
/// it, up to 511 bytes, and overlaps the last one.
const BEFORE: usize = 10;

/// Where a frame is, and when it plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub byte: usize,
    pub seconds: f64,
}

/// The length and the time of the layer III frame whose header starts `bytes`, if one does.
fn header(bytes: &[u8]) -> Option<(usize, f64)> {
    let [0xff, flags, info, ..] = *bytes else {
        return None;
    };
    let version = (flags >> 3) & 3;
    if flags & 0xe0 != 0xe0 || version == 1 || (flags >> 1) & 3 != 1 {
        return None;
    }
    let first = version == 3;
    let speeds = if first { MPEG1_KBPS } else { MPEG2_KBPS };
    let kbps = *speeds
        .get(usize::from(info >> 4))
        .filter(|kbps| **kbps > 0)?;
    let base = *MPEG1_RATES.get(usize::from((info >> 2) & 3))?;
    let rate = match version {
        3 => base,
        2 => base / 2,
        _ => base / 4,
    };
    let samples = if first { 1152 } else { 576 };
    let length = samples / 8 * kbps * 1000 / rate + u32::from((info >> 1) & 1);
    Some((length as usize, f64::from(samples) / f64::from(rate)))
}

/// The size of the tag before the sound, which holds words and pictures.
fn tag(bytes: &[u8]) -> usize {
    match bytes {
        [b'I', b'D', b'3', _, _, _, a, b, c, d, ..] => {
            let seven = [a, b, c, d].into_iter();
            10 + seven.fold(0, |size, byte| size << 7 | usize::from(byte & 0x7f))
        }
        _ => 0,
    }
}

/// Where to start decoding for the sound at `seconds`: a few frames before it. None until `bytes`,
/// a stream from its start, reach it, or when they never will.
pub fn start_at(bytes: &[u8], seconds: f64) -> Option<Frame> {
    let mut at = Frame {
        byte: tag(bytes),
        seconds: 0.0,
    };
    let mut before = std::collections::VecDeque::with_capacity(BEFORE);
    while let Some(rest) = bytes.get(at.byte..).filter(|rest| rest.len() >= 4) {
        let Some((length, time)) = header(rest) else {
            at.byte += 1;
            continue;
        };
        if length > rest.len() {
            return None;
        }
        if before.len() == BEFORE {
            before.pop_front();
        }
        before.push_back(at);
        if at.seconds + time > seconds {
            return before.front().copied();
        }
        at = Frame {
            byte: at.byte + length,
            seconds: at.seconds + time,
        };
    }
    None
}
