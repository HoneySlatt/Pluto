//! The inline editor for one custom model (the pencil on its row): display
//! name plus the option descriptors the composer offers for it. Ported from
//! `components/settings/CustomModelEditor.tsx` and
//! `components/settings/customModelEditor.logic.ts`; the stored shape follows
//! `toCustomModelSetting` in `packages/shared/src/model.ts`.
//!
//! The draft stays local until Save; Escape or Cancel drops it.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, Galley, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use serde_json::{Map, Value, json};

use crate::theme::{self, Weight, font};
use crate::ui::settings::Flow;
use crate::ui::widgets;

/// `ProviderOptionChoice` being edited; `key` keeps text fields stable.
struct Choice {
    key: u64,
    id: String,
    label: String,
    is_default: bool,
    description: Option<String>,
}

/// `ProviderOptionDescriptor` being edited.
struct Descriptor {
    key: u64,
    boolean: bool,
    id: String,
    label: String,
    choices: Vec<Choice>,
    current_boolean: Option<bool>,
    description: Option<String>,
}

/// `DescriptorPreset`: an option id a driver reads, with its usual choices.
struct Preset {
    id: &'static str,
    label: &'static str,
    boolean: bool,
    choices: &'static [(&'static str, &'static str, bool)],
}

const EFFORT: &[(&str, &str, bool)] = &[
    ("low", "Low", false),
    ("medium", "Medium", true),
    ("high", "High", false),
    ("xhigh", "Extra High", false),
];

const fn select(
    id: &'static str,
    label: &'static str,
    choices: &'static [(&'static str, &'static str, bool)],
) -> Preset {
    Preset {
        id,
        label,
        boolean: false,
        choices,
    }
}

const fn toggle(id: &'static str, label: &'static str) -> Preset {
    Preset {
        id,
        label,
        boolean: true,
        choices: &[],
    }
}

/// What the box of the editor and that of an option leave on each side.
const PAD: f32 = 13.0;
const BOX_PAD: f32 = 11.0;
const LINE: f32 = 36.0;
const NO_OPTIONS: &str = "No custom options. The composer uses the provider's default options.";
const SHOWN: &str = "Options shown in the composer";
const COPY_WIDTH: f32 = 176.0;
const CHOICE_VALUE: f32 = 112.0;

/// The narrowest that a field for a label is: a few letters show.
const FEW_LETTERS: f32 = 48.0;

/// An option in the width that it is drawn in, its places from its box's corner: the fields of its
/// header on one line, on two or three where they do not fit, or each on its own, then its choices.
struct OptionLayout {
    close: Rect,
    kind: Rect,
    /// The select of the options that the agent knows, and the field of another's id.
    known: Option<Rect>,
    id: Option<Rect>,
    label: Rect,
    /// The top of the first choice.
    choices: f32,
    choice: ChoiceLayout,
    height: f32,
}

/// A choice, its places from the left of its option's box and from its own top.
struct ChoiceLayout {
    value: Rect,
    label: Rect,
    /// The switch before "Default".
    default: Rect,
    remove: Rect,
    /// Down to the next choice.
    height: f32,
}

impl OptionLayout {
    fn of(ui: &Ui, descriptor: &Descriptor, presets: &[Preset], width: f32) -> Self {
        let (left, right) = (BOX_PAD, width - BOX_PAD);
        // "Option 1".
        let after_number = left + 56.0 + 8.0;
        let small = |from: f32, to: f32, line: f32| {
            Rect::from_min_max(Pos2::new(from, line + 1.0), Pos2::new(to, line + 29.0))
        };
        let field = |from: f32, to: f32, line: f32| {
            Rect::from_min_max(Pos2::new(from, line), Pos2::new(to, line + 30.0))
        };
        let top = BOX_PAD;
        let close = Rect::from_min_size(Pos2::new(right - 20.0, top + 5.0), Vec2::splat(20.0));
        let has_known = !presets.is_empty();
        let has_id = !presets.iter().any(|preset| preset.id == descriptor.id);

        let mut x = after_number;
        let mut known = has_known.then(|| small(x, x + 160.0, top));
        x += if has_known { 160.0 + 8.0 } else { 0.0 };
        let mut id = has_id.then(|| field(x, x + 144.0, top));
        x += if has_id { 144.0 + 8.0 } else { 0.0 };
        let mut kind = small(close.left() - 8.0 - 144.0, close.left() - 8.0, top);
        let mut label = field(x, kind.left() - 8.0, top);
        let first = known.or(id).map_or(0.0, |first| first.right());
        if first > close.left() - 8.0 {
            let mut line = top;
            let mut next = || {
                line += LINE;
                line
            };
            known = has_known.then(|| small(left, right, next()));
            id = has_id.then(|| field(left, right, next()));
            kind = small(left, right, next());
            label = field(left, right, next());
        } else if label.width() < FEW_LETTERS {
            let second = top + LINE;
            kind = small(right - 144.0, right, second);
            let before_kind = kind.left() - 8.0;
            label = if has_known && has_id {
                id = Some(field(left, (left + 144.0).min(before_kind), second));
                field(left, right, second + LINE)
            } else {
                field(left, before_kind, second)
            };
        }
        let header = label.bottom().max(top + 30.0);
        let default = 26.0 + 6.0 + widgets::text_width(ui, "Default", font(11.0, Weight::Regular));
        // The choices stand under the first field, or at the left edge.
        let taken = CHOICE_VALUE + 8.0 + 8.0 + default + 8.0 + 20.0;
        let indent = if right - after_number - taken < 80.0 {
            left
        } else {
            after_number
        };
        let choice = ChoiceLayout::of(indent, right, default, taken);
        let choices = if descriptor.boolean {
            0.0
        } else {
            8.0 + descriptor.choices.len() as f32 * choice.height + 24.0
        };
        Self {
            close,
            kind,
            known,
            id,
            label,
            choices: header + 8.0,
            choice,
            height: header + choices + 10.0 + 1.0,
        }
    }
}

