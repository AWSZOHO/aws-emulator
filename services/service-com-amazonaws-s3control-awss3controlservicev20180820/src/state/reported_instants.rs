// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant a DOCUMENT of this service reports is rendered
//! at, and which elements report one.
//!
//! S3 Control reports an instant as a UTC ISO-8601 date-time ending in `Z` at
//! one-second resolution — an access point's `CreationDate`, an Access Grants
//! record's `CreatedAt`, a Batch Operations job's `CreationTime`,
//! `SuspendedDate` and `TerminationDate`, a vended credential's `Expiration` —
//! so the width is a property of the document this service writes rather than
//! of one member or of where the instant came from. A client that parses the
//! value with a fixed format, or compares it by shape, meets one form
//! everywhere; a consumer that treats the serialized text as canonical never
//! sees an instant the service would not have sent.
//!
//! The framework's restXml serializer renders a timestamp at whatever
//! resolution the VALUE carries, dropping only trailing zeros from its fraction
//! (`aws_smithy_types::date_time::Format::DateTime`), so an instant taken from
//! the clock is rendered with the microsecond fraction the host clock gave it.
//! That serializer is in the read-only vendored tree, so the rule is applied to
//! the finished document instead — [`with_second_resolution`], which
//! [`crate::service::reported_instants`] hands every response this service
//! answers through.
//!
//! Correcting the DOCUMENT rather than the stored value is what keeps the
//! records themselves at the resolution the clock gave them: a job listing
//! orders jobs newest-first by creation instant and resumes at a page token
//! naming one, so two jobs created in the same second keep the order they were
//! created in.
//!
//! The sibling Amazon S3 crate states the same rule for its own documents
//! (`service::wire`), with the same two scopes: only the elements the service
//! reports an instant in are looked at, and only text that reads back as an
//! instant is rewritten.

use ::aws_smithy_types::DateTime;

/// The elements a response document of this service reports an instant in.
///
/// Every `timestamp` member of this service's output shapes and of the shapes
/// those outputs reach, under the element name restXml writes it with — the
/// member's own name, none of them carrying an `@xmlName` override
/// (`smithy_query(query="shape", shape="Credentials,AsyncOperation,
/// LifecycleExpiration,Transition,S3ObjectMetadata,RegionalBucket,
/// JobDescriptor,S3CopyObjectOperation,JobManifestGeneratorFilter,
/// S3Retention")`). The generated schemas carry an operation's own members and
/// not the shapes they reach, so which elements a document reports a timestamp
/// in cannot be walked at serialization time; the catalog is stated here, and
/// the crate's `tests/all/reported_instant_resolution.rs` drives the elements a
/// client can reach over the wire.
///
/// A timestamp the CALLER sent and this service stored is here too, for the
/// reason every other one is: the form belongs to the document S3 Control
/// writes, so a copy job's `ModifiedSinceConstraint` reads back in the same
/// form that job's `CreationTime` does, however the request that stored it
/// spelled it.
pub const DOCUMENT_INSTANT_ELEMENTS: &[&str] = &[
    "CreatedAfter",
    "CreatedAt",
    "CreatedBefore",
    "CreationDate",
    "CreationTime",
    "Date",
    "Expiration",
    "HttpExpiresDate",
    "ModifiedSinceConstraint",
    "ObjectLockRetainUntilDate",
    "RetainUntilDate",
    "SuspendedDate",
    "TerminationDate",
    "UnModifiedSinceConstraint",
];

/// `document` with every instant it reports rendered at the resolution this
/// service reports one — a UTC ISO-8601 date-time ending in `Z` with no
/// sub-second fraction — or `None` when it reports none to correct.
///
/// A document that carries none of the elements the catalog names, or carries
/// nothing in them that reads back as an instant, is reported as needing
/// nothing, so a caller hands its response back exactly as its renderer wrote
/// it.
pub fn with_second_resolution(document: &str) -> Option<String> {
    let mut rendered = document.to_string();
    let mut corrected = false;
    for element in DOCUMENT_INSTANT_ELEMENTS {
        if let Some(next) = with_second_resolution_text(&rendered, element) {
            rendered = next;
            corrected = true;
        }
    }
    corrected.then_some(rendered)
}

