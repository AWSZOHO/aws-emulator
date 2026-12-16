// SPDX-License-Identifier: CC0-1.0

//! What a document body with NO DOCUMENT TREE states about the document itself.
//!
//! A document's `Description` is always the one its CONTENT states — no document write
//! carries a description member of its own, so `CreateDocument` and `UpdateDocument` derive
//! it from the body they were handed, the way they derive the schema version and the
//! parameters ([`super::parse_document_content`]). For a `JSON` or `YAML` body that is the
//! `description` its tree declares; a `TEXT` body has no tree, and this is where a read gets
//! the description from for it.
//!
//! The one `TEXT` body this service serves is a Change Calendar entry, whose calendar-level
//! description is read by the maintained iCalendar reader beside the rest of that entry
//! ([`super::change_calendar::calendar_description`]); content of a type that is no calendar
//! states no description this way, rather than having one guessed out of free text.

use super::change_calendar::{calendar_description, CHANGE_CALENDAR_DOCUMENT_TYPE};

/// The `Description` a `document_type` document whose body carries no document tree states,
/// or `None` when it states none.
#[must_use]
pub fn text_body_description(content: &str, document_type: &str) -> Option<String> {
    if document_type != CHANGE_CALENDAR_DOCUMENT_TYPE {
        return None;
    }
    calendar_description(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the description a body with no document tree states is the calendar description
    /// its entry declares, for a Change Calendar document and for no other type.
    #[test]
    fn a_calendar_entrys_own_description_is_the_documents() {
        let entry = |description: &str| {
            format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-CALENDAR-TYPE:DEFAULT_OPEN\r\n\
                 X-WR-CALDESC:{description}\r\nEND:VCALENDAR"
            )
        };
        // (case, the content, the document type, what it states)
        let rows: Vec<(&str, String, &str, Option<&str>)> = vec![
            (
                "a calendar stating a description",
                entry("weekly change window"),
                CHANGE_CALENDAR_DOCUMENT_TYPE,
                Some("weekly change window"),
            ),
            (
                "a calendar stating one with punctuation",
                entry("Q3 freeze: no changes, 09:00-17:00"),
                CHANGE_CALENDAR_DOCUMENT_TYPE,
                Some("Q3 freeze: no changes, 09:00-17:00"),
            ),
            (
                "a calendar stating none",
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR".to_string(),
                CHANGE_CALENDAR_DOCUMENT_TYPE,
                None,
            ),
            (
                "free text that is no calendar at all",
                "just some text".to_string(),
                CHANGE_CALENDAR_DOCUMENT_TYPE,
                None,
            ),
            (
                "a document of another type carrying the same bytes",
                entry("weekly change window"),
                "Command",
                None,
            ),
        ];

        for (case, content, document_type, expected) in rows {
            let stated = text_body_description(&content, document_type);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
