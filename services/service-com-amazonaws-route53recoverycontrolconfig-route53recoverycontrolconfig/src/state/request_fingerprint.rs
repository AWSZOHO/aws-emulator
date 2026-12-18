// SPDX-License-Identifier: CC0-1.0

//! The string a `ClientToken` stands for: one create request's parameters, encoded so that
//! two requests encode alike exactly when they ask for the same thing.
//!
//! A `ClientToken` is honoured by comparing the fingerprint of the request it arrives on
//! with the fingerprint of the request that first spent it
//! ([`crate::state::TokenOutcome`]): equal means a retry of the same call and the first
//! resource is answered, different means the token was reused for another call and the
//! create is refused. That reading is only as good as the encoding: an encoding under which
//! two DIFFERENT requests can produce one string turns the refusal into a wrong success,
//! answering the second caller with a resource whose parameters are not the ones it asked
//! for.
//!
//! So a field is never joined on a separator character. Every value this service
//! fingerprints is a caller-supplied name, ARN, tag key or tag value, and the class the
//! request-body validator applies to them admits every printable ASCII character but
//! `;'<>&"` and whitespace ([`crate::service`]), so any separator chosen from that class
//! can also occur INSIDE a value. Each field is written length-prefixed instead,
//! `<byte length>:<value>`, which makes the encoding injective: reading it back is
//! unambiguous — take the digits up to the `:`, then exactly that many bytes — so one
//! encoded string comes from exactly one sequence of values, whatever characters they
//! carry.
//!
//! A list or a map is encoded into a fingerprint of its own and then appended as ONE
//! length-prefixed field ([`RequestFingerprint::nested`]), so nesting stays unambiguous for
//! the same reason.

use std::collections::HashMap;
use std::fmt::Write as _;

/// One create request's fingerprinted parameters, built field by field.
///
/// Values are appended in the order the caller adds them, so two fingerprints are
/// comparable only when the same operation built them from the same members in the same
/// order — which is how each create handler uses it: one builder per request, filled from
/// that operation's own members.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RequestFingerprint {
    encoded: String,
}

impl RequestFingerprint {
    /// An empty fingerprint, to be filled with the request's fields.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append one string field, length-prefixed so no character it carries can be read as
    /// the boundary between this field and the next.
    #[must_use]
    pub fn field(mut self, value: &str) -> Self {
        // The length is in BYTES and the value follows it verbatim, so the pair reads back
        // unambiguously for any UTF-8 value.
        let _ = write!(self.encoded, "{}:{value}", value.len());
        self
    }

    /// Append one field whose value is not a string — a number or a boolean — in its
    /// `Display` spelling.
    #[must_use]
    pub fn value(self, value: impl std::fmt::Display) -> Self {
        self.field(&value.to_string())
    }

    /// Append a whole fingerprint as ONE field, so a composite member's own fields can
    /// never be read as the fields around it.
    #[must_use]
    pub fn nested(self, nested: Self) -> Self {
        self.field(&nested.finish())
    }