impl ChoiceLayout {
    /// From `left` to `right`, where "Default" and its switch are `default` wide, and all but the
    /// label `taken`.
    fn of(left: f32, right: f32, default: f32, taken: f32) -> Self {
        let field = |from: f32, to: f32, line: f32| {
            Rect::from_min_max(Pos2::new(from, line), Pos2::new(to, line + 30.0))
        };
        let switch = |left: f32, line: f32| {
            Rect::from_min_size(Pos2::new(left, line), Vec2::new(26.0, 16.0))
        };
        let remove = Rect::from_min_size(Pos2::new(right - 20.0, 5.0), Vec2::splat(20.0));
        if right - left - taken < FEW_LETTERS {
            // The label and the switch go under the value.
            let default = switch(right - default, LINE + 7.0);
            return Self {
                value: field(left, remove.left() - 8.0, 0.0),
                label: field(left, default.left() - 8.0, LINE),
                default,
                remove,
                height: 2.0 * LINE,
            };
        }
        let default = switch(remove.left() - 8.0 - default, 7.0);
        let value = field(left, left + CHOICE_VALUE, 0.0);
        Self {
            value,
            label: field(value.right() + 8.0, default.left() - 8.0, 0.0),
            default,
            remove,
            height: LINE,
        }
    }
}

/// `DESCRIPTOR_PRESETS_BY_KIND`.
fn presets(driver: &str) -> &'static [Preset] {
    const CODEX: &[Preset] = &[
        select("reasoningEffort", "Reasoning", EFFORT),
        select(
            "serviceTier",
            "Speed",
            &[("default", "Standard", true), ("fast", "Fast", false)],
        ),
    ];
    const CLAUDE: &[Preset] = &[
        select(
            "effort",
            "Reasoning",
            &[
                ("low", "Low", false),
                ("medium", "Medium", false),
                ("high", "High", true),
                ("xhigh", "Extra High", false),
                ("max", "Max", false),
            ],
        ),
        toggle("fastMode", "Fast Mode"),
        toggle("thinking", "Thinking"),
    ];
    const CURSOR: &[Preset] = &[
        select("reasoning", "Reasoning", EFFORT),
        toggle("fastMode", "Fast Mode"),
        toggle("thinking", "Thinking"),
    ];
    const PI: &[Preset] = &[select(
        "thinking",
        "Thinking",
        &[
            ("off", "Off", false),
            ("minimal", "Minimal", false),
            ("low", "Low", false),
            ("medium", "Medium", true),
            ("high", "High", false),
            ("xhigh", "Extra High", false),
            ("max", "Max", false),
        ],
    )];
    // The older server's, which T3 replaced by `cursor`.
    const GROK: &[Preset] = &[select("reasoningEffort", "Reasoning", EFFORT)];
    const OPENCODE: &[Preset] = &[
        select("variant", "Reasoning", EFFORT),
        select(
            "agent",
            "Agent",
            &[("build", "Build", true), ("plan", "Plan", false)],
        ),
    ];
    match driver {
        "codex" => CODEX,
        "claudeAgent" => CLAUDE,
        "cursor" => CURSOR,
        "pi" => PI,
        "grok" => GROK,
        "opencode" => OPENCODE,
        _ => &[],
    }
}

pub(crate) struct CustomModelEditor {
    /// The provider instance and the model being edited.
    pub(crate) row: String,
    pub(crate) slug: String,
    driver: String,
    name: String,
    descriptors: Vec<Descriptor>,
    error: Option<String>,
    /// The open select: "id:<key>", "type:<key>" or "copy".
    select: Option<String>,
    next_key: u64,
    focused: bool,
}

pub(crate) enum EditorEvent {
    None,
    /// The stored `customModels` entry (`toCustomModelSetting`).
    Save(Value),
    Cancel,
}

