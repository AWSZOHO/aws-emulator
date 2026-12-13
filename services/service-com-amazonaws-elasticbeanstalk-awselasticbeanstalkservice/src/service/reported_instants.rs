// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service's response documents report is
//! rendered at, and which elements report one.
//!
//! Elastic Beanstalk reports an instant as a UTC ISO-8601 date-time ending in `Z`
//! with a THREE-DIGIT fractional-second field — millisecond resolution, the three
//! digits written whether or not the instant falls on a whole millisecond or on a
//! whole second. The width belongs to the DOCUMENT this service writes rather than
//! to one member or to where the instant came from: an application's `DateCreated`
//! and `DateUpdated`, an application version's, a configuration set's, an
//! environment's, a platform version's, an event's `EventDate`, a managed action's
//! `WindowStartTime`, a managed action's `ExecutedTime` and `FinishedTime`, an
//! instance's `LaunchedAt`, a health report's `RefreshedAt`, retrieved environment
//! information's `SampleTimestamp` and a deployment's `DeploymentTime`. A client
//! parsing one with a fixed-width reader, comparing one by shape, or sending one
//! back as a window bound meets the same form everywhere.
//!
//! The framework's awsQuery/XML serializer renders a timestamp at whatever
//! resolution the VALUE carries and drops trailing zeros from its fraction
//! (`aws_smithy_types::date_time::Format::DateTime`, applied in
//! `vendor/smithy-schema-server/src/xml.rs`'s `write_timestamp`), so an instant
//! taken from the clock went out with the host clock's microsecond fraction, and an
//! instant that happened to fall on a whole second went out with none at all — two
//! widths, neither of them this service's. That serializer is in the read-only
//! vendored tree, so the rule is applied to the finished document instead:
//! [`as_reported`], which [`crate::service::query_error_envelope`] hands every
//! response this service answers through.
//!
//! Correcting the DOCUMENT rather than the stored value is what keeps the records
//! themselves at the resolution the clock gave them, which is what the event log's
//! window is resolved at ([`crate::state::instant_key`]): truncating to the
//! millisecond is monotone, so a bound a client copies out of a reported instant
//! still selects exactly the records the report dates at or after it.
//!
//! The sibling Amazon S3 and S3 Control crates state the same rule for their own
//! documents at their own resolution (`service::wire`,
//! `state::reported_instants`), with the same two scopes: only the elements the
//! model reports an instant in are looked at, and only text that reads back as an
//! instant is rewritten.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::aws_smithy_types::body::SdkBody;
use ::aws_smithy_types::DateTime;
use ::service_common::date_time_json::{date_time_text_with, FractionalSeconds};

/// The elements a response document of this service reports an instant in.
///
/// Every `timestamp` member of this service's output shapes and of the shapes those
/// outputs reach, under the element name awsQuery writes it with — the member's own
/// name, none of them carrying an `@xmlName` override
/// (`smithy_query(query="shape", shape="ApplicationDescription,
/// ApplicationVersionDescription,ConfigurationSettingsDescription,
/// EnvironmentDescription,PlatformDescription,EventDescription,ManagedAction,
/// ManagedActionHistoryItem,SingleInstanceHealth,EnvironmentInfoDescription,
/// Deployment,DescribeEnvironmentHealthResult,DescribeInstancesHealthResult")`).
/// The generated schemas carry an operation's own members and not the shapes they
/// reach, so which elements a document reports a timestamp in cannot be walked at
/// serialization time; the catalog is stated here, and the crate's
/// `tests/all/reported_instant_resolution.rs` drives the elements a client can
/// reach over the wire.
pub const DOCUMENT_INSTANT_ELEMENTS: &[&str] = &[
    "DateCreated",
    "DateUpdated",
    "DeploymentTime",
    "EventDate",
    "ExecutedTime",
    "FinishedTime",
    "LaunchedAt",
    "RefreshedAt",
    "SampleTimestamp",
    "WindowStartTime",
];

