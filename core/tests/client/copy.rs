//! The text an entry is written as, in the copy on disk.

use om_core::{copy::text, entry::Entry};
use serde_json::json;

#[test]
fn an_entry_is_written_with_everything_that_can_be_read_of_it() {
    let spoken: Entry = serde_json::from_value(json!({
        "id": "a", "kind": "voice",
        "occurred_at": "2026-12-29T15:00:00Z", "recorded_at": "2026-12-29T15:00:01Z",
        "parent_id": "b", "blob": null, "transcription": "done",
        "transcript": { "text": "Water the tomatoes.", "model": "m" },
    }))
    .unwrap();
    assert_eq!(
        text(&spoken),
        "---\nid: a\nkind: voice\noccurred_at: 2026-12-29T15:00:00Z\nabout: b\n---\n\n## Transcript\n\nWater the tomatoes.\n"
    );

    let drawn: Entry = serde_json::from_value(json!({
        "id": "c", "kind": "image", "scope": "garden", "body": "The plan.",
        "occurred_at": "2026-12-29T15:00:00Z", "recorded_at": "2026-12-29T15:00:01Z",
        "blob": null, "transcript": null, "transcription": null,
        "description": { "text": "Two beds and a path.", "model": "m", "doubts": ["a word by the gate", "a date"] },
    }))
    .unwrap();
    assert_eq!(
        text(&drawn),
        concat!(
            "---\nid: c\nkind: image\noccurred_at: 2026-12-29T15:00:00Z\nscope: garden\n---\n",
            "\nThe plan.\n",
            "\n## What the picture shows\n\nTwo beds and a path.\n",
            "\nUnsure: a word by the gate\n",
            "\nUnsure: a date\n",
        )
    );
}
