// SPDX-License-Identifier: CC0-1.0

//! The pagination members this service documents as RESERVED, and why a value outside the
//! bound the model carries on one of them does not refuse the call.
//!
//! ## The rule
//!
//! A pagination member the model documents as reserved — "Reserved for future use. Currently
//! set to null." (`DescribeReleaseLabelInput$MaxResults`, and the `NextToken` beside it) —
//! decides nothing about the answer: the read it belongs to does not page its answer at all,
//! so it answers the COMPLETE catalog, and the value the member carries neither trims that
//! answer nor fails the call. The recorded answer for such a member set to a value outside
//! the `@range` its target happens to declare is the whole catalog, not a refusal.
//!
//! Every page size that IS a page size keeps its bound: `ListReleaseLabels` and
//! `ListSessions` page by theirs, and a value outside the band those members declare is
//! refused by the framework's own walk, in this service's wording.
//!
//! ## Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step enforces every constraint the model declares before a handler runs, so no handler
//! can serve a request a modelled bound has already refused, and
//! `Service::override_refusal` can only reword such a refusal. What this module does instead
//! is DROP the reserved member from the request — only for the operation that documents it as
//! reserved, and only when the value is one the member's own bound would refuse — so the
//! request the walk reads is the request naming no page size, which is the read whose answer
//! AWS gives: the whole catalog.
//!
//! Nothing else of the request changes: the path, the method, the headers and every other
//! member travel on, and the handler, every other constraint and the modelled status stay the
//! framework's.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::ServerHttpProtocol;

/// One reserved pagination member: the operation that carries it, the member as the wire
/// spells it, and the band the model declares on the member's target.
struct ReservedPageSize {
    /// The operation the request was routed to, as the routing table names it.
    operation: &'static str,
    /// The input member, as this service's one protocol (awsJson1_1) spells it in the body.
    member: &'static str,
    /// The smallest and largest value the modelled `@range` on the member's target admits,
    /// and so the band outside which the framework's walk would refuse the request.
    smallest: i64,
    largest: i64,
}

/// Every pagination member of this service that is RESERVED rather than a page size.
///
/// Source: `smithy_query(query="operation", operation="DescribeReleaseLabel")` —
/// `MaxResults` targets `MaxResultsNumber`, whose `@range` is `{min: 1, max: 100}`, and the
/// member's own documentation is "Reserved for future use. Currently set to null." The
/// `NextToken` beside it is reserved too and needs no row: it carries no modelled bound, so
/// no value of it is refused ahead of the handler. Every other paginated read of this
/// service pages by its `MaxResults` and keeps that bound.
const RESERVED_PAGE_SIZES: &[ReservedPageSize] = &[ReservedPageSize {
    operation: "DescribeReleaseLabel",
    member: "MaxResults",
    smallest: 1,
    largest: 100,
}];

