//! Writing a note that is more than a line: the page an app shows in a web
//! view to write Markdown as it will look, and what the page says back. The
//! same page, not editable, shows a note that was written (ADR 0066).

use serde::Deserialize;

const PAGE: &str = include_str!("editor.html");
const MILKDOWN: &str = include_str!("editor_milkdown.js");

/// What the editor's page says to the app that shows it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, uniffi::Enum)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditorSaid {
    /// The text is on screen.
    Ready,
    /// What the text has become, as Markdown, said after each change.
    Changed { text: String },
    /// How tall the text is, in the page's own points, for an app that
    /// shows it whole among other things.
    Height { px: u32 },
}

/// The page that shows `text`, which is Markdown, as it will look: to be
/// written in when `editable`, and only read otherwise; in light ink when
/// `dark`, for an app that draws it on something dark. It is shown as
/// coming from [`crate::player::player_origin`].
#[uniffi::export]
pub fn editor_page(text: String, editable: bool, dark: bool) -> String {
    let said = |yes: bool| if yes { "true" } else { "false" };
    // The text last: nothing written in a note is read as a place to fill.
    PAGE.replace("/*EDITABLE*/", said(editable))
        .replace("/*DARK*/", said(dark))
        .replace("/*MILKDOWN*/", MILKDOWN)
        .replace("/*TEXT*/", &in_a_script(&text))
}

/// What the page said, if it is something an editor says.
#[uniffi::export]
pub fn editor_said(message: String) -> Option<EditorSaid> {
    serde_json::from_str(&message).ok()
}

/// Text as a JavaScript string that nothing in it can end: neither the
/// string, nor the script it is written in.
fn in_a_script(text: &str) -> String {
    serde_json::Value::from(text)
        .to_string()
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
