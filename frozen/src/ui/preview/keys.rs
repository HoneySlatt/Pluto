//! The keyboard over a page: a key goes to it as in a browser of its own, down, with what it types,
//! then up (`ServerBrowserSurface.tsx`, `handleKey`). Pluto's shortcuts wait meanwhile
//! (`App::run_shortcuts`); Shift+Escape gives the keyboard back.

use eframe::egui::{Event, ImeEvent, Key, Modifiers};

use crate::preview::KeyStroke;

/// What the keyboard gives a page.
#[derive(Debug, PartialEq)]
pub(super) enum Typed {
    Key(KeyStroke),
    /// Words without a key: pasted, or composed by an input method.
    Text(String),
    /// Shift+Escape: the page lets go of the keyboard.
    Leave,
}

/// What `events` give a page, in order. `held` are the keys down on it: the page hears a key go up
/// only when it heard it go down.
pub(super) fn typed(events: &[Event], held: &mut Vec<KeyStroke>) -> Vec<Typed> {
    let mut given = Vec::new();
    let mut events = events.iter().peekable();
    while let Some(event) = events.next() {
        match event {
            Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } => {
                let modifiers = &itself(*key, true, *modifiers);
                // What the key types comes right after it.
                let typed = events.next_if(|next| matches!(next, Event::Text(_)));
                let typed = typed.and_then(|event| match event {
                    Event::Text(text) => Some(text.as_str()),
                    _ => None,
                });
                if (*key, *modifiers) == (Key::Escape, Modifiers::SHIFT) {
                    given.push(Typed::Leave);
                    continue;
                }
                let Some(mut stroke) = stroke(*key, *physical_key, typed, *modifiers) else {
                    given.extend(typed.map(|text| Typed::Text(text.to_owned())));
                    continue;
                };
                stroke.repeat = *repeat;
                held.retain(|other| other.code != stroke.code);
                held.push(stroke.clone());
                given.push(Typed::Key(stroke));
            }
            Event::Key {
                key,
                physical_key,
                pressed: false,
                modifiers,
                ..
            } => {
                let code = place((*physical_key).unwrap_or(*key));
                let up = |stroke: &KeyStroke| Some(stroke.code.as_str()) == code.as_deref();
                if let Some(index) = held.iter().position(up) {
                    let stroke = held.remove(index);
                    // The other Shift may still be down.
                    let twin = held.iter().any(|other| other.key == stroke.key);
                    let modifiers = modifier_bits(itself(*key, twin, *modifiers));
                    given.push(Typed::Key(released(stroke, modifiers)));
                }
            }
            // The shortcuts that egui keeps for itself: it tells of their press alone, and the
            // text menu asks for them without a key.
            Event::Copy => given.extend(pressed_once(Key::C)),
            Event::Cut => given.extend(pressed_once(Key::X)),
            Event::Paste(text) | Event::Ime(ImeEvent::Commit(text)) => {
                given.push(Typed::Text(text.clone()));
            }
            // A character whose key egui does not know, as "²" on a French keyboard.
            Event::Text(text) => {
                let mut characters = text.chars();
                match (characters.next(), characters.next()) {
                    (Some(_), None) => {
                        let stroke = KeyStroke {
                            key: text.clone(),
                            code: String::new(),
                            virtual_key: 0,
                            text: Some(text.clone()),
                            pressed: true,
                            repeat: false,
                            modifiers: 0,
                        };
                        given.push(Typed::Key(stroke.clone()));
                        given.push(Typed::Key(released(stroke, 0)));
                    }
                    _ => given.push(Typed::Text(text.clone())),
                }
            }
            _ => {}
        }
    }
    given
}

/// `modifiers` with what `key` itself does, when it is one of them: egui may tell them as they were
/// just before.
fn itself(key: Key, down: bool, mut modifiers: Modifiers) -> Modifiers {
    match key {
        Key::ShiftLeft | Key::ShiftRight => modifiers.shift = down,
        Key::ControlLeft | Key::ControlRight => modifiers.ctrl = down,
        Key::AltLeft => modifiers.alt = down,
        _ => {}
    }
    modifiers
}

