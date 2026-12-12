// SPDX-License-Identifier: CC0-1.0

//! The value a constraint clause QUOTES: the whole one the request carried.
//!
//! An AWS constraint clause states the value that broke the constraint as the request sent
//! it — `Value '<the submitted value>' at '<member>' failed to satisfy constraint: …` —
//! however long that value was. The framework's constraint walk renders it through a ceiling
//! of its own (a byte-bounded prefix plus `... [<n> bytes]`,
//! `vendor/smithy-schema-server/src/constraints.rs`), which is wire text AWS never emits: a
//! caller comparing the echo against what it sent cannot find its own value in it, and a
//! caller fixing the parameter from the clause is shown a value it never submitted.
//!
//! The restoring RULE is the shared one
//! ([`service_common::validation_message::quoting_the_whole_submitted_value`]): a clause is
//! restored only when the text the walk stored IS that value's elision — the value itself, or
//! a prefix of it plus the marker naming its byte count — so a clause the walk wrote from
//! anything else keeps the framework's own text. What this module supplies is the VALUES to
//! restore from, for the seam Route 53 words its refusals in.
//!
//! Where they come from: [`service_common::quoted_refusals`] is the shared wrapper for this,
//! and it re-reads the request through the framework's own deserializer — which takes the
//! OPERATION's input type, so it wraps one operation at a time. Route 53 words every refusal
//! of every one of its operations in ONE seam
//! ([`crate::service::EmulatedService::override_refusal`], which the framework hands no
//! request at all), so the values are collected from the request's URI instead and put in
//! scope around that request's whole run ([`serving`], called from
//! [`crate::service::envelope::ErrorEnvelope`]) — the same way the other renderings of this
//! service's refusals carry the one request fact they need
//! ([`crate::service::validation_field`], [`crate::service::tag_resource_id`]).
//!
//! WHAT IS RESTORED, and what is not: every value the URI carries — each path segment and
//! each query parameter's value, decoded as the codec that reads the request decodes them —
//! is offered to that rule, so a clause about a member bound to the URI quotes the caller's
//! own bytes. A clause about a member that arrived in the BODY keeps the framework's text:
//! the body is not read here, and stating a value that was not shown to be the one the
//! member held would be worse than the framework's honest elision. A value the walk WITHHELD
//! (a `@sensitive` member's) is left exactly as the walk recorded it, because putting a
//! withheld value back is a second, independent claim about this service.
//!
//! The bound on what one message may carry: a value is restored only up to the ceiling the
//! shared walk holds one clause to ([`service_common::validation::MAX_RESTORED_ECHO`]), and
//! all the clauses of one message together only up to [`MAX_RESTORED_TOTAL`] — so a caller
//! choosing a long value cannot draw a longer message through this seam than through that
//! walk. The number of values is bounded by the request URI, which the transport already
//! bounds, and the number of clauses by the walk's own violation ceiling
//! ([`service_common::validation::MAX_VIOLATIONS`]); each test is a prefix comparison.

use std::future::Future;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema_server::Violation;
use service_common::validation::{SubmittedEcho, MAX_RESTORED_ECHO};
use service_common::validation_message::quoting_the_whole_submitted_value;

/// The restored bytes all the clauses of ONE message may carry together.
///
/// The shared collecting walk bounds a message the same way it bounds a single clause, at
/// four times its per-value ceiling ([`MAX_RESTORED_ECHO`], the one this seam holds a value
/// to), so a request cannot buy an arbitrarily long message by breaking many constraints at
/// once. Stated as that relation rather than as a figure of its own, so the two paths cannot
/// drift onto two budgets.
const MAX_RESTORED_TOTAL: usize = 4 * MAX_RESTORED_ECHO;

tokio::task_local! {
    /// The values the URI of the request this task is serving carries, put in scope by
    /// [`serving`] around that request's whole run and read back by [`stated`].
    ///
    /// Absent means this task is serving no request — a refusal made outside an operation's
    /// run — and then every clause keeps the value half the framework wrote.
    static SUBMITTED_URI_VALUES: Vec<String>;
}

/// Every value `req` carries in its URI: each non-empty path segment and each query
/// parameter's value, decoded the way the protocol's own deserializer decodes a bound member
/// (`smithy_server_runtime::percent_decode`), so a value restored here is the one the
/// deserializer built the input from.
fn uri_values(req: &RtRequest) -> Vec<String> {
    let uri = req.uri();
    let mut values: Vec<String> = service_common::uri_path(uri)
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(smithy_server_runtime::percent_decode)
        .collect();
    if let Some(query) = service_common::request_query(uri) {
        values.extend(query.split('&').map(|pair| {
            let (_, value) = pair.split_once('=').unwrap_or((pair, ""));
            smithy_server_runtime::percent_decode(value)
        }));
    }
    values
}

/// Serve `served` with the values `req`'s URI carries in scope.
///
/// It adds nothing to the request walk: the future handed in is the modelled operation's own
/// run, awaited unchanged.
pub async fn serving<T>(req: &RtRequest, served: impl Future<Output = T>) -> T {
    SUBMITTED_URI_VALUES.scope(uri_values(req), served).await
}

