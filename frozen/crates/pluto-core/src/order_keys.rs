//! The keys that place a thread in the sidebar (`shared/pinOrderKey.ts`, `threadSort.ts`):
//! fractions in (0, 1) written with lowercase letters as digits, compared as plain text; a smaller
//! key lists higher. A key never ends with the smallest digit, which would leave no room above it.

const DIGITS: &[u8; 26] = b"abcdefghijklmnopqrstuvwxyz";

/// The prefix of a tier that lists before every plain key (`LEADING_ORDER_TIER`).
const LEADING_TIER: &str = "0";

/// `isValidPinOrderKey`.
pub fn valid(key: &str) -> bool {
    let key = key.strip_prefix(LEADING_TIER).unwrap_or(key);
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase()) && !key.ends_with('a')
}

/// `pinOrderMidpoint`: a key strictly between `a` and `b`, which are made of digits only ("" is
/// the open bound on either side) and in order.
fn midpoint(a: &str, b: &str) -> String {
    let digit = |key: &str, at: usize| key.as_bytes().get(at).copied();
    if !b.is_empty() {
        let shared = (0..b.len())
            .take_while(|&n| digit(a, n).unwrap_or(DIGITS[0]) == b.as_bytes()[n])
            .count();
        if shared > 0 {
            let rest = midpoint(a.get(shared..).unwrap_or(""), &b[shared..]);
            return format!("{}{rest}", &b[..shared]);
        }
    }
    let value = |digit: u8| usize::from(digit.saturating_sub(DIGITS[0]));
    let low = digit(a, 0).map_or(0, value);
    let high = digit(b, 0).map_or(DIGITS.len(), value);
    if high.saturating_sub(low) > 1 {
        return char::from(DIGITS[(low + high).div_ceil(2).min(25)]).to_string();
    }
    if b.len() > 1 {
        return b[..1].to_owned();
    }
    let rest = midpoint(a.get(1..).unwrap_or(""), "");
    format!("{}{rest}", char::from(DIGITS[low]))
}

/// `pinOrderKeyBetween`: a key strictly between two others, `None` being the open end on either
/// side. `None` when a bound is corrupt or the bounds are out of order.
pub fn between(before: Option<&str>, after: Option<&str>) -> Option<String> {
    let bounds_valid = before.is_none_or(valid) && after.is_none_or(valid);
    if !bounds_valid || matches!((before, after), (Some(a), Some(b)) if a >= b) {
        return None;
    }
    let (a, b) = (before.unwrap_or(""), after.unwrap_or(""));
    let plain = |key: &str| key.strip_prefix(LEADING_TIER).unwrap_or("").to_owned();
    Some(if b.starts_with(LEADING_TIER) {
        format!("{LEADING_TIER}{}", midpoint(&plain(a), &plain(b)))
    } else if a.starts_with(LEADING_TIER) {
        format!("{LEADING_TIER}{}", midpoint(&plain(a), ""))
    } else {
        midpoint(a, b)
    })
}

/// `activeOrderKeyAt`: the key of a thread nobody placed, from the time it came to the Active
/// section, newest first, before every key a user gave.
pub fn implied(timestamp_ms: i64) -> String {
    const WIDTH: usize = 10;
    const MAX: u64 = 26_u64.pow(WIDTH as u32) - 1;
    let mut value = MAX - u64::try_from(timestamp_ms).unwrap_or(0).min(MAX);
    let mut digits = [DIGITS[0]; WIDTH];
    for digit in digits.iter_mut().rev() {
        *digit = DIGITS[(value % 26) as usize];
        value /= 26;
    }
    let digits: String = digits.into_iter().map(char::from).collect();
    // The last digit keeps room for a thread placed directly above.
    format!("{LEADING_TIER}{digits}n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_falls_between_its_bounds() {
        assert_eq!(between(None, None).as_deref(), Some("n"));
        assert_eq!(between(None, Some("n")).as_deref(), Some("h"));
        assert_eq!(between(None, Some("b")).as_deref(), Some("an"));
        let now = implied(1_766_000_000_000);
        for (a, b) in [
            (None, Some("ab")),
            (Some("b"), Some("c")),
            (Some("b"), Some("bn")),
            (Some("ban"), Some("bb")),
            (Some("z"), None),
            (Some("zz"), None),
            (None, Some(now.as_str())),
            (Some(now.as_str()), Some("n")),
            (Some(now.as_str()), None),
        ] {
            let key = between(a, b).unwrap_or_else(|| panic!("no key in {a:?}..{b:?}"));
            assert!(valid(&key), "{key} in {a:?}..{b:?}");
            assert!(a.is_none_or(|a| a < key.as_str()), "{key} after {a:?}");
            assert!(b.is_none_or(|b| key.as_str() < b), "{key} before {b:?}");
        }
    }

    #[test]
    fn corrupt_or_crossed_bounds_give_no_key() {
        assert!(!valid("ba") && !valid("") && !valid("0") && !valid("B") && !valid("é"));
        assert_eq!(between(Some("c"), Some("b")), None);
        assert_eq!(between(Some("b"), Some("b")), None);
        assert_eq!(between(Some("ba"), None), None);
        assert_eq!(between(None, Some("0")), None);
    }

    #[test]
    fn a_later_time_lists_above_and_all_of_them_above_a_placed_thread() {
        // The figure T3's `activeOrderKeyAt` gives for this instant.
        assert_eq!(implied(0), "0zzzzzzzzzzn");
        assert!(implied(2_000) < implied(1_000));
        assert!(implied(1_000).as_str() < "an");
        assert!(valid(&implied(-5)) && valid(&implied(i64::MAX)));
    }
}