/// The keys of `held`, let go: the page lost the keyboard.
pub(super) fn let_go(held: &mut Vec<KeyStroke>) -> Vec<KeyStroke> {
    let held = std::mem::take(held);
    held.into_iter().map(|key| released(key, 0)).collect()
}

fn released(stroke: KeyStroke, modifiers: u32) -> KeyStroke {
    KeyStroke {
        text: None,
        pressed: false,
        repeat: false,
        modifiers,
        ..stroke
    }
}

/// Ctrl and `key`, down then up.
fn pressed_once(key: Key) -> Vec<Typed> {
    let Some(stroke) = stroke(key, Some(key), None, Modifiers::CTRL) else {
        return Vec::new();
    };
    let up = released(stroke.clone(), modifier_bits(Modifiers::CTRL));
    vec![Typed::Key(stroke), Typed::Key(up)]
}

/// `key` going down, at `physical` on the keyboard, with the text it types. None for a key that no
/// page knows.
fn stroke(
    key: Key,
    physical: Option<Key>,
    typed: Option<&str>,
    modifiers: Modifiers,
) -> Option<KeyStroke> {
    let code = place(physical.unwrap_or(key))?;
    let (name, virtual_key) = named(key, modifiers.shift)?;
    let shortcut = modifiers.ctrl || modifiers.mac_cmd;
    // Alt with a letter opens a menu and writes nothing, but on macOS, where it writes signs.
    let writes = !shortcut && (!modifiers.alt || cfg!(target_os = "macos"));
    let typed = typed.filter(|_| writes);
    let one = typed.filter(|text| text.chars().count() == 1);
    let text = match key {
        Key::Enter if !shortcut => Some("\r"),
        _ => typed,
    };
    Some(KeyStroke {
        key: one.map_or(name, str::to_owned),
        code,
        virtual_key,
        text: text.map(str::to_owned),
        pressed: true,
        repeat: false,
        modifiers: modifier_bits(modifiers),
    })
}

/// The CDP modifier bits, which the server's stream shares: Alt 1, Ctrl 2, Meta 4, Shift 8.
pub(super) fn modifier_bits(modifiers: Modifiers) -> u32 {
    u32::from(modifiers.alt)
        | (u32::from(modifiers.ctrl) << 1)
        | (u32::from(modifiers.mac_cmd) << 2)
        | (u32::from(modifiers.shift) << 3)
}

/// A key's DOM `key`, for what it does or writes, and its Windows virtual key code.
fn named(key: Key, shift: bool) -> Option<(String, u32)> {
    let name = key.name();
    if let &[letter @ b'A'..=b'Z'] = name.as_bytes() {
        let written = if shift {
            letter
        } else {
            letter.to_ascii_lowercase()
        };
        return Some((char::from(written).to_string(), letter.into()));
    }
    if let &[digit @ b'0'..=b'9'] = name.as_bytes() {
        return Some((name.to_owned(), digit.into()));
    }
    if let Some(number @ 1..=24) = function_key(name) {
        return Some((name.to_owned(), 111 + number));
    }
    let (name, virtual_key) = match key {
        Key::Enter => ("Enter", 13),
        Key::Tab => ("Tab", 9),
        Key::Backspace => ("Backspace", 8),
        Key::Delete => ("Delete", 46),
        Key::Insert => ("Insert", 45),
        Key::Escape => ("Escape", 27),
        Key::Space => (" ", 32),
        Key::ArrowLeft => ("ArrowLeft", 37),
        Key::ArrowUp => ("ArrowUp", 38),
        Key::ArrowRight => ("ArrowRight", 39),
        Key::ArrowDown => ("ArrowDown", 40),
        Key::Home => ("Home", 36),
        Key::End => ("End", 35),
        Key::PageUp => ("PageUp", 33),
        Key::PageDown => ("PageDown", 34),
        Key::ShiftLeft | Key::ShiftRight => ("Shift", 16),
        Key::ControlLeft | Key::ControlRight => ("Control", 17),
        Key::AltLeft | Key::AltRight => ("Alt", 18),
        Key::SuperLeft => ("Meta", 91),
        Key::SuperRight => ("Meta", 92),
        Key::Semicolon => (";", 186),
        Key::Colon => (":", 186),
        Key::Equals => ("=", 187),
        Key::Plus => ("+", 187),
        Key::Comma => (",", 188),
        Key::Minus => ("-", 189),
        Key::Period => (".", 190),
        Key::Slash => ("/", 191),
        Key::Questionmark => ("?", 191),
        Key::Backtick => ("`", 192),
        Key::OpenBracket => ("[", 219),
        Key::OpenCurlyBracket => ("{", 219),
        Key::Backslash => ("\\", 220),
        Key::Pipe => ("|", 220),
        Key::CloseBracket => ("]", 221),
        Key::CloseCurlyBracket => ("}", 221),
        Key::Quote => ("'", 222),
        Key::Exclamationmark => ("!", 49),
        Key::IntlBackslash => ("\\", 226),
        _ => return None,
    };
    Some((name.to_owned(), virtual_key))
}

