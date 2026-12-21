// SPDX-License-Identifier: CC0-1.0

//! The LAYOUT AWS stores a catalog policy's document in, and so the text a read of one
//! of its versions serves.
//!
//! `GetPolicyVersion` returns "the policy document", URL-encoded per RFC 3986, as the
//! service holds it — the bytes, not an equivalent document: a client that hashes,
//! diffs or displays a managed policy's text compares those bytes with AWS's. AWS
//! publishes and stores the documents of its own catalog in the layout the policy
//! editor writes, one member of an object per line, two spaces of indentation per
//! nesting level and a space after each member's name, which is the layout written
//! here.
//!
//! The catalog's tables carry each policy's document as its CONTENT — the statements
//! AWS publishes for it ([`super::AwsManagedPolicy::document`]) — and this writes that
//! content out in the layout above, so one rule decides the layout of every entry
//! instead of each row carrying its own copy of it. The content itself is untouched:
//! the member order, the values and the statement structure are the entry's.
//!
//! Only AWS's OWN catalog is laid out here. A policy this account created is held as
//! the account wrote it, which is a different store and a different rule.

// This emulator's reading of a JSON document that keeps every object's members in the
// order the text declares them, which is what makes the layout below a re-layout of the
// same document rather than a reordering of it (a general-purpose JSON value sorts an
// object's members, so `Version` would follow `Statement`).
use ::service_common::ordered_json::Document;

/// `document` in the layout AWS stores a catalog policy's document in: every member of
/// an object on its own line, two spaces of indentation per nesting level, a space
/// after each member's name, and each element of an array on its own line.
///
/// The layout is the maintained serializer's pretty form, over the order-preserving
/// reading above, so neither the layout nor the escaping of the text is written by
/// hand here. Text that is not JSON at all is returned as it stands: this is a layout,
/// not a validation, and nothing in the catalog may be laid out into something a client
/// could not parse.
#[must_use]
pub fn published_document_layout(document: &str) -> String {
    Document::read(document)
        .ok()
        .and_then(|parsed| ::serde_json::to_string_pretty(&parsed).ok())
        .unwrap_or_else(|| document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a catalog policy's document is stored in AWS's publication layout — a member
    /// of an object per line, two spaces per nesting level, a space after each member's
    /// name — with the document's own content, order included, untouched.
    #[test]
    fn a_catalog_document_is_laid_out_as_aws_stores_it() {
        // The rows differ along what the rule generalises over: the nesting of the
        // document (a flat object, a statement list, a list of values, a condition block),
        // the number of statements, an empty collection, and text that is no document at
        // all.
        let rows: [(&str, &str, &str); 6] = [
            (
                "one statement whose values are strings",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#,
                "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \
                 \"Effect\": \"Allow\",\n      \"Action\": \"*\",\n      \"Resource\": \"*\"\n    \
                 }\n  ]\n}",
            ),
            (
                "an action list, whose elements stand one per line",
                r#"{"Statement":[{"Action":["s3:Get*","s3:List*"]}]}"#,
                "{\n  \"Statement\": [\n    {\n      \"Action\": [\n        \"s3:Get*\",\n        \
                 \"s3:List*\"\n      ]\n    }\n  ]\n}",
            ),
            (
                "two statements",
                r#"{"Statement":[{"Effect":"Allow"},{"Effect":"Deny"}]}"#,
                "{\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\"\n    },\n    {\n      \
                 \"Effect\": \"Deny\"\n    }\n  ]\n}",
            ),
            (
                "a condition block, which nests one level further",
                r#"{"Statement":[{"Condition":{"StringEquals":{"aws:PrincipalOrgID":"o-1"}}}]}"#,
                "{\n  \"Statement\": [\n    {\n      \"Condition\": {\n        \
                 \"StringEquals\": {\n          \"aws:PrincipalOrgID\": \"o-1\"\n        }\n      \
                 }\n    }\n  ]\n}",
            ),
            (
                "an empty statement list",
                r#"{"Version":"2012-10-17","Statement":[]}"#,
                "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": []\n}",
            ),
            (
                "text that is not a JSON document at all",
                "not a document",
                "not a document",
            ),
        ];

        for (case, carried, expected) in rows {
            let actual = published_document_layout(carried);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the stored layout {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE as an invariant: the layout is a fixed point — laying out a document already
    /// stored in it changes nothing — and it never changes the document's content, so the
    /// text parses to the same policy it was carried as.
    #[test]
    fn laying_out_a_stored_document_changes_nothing_about_it() {
        // Every document the catalog carries is a case, so the invariant is asserted over
        // the whole table rather than over a row of it.
        for entry in super::super::AWS_MANAGED_POLICIES {
            let Some(carried) = entry.document else {
                continue;
            };
            let case = entry.arn();
            let stored = published_document_layout(carried);
            let again = published_document_layout(&stored);
            assert_eq!(
                again, stored,
                "case {case:?}: laying out a stored document must change nothing, got \
                 {again:?}"
            );
            let carried_value: ::serde_json::Value = ::serde_json::from_str(carried)
                .unwrap_or_else(|error| panic!("case {case:?}: the carried document must be JSON: {error}"));
            let stored_value: ::serde_json::Value = ::serde_json::from_str(&stored)
                .unwrap_or_else(|error| panic!("case {case:?}: the stored document must be JSON: {error}"));
            assert_eq!(
                stored_value, carried_value,
                "case {case:?}: the layout must not change what the document says, got \
                 {stored:?}"
            );
            assert!(
                stored.contains('\n'),
                "case {case:?}: a stored document is written one member per line, got \
                 {stored:?}"
            );
        }
    }
}