fn text_of(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

impl CustomModelEditor {
    /// `draftFromDefinition` for a stored entry (a slug or `{slug, name, capabilities}`).
    pub(crate) fn new(row: &str, driver: &str, entry: &Value) -> Self {
        let slug = entry
            .as_str()
            .or(entry["slug"].as_str())
            .unwrap_or_default()
            .trim()
            .to_owned();
        let name = entry["name"].as_str().map(str::trim).unwrap_or_default();
        let mut editor = Self {
            row: row.to_owned(),
            name: if name == slug {
                String::new()
            } else {
                name.to_owned()
            },
            slug,
            driver: driver.to_owned(),
            descriptors: Vec::new(),
            error: None,
            select: None,
            next_key: 0,
            focused: false,
        };
        let descriptors: Vec<Value> = entry["capabilities"]["optionDescriptors"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        editor.descriptors = descriptors
            .iter()
            .map(|d| editor.descriptor_to_editor(d))
            .collect();
        editor
    }

    fn key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    /// `descriptorToEditor`: prompt-injected choices are dropped, and the
    /// current value (else the flagged default) becomes the default choice.
    fn descriptor_to_editor(&mut self, descriptor: &Value) -> Descriptor {
        let boolean = descriptor["type"] == "boolean";
        let injected: Vec<&str> = descriptor["promptInjectedValues"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let options: Vec<&Value> = if boolean {
            Vec::new()
        } else {
            descriptor["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|o| !injected.contains(&o["id"].as_str().unwrap_or_default()))
                .collect()
        };
        let default = options
            .iter()
            .position(|o| {
                descriptor["currentValue"].is_string() && o["id"] == descriptor["currentValue"]
            })
            .or_else(|| options.iter().position(|o| o["isDefault"] == true));
        let key = self.key();
        let choices = options
            .iter()
            .enumerate()
            .map(|(index, option)| Choice {
                key: self.key(),
                id: option["id"].as_str().unwrap_or_default().to_owned(),
                label: option["label"].as_str().unwrap_or_default().to_owned(),
                is_default: Some(index) == default,
                description: text_of(&option["description"]),
            })
            .collect();
        Descriptor {
            key,
            boolean,
            id: descriptor["id"].as_str().unwrap_or_default().to_owned(),
            label: descriptor["label"].as_str().unwrap_or_default().to_owned(),
            choices,
            current_boolean: if boolean {
                descriptor["currentValue"].as_bool()
            } else {
                None
            },
            description: text_of(&descriptor["description"]),
        }
    }

    fn preset_choices(&mut self, preset: &Preset) -> Vec<Choice> {
        preset
            .choices
            .iter()
            .map(|(id, label, is_default)| Choice {
                key: self.key(),
                id: (*id).to_owned(),
                label: (*label).to_owned(),
                is_default: *is_default,
                description: None,
            })
            .collect()
    }

    /// `descriptorFromPreset`.
    fn descriptor_from_preset(&mut self, preset: &Preset) -> Descriptor {
        Descriptor {
            key: self.key(),
            boolean: preset.boolean,
            id: preset.id.to_owned(),
            label: preset.label.to_owned(),
            choices: self.preset_choices(preset),
            current_boolean: None,
            description: None,
        }
    }

    /// `validateDraft`: the first problem in reading order.
    fn validate(&self) -> Option<String> {
        let mut seen: Vec<&str> = Vec::new();
        for (index, descriptor) in self.descriptors.iter().enumerate() {
            let position = format!("Option {}", index + 1);
            let id = descriptor.id.trim();
            if id.is_empty() {
                return Some(format!("{position} needs an id."));
            }
            if seen.contains(&id) {
                return Some(format!("{position}: id \"{id}\" is used twice."));
            }
            seen.push(id);
            if descriptor.label.trim().is_empty() {
                return Some(format!("{position} needs a label."));
            }
            if descriptor.boolean {
                continue;
            }
            if descriptor.choices.is_empty() {
                return Some(format!("{position} needs at least one choice."));
            }
            let mut choices: Vec<&str> = Vec::new();
            for choice in &descriptor.choices {
                let choice_id = choice.id.trim();
                if choice_id.is_empty() {
                    return Some(format!("{position} has a choice without a value."));
                }
                if choices.contains(&choice_id) {
                    return Some(format!("{position}: choice \"{choice_id}\" is used twice."));
                }
                choices.push(choice_id);
            }
        }
        None
    }

    /// `definitionFromDraft` then `toCustomModelSetting`: a bare slug unless
    /// it has a name of its own or options.
    fn setting(&self) -> Value {
        let descriptors: Vec<Value> = self
            .descriptors
            .iter()
            .map(|descriptor| {
                let mut out = Map::new();
                out.insert("id".into(), json!(descriptor.id.trim()));
                out.insert("label".into(), json!(descriptor.label.trim()));
                out.insert(
                    "type".into(),
                    json!(if descriptor.boolean {
                        "boolean"
                    } else {
                        "select"
                    }),
                );
                if let Some(description) = &descriptor.description {
                    out.insert("description".into(), json!(description));
                }
                if descriptor.boolean {
                    if let Some(current) = descriptor.current_boolean {
                        out.insert("currentValue".into(), json!(current));
                    }
                } else {
                    let options: Vec<Value> = descriptor
                        .choices
                        .iter()
                        .map(|choice| {
                            let id = choice.id.trim();
                            let label = choice.label.trim();
                            let mut option = Map::new();
                            option.insert("id".into(), json!(id));
                            option.insert(
                                "label".into(),
                                json!(if label.is_empty() { id } else { label }),
                            );
                            if let Some(description) = &choice.description {
                                option.insert("description".into(), json!(description));
                            }
                            if choice.is_default {
                                option.insert("isDefault".into(), json!(true));
                            }
                            Value::Object(option)
                        })
                        .collect();
                    if let Some(current) = descriptor
                        .choices
                        .iter()
                        .find(|c| c.is_default)
                        .map(|c| c.id.trim())
                    {
                        out.insert("currentValue".into(), json!(current));
                    }
                    out.insert("options".into(), Value::Array(options));
                }
                Value::Object(out)
            })
            .collect();
        let name = self.name.trim();
        if (name.is_empty() || name == self.slug) && descriptors.is_empty() {
            return json!(self.slug);
        }
        let mut setting = Map::new();
        setting.insert("slug".into(), json!(self.slug));
        if !name.is_empty() && name != self.slug {
            setting.insert("name".into(), json!(name));
        }
        if !descriptors.is_empty() {
            setting.insert(
                "capabilities".into(),
                json!({"optionDescriptors": descriptors}),
            );
        }
        Value::Object(setting)
    }

    /// The editor's height in `width`, including its `mt-1 mb-2` margins.
    pub(crate) fn height(&self, ui: &Ui, has_candidates: bool, width: f32) -> f32 {
        let room = width - 2.0 * PAD;
        let presets = presets(&self.driver);
        let mut options = shown_height(ui, has_candidates, room) + 8.0;
        if self.descriptors.is_empty() {
            options += no_options(ui, room).size().y + 8.0;
        }
        for descriptor in &self.descriptors {
            options += OptionLayout::of(ui, descriptor, presets, room).height + 8.0;
        }
        options += match self.additions(ui, room).last() {
            Some((_, place)) => place.bottom(),
            None => 0.0,
        };
        let error = self.error_text(ui, room);
        let error = error.map_or(0.0, |error| error.size().y + 12.0);
        4.0 + 13.0 + 48.0 + 12.0 + options + 12.0 + error + 28.0 + 13.0 + 8.0
    }

    /// The buttons that add an option, from the corner of the first: the options that the agent
    /// knows and the model lacks, by their index, then one of another id.
    fn additions(&self, ui: &Ui, room: f32) -> Vec<(Option<usize>, Rect)> {
        let presets = presets(&self.driver).iter().enumerate();
        let lacking = presets.filter(|(_, p)| !self.descriptors.iter().any(|d| d.id == p.id));
        let mut buttons: Vec<(Option<usize>, &str, f32)> = lacking
            .map(|(index, preset)| (Some(index), preset.label, 0.0))
            .collect();
        if let Some(last) = buttons.last_mut() {
            last.2 = 8.0;
        }
        buttons.push((None, CUSTOM_OPTION, 0.0));
        let mut flow = Flow::new(Pos2::ZERO, room, 24.0);
        let places = buttons.into_iter().map(|(index, label, gap)| {
            let width = ghost_xs_width(ui, label);
            let at = flow.place(width, gap);
            (index, Rect::from_min_size(at, Vec2::new(width, 24.0)))
        });
        places.collect()
    }

    fn error_text(&self, ui: &Ui, room: f32) -> Option<Arc<Galley>> {
        let small = font(12.0, Weight::Regular);
        let error = self.error.as_ref()?;
        Some(widgets::galley(ui, error, small, DESTRUCTIVE, 16.0, room))
    }

    /// Paints the editor at `rect` (its border box) and handles its input.
    /// `candidates` are the built-in models offered by "Copy from…".
    pub(crate) fn show(&mut self, ui: &mut Ui, rect: Rect, candidates: &[Value]) -> EditorEvent {
        let presets = presets(&self.driver);
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            // `bg-muted/20`.
            theme::overlay(0.008),
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        let left = rect.left() + PAD;
        let right = rect.right() - PAD;
        let mut y = rect.top() + PAD;
        let muted = theme::muted_foreground();

        widgets::text(
            ui,
            Pos2::new(left, y),
            "Display name",
            font(12.0, Weight::Regular),
            muted,
            16.0,
        );
        y += 20.0;
        let name_rect = Rect::from_min_size(
            Pos2::new(left, y),
            Vec2::new((right - left).min(288.0), 28.0),
        );
        let slug = self.slug.clone();
        let response = input(
            ui,
            name_rect,
            (&self.row, &self.slug, "name"),
            &mut self.name,
            ("Display name", &slug),
            font(14.0, Weight::Regular),
        );
        if !self.focused {
            response.request_focus();
            self.focused = true;
        }
        y += 28.0 + 12.0;

        // "Options shown in the composer" and "Copy from…".
        let mut copy_from: Option<usize> = None;
        let shown = shown_height(ui, !candidates.is_empty(), right - left);
        // Beside the button that copies them, or above it.
        let words = if shown == 28.0 { y + 6.0 } else { y };
        widgets::text(
            ui,
            Pos2::new(left, words),
            SHOWN,
            font(12.0, Weight::Regular),
            muted,
            16.0,
        );
        if !candidates.is_empty() {
            let trigger = Rect::from_min_size(
                Pos2::new(right - COPY_WIDTH, y + shown - 28.0),
                Vec2::new(COPY_WIDTH, 28.0),
            );
            let named = ("Copy the options of a model", "Copy from…");
            if select_trigger(ui, trigger, (&self.row, "copy"), named) {
                toggle_select(&mut self.select, "copy");
            }
            let items: Vec<(Option<String>, String)> = candidates
                .iter()
                .map(|m| {
                    (
                        None,
                        m["name"]
                            .as_str()
                            .or(m["slug"].as_str())
                            .unwrap_or_default()
                            .to_owned(),
                    )
                })
                .collect();
            copy_from = select_popup(ui, &mut self.select, "copy", trigger, &items, None, true);
        }
        y += shown + 8.0;
        if self.descriptors.is_empty() {
            let words = no_options(ui, right - left);
            let height = words.size().y;
            ui.painter().galley(Pos2::new(left, y), words, muted);
            y += height + 8.0;
        }

        let mut remove: Option<usize> = None;
        let mut set_preset: Option<(usize, Option<usize>)> = None;
        let mut set_type: Option<(usize, bool)> = None;
        let mut add_choice: Option<usize> = None;
        let mut remove_choice: Option<(usize, usize)> = None;
        let mut make_default: Option<(usize, usize, bool)> = None;
        let mut edited = false;
        let row_id = self.row.clone();
        for index in 0..self.descriptors.len() {
            let layout = OptionLayout::of(ui, &self.descriptors[index], presets, right - left);
            let height = layout.height;
            let boxed = Rect::from_min_size(Pos2::new(left, y), Vec2::new(right - left, height));
            let within = |place: Rect| place.translate(boxed.min.to_vec2());
            ui.painter().rect(
                boxed,
                CornerRadius::same(8),
                theme::alpha(theme::background(), 0.4),
                Stroke::new(1.0, theme::alpha(theme::border(), 0.6)),
                StrokeKind::Inside,
            );
            let descriptor = &mut self.descriptors[index];
            let key = descriptor.key;
            let number = format!("Option {}", index + 1);
            widgets::text(
                ui,
                boxed.min + Vec2::new(BOX_PAD, BOX_PAD + 7.0),
                &number,
                font(11.0, Weight::Regular),
                muted,
                16.0,
            );
            // Remove, type select, label, then the id select and custom id.
            let remove_option = format!("Remove option {}", index + 1);
            if micro_x(
                ui,
                within(layout.close),
                (&row_id, key, "remove"),
                &remove_option,
            ) {
                remove = Some(index);
            }
            let type_trigger = within(layout.kind);
            let type_label = if descriptor.boolean {
                "Toggle"
            } else {
                "Choices"
            };
            let type_id = format!("type:{key}");
            let named = (format!("{number}, type"), type_label);
            if select_trigger(
                ui,
                type_trigger,
                (&row_id, key, "type"),
                (&named.0, named.1),
            ) {
                toggle_select(&mut self.select, &type_id);
            }
            let preset_index = presets.iter().position(|p| p.id == descriptor.id);
            let id_id = format!("id:{key}");
            let id_trigger = layout.known.map(within);
            if let Some(trigger) = id_trigger {
                let shown = preset_index.map_or("Custom…", |i| presets[i].id);
                if select_trigger(ui, trigger, (&row_id, key, "id"), (&number, shown)) {
                    toggle_select(&mut self.select, &id_id);
                }
            }
            if let Some(field) = layout.id {
                edited |= input(
                    ui,
                    within(field),
                    (&row_id, key, "id"),
                    &mut descriptor.id,
                    (&format!("{number}, id"), "optionId"),
                    theme::mono(12.0),
                )
                .changed();
            }
            edited |= input(
                ui,
                within(layout.label),
                (&row_id, key, "label"),
                &mut descriptor.label,
                (&format!("{number}, label"), "Label"),
                font(12.0, Weight::Regular),
            )
            .changed();

            if !descriptor.boolean {
                let mut cy = boxed.top() + layout.choices;
                let places = &layout.choice;
                let choice_left = boxed.left() + places.value.left();
                for (choice_index, choice) in descriptor.choices.iter_mut().enumerate() {
                    let ckey = choice.key;
                    let within = |place: Rect| place.translate(Vec2::new(boxed.left(), cy));
                    let of = format!("{number}, choice {}", choice_index + 1);
                    edited |= input(
                        ui,
                        within(places.value),
                        (&row_id, ckey, "value"),
                        &mut choice.id,
                        (&format!("{of}, value"), "value"),
                        theme::mono(12.0),
                    )
                    .changed();
                    let (id, name) = ((&row_id, ckey, "remove"), format!("Remove {of}"));
                    if micro_x(ui, within(places.remove), id, &name) {
                        remove_choice = Some((index, choice_index));
                    }
                    let track = within(places.default);
                    let (id, name) = ((&row_id, ckey, "default"), format!("{of}, default"));
                    if small_switch(ui, track, id, choice.is_default, &name) {
                        make_default = Some((index, choice_index, !choice.is_default));
                    }
                    widgets::text(
                        ui,
                        track.right_top() + Vec2::new(6.0, 0.0),
                        "Default",
                        font(11.0, Weight::Regular),
                        muted,
                        16.0,
                    );
                    edited |= input(
                        ui,
                        within(places.label),
                        (&row_id, ckey, "label"),
                        &mut choice.label,
                        (&format!("{of}, label"), "Label"),
                        font(12.0, Weight::Regular),
                    )
                    .changed();
                    cy += places.height;
                }
                let add = Rect::from_min_size(
                    Pos2::new(choice_left - 8.0, cy),
                    Vec2::new(ghost_xs_width(ui, "Add choice"), 24.0),
                );
                if ghost_xs(ui, add, (&row_id, key, "add-choice"), "Add choice") {
                    add_choice = Some(index);
                }
            }
            if let Some(trigger) = id_trigger {
                let mut items: Vec<(Option<String>, String)> = presets
                    .iter()
                    .map(|p| (Some(p.id.to_owned()), p.label.to_owned()))
                    .collect();
                items.push((None, "Custom…".to_owned()));
                let current = Some(preset_index.unwrap_or(presets.len()));
                if let Some(chosen) = select_popup(
                    ui,
                    &mut self.select,
                    &id_id,
                    trigger,
                    &items,
                    current,
                    false,
                ) {
                    set_preset = Some((index, (chosen < presets.len()).then_some(chosen)));
                }
            }
            let items = vec![(None, "Choices".to_owned()), (None, "Toggle".to_owned())];
            let current = Some(usize::from(self.descriptors[index].boolean));
            if let Some(chosen) = select_popup(
                ui,
                &mut self.select,
                &type_id,
                type_trigger,
                &items,
                current,
                true,
            ) {
                set_type = Some((index, chosen == 1));
            }
            y += height + 8.0;
        }

        // Presets not used yet, then "Custom option".
        let mut add_preset: Option<usize> = None;
        let mut add_custom = false;
        let additions = self.additions(ui, right - left);
        for (index, place) in &additions {
            let place = place.translate(Vec2::new(left, y));
            match *index {
                Some(index) => {
                    let id = (&row_id, "preset", index);
                    if ghost_xs(ui, place, id, presets[index].label) {
                        add_preset = Some(index);
                    }
                }
                None => add_custom = ghost_xs(ui, place, (&row_id, "option"), CUSTOM_OPTION),
            }
        }
        y += additions.last().map_or(0.0, |(_, place)| place.bottom()) + 12.0;

        if let Some(error) = self.error_text(ui, right - left) {
            let height = error.size().y;
            ui.painter().galley(Pos2::new(left, y), error, DESTRUCTIVE);
            y += height + 12.0;
        }
        let save_w = (widgets::text_width(ui, "Save", font(14.0, Weight::Medium)) + 20.0).round();
        let save = Rect::from_min_size(Pos2::new(left, y), Vec2::new(save_w, 28.0));
        let cancel_w =
            (widgets::text_width(ui, "Cancel", font(14.0, Weight::Medium)) + 20.0).round();
        let cancel =
            Rect::from_min_size(Pos2::new(save.right() + 8.0, y), Vec2::new(cancel_w, 28.0));
        let save_clicked = small_button(ui, save, (&row_id, "save"), "Save", true);
        let cancel_clicked = small_button(ui, cancel, (&row_id, "cancel"), "Cancel", false);

        // Apply this frame's edits.
        if edited
            || remove.is_some()
            || set_preset.is_some()
            || set_type.is_some()
            || add_choice.is_some()
            || remove_choice.is_some()
            || make_default.is_some()
            || add_preset.is_some()
            || add_custom
            || copy_from.is_some()
        {
            self.error = None;
        }
        if let Some((index, preset)) = set_preset {
            match preset {
                // `applyPresetId`: the preset's label, type and choices.
                Some(p) => {
                    let choices = self.preset_choices(&presets[p]);
                    let descriptor = &mut self.descriptors[index];
                    descriptor.id = presets[p].id.to_owned();
                    descriptor.label = presets[p].label.to_owned();
                    descriptor.boolean = presets[p].boolean;
                    descriptor.choices = choices;
                    descriptor.current_boolean = None;
                    descriptor.description = None;
                }
                None => self.descriptors[index].id.clear(),
            }
        }
        if let Some((index, boolean)) = set_type {
            self.descriptors[index].boolean = boolean;
        }
        if let Some((index, choice, on)) = make_default {
            for (i, c) in self.descriptors[index].choices.iter_mut().enumerate() {
                if i == choice {
                    c.is_default = on;
                } else if on {
                    // Only one choice can be the default.
                    c.is_default = false;
                }
            }
        }
        if let Some((index, choice)) = remove_choice {
            self.descriptors[index].choices.remove(choice);
        }
        if let Some(index) = add_choice {
            let key = self.key();
            self.descriptors[index].choices.push(Choice {
                key,
                id: String::new(),
                label: String::new(),
                is_default: false,
                description: None,
            });
        }
        if let Some(index) = remove {
            self.descriptors.remove(index);
        }
        if let Some(index) = add_preset {
            let descriptor = self.descriptor_from_preset(&presets[index]);
            self.descriptors.push(descriptor);
        }
        if add_custom {
            let key = self.key();
            self.descriptors.push(Descriptor {
                key,
                boolean: false,
                id: String::new(),
                label: String::new(),
                choices: Vec::new(),
                current_boolean: None,
                description: None,
            });
        }
        if let Some(index) = copy_from {
            // `descriptorsFromCapabilities`: Claude's context window needs
            // runtime mappings a custom entry does not carry.
            let claude = self.driver == "claudeAgent";
            let descriptors: Vec<Value> = candidates[index]["capabilities"]["optionDescriptors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| !(claude && d["id"] == "contextWindow"))
                .cloned()
                .collect();
            self.descriptors = descriptors
                .iter()
                .map(|d| self.descriptor_to_editor(d))
                .collect();
        }
        if cancel_clicked
            || (self.select.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            return EditorEvent::Cancel;
        }
        if save_clicked {
            match self.validate() {
                Some(problem) => self.error = Some(problem),
                None => return EditorEvent::Save(self.setting()),
            }
        }
        EditorEvent::None
    }
}

fn toggle_select(open: &mut Option<String>, id: &str) {
    *open = if open.as_deref() == Some(id) {
        None
    } else {
        Some(id.to_owned())
    };
}

/// An `Input`: `size="sm"` (28px) or `size="compact"` (30px) with 10px insets.
fn input(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    text: &mut String,
    (name, placeholder): (&str, &str),
    text_font: egui::FontId,
) -> egui::Response {
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        theme::control_surface(),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let field = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top() + 1.0),
        Pos2::new(
            (rect.right() - 10.0).max(rect.left() + 10.0),
            rect.bottom() - 1.0,
        ),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
    child.set_clip_rect(field.intersect(ui.clip_rect()));
    let response = child.add(
        egui::TextEdit::singleline(text)
            .id(egui::Id::new(("custom-model-editor", id)))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(text_font.clone())
            .text_color(theme::foreground())
            .vertical_align(egui::Align::Center)
            .desired_width(field.width())
            .min_size(Vec2::new(0.0, field.height())),
    );
    widgets::name_field(&response, name);
    // Painted like the settings fields: egui's hint text renders lighter.
    if text.is_empty() {
        let clipped = ui.painter().with_clip_rect(field.intersect(ui.clip_rect()));
        let galley = ui.painter().layout_no_wrap(
            placeholder.to_owned(),
            text_font,
            theme::muted_foreground(),
        );
        let pos = Pos2::new(field.left(), field.center().y - galley.size().y / 2.0);
        clipped.galley(pos, galley, theme::muted_foreground());
    }
    response
}

/// `SelectTrigger size="compact"`, with its name: the value at 8px and a chevron.
fn select_trigger(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    (name, label): (&str, &str),
) -> bool {
    let response = ui.interact(rect, ui.id().with(("cme-select", id)), Sense::click());
    widgets::name_select(&response, name, label);
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        if response.hovered() {
            theme::overlay(0.05)
        } else {
            theme::control_surface()
        },
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.top()),
            Pos2::new(rect.right() - 24.0, rect.bottom()),
        ),
        label,
        font(14.0, Weight::Regular),
        theme::foreground(),
    );
    theme::paint_icon(
        ui,
        "chevron-down",
        Rect::from_center_size(
            Pos2::new(rect.right() - 14.0, rect.center().y),
            Vec2::splat(12.0),
        ),
        12.0,
        theme::alpha(theme::muted_foreground(), 0.8),
    );
    response.clicked()
}

/// `SelectPopup`: 28px items (a mono id, then the muted label), under the
/// trigger, at least as wide as it; returns the chosen index.
fn select_popup(
    ui: &mut Ui,
    open: &mut Option<String>,
    id: &str,
    anchor: Rect,
    items: &[(Option<String>, String)],
    current: Option<usize>,
    end: bool,
) -> Option<usize> {
    if open.as_deref() != Some(id) {
        return None;
    }
    let widths: Vec<f32> = items
        .iter()
        .map(|(code, label)| {
            code.as_ref()
                .map_or(0.0, |c| widgets::text_width(ui, c, theme::mono(12.0)) + 8.0)
                + widgets::text_width(ui, label, font(14.0, Weight::Regular))
        })
        .collect();
    let width = (widths.iter().cloned().fold(0.0, f32::max) + 16.0 + 8.0 + 2.0)
        .max(anchor.width())
        .ceil();
    let height = items.len() as f32 * 28.0 + 8.0 + 2.0;
    let x = if end {
        anchor.right() - 1.0 - width
    } else {
        anchor.left() + 1.0
    };
    let rect = Rect::from_min_size(
        Pos2::new(x, anchor.bottom() + 5.5),
        Vec2::new(width, height),
    );
    let mut chosen = None;
    widgets::popup(ui, open, id, rect, anchor, |ui, inner| {
        let hovered = items.iter().enumerate().position(|(index, _)| {
            ui.rect_contains_pointer(Rect::from_min_size(
                Pos2::new(inner.left() + 5.0, inner.top() + 5.0 + index as f32 * 28.0),
                Vec2::new(inner.width() - 10.0, 28.0),
            ))
        });
        for (index, (code, label)) in items.iter().enumerate() {
            let row = Rect::from_min_size(
                Pos2::new(inner.left() + 5.0, inner.top() + 5.0 + index as f32 * 28.0),
                Vec2::new(inner.width() - 10.0, 28.0),
            );
            let response =
                ui.interact(row, ui.id().with(("cme-option", id, index)), Sense::click());
            widgets::name_button(&response, label);
            if hovered.or(current) == Some(index) {
                ui.painter()
                    .rect_filled(row, CornerRadius::same(6), theme::overlay(0.078));
            }
            let mut tx = row.left() + 8.0;
            if let Some(code) = code {
                tx += widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(tx, row.top()), row.max),
                    code,
                    theme::mono(12.0),
                    theme::foreground(),
                ) + 8.0;
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(tx, row.top()), row.max),
                    label,
                    font(14.0, Weight::Regular),
                    theme::muted_foreground(),
                );
            } else {
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(tx, row.top()), row.max),
                    label,
                    font(14.0, Weight::Regular),
                    theme::foreground(),
                );
            }
            if response.clicked() {
                chosen = Some(index);
            }
        }
    });
    if chosen.is_some() {
        *open = None;
    }
    chosen
}