/// `response` with every instant its document reports rendered at the resolution
/// this service reports one.
///
/// Status, headers and every other byte of the body are left exactly as the
/// renderer wrote them; a response whose document reports no instant to correct is
/// returned untouched. A `content-length` the renderer announced is corrected
/// rather than left stale, the way
/// [`crate::service::query_error_envelope::with_request_id`] corrects it.
pub fn as_reported(mut response: RtResponse) -> RtResponse {
    let rewritten = {
        // A document is built in memory by its renderer, so the bytes are readable
        // here; a streamed body is not one of this service's documents.
        let Some(bytes) = response.body().bytes() else {
            return response;
        };
        let Ok(text) = ::std::str::from_utf8(bytes) else {
            return response;
        };
        match with_millisecond_resolution(text) {
            Some(rewritten) => rewritten,
            None => return response,
        }
    };
    if response.headers().get("content-length").is_some() {
        let length = rewritten.len().to_string();
        let _ = response.headers_mut().try_insert("content-length", length);
    }
    *response.body_mut() = SdkBody::from(rewritten);
    response
}

/// `document` with every instant it reports rendered at the resolution this service
/// reports one — a UTC ISO-8601 date-time ending in `Z` with exactly three
/// fractional-second digits — or `None` when it reports none to correct.
///
/// A document that carries none of the elements the catalog names, or carries
/// nothing in them that reads back as an instant, is reported as needing nothing,
/// so a caller hands its response back exactly as its renderer wrote it.
pub fn with_millisecond_resolution(document: &str) -> Option<String> {
    let mut rendered = document.to_string();
    let mut corrected = false;
    for element in DOCUMENT_INSTANT_ELEMENTS {
        if let Some(next) = with_millisecond_resolution_text(&rendered, element) {
            rendered = next;
            corrected = true;
        }
    }
    corrected.then_some(rendered)
}

