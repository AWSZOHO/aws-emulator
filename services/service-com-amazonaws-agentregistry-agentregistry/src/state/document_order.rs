// SPDX-License-Identifier: CC0-1.0

//! The order this service reads a `Document` object's members in.
//!
//! A `Document` object is an unordered map, whose own iteration order says nothing: two
//! containers holding the same members can yield them in different orders, and so can two
//! instances of one container. So everything this service reads out of such an object it
//! reads in KEY ORDER, through [`in_key_order`] — the term a malformed metadata filter is
//! refused by, and the canonical text a resuming pagination token is matched against, are
//! both the members of one expression in one order, rather than two orders of the same
//! document that nothing forces to agree.

use std::collections::HashMap;

use ::aws_smithy_types::Document;

/// The members of one `Document` object in KEY ORDER, because the object is an unordered
/// map whose own iteration order says nothing — so what this service reads out of one, and
/// how it answers for it, is the same for every container holding the same members.
///
/// For a container a caller's own request carries, whose breadth the reader bounds before
/// this is reached.
pub fn in_key_order(entries: &HashMap<String, Document>) -> Vec<(&str, &Document)> {
    let mut members: Vec<(&str, &Document)> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value))
        .collect();
    members.sort_unstable_by_key(|(key, _)| *key);
    members
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `Document` object holding `members`, inserted in the order given.
    fn object(members: &[&str]) -> Document {
        let mut entries = HashMap::new();
        for key in members {
            entries.insert((*key).to_string(), Document::String((*key).to_string()));
        }
        Document::Object(entries)
    }

    /// The members come back ordered by key, and each key beside the value it holds —
    /// whatever order the container yields them in and whatever order they were written in.
    ///
    /// The rows span what the ordering has to separate: nothing at all, one member, members
    /// written in the reverse of their key order, the operator and logical names a metadata
    /// filter is written with (`$and` sorting before `$eq`, `$in` before `$ne`), names one of
    /// which is a prefix of another, and names differing only in case — which sort by the
    /// byte order a key order is taken in, upper case first.
    #[test]
    fn a_document_objects_members_are_read_in_key_order() {
        // (case, the members as the container was written, their key order)
        let cases: [(&str, &[&str], &[&str]); 7] = [
            ("no member", &[], &[]),
            ("one member", &["name"], &["name"]),
            (
                "members written in reverse of their key order",
                &["zzz", "mmm", "aaa"],
                &["aaa", "mmm", "zzz"],
            ),
            (
                "the logical operators of the filter grammar",
                &["$or", "$and"],
                &["$and", "$or"],
            ),
            (
                "the field-level operators of the filter grammar",
                &["$ne", "$in", "$eq"],
                &["$eq", "$in", "$ne"],
            ),
            (
                "a name that is a prefix of another",
                &["customMetadata.environment", "customMetadata.env"],
                &["customMetadata.env", "customMetadata.environment"],
            ),
            (
                "names differing only in case",
                &["recordId", "RecordId"],
                &["RecordId", "recordId"],
            ),
        ];
        for (case, written, key_order) in cases {
            let Document::Object(entries) = object(written) else {
                panic!("case {case:?}: the fixture is an object");
            };
            let members = in_key_order(&entries);
            let read: Vec<&str> = members.iter().map(|(key, _)| *key).collect();
            assert_eq!(
                read, key_order,
                "case {case:?}: expected the members in key order {key_order:?}, got {read:?}"
            );
            for (key, value) in members {
                assert_eq!(
                    value,
                    &Document::String(key.to_string()),
                    "case {case:?}: expected key {key:?} beside its own value, got {value:?}"
                );
            }
        }
    }
}