/// `violation` with its clause's value half restored to the whole value the request carried,
/// when one of `values` is the value the framework elided into it and `budget` still admits
/// it. The bytes a restored clause spends are taken off `budget`.
fn restored(violation: &Violation, values: &[String], budget: &mut usize) -> Violation {
    // A value the walk withheld is not restored from here: see the module docs.
    if violation.sensitive {
        return violation.clone();
    }
    let ceiling = MAX_RESTORED_ECHO.min(*budget);
    values
        .iter()
        .filter(|submitted| submitted.len() <= ceiling)
        .find_map(|submitted| {
            let stated = quoting_the_whole_submitted_value(
                violation.clone(),
                &SubmittedEcho::Rendered(submitted.clone()),
            );
            (stated.value != violation.value).then(|| {
                *budget = budget.saturating_sub(submitted.len());
                stated
            })
        })
        .unwrap_or_else(|| violation.clone())
}

/// `violations` with every clause about a value the request's URI carried quoting that whole
/// value, and every other clause — and every violation of a request with no URI in scope —
/// handed back as the framework wrote it.
pub fn stated(violations: &[Violation]) -> Vec<Violation> {
    let Ok(values) = SUBMITTED_URI_VALUES.try_with(Vec::clone) else {
        return violations.to_vec();
    };
    let mut budget = MAX_RESTORED_TOTAL;
    violations
        .iter()
        .map(|violation| restored(violation, &values, &mut budget))
        .collect()
}

#[cfg(test)]
mod tests {
    //! The values read off a URI and the one clause they restore, with the whole refusal
    //! covered end to end by the crate's integration suite.

    use super::*;
    use aws_smithy_schema_server::ViolationKind;
    use aws_smithy_types::body::SdkBody;

    /// The ceiling the framework's own walk elides a rendered value at
    /// (`vendor/smithy-schema-server/src/constraints.rs`'s `MAX_ECHOED_VALUE`), which is
    /// what a stored echo has to be longer than for there to be anything to restore.
    const FRAMEWORK_CEILING: usize = 256;

    /// A request to `uri` with no body.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method("GET").expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// The echo the framework's walk stores for `submitted`: the value itself, or its
    /// prefix plus the marker naming its byte count.
    fn as_the_walk_stores_it(submitted: &str) -> String {
        if submitted.len() <= FRAMEWORK_CEILING {
            return submitted.to_string();
        }
        format!(
            "{}... [{} bytes]",
            &submitted[..FRAMEWORK_CEILING],
            submitted.len()
        )
    }

    /// One violation at `path` over a `@length` maximum, carrying `stored` as its echo.
    fn violation(path: &str, stored: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(1024),
            value: Some(stored.to_string()),
            sensitive: false,
        }
    }

    /// Every value a URI carries is read off it, whichever binding carried it.
    #[test]
    fn the_values_of_a_uri_are_its_segments_and_its_query_values() {
        let values = uri_values(&request(
            "/2013-04-01/queryloggingconfig?nexttoken=abc%20def&maxresults=7",
        ));
        for expected in ["2013-04-01", "queryloggingconfig", "abc def", "7"] {
            assert!(
                values.iter().any(|value| value == expected),
                "expected the URI's values to carry {expected:?}, got {values:?}"
            );
        }
    }

    /// A clause the framework elided is restored to the whole value the URI carried; a
    /// clause it wrote from anything else, and one about a value no leaf of the URI holds,
    /// keep the framework's own text.
    #[tokio::test]
    async fn only_an_elided_clause_is_restored() {
        let submitted = "t".repeat(1025);
        let stored = as_the_walk_stores_it(&submitted);
        assert_ne!(
            stored, submitted,
            "the fixture value must be long enough for the framework to elide it"
        );
        let req = request(&format!("/2013-04-01/queryloggingconfig?nexttoken={submitted}"));

        // (case, the clause's stored value half, what it must state)
        let rows = [
            (
                "the elision of a value the URI carried",
                stored.clone(),
                submitted.clone(),
            ),
            (
                "a value the walk already stored whole",
                "short-value".to_string(),
                "short-value".to_string(),
            ),
            (
                "the elision of a value no leaf of the URI holds",
                as_the_walk_stores_it(&"z".repeat(1025)),
                as_the_walk_stores_it(&"z".repeat(1025)),
            ),
            (
                "a collection's own size summary",
                "11 items".to_string(),
                "11 items".to_string(),
            ),
        ];

        for (case, stored, expected) in rows {
            let restated = serving(&req, async { stated(&[violation("nextToken", &stored)]) }).await;
            assert_eq!(
                restated[0].value.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the clause to state the right value half"
            );
            assert_eq!(
                restated[0].path, "nextToken",
                "case {case:?}: only the value half may change"
            );
        }

        // A value past the ceiling one clause is held to is left as the walk wrote it,
        // whatever the request carried.
        let past_the_ceiling = "t".repeat(MAX_RESTORED_ECHO + 1);
        let req = request(&format!(
            "/2013-04-01/queryloggingconfig?nexttoken={past_the_ceiling}"
        ));
        let stored_long = as_the_walk_stores_it(&past_the_ceiling);
        let restated = serving(&req, async {
            stated(&[violation("nextToken", &stored_long)])
        })
        .await;
        assert_eq!(
            restated[0].value.as_deref(),
            Some(stored_long.as_str()),
            "a value past the per-clause ceiling must keep the framework's own value half"
        );

        // Outside a request's run there is nothing to restore from.
        let outside = stated(&[violation("nextToken", &stored)]);
        assert_eq!(
            outside[0].value.as_deref(),
            Some(stored.as_str()),
            "outside a request every clause must keep the framework's own value half"
        );
    }
}
