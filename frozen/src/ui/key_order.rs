//! One key that decides for each frame. A slow frame hands over several presses at once: Ctrl+K,
//! some words, then Enter. Drawn together, the words would go to the composer, which still has the
//! keyboard, and Enter would send them to an agent before the palette shows. What follows such a
//! press therefore waits for the next frame, where the keyboard is where that press put it.

use std::collections::VecDeque;

use eframe::egui::{self, Event, Key};

/// The input that waits, oldest first.
#[derive(Default)]
pub struct KeyOrder {
    waiting: VecDeque<Event>,
}

/// A press that may send, close or open something, or give the keyboard to another control.
fn decides(event: &Event) -> bool {
    matches!(event, Event::Key { key, pressed: true, modifiers, .. }
        if modifiers.ctrl || modifiers.alt || modifiers.command
            || matches!(key, Key::Enter | Key::Escape | Key::Tab))
}

/// Something typed: the key repeated while it is held counts as one press.
fn types(event: &Event) -> bool {
    match event {
        Event::Key {
            pressed, repeat, ..
        } => *pressed && !repeat,
        Event::Text(_) | Event::Paste(_) => true,
        _ => false,
    }
}

/// How many of `events` one frame may read.
fn one_frame(events: &VecDeque<Event>) -> usize {
    let mut decided = None;
    let mut typed = false;
    let mut pasted = false;
    for (index, event) in events.iter().enumerate() {
        // A paste does not say what was held with it: egui tells what is held by the end of the
        // frame, and Shift pressed since would make another paste of it.
        if pasted && matches!(event, Event::ModifiersChanged(_)) {
            return index;
        }
        pasted |= matches!(event, Event::Paste(_));
        if !types(event) {
            continue;
        }
        // The text that a press writes comes right after it.
        let own_text = matches!(event, Event::Text(_)) && decided == index.checked_sub(1);
        if (decided.is_some() && !own_text) || (typed && decides(event)) {
            return index;
        }
        if decides(event) {
            decided = Some(index);
        }
        typed = true;
    }
    events.len()
}

impl egui::Plugin for KeyOrder {
    fn debug_name(&self) -> &'static str {
        "KeyOrder"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // A frame drawn a second time reads nothing new.
        if ctx.current_pass_index() > 0 {
            return;
        }
        self.waiting.extend(input.events.drain(..));
        let now = one_frame(&self.waiting);
        input.events.extend(self.waiting.drain(..now));
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        if !self.waiting.is_empty() {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn key(key: Key, modifiers: Modifiers, repeat: bool) -> [Event; 2] {
        [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: repeat && pressed,
            modifiers,
        })
    }

    fn letter(key_: Key, text: &str) -> Vec<Event> {
        let [down, up] = key(key_, Modifiers::NONE, false);
        vec![down, Event::Text(text.into()), up]
    }

    /// The text and the pressed keys that each frame reads.
    fn frames(events: Vec<Event>) -> Vec<String> {
        let mut waiting = VecDeque::from(events);
        let mut frames = Vec::new();
        while !waiting.is_empty() {
            let now = one_frame(&waiting);
            assert!(now > 0);
            let read = waiting.drain(..now).filter_map(|event| match event {
                Event::Key {
                    key, pressed: true, ..
                } => Some(format!("{key:?}")),
                Event::Text(text) | Event::Paste(text) => Some(format!("'{text}'")),
                _ => None,
            });
            frames.push(read.collect::<Vec<_>>().join(" "));
        }
        frames
    }

    #[test]
    fn a_press_that_decides_is_alone_in_its_frame() {
        let typed = [
            key(Key::K, Modifiers::COMMAND, false).to_vec(),
            letter(Key::A, "a"),
            letter(Key::B, "b"),
            key(Key::Enter, Modifiers::NONE, false).to_vec(),
            key(Key::Enter, Modifiers::NONE, false).to_vec(),
            letter(Key::C, "c"),
        ];
        let read = frames(typed.concat());
        assert_eq!(read, ["K", "A 'a' B 'b'", "Enter", "Enter", "C 'c'"]);
    }

    /// Whoever reads the paste asks egui what is held: it must not be what is held after it.
    #[test]
    fn a_paste_is_read_with_the_keys_it_was_pressed_with() {
        let held = Event::ModifiersChanged;
        let paste = || Event::Paste("words".into());
        let events = [
            held(Modifiers::COMMAND),
            paste(),
            held(Modifiers::SHIFT),
            held(Modifiers::NONE),
            paste(),
            paste(),
        ];
        let mut waiting = VecDeque::from(events);
        let mut read = Vec::new();
        while !waiting.is_empty() {
            read.push(one_frame(&waiting));
            waiting.drain(..read[read.len() - 1]);
        }
        assert_eq!(read, [2, 4]);
        // Alone, a change of what is held waits for nothing.
        let alone = VecDeque::from([held(Modifiers::SHIFT), held(Modifiers::NONE)]);
        assert_eq!(one_frame(&alone), 2);
    }

    #[test]
    fn plain_typing_and_a_held_key_wait_for_nothing() {
        assert_eq!(
            frames([letter(Key::A, "a"), letter(Key::B, "b")].concat()),
            ["A 'a' B 'b'"]
        );
        let held = key(Key::Enter, Modifiers::NONE, true);
        let read = frames([held.clone(), held].concat());
        assert_eq!(read, ["Enter Enter"]);
    }

    #[test]
    fn a_press_keeps_the_text_it_writes() {
        let mut events = key(Key::A, Modifiers::ALT, false).to_vec();
        events.insert(1, Event::Text("å".into()));
        events.extend(letter(Key::B, "b"));
        assert_eq!(frames(events), ["A 'å'", "B 'b'"]);
    }

    #[test]
    fn a_paste_is_read_before_the_enter_that_follows() {
        let mut events = vec![Event::Paste("words".into())];
        events.extend(key(Key::Enter, Modifiers::NONE, false));
        assert_eq!(frames(events), ["'words'", "Enter"]);
    }
}
