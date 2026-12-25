//! Find on a page of the preview (`findInPage`, which only Electron's own pages have): a script
//! marks every match on the page and brings the current one into view.
//!
//! It searches the page's own document: neither its frames nor what is typed in its fields.
//!
//! The script runs in a world of its own (`Page.createIsolatedWorld`): it has the page's document but
//! none of its scripts, so that a page can neither read the words nor change the count. What the
//! script leaves is the document's, and a page that looks sees it: two entries of `CSS.highlights`,
//! whose ranges hold the matches found, one more adopted style sheet, and what the search scrolled.

use serde_json::{Value, json};

/// How long the page may search, in milliseconds: it draws nothing meanwhile.
const TIME: u64 = 2_000;

/// The script's world, by name: Chromium gives a document's own again, and a new document another.
const WORLD: &str = "pluto-find";

/// What a search came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// The request it answers.
    pub asked: u64,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// The current match, from 1, or 0 without any.
    Matches { active: usize, matches: usize },
    /// The page searched for longer than `TIME`.
    Late,
    /// The page could not be searched.
    Failed,
}

/// A search on its way to a page.
pub(super) struct Search {
    pub(super) asked: u64,
    pub(super) query: String,
    pub(super) from: usize,
    pub(super) step: i64,
}

/// `(query, from, step)`: marks the matches of `query` and goes `step` from the match `from`, or
/// to the first in view when it is 0. An empty query takes the marks away.
///
/// The marks are custom highlights: neither the page's elements nor its selection change. A match
/// may cross elements (`foo <b>bar</b>`), not blocks, and any white space stands for another.
const SCRIPT: &str = r#"(function (query, from, step) {
  var LIMIT = 10000;
  var paints = window.Highlight && window.CSS && CSS.highlights;
  var sheets = Array.from(document.adoptedStyleSheets || []);
  // A variable of this world: the page has none of it.
  var ours = window.sheet;
  if (paints) {
    CSS.highlights.delete('pluto-find');
    CSS.highlights.delete('pluto-find-active');
  }
  if (!query.trim() || !document.body) {
    var others = sheets.filter(function (sheet) { return sheet !== ours; });
    if (others.length < sheets.length) document.adoptedStyleSheets = others;
    return { active: 0, matches: 0 };
  }

  // The page's text, a NUL between two blocks, and where each text node starts in it.
  var skipped = /^(script|style|noscript|template|textarea|select|iframe|object|canvas|svg|audio|video)$/i;
  var text = '';
  var starts = [];
  var nodes = [];
  (function read(parent) {
    for (var node = parent.firstChild; node; node = node.nextSibling) {
      if (node.nodeType === 3) {
        starts.push(text.length);
        nodes.push(node);
        text += node.data;
      } else if (node.nodeType === 1 && !skipped.test(node.localName)) {
        var display = getComputedStyle(node).display;
        if (display === 'none') continue;
        var within = /^(inline|contents|ruby)$/.test(display) && node.localName !== 'br';
        if (!within) text += '\0';
        read(node);
        if (!within) text += '\0';
      }
    }
  })(document.body);

  function place(index) {
    var low = 0, high = starts.length - 1;
    while (low < high) {
      var middle = (low + high + 1) >> 1;
      if (starts[middle] <= index) low = middle; else high = middle - 1;
    }
    return [nodes[low], index - starts[low]];
  }

  var words = query.split(/\s+/).map(function (word) {
    return word.replace(/[\\^$.*+?()[\]{}|\/]/g, '\\$&');
  });
  var pattern = new RegExp(words.join('\\s+'), 'giu');
  var ranges = [];
  for (var match; ranges.length < LIMIT && (match = pattern.exec(text)); ) {
    var first = place(match.index);
    var last = place(match.index + match[0].length - 1);
    var range = document.createRange();
    range.setStart(first[0], first[1]);
    range.setEnd(last[0], last[1] + 1);
    var shown = getComputedStyle(first[0].parentElement).visibility === 'visible';
    if (shown && range.getClientRects().length) ranges.push(range);
  }
  if (!ranges.length) return { active: 0, matches: 0 };

  var active = from - 1 + step;
  if (!from) {
    active = ranges.findIndex(function (range) {
      return range.getBoundingClientRect().bottom > 0;
    });
    if (active < 0) active = 0;
  }
  active = ((active % ranges.length) + ranges.length) % ranges.length;
  var current = ranges[active];

  if (paints) {
    var all = new Highlight();
    ranges.forEach(function (range) { all.add(range); });
    var here = new Highlight(current);
    here.priority = 1;
    CSS.highlights.set('pluto-find', all);
    CSS.highlights.set('pluto-find-active', here);
    if (!ours) {
      ours = window.sheet = new CSSStyleSheet();
      ours.replaceSync(
        '::highlight(pluto-find){background-color:#ffff00;color:#000}' +
        '::highlight(pluto-find-active){background-color:#ff9632;color:#000}');
    }
    if (sheets.indexOf(ours) < 0) document.adoptedStyleSheets = sheets.concat(ours);
  }

  // Each box that scrolls brings it to its middle, unless it shows it already.
  for (var box = current.startContainer.parentElement; box; box = box.parentElement) {
    var root = box === document.scrollingElement;
    if (!root && (box === document.body || !/auto|scroll|hidden/.test(getComputedStyle(box).overflow))) {
      continue;
    }
    var view = root
      ? { top: 0, bottom: innerHeight, left: 0, right: innerWidth }
      : box.getBoundingClientRect();
    var at = current.getBoundingClientRect();
    var out = at.top < view.top || at.bottom > view.bottom;
    var aside = at.left < view.left || at.right > view.right;
    if (out || aside) {
      box.scrollBy({
        top: out ? (at.top + at.bottom - view.top - view.bottom) / 2 : 0,
        left: aside ? (at.left + at.right - view.left - view.right) / 2 : 0,
        behavior: 'instant',
      });
    }
  }
  return { active: active + 1, matches: ranges.length };
})"#;

