//! Writing a note that is more than a line: the page an app shows in a web
//! view to write Markdown as it will look, and what the page says back. The
//! same page, not editable, shows a note that was written (ADR 0066).

use serde::Deserialize;

const PAGE: &str = include_str!("editor.html");
const MILKDOWN: &str = include_str!("editor_milkdown.js");
/// The letter a text is written and read in (ADR 0069).
const FONT: &str = include_str!("editor_font.css");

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
        .replace("/*FONT*/", FONT)
        .replace("/*MILKDOWN*/", MILKDOWN)
        .replace("/*TEXT*/", &in_a_script(&text))
}

/// What an app asks of the editor's page for the text where the cursor
/// is: the buttons over a text that is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditorAsk {
    /// The line becomes a heading: 1 is the largest, 3 the smallest offered.
    Heading { level: u8 },
    /// The line becomes an item of a list with dots.
    Bullets,
    /// The line becomes an item of a numbered list.
    Numbers,
    /// The line becomes plain text again.
    Text,
    /// What is selected is made bold, or no longer.
    Bold,
    /// A table of two columns and two rows is put in.
    Table,
    /// A row is added under the one the cursor is in.
    Row,
    /// A column is added after the one the cursor is in.
    Column,
    /// The row the cursor is in is taken away.
    DeleteRow,
    /// The column the cursor is in is taken away.
    DeleteColumn,
    /// The table the cursor is in is taken away, whole.
    DeleteTable,
}

/// The words the page runs to do what is asked.
#[uniffi::export]
pub fn editor_ask(ask: EditorAsk) -> String {
    match ask {
        EditorAsk::Heading { level } => format!("om.format(\"heading\", {})", level.clamp(1, 3)),
        EditorAsk::Bullets => "om.format(\"bullets\")".into(),
        EditorAsk::Numbers => "om.format(\"numbers\")".into(),
        EditorAsk::Text => "om.format(\"text\")".into(),
        EditorAsk::Bold => "om.format(\"bold\")".into(),
        EditorAsk::Table => "om.format(\"table\", { row: 2, col: 2 })".into(),
        EditorAsk::Row => "om.format(\"row\")".into(),
        EditorAsk::Column => "om.format(\"column\")".into(),
        EditorAsk::DeleteRow => "om.format(\"delete\", \"row\")".into(),
        EditorAsk::DeleteColumn => "om.format(\"delete\", \"column\")".into(),
        EditorAsk::DeleteTable => "om.format(\"delete\", \"table\")".into(),
    }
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