    /// Append a list member: its elements in the order the request declared them, nested
    /// as one field. Order matters, as it does in the member itself.
    #[must_use]
    pub fn list<'a>(self, values: impl IntoIterator<Item = &'a str>) -> Self {
        self.nested(
            values
                .into_iter()
                .fold(Self::new(), |fingerprint, value| fingerprint.field(value)),
        )
    }

    /// Append a `Tags` map: every key and value as its own field, the pairs sorted by key
    /// so the same tag set written in another order is the same request, the whole nested
    /// as one field.
    ///
    /// The map's key targets the service's unconstrained string type and its value a type
    /// whose pattern admits every non-whitespace character
    /// (`smithy_query(query="shape",shape="__mapOf__stringMin0Max256PatternS")`), so a tag
    /// is exactly the kind of value that must not be joined on a separator.
    #[must_use]
    pub fn tags(self, tags: Option<&HashMap<String, String>>) -> Self {
        let mut pairs: Vec<(&str, &str)> = tags
            .map(|tags| {
                tags.iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        pairs.sort_unstable();
        self.nested(pairs.iter().fold(Self::new(), |fingerprint, (key, value)| {
            fingerprint.field(key).field(value)
        }))
    }

    /// The encoded string, as the token ledger stores and compares it.
    pub fn finish(self) -> String {
        self.encoded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a fingerprint from a list of fields.
    fn fields(values: &[&str]) -> String {
        values
            .iter()
            .fold(RequestFingerprint::new(), |fingerprint, value| {
                fingerprint.field(value)
            })
            .finish()
    }

    /// A tag set written as its `(key, value)` pairs.
    type TagPairs = &'static [(&'static str, &'static str)];

    /// A tag map from its pairs.
    fn tag_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// Two different field sequences never encode alike, whatever characters the values
    /// carry — including every character a separator could have been chosen from.
    #[test]
    fn different_fields_never_encode_alike() {
        // Rows: pairs of DIFFERENT field sequences that a separator-joined encoding
        // collides. The values are drawn from the class the request-body validator applies
        // to this service's string members (printable ASCII without `;'<>&"` and
        // whitespace, `crate::service`), which is what makes each candidate separator legal
        // inside a value; the last row uses this encoding's own punctuation.
        let rows: [(&[&str], &[&str]); 7] = [
            (&["a", "b"], &["a|b"]),
            (&["a|b", "c"], &["a", "b|c"]),
            (&["a", "b"], &["ab", ""]),
            (&["", "ab"], &["ab", ""]),
            (&["a=b", "c"], &["a", "b=c"]),
            (&["a,b", ""], &["a", ",b"]),
            (&["1:x"], &["1", "x"]),
        ];
        for (left, right) in rows {
            let case = format!("{left:?} vs {right:?}");
            let (encoded_left, encoded_right) = (fields(left), fields(right));
            assert_ne!(
                encoded_left, encoded_right,
                "case {case}: two different requests must not fingerprint alike, both got \
                 {encoded_left:?}"
            );
        }
    }

    /// The same field sequence always encodes alike, so a true retry is still a retry.
    #[test]
    fn the_same_fields_encode_alike() {
        for values in [
            vec!["a", "b"],
            vec!["a|b", "c=d,e"],
            vec![""],
            vec!["\u{1f600}", "name"],
        ] {
            let case = format!("{values:?}");
            assert_eq!(
                fields(&values),
                fields(&values),
                "case {case}: the same request must fingerprint alike"
            );
        }
    }

    /// A tag set fingerprints by its PAIRS, not by the string they render to: tag sets that
    /// a `key=value`, comma-joined rendering collides fingerprint differently, and the same
    /// set written in another insertion order fingerprints alike.
    #[test]
    fn tag_sets_fingerprint_by_their_pairs() {
        // Rows: pairs of tag sets an unescaped `key=value` join renders identically — a
        // delimiter inside a value, a delimiter inside a key, and a pair boundary moved.
        let colliding: [(TagPairs, TagPairs); 3] = [
            (&[("a", "b,c=d")], &[("a", "b"), ("c", "d")]),
            (&[("a=b", "c")], &[("a", "b=c")]),
            (&[("a", "b"), ("c", "d")], &[("a", "b,c=d")]),
        ];
        for (left, right) in colliding {
            let case = format!("{left:?} vs {right:?}");
            let encoded_left = RequestFingerprint::new().tags(Some(&tag_map(left))).finish();
            let encoded_right = RequestFingerprint::new()
                .tags(Some(&tag_map(right)))
                .finish();
            assert_ne!(
                encoded_left, encoded_right,
                "case {case}: different tag sets must not fingerprint alike, both got \
                 {encoded_left:?}"
            );
        }

        // The same set, inserted in the opposite order, is the same request.
        let forward = tag_map(&[("a", "1"), ("b", "2"), ("c", "3")]);
        let mut backward = HashMap::new();
        for (key, value) in [("c", "3"), ("b", "2"), ("a", "1")] {
            backward.insert(key.to_string(), value.to_string());
        }
        assert_eq!(
            RequestFingerprint::new().tags(Some(&forward)).finish(),
            RequestFingerprint::new().tags(Some(&backward)).finish(),
            "case one tag set in two insertion orders: it must fingerprint alike"
        );

        // No tags and an empty map are the same request; either differs from a map holding
        // a tag.
        assert_eq!(
            RequestFingerprint::new().tags(None).finish(),
            RequestFingerprint::new()
                .tags(Some(&HashMap::new()))
                .finish(),
            "case absent vs empty Tags: an absent map is an empty tag set"
        );
        assert_ne!(
            RequestFingerprint::new().tags(None).finish(),
            RequestFingerprint::new()
                .tags(Some(&tag_map(&[("a", "")])))
                .finish(),
            "case absent Tags vs one empty-valued tag: these are different requests"
        );
    }

    /// A list member fingerprints by its elements and their order, and a nested member's
    /// fields never bleed into the fields around it.
    #[test]
    fn lists_fingerprint_by_their_elements_and_order() {
        // Rows: pairs of list members a `,`-joined rendering collides, plus a reordering
        // and an empty list against a list holding the empty string.
        let rows: [(Vec<&str>, Vec<&str>); 4] = [
            (vec!["a,b"], vec!["a", "b"]),
            (vec!["a", "b"], vec!["a,b"]),
            (vec!["a", "b"], vec!["b", "a"]),
            (vec![], vec![""]),
        ];
        for (left, right) in rows {
            let case = format!("{left:?} vs {right:?}");
            let encoded_left = RequestFingerprint::new().list(left.iter().copied()).finish();
            let encoded_right = RequestFingerprint::new()
                .list(right.iter().copied())
                .finish();
            assert_ne!(
                encoded_left, encoded_right,
                "case {case}: different list members must not fingerprint alike, both got \
                 {encoded_left:?}"
            );
        }

        // A list's elements cannot be read as the field that follows the list.
        let nested = RequestFingerprint::new().list(["a"]).field("b").finish();
        let flat = RequestFingerprint::new().list(["a", "b"]).finish();
        assert_ne!(
            nested, flat,
            "case a list then a field vs a two-element list: these are different requests, \
             both got {nested:?}"
        );
    }
}
