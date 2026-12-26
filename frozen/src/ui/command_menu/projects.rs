//! The projects that `@` offers (`matchComposerProjectItems`): one is written as the link of its
//! folder, for the agent to read there.

use super::{Item, ItemKind};
use crate::app::App;
use crate::ui::md_links::basename;

const LIMIT: usize = 5;

/// `foldSearchText`: in lowercase, the accented Latin letters as the plain ones. The letters of
/// the languages of Europe, precomposed as keyboards write them, or with their mark apart.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        fold_letter(c, &mut out);
    }
    out
}

/// The same for one letter, added to `out`: none, one or two.
pub(crate) fn fold_letter(letter: char, out: &mut String) {
    for c in letter.to_lowercase() {
        let plain = match c {
            '\u{300}'..='\u{36f}' => "",
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ð' | 'ď' | 'đ' => "d",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
            'œ' => "oe",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ß' => "ss",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'þ' => "th",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            c => {
                out.push(c);
                continue;
            }
        };
        out.push_str(plain);
    }
}

impl App {
    /// The projects whose title or own folder has `query`. The folders above it are shared with
    /// every other project, and the server's own folders are no project of the user's.
    pub(super) fn project_items(&self, query: &str) -> Vec<Item> {
        let query = fold(query.trim());
        if query.is_empty() {
            return Vec::new();
        }
        self.state
            .projects
            .iter()
            .filter(|project| project.archived_at.is_none())
            .filter(|project| {
                fold(&project.title).contains(&query)
                    || fold(basename(&project.workspace_root)).contains(&query)
            })
            .filter(|project| !self.is_scratch(project) && !self.is_chats(project))
            .take(LIMIT)
            .map(|project| Item {
                id: format!("project:{}", project.id),
                label: project.title.clone(),
                description: project.workspace_root.clone(),
                kind: ItemKind::Path {
                    path: project.workspace_root.clone(),
                    directory: true,
                },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_case_do_not_part_two_words() {
        assert_eq!(fold("Café DÉJÀ"), "cafe deja");
        assert_eq!(fold("cafe\u{301}"), "cafe");
        assert_eq!(fold("Œuvre Straße Łódź"), "oeuvre strasse lodz");
        // Other scripts keep theirs.
        assert_eq!(fold("Привет 日本"), "привет 日本");
        assert_eq!(fold("й"), "й");
    }
}