const CUSTOM_OPTION: &str = "Custom option";
const DESTRUCTIVE: Color32 = Color32::from_rgb(251, 65, 74);

/// The title of the options, and the button that copies them beside it or under it.
fn shown_height(ui: &Ui, has_candidates: bool, room: f32) -> f32 {
    let title = widgets::text_width(ui, SHOWN, font(12.0, Weight::Regular));
    if !has_candidates {
        16.0
    } else if title + 8.0 + COPY_WIDTH <= room {
        28.0
    } else {
        16.0 + 8.0 + 28.0
    }
}

fn no_options(ui: &Ui, room: f32) -> Arc<Galley> {
    let color = theme::alpha(theme::muted_foreground(), 0.7);
    widgets::galley(
        ui,
        NO_OPTIONS,
        font(12.0, Weight::Regular),
        color,
        16.0,
        room,
    )
}

/// What a `ghost_xs` button takes, up to the next one (`-ms-2`, `gap-1`).
fn ghost_xs_width(ui: &Ui, label: &str) -> f32 {
    (widgets::text_width(ui, label, font(12.0, Weight::Regular)) + 30.0).round() - 4.0
}

/// `Button size="xs" variant="ghost-muted"` with a plus, 24px tall; returns whether it was
/// clicked.
fn ghost_xs(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str) -> bool {
    let response = ui.interact(rect, ui.id().with(("cme-xs", id)), Sense::click());
    widgets::name_button(&response, label);
    let color = if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::accent());
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    theme::paint_icon(
        ui,
        "plus",
        Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.center().y - 6.0),
            Vec2::splat(12.0),
        ),
        12.0,
        color,
    );
    widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(rect.left() + 20.0, rect.top()), rect.max),
        label,
        font(12.0, Weight::Regular),
        color,
    );
    response.clicked()
}