/// `document` with the text of every `element` that reads back as an instant
/// re-rendered by [`at_second_resolution`], or `None` when nothing changed.
///
/// The text of an element is the run between its start and end tags, and an
/// instant carries no markup, so the run is read without a parser; text that
/// does NOT read back as an instant is left exactly as it is.
fn with_second_resolution_text(document: &str, element: &str) -> Option<String> {
    let open = format!("<{element}>");
    // A document that does not carry the element at all is left alone without
    // copying it: the catalog is walked for every response, and most responses
    // report no instant.
    if !document.contains(&open) {
        return None;
    }
    let close = format!("</{element}>");
    let mut rendered = String::with_capacity(document.len());
    let mut rest = document;
    let mut changed = false;
    while let Some(start) = rest.find(&open) {
        let after_open = start + open.len();
        let Some(text_length) = rest.get(after_open..).and_then(|tail| tail.find(&close)) else {
            break;
        };
        let text = rest.get(after_open..after_open + text_length)?;
        rendered.push_str(rest.get(..after_open)?);
        match at_second_resolution(text) {
            Some(instant) => {
                changed |= instant != text;
                rendered.push_str(&instant);
            }
            None => rendered.push_str(text),
        }
        rest = rest.get(after_open + text_length..)?;
    }
    rendered.push_str(rest);
    changed.then_some(rendered)
}