fn function_key(name: &str) -> Option<u32> {
    name.strip_prefix('F')?.parse().ok()
}

/// A key's DOM `code`: its place, named after a US keyboard.
fn place(key: Key) -> Option<String> {
    let name = key.name();
    if let &[letter @ b'A'..=b'Z'] = name.as_bytes() {
        return Some(format!("Key{}", char::from(letter)));
    }
    if let &[digit @ b'0'..=b'9'] = name.as_bytes() {
        return Some(format!("Digit{}", char::from(digit)));
    }
    let place = match key {
        Key::Space => "Space",
        Key::ShiftLeft => "ShiftLeft",
        Key::ShiftRight => "ShiftRight",
        Key::ControlLeft => "ControlLeft",
        Key::ControlRight => "ControlRight",
        Key::AltLeft => "AltLeft",
        Key::AltRight => "AltRight",
        Key::SuperLeft => "MetaLeft",
        Key::SuperRight => "MetaRight",
        Key::Semicolon | Key::Colon => "Semicolon",
        Key::Equals | Key::Plus => "Equal",
        Key::Comma => "Comma",
        Key::Minus => "Minus",
        Key::Period => "Period",
        Key::Slash | Key::Questionmark => "Slash",
        Key::Backtick => "Backquote",
        Key::OpenBracket | Key::OpenCurlyBracket => "BracketLeft",
        Key::Backslash | Key::Pipe => "Backslash",
        Key::CloseBracket | Key::CloseCurlyBracket => "BracketRight",
        Key::Quote => "Quote",
        Key::Exclamationmark => "Digit1",
        Key::IntlBackslash => "IntlBackslash",
        // The others' place has the name of what they do.
        _ => return named(key, false).map(|(name, _)| name),
    };
    Some(place.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, physical: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(physical),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// `key code virtual-key text modifiers`, after `+` down and `-` up.
    fn told(given: &[Typed]) -> Vec<String> {
        let told = given.iter().map(|given| match given {
            Typed::Key(stroke) => format!(
                "{}{} {} {} {:?} {}",
                if stroke.pressed { '+' } else { '-' },
                stroke.key,
                stroke.code,
                stroke.virtual_key,
                stroke.text.as_deref().unwrap_or_default(),
                stroke.modifiers
            ),
            Typed::Text(text) => format!("text {text}"),
            Typed::Leave => "leave".to_owned(),
        });
        told.collect()
    }

    #[test]
    fn a_letter_goes_down_with_its_text_then_up() {
        let none = Modifiers::NONE;
        let mut held = Vec::new();
        // The A of a French keyboard is where a US one has its Q.
        let events = [
            key(Key::A, Key::Q, true, none),
            Event::Text("a".into()),
            key(Key::A, Key::Q, false, none),
            // As Wayland's come: Shift's own event is told without it.
            key(Key::ShiftLeft, Key::ShiftLeft, true, none),
            key(Key::A, Key::Q, true, Modifiers::SHIFT),
            Event::Text("A".into()),
        ];
        assert_eq!(
            told(&typed(&events, &mut held)),
            [
                r#"+a KeyQ 65 "a" 0"#,
                r#"-a KeyQ 65 "" 0"#,
                r#"+Shift ShiftLeft 16 "" 8"#,
                r#"+A KeyQ 65 "A" 8"#,
            ]
        );
        // What is down when the page loses the keyboard goes up.
        let up: Vec<Typed> = let_go(&mut held).into_iter().map(Typed::Key).collect();
        assert_eq!(
            told(&up),
            [r#"-Shift ShiftLeft 16 "" 0"#, r#"-A KeyQ 65 "" 0"#]
        );
        assert!(held.is_empty());
        // Its real release then is no news, nor is one of a key that went down elsewhere.
        assert!(typed(&[key(Key::A, Key::Q, false, none)], &mut held).is_empty());
    }

    /// A page may follow Shift by its own events: each says how things are after it.
    #[test]
    fn a_modifier_counts_itself() {
        let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
        let mut held = Vec::new();
        let events = [
            key(Key::ShiftLeft, Key::ShiftLeft, true, none),
            key(Key::ShiftRight, Key::ShiftRight, true, shift),
            key(Key::ShiftLeft, Key::ShiftLeft, false, shift),
            key(Key::ShiftRight, Key::ShiftRight, false, shift),
            key(Key::ControlLeft, Key::ControlLeft, true, none),
            key(Key::ControlLeft, Key::ControlLeft, false, Modifiers::CTRL),
        ];
        assert_eq!(
            told(&typed(&events, &mut held)),
            [
                r#"+Shift ShiftLeft 16 "" 8"#,
                r#"+Shift ShiftRight 16 "" 8"#,
                r#"-Shift ShiftLeft 16 "" 8"#,
                r#"-Shift ShiftRight 16 "" 0"#,
                r#"+Control ControlLeft 17 "" 2"#,
                r#"-Control ControlLeft 17 "" 0"#,
            ]
        );
    }

    #[test]
    fn keys_that_write_nothing_go_by_their_names() {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let mut held = Vec::new();
        let events = [
            key(Key::Enter, Key::Enter, true, Modifiers::NONE),
            key(Key::ArrowUp, Key::ArrowUp, true, Modifiers::NONE),
            key(Key::F5, Key::F5, true, Modifiers::NONE),
            key(Key::B, Key::B, true, ctrl),
            key(Key::Enter, Key::Enter, true, ctrl),
            // A menu's letter writes nothing.
            key(Key::F, Key::F, true, Modifiers::ALT),
            Event::Text("f".into()),
        ];
        assert_eq!(
            told(&typed(&events, &mut held)),
            [
                r#"+Enter Enter 13 "\r" 0"#,
                r#"+ArrowUp ArrowUp 38 "" 0"#,
                r#"+F5 F5 116 "" 0"#,
                r#"+b KeyB 66 "" 2"#,
                r#"+Enter Enter 13 "" 2"#,
                r#"+f KeyF 70 "" 1"#,
            ]
        );
    }

    #[test]
    fn what_the_layout_writes_is_what_the_page_reads() {
        let mut held = Vec::new();
        let events = [
            // French: the key of the 1 writes "&", which egui has no name for.
            key(Key::Num1, Key::Num1, true, Modifiers::NONE),
            Event::Text("&".into()),
            // AltGr is no Alt here: "@" is on the 0.
            key(Key::Num0, Key::Num0, true, Modifiers::NONE),
            Event::Text("@".into()),
            Event::Text("²".into()),
            Event::Paste("two words".into()),
            Event::Ime(ImeEvent::Commit("日本".into())),
        ];
        assert_eq!(
            told(&typed(&events, &mut held)),
            [
                r#"+& Digit1 49 "&" 0"#,
                r#"+@ Digit0 48 "@" 0"#,
                r#"+²  0 "²" 0"#,
                r#"-²  0 "" 0"#,
                "text two words",
                "text 日本",
            ]
        );
    }

    #[test]
    fn copy_is_a_key_of_the_page_and_shift_escape_leaves_it() {
        let mut held = Vec::new();
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let events = [
            Event::Copy,
            // egui tells of its release alone.
            key(Key::C, Key::C, false, ctrl),
            key(Key::Escape, Key::Escape, true, Modifiers::NONE),
            key(Key::Escape, Key::Escape, true, Modifiers::SHIFT),
        ];
        assert_eq!(
            told(&typed(&events, &mut held)),
            [
                r#"+c KeyC 67 "" 2"#,
                r#"-c KeyC 67 "" 2"#,
                r#"+Escape Escape 27 "" 0"#,
                "leave",
            ]
        );
    }
}
