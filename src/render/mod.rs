mod diff;
mod json_escape;
mod tree;

pub(crate) use diff::render_diff_text;
pub(crate) use json_escape::escape_json_invisible;

use std::borrow::Cow;

pub(crate) use tree::{render_trace_tree_text, span_branches};

pub(crate) fn is_invisible_format(character: char) -> bool {
    matches!(
        character,
        '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{2028}'..='\u{2029}'
            | '\u{115f}'..='\u{1160}' | '\u{3164}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

pub(crate) fn single_line(value: &str) -> Cow<'_, str> {
    if !value
        .chars()
        .any(|character| character.is_control() || is_invisible_format(character))
    {
        return Cow::Borrowed(value);
    }
    let mut line = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_control() || is_invisible_format(character) {
            line.extend(character.escape_default());
        } else {
            line.push(character);
        }
    }
    Cow::Owned(line)
}