/// The instant `text` names, rendered at the resolution this service reports
/// one, or `None` for text that does not read back as an ISO-8601 instant at
/// all.
///
/// The whole second is the one the instant falls in (the calendar is the
/// library's), so the value reported is an instant that has passed rather than
/// one still to come: anything finer is resolution the document does not carry.
fn at_second_resolution(text: &str) -> Option<String> {
    let instant = DateTime::from_str(text, ::aws_smithy_types::date_time::Format::DateTime).ok()?;
    DateTime::from_secs(instant.secs())
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `document` as this rule reports it, whether or not it needed correcting.
    fn reported(document: &str) -> String {
        with_second_resolution(document).unwrap_or_else(|| document.to_string())
    }

    #[test]
    fn every_instant_a_document_reports_is_rendered_at_one_second() {
        // The rows differ along what the rule generalises over: which element
        // reports the instant, how much of a second the value carries (a
        // microsecond fraction, a millisecond one, a nanosecond one, none at
        // all), how many instants one document reports, and whether the
        // instant was minted by this service or sent by the caller and echoed.
        let cases: [(&str, &str, &str); 7] = [
            (
                "an access point creation date at microsecond resolution",
                "<GetAccessPointResult><CreationDate>2026-12-11T00:17:32.900228Z</CreationDate>\
                 </GetAccessPointResult>",
                "<GetAccessPointResult><CreationDate>2026-12-11T00:17:32Z</CreationDate>\
                 </GetAccessPointResult>",
            ),
            (
                "a value already at one second",
                "<GetAccessPointResult><CreationDate>2026-12-11T00:17:32Z</CreationDate>\
                 </GetAccessPointResult>",
                "<GetAccessPointResult><CreationDate>2026-12-11T00:17:32Z</CreationDate>\
                 </GetAccessPointResult>",
            ),
            (
                "a millisecond fraction",
                "<Job><CreationTime>2026-12-11T00:17:32.900Z</CreationTime></Job>",
                "<Job><CreationTime>2026-12-11T00:17:32Z</CreationTime></Job>",
            ),
            (
                "a nanosecond fraction",
                "<Job><CreationTime>2026-12-11T00:17:32.000000001Z</CreationTime></Job>",
                "<Job><CreationTime>2026-12-11T00:17:32Z</CreationTime></Job>",
            ),
            (
                "several instants, in several elements",
                "<Job><CreationTime>2026-12-11T00:17:32.5Z</CreationTime>\
                 <SuspendedDate>2026-12-11T00:17:33.25Z</SuspendedDate>\
                 <TerminationDate>2026-12-11T00:18:00.125Z</TerminationDate></Job>",
                "<Job><CreationTime>2026-12-11T00:17:32Z</CreationTime>\
                 <SuspendedDate>2026-12-11T00:17:33Z</SuspendedDate>\
                 <TerminationDate>2026-12-11T00:18:00Z</TerminationDate></Job>",
            ),
            (
                "the same element reported once per listed record",
                "<Jobs><member><CreationTime>2026-12-11T00:17:32.900228Z</CreationTime></member>\
                 <member><CreationTime>2026-12-11T00:17:33.1Z</CreationTime></member></Jobs>",
                "<Jobs><member><CreationTime>2026-12-11T00:17:32Z</CreationTime></member>\
                 <member><CreationTime>2026-12-11T00:17:33Z</CreationTime></member></Jobs>",
            ),
            (
                "an instant the caller sent and this service echoes",
                "<S3PutObjectCopy><ModifiedSinceConstraint>2026-01-02T03:04:05.678901Z\
                 </ModifiedSinceConstraint></S3PutObjectCopy>",
                "<S3PutObjectCopy><ModifiedSinceConstraint>2026-01-02T03:04:05Z\
                 </ModifiedSinceConstraint></S3PutObjectCopy>",
            ),
        ];

        for (case, rendered, expected) in cases {
            assert_eq!(
                reported(rendered),
                expected,
                "case {case:?}: expected every instant at one-second resolution, got {:?}",
                reported(rendered)
            );
            // Idempotent: a document already in this form says exactly what it
            // said, and is reported as needing nothing.
            assert_eq!(
                with_second_resolution(expected),
                None,
                "case {case:?}: expected a document already in this form to need no correction, \
                 got {:?}",
                with_second_resolution(expected)
            );
        }
    }

    #[test]
    fn nothing_but_an_instant_is_ever_rewritten() {
        // The rows are documents this service answers that carry no instant at
        // all, or carry text in an instant's element that is not one: every one
        // needs no correction and is reported byte for byte.
        let cases: [(&str, &str); 5] = [
            (
                "a document reporting no instant",
                "<GetAccessPointPolicyResult><Policy>{\"Version\":\"2012-10-17\"}</Policy>\
                 </GetAccessPointPolicyResult>",
            ),
            (
                "a policy document that happens to name an instant",
                "<GetAccessPointPolicyResult><Policy>{\"Condition\":{\"DateLessThan\":\
                 {\"aws:CurrentTime\":\"2026-12-11T00:17:32.900228Z\"}}}</Policy>\
                 </GetAccessPointPolicyResult>",
            ),
            (
                "a value in an instant's element that is not an instant",
                "<Job><CreationTime>not-an-instant</CreationTime></Job>",
            ),
            (
                "an empty instant element",
                "<Job><CreationTime></CreationTime></Job>",
            ),
            (
                "a failure envelope",
                "<ErrorResponse><Error><Code>NoSuchAccessPoint</Code></Error></ErrorResponse>",
            ),
        ];

        for (case, rendered) in cases {
            assert_eq!(
                with_second_resolution(rendered),
                None,
                "case {case:?}: expected the document to need no correction, got {:?}",
                with_second_resolution(rendered)
            );
        }
    }

    #[test]
    fn the_catalog_names_each_element_once_in_order() {
        let mut sorted = DOCUMENT_INSTANT_ELEMENTS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted, DOCUMENT_INSTANT_ELEMENTS,
            "expected the catalog to name each element once, in order, got \
             {DOCUMENT_INSTANT_ELEMENTS:?}"
        );
    }
}