/// `req` with every reserved page size it carries outside that member's own band dropped, or
/// `None` where there is nothing to drop — which is every other request.
///
/// `None` covers: an operation whose page size really pages its answer, a request carrying no
/// such member, a value the member's modelled type cannot be read from (no page size in any
/// form, which stays the request layer's own refusal), a value the band admits, a body that is
/// not a JSON object, and a request this emulator cannot rebuild.
#[must_use]
pub fn without_a_reserved_page_size(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtRequest> {
    let operation = protocol.routing_key(req).ok()?;
    let reserved: Vec<&ReservedPageSize> = RESERVED_PAGE_SIZES
        .iter()
        .filter(|reserved| reserved.operation == operation)
        .collect();
    if reserved.is_empty() {
        return None;
    }
    let body = req.body().bytes()?;
    let dropped = body_without_the_reserved_members(body, &reserved)?;
    let Some(mut served) = req.try_clone() else {
        // A body this request cannot replay cannot be carried into a rewritten one, so the
        // request is served exactly as it arrived — which is the walk's refusal of the value
        // the member carries. Traced, because it is the one path where this rule is not
        // applied.
        ::tracing::warn!(
            operation,
            "a reserved pagination member was left as the caller sent it: the request cannot \
             be rebuilt"
        );
        return None;
    };
    // A length the client advertised is corrected, so nothing downstream frames the shortened
    // body by the length of the one that arrived.
    if served.headers().get("content-length").is_some() {
        let length = dropped.len().to_string();
        let _ = served.headers_mut().try_insert("content-length", length);
    }
    *served.body_mut() = SdkBody::from(dropped);
    Some(served)
}

/// `body` with every member of `reserved` that carries a value outside its own band removed,
/// or `None` when it carries no such value — so a request whose page size the member admits is
/// never rebuilt.
///
/// The value is read exactly as wide as the integer the member is deserialized into: text, a
/// fraction or an object is no page size at all and is left to the layer that refuses it.
/// Every member that stays is carried over as the request spelled it.
fn body_without_the_reserved_members(
    body: &[u8],
    reserved: &[&ReservedPageSize],
) -> Option<String> {
    let mut object = match ::serde_json::from_slice::<::serde_json::Value>(body).ok()? {
        ::serde_json::Value::Object(object) => object,
        _ => return None,
    };
    let mut rewritten = false;
    for reserved in reserved {
        let outside = object
            .get(reserved.member)
            .and_then(::serde_json::Value::as_i64)
            .is_some_and(|asked| asked < reserved.smallest || asked > reserved.largest);
        if outside {
            object.remove(reserved.member);
            rewritten = true;
        }
    }
    rewritten.then(|| ::serde_json::Value::Object(object).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reserved member and its band, read off the one table above so the cases cannot
    /// disagree with what the seam applies.
    fn reserved() -> Vec<&'static ReservedPageSize> {
        RESERVED_PAGE_SIZES.iter().collect()
    }

    /// RULE: the reserved member is dropped exactly for a value its own band would refuse,
    /// and every other member of the body is carried over. The rows span both published
    /// bounds, one past each, values far outside, a negative one, a value no integer member
    /// can be read from and a body carrying no such member at all.
    #[test]
    fn only_a_value_the_band_does_not_admit_is_dropped() {
        // (case, the body a client sent, the members the walk is served)
        let rows: Vec<(&str, String, Option<Vec<&str>>)> = vec![
            (
                "no page size at all",
                r#"{"ReleaseLabel":"emr-7.0.0"}"#.to_string(),
                None,
            ),
            (
                "the smallest value the band admits",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":1}"#.to_string(),
                None,
            ),
            (
                "the largest value the band admits",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":100}"#.to_string(),
                None,
            ),
            (
                "one below the smallest",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":0}"#.to_string(),
                Some(vec!["ReleaseLabel"]),
            ),
            (
                "one above the largest",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":101}"#.to_string(),
                Some(vec!["ReleaseLabel"]),
            ),
            (
                "far above the largest",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":1000000}"#.to_string(),
                Some(vec!["ReleaseLabel"]),
            ),
            (
                "a negative page size",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":-7}"#.to_string(),
                Some(vec!["ReleaseLabel"]),
            ),
            (
                "the other members the request carries, kept as sent",
                r#"{"NextToken":"reserved","MaxResults":0,"ReleaseLabel":"emr-7.0.0"}"#
                    .to_string(),
                Some(vec!["NextToken", "ReleaseLabel"]),
            ),
            (
                "a page size the member's type cannot be read from",
                r#"{"ReleaseLabel":"emr-7.0.0","MaxResults":"many"}"#.to_string(),
                None,
            ),
            (
                "a body that is not an object",
                r#"["MaxResults"]"#.to_string(),
                None,
            ),
        ];

        for (case, sent, expected) in rows {
            let served = body_without_the_reserved_members(sent.as_bytes(), &reserved());
            let members = served.as_deref().map(|body| {
                let object: ::serde_json::Value =
                    ::serde_json::from_str(body).expect("the rewritten body is JSON");
                let mut names: Vec<String> = object
                    .as_object()
                    .expect("the rewritten body is an object")
                    .keys()
                    .cloned()
                    .collect();
                names.sort();
                names
            });
            let expected = expected.map(|names| {
                let mut names: Vec<String> =
                    names.into_iter().map(ToString::to_string).collect();
                names.sort();
                names
            });
            assert_eq!(
                members, expected,
                "case {case:?}: expected the served members to be {expected:?}, got {members:?}"
            );
        }
    }
}