/// The parameters of `Page.createIsolatedWorld` for the page whose main frame is `frame`.
pub(super) fn world(frame: &str) -> Value {
    json!({"frameId": frame, "worldName": WORLD})
}

/// The parameters of `Runtime.evaluate` that search the page in `world`.
pub(super) fn evaluate(search: &Search, world: i64) -> Value {
    let Search {
        query, from, step, ..
    } = search;
    let query = Value::from(query.as_str());
    json!({
        "expression": format!("{SCRIPT}({query},{from},{step})"),
        "contextId": world,
        "returnByValue": true,
        "timeout": TIME,
    })
}

/// What the browser's `message` says of the search `asked`.
pub(super) fn answer(asked: u64, message: &Value) -> Found {
    let value = &message["result"]["result"]["value"];
    let count = |name: &str| value[name].as_u64().and_then(|count| count.try_into().ok());
    let outcome = match (count("active"), count("matches")) {
        (Some(active), Some(matches)) if active <= matches => Outcome::Matches { active, matches },
        // V8's words for a script that its time limit ended.
        _ if message["error"]["message"] == "Execution was terminated" => Outcome::Late,
        _ => Outcome::Failed,
    };
    Found { asked, outcome }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_stays_a_string_of_the_script() {
        let typed = "a\"); alert(1) //\n\u{2028}\\";
        let search = Search {
            asked: 1,
            query: typed.into(),
            from: 3,
            step: -1,
        };
        let params = evaluate(&search, 9);
        let expression = params["expression"].as_str().expect("an expression");
        let call = expression.strip_prefix(SCRIPT).expect("the script first");
        let arguments = call.trim_start_matches('(').trim_end_matches(')');
        let read: Value = serde_json::from_str(&format!("[{arguments}]")).expect("plain values");
        assert_eq!(read, json!([typed, 3, -1]));
    }

    #[test]
    fn an_answer_that_is_not_a_count_is_not_a_page_without_a_match() {
        let page = |value: Value| json!({"result": {"result": {"value": value}}});
        let outcome = |message: &Value| {
            let found = answer(4, message);
            assert_eq!(found.asked, 4);
            found.outcome
        };
        let matches = |active, matches| Outcome::Matches { active, matches };
        let counted = page(json!({"active": 2, "matches": 5}));
        assert_eq!(outcome(&counted), matches(2, 5));
        let none = page(json!({"active": 0, "matches": 0}));
        assert_eq!(outcome(&none), matches(0, 0));
        let late = json!({"error": {"code": -32000, "message": "Execution was terminated"}});
        assert_eq!(outcome(&late), Outcome::Late);
        for strange in [
            json!({"error": {"message": "Cannot find context with specified id"}}),
            Value::Null,
            page(json!({"active": 9, "matches": 5})),
            page(json!({"active": -1, "matches": "many"})),
            page(json!([1, 2])),
        ] {
            assert_eq!(outcome(&strange), Outcome::Failed, "{strange}");
        }
    }

    /// Chromium alone runs the script: this reads that it takes away, before anything else, each
    /// mark that it sets.
    #[test]
    fn the_script_takes_away_every_mark_that_it_sets() {
        let (before, after) = SCRIPT
            .split_once("if (!query.trim()")
            .expect("an empty query ends there");
        let set = after.split("CSS.highlights.set('").skip(1);
        let names: Vec<&str> = set.map(|rest| rest.split('\'').next().unwrap()).collect();
        assert_eq!(names, ["pluto-find", "pluto-find-active"]);
        for name in names {
            let taken = format!("CSS.highlights.delete('{name}');");
            assert!(before.contains(&taken), "{name} stays on the page");
        }
    }
}