/// `Button size="icon-micro" variant="ghost-muted"` with an X, called `name`.
fn micro_x(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, name: &str) -> bool {
    let response = ui.interact(rect, ui.id().with(("cme-x", id)), Sense::click());
    widgets::name_button(&response, name);
    let color = if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::accent());
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    theme::paint_icon(
        ui,
        "x",
        Rect::from_center_size(rect.center(), Vec2::splat(12.0)),
        12.0,
        color,
    );
    response.clicked()
}

/// `Switch size="sm"`, called `name`: a 26×16 track with a 12px thumb.
fn small_switch(
    ui: &Ui,
    track: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    name: &str,
) -> bool {
    let response = ui.interact(track, ui.id().with(("cme-switch", id)), Sense::click());
    widgets::name_switch(&response, on, name);
    ui.painter().rect_filled(
        track,
        CornerRadius::same(8),
        if on {
            theme::primary()
        } else {
            theme::overlay(0.08)
        },
    );
    let thumb_x = track.left() + if on { 12.0 } else { 2.0 };
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(thumb_x, track.top() + 2.0), Vec2::splat(12.0)),
        CornerRadius::same(6),
        theme::background(),
    );
    response.clicked()
}

/// `Button size="sm"`: outline (Save) or ghost (Cancel).
fn small_button(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    outline: bool,
) -> bool {
    let response = ui.interact(rect, ui.id().with(("cme-button", id)), Sense::click());
    widgets::name_button(&response, label);
    if outline {
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            if response.hovered() {
                theme::overlay(0.06)
            } else {
                theme::control_surface()
            },
            Stroke::new(1.0, theme::input()),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::accent());
    }
    let width = widgets::text_width(ui, label, font(14.0, Weight::Medium));
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(rect.center().x - width / 2.0, rect.top()),
            rect.max,
        ),
        label,
        font(14.0, Weight::Medium),
        theme::foreground(),
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_driver_has_the_options_it_reads() {
        let ids = |driver: &str| {
            presets(driver)
                .iter()
                .map(|preset| preset.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("codex"), ["reasoningEffort", "serviceTier"]);
        assert_eq!(ids("claudeAgent"), ["effort", "fastMode", "thinking"]);
        assert_eq!(ids("cursor"), ["reasoning", "fastMode", "thinking"]);
        assert_eq!(ids("grok"), ["reasoningEffort"]);
        assert_eq!(ids("pi"), ["thinking"]);
        assert_eq!(ids("opencode"), ["variant", "agent"]);
        assert_eq!(ids("unknown"), [""; 0]);
    }

    #[test]
    fn drafts_validate_and_store_like_upstream() {
        let bare = CustomModelEditor::new("codex", "codex", &json!("my-model"));
        assert_eq!(bare.setting(), json!("my-model"));
        let mut editor = CustomModelEditor::new(
            "codex",
            "codex",
            &json!({"slug": "m", "name": "M", "capabilities": {"optionDescriptors": [
                {"id": "effort", "label": "Effort", "type": "select", "currentValue": "high",
                 "promptInjectedValues": ["ultrathink"],
                 "options": [{"id": "low", "label": "Low", "isDefault": true}, {"id": "high", "label": ""}, {"id": "ultrathink", "label": "U"}]}
            ]}}),
        );
        assert_eq!(editor.validate(), None);
        assert_eq!(
            editor.setting(),
            json!({"slug": "m", "name": "M", "capabilities": {"optionDescriptors": [
                {"id": "effort", "label": "Effort", "type": "select", "currentValue": "high",
                 "options": [{"id": "low", "label": "Low"}, {"id": "high", "label": "high", "isDefault": true}]}
            ]}})
        );
        let preset = editor.descriptor_from_preset(&presets("codex")[1]);
        editor.descriptors.push(preset);
        editor.descriptors[1].id = "effort".into();
        assert_eq!(
            editor.validate().as_deref(),
            Some("Option 2: id \"effort\" is used twice.")
        );
        editor.descriptors[1].id = "speed".into();
        editor.descriptors[1].choices.clear();
        assert_eq!(
            editor.validate().as_deref(),
            Some("Option 2 needs at least one choice.")
        );
        // Two choices (156) and none (84) under "Copy from…", each option's fields on one line.
        let options = 28.0 + 8.0 + 156.0 + 8.0 + 84.0 + 8.0 + 24.0;
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut height = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            height = editor.height(ui, true, 800.0);
        });
        output.textures_delta.clear();
        assert_eq!(
            height,
            4.0 + 13.0 + 48.0 + 12.0 + options + 12.0 + 28.0 + 13.0 + 8.0
        );
    }
}