/// `document` with the text of every `element` that reads back as an instant
/// re-rendered by [`at_millisecond_resolution`], or `None` when nothing changed.
///
/// The text of an element is the run between its start and end tags, and an instant
/// carries no markup, so the run is read without a parser; text that does NOT read
/// back as an instant is left exactly as it is.
fn with_millisecond_resolution_text(document: &str, element: &str) -> Option<String> {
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
        match at_millisecond_resolution(text) {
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

/// The instant `text` names, rendered at the resolution this service reports one, or
/// `None` for text that does not read back as an ISO-8601 instant at all.
///
/// The whole second is the library's own calendar rendering and the fraction is the
/// instant's milliseconds, truncated rather than rounded, so the value reported is
/// an instant that has passed rather than one still to come: anything finer is
/// resolution the document does not carry. The rendering is the tree's one
/// millisecond date-time rendering, so every service answering this form writes one
/// text.
fn at_millisecond_resolution(text: &str) -> Option<String> {
    let instant = DateTime::from_str(text, ::aws_smithy_types::date_time::Format::DateTime).ok()?;
    date_time_text_with(&instant, FractionalSeconds::Milliseconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `document` as this rule reports it, whether or not it needed correcting.
    fn reported(document: &str) -> String {
        with_millisecond_resolution(document).unwrap_or_else(|| document.to_string())
    }

    /// RULE: every instant a document of this service reports carries exactly three
    /// fractional-second digits and a `Z`.
    #[test]
    fn every_instant_a_document_reports_is_rendered_at_one_millisecond() {
        // The rows differ along what the rule generalises over: which element
        // reports the instant, how much of a second the value carries (a
        // microsecond fraction, a millisecond one, a nanosecond one, a single
        // tenth, none at all), how many instants one document reports, and whether
        // the record is a create's own answer or an element of a listed one.
        let cases: [(&str, &str, &str); 8] = [
            (
                "an application creation date at microsecond resolution",
                "<CreateApplicationResult><Application>\
                 <DateCreated>2026-12-10T06:48:38.911565Z</DateCreated>\
                 <DateUpdated>2026-12-10T06:48:38.911565Z</DateUpdated>\
                 </Application></CreateApplicationResult>",
                "<CreateApplicationResult><Application>\
                 <DateCreated>2026-12-10T06:48:38.911Z</DateCreated>\
                 <DateUpdated>2026-12-10T06:48:38.911Z</DateUpdated>\
                 </Application></CreateApplicationResult>",
            ),
            (
                "a value already at one millisecond",
                "<Application><DateCreated>2026-12-10T06:48:38.911Z</DateCreated></Application>",
                "<Application><DateCreated>2026-12-10T06:48:38.911Z</DateCreated></Application>",
            ),
            (
                "an instant on the whole second, which the serializer writes bare",
                "<Application><DateCreated>2026-12-10T06:48:38Z</DateCreated></Application>",
                "<Application><DateCreated>2026-12-10T06:48:38.000Z</DateCreated></Application>",
            ),
            (
                "a single tenth of a second",
                "<ApplicationVersion><DateUpdated>2026-12-10T06:48:38.5Z</DateUpdated>\
                 </ApplicationVersion>",
                "<ApplicationVersion><DateUpdated>2026-12-10T06:48:38.500Z</DateUpdated>\
                 </ApplicationVersion>",
            ),
            (
                "a nanosecond fraction, which is truncated and not rounded",
                "<Event><EventDate>2026-12-10T06:48:38.000999999Z</EventDate></Event>",
                "<Event><EventDate>2026-12-10T06:48:38.000Z</EventDate></Event>",
            ),
            (
                "several instants, in several elements",
                "<ManagedActionHistoryItem>\
                 <ExecutedTime>2026-12-10T06:48:38.911565Z</ExecutedTime>\
                 <FinishedTime>2026-12-10T06:49:00.25Z</FinishedTime>\
                 </ManagedActionHistoryItem>",
                "<ManagedActionHistoryItem>\
                 <ExecutedTime>2026-12-10T06:48:38.911Z</ExecutedTime>\
                 <FinishedTime>2026-12-10T06:49:00.250Z</FinishedTime>\
                 </ManagedActionHistoryItem>",
            ),
            (
                "the same element reported once per listed record",
                "<ConfigurationSettings><member><DateCreated>2026-12-10T06:48:36.160037Z\
                 </DateCreated></member><member><DateCreated>2026-12-10T06:48:37.1Z\
                 </DateCreated></member></ConfigurationSettings>",
                "<ConfigurationSettings><member><DateCreated>2026-12-10T06:48:36.160Z\
                 </DateCreated></member><member><DateCreated>2026-12-10T06:48:37.100Z\
                 </DateCreated></member></ConfigurationSettings>",
            ),
            (
                "an instant reported beside one that is not a timestamp",
                "<EnvironmentInfo><Ec2InstanceId>i-0abc</Ec2InstanceId>\
                 <SampleTimestamp>2026-12-10T06:48:38.911565Z</SampleTimestamp>\
                 </EnvironmentInfo>",
                "<EnvironmentInfo><Ec2InstanceId>i-0abc</Ec2InstanceId>\
                 <SampleTimestamp>2026-12-10T06:48:38.911Z</SampleTimestamp>\
                 </EnvironmentInfo>",
            ),
        ];

        for (case, rendered, expected) in cases {
            assert_eq!(
                reported(rendered),
                expected,
                "case {case:?}: expected every instant at millisecond resolution, got {:?}",
                reported(rendered)
            );
            // Idempotent: a document already in this form says exactly what it
            // said, and is reported as needing nothing.
            assert_eq!(
                with_millisecond_resolution(expected),
                None,
                "case {case:?}: expected a document already in this form to need no \
                 correction, got {:?}",
                with_millisecond_resolution(expected)
            );
        }
    }

    /// RULE: nothing but an instant in one of the catalog's elements is rewritten.
    #[test]
    fn nothing_but_an_instant_is_ever_rewritten() {
        // The rows are documents this service answers that carry no instant at all,
        // or carry text in an instant's element that is not one: every one needs no
        // correction and is reported byte for byte.
        let cases: [(&str, &str); 5] = [
            (
                "a document reporting no instant",
                "<CheckDNSAvailabilityResult><Available>true</Available>\
                 </CheckDNSAvailabilityResult>",
            ),
            (
                "an instant in an element that reports no timestamp",
                "<EnvironmentInfo><Message>https://bundle?expires=2026-12-10T06:48:38.911565Z\
                 </Message></EnvironmentInfo>",
            ),
            (
                "a value in an instant's element that is not an instant",
                "<Event><EventDate>not-an-instant</EventDate></Event>",
            ),
            (
                "an empty instant element",
                "<Application><DateCreated></DateCreated></Application>",
            ),
            (
                "a failure envelope",
                "<ErrorResponse><Error><Code>InvalidParameterValue</Code></Error>\
                 </ErrorResponse>",
            ),
        ];

        for (case, rendered) in cases {
            assert_eq!(
                with_millisecond_resolution(rendered),
                None,
                "case {case:?}: expected the document to need no correction, got {:?}",
                with_millisecond_resolution(rendered)
            );
        }
    }

    /// The catalog names each element once, in order, so a reader can find one.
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
