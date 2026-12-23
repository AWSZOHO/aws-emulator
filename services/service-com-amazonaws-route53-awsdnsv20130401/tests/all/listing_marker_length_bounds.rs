// SPDX-License-Identifier: CC0-1.0

//! RULE: a listing's CONTINUATION MARKER past its modelled `@length` maximum is refused with
//! the constraint sentence stated at that member's OWN name and that member's own maximum.
//!
//! Route 53 refuses an input outside a modelled constraint with HTTP 400 `InvalidInput` — the
//! one input error this model declares — stating the per-member envelope `1 validation error
//! detected: Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>`.
//! A marker says WHERE THE NEXT PAGE RESUMES rather than which resource the request acts on,
//! so the member path a clause about one carries is the marker's own name in the lowerCamel a
//! member path is spelled in, and the limit is the one that member's target declares —
//! whatever identifier type the marker happens to be spelled in, and however that type's
//! refusals are stated when a member ADDRESSES a resource of it.
//!
//! The rows span what the rule generalises over: the marker member (`TrafficPolicyIdMarker`,
//! `HostedZoneIdMarker`, `Marker`), the type it is spelled in (`TrafficPolicyId`,
//! `ResourceId`, `PageMarker`), that type's own maximum (36, 32, 64), the listing it resumes,
//! whether the request carries required parameters beside the marker, and how far past the
//! bound the value sits. The bound itself is covered on both sides: a marker AT the maximum
//! reaches the listing, and the contrasting member of one listing — an addressing member of
//! the same type as another listing's marker — is stated at the validation field that type
//! publishes.
//!
//! Every bound and member path here is read off the model
//! (`smithy_query(query="operation",operation="ListTrafficPolicies,\
//! ListTrafficPolicyInstances,ListTrafficPolicyInstancesByPolicy,ListHealthChecks")`).
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records`, so every request
//! goes through the same router a socket-served request goes through.

use super::hosted_zone_records::{call, router};

/// The one input error this service's model declares for an input it cannot use —
/// `InvalidInput`, HTTP 400.
const INVALID_INPUT: &str = "InvalidInput";

/// The clause text a constraint-validation refusal of one member carries.
const CONSTRAINT_CLAUSE: &str = "failed to satisfy constraint";

/// A well-formed traffic policy id, 36 characters of `TrafficPolicyId`'s bound, for the
/// requests whose required members have to be inside their own constraints before the marker
/// beside them is judged. No policy of the store carries it, which the length refusal comes
/// before.
const POLICY_ID: &str = "7c7f5a1e-0b2d-4c6a-9f3e-5d8b1a2c4e6f";

/// `TrafficPolicyVersion`'s minimum, the version a request naming one sends.
const FIRST_VERSION: &str = "1";

/// A marker of `length` ASCII letters.
fn marker_of(length: usize) -> String {
    "a".repeat(length)
}

/// The whole message a value past a `@length` maximum earns: the per-member envelope naming
/// the member path, the submitted value and the maximum that was exceeded.
fn over_length_message(value: &str, member: &str, maximum: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must have length less than or equal to {maximum}"
    )
}

/// One listing's continuation marker: the URI the marker is sent on (with the marker's own
/// query parameter last and open), the member path a clause about it is stated at, and the
/// `@length` maximum its target declares.
struct Marker {
    /// What this row is, named in every assertion it drives.
    case: &'static str,
    /// The request URI up to and including `<the marker's query parameter>=`.
    uri_prefix: String,
    member: &'static str,
    maximum: usize,
}

/// Every continuation marker this suite drives, one per `(listing, marker member)`.
fn markers() -> Vec<Marker> {
    vec![
        Marker {
            case: "the traffic policy id marker of ListTrafficPolicies",
            uri_prefix: "/2013-04-01/trafficpolicies?trafficpolicyid=".to_string(),
            member: "trafficPolicyIdMarker",
            maximum: 36,
        },
        Marker {
            case: "the hosted zone id marker of ListTrafficPolicyInstances",
            uri_prefix: "/2013-04-01/trafficpolicyinstances?hostedzoneid=".to_string(),
            member: "hostedZoneIdMarker",
            maximum: 32,
        },
        Marker {
            case: "the hosted zone id marker of ListTrafficPolicyInstancesByPolicy, beside the \
                   policy it filters by",
            uri_prefix: format!(
                "/2013-04-01/trafficpolicyinstances/trafficpolicy\
                 ?id={POLICY_ID}&version={FIRST_VERSION}&hostedzoneid="
            ),
            member: "hostedZoneIdMarker",
            maximum: 32,
        },
        Marker {
            case: "the page marker of ListHealthChecks, which is spelled in no identifier type",
            uri_prefix: "/2013-04-01/healthcheck?marker=".to_string(),
            member: "marker",
            maximum: 64,
        },
    ]
}

#[tokio::test]
async fn a_marker_past_its_bound_is_refused_at_the_markers_own_name() {
    let router = router();
    for row in markers() {
        // One past the maximum is the boundary case; the wider ones are there so the clause
        // cannot be right only for a value of one particular length.
        for past in [1usize, 2, 16] {
            let value = marker_of(row.maximum + past);
            let case = format!("{} with a marker of {} characters", row.case, value.len());
            let reply = call(&router, "GET", &format!("{}{value}", row.uri_prefix), "").await;
            assert_eq!(
                (reply.status, reply.error_code()),
                (400, INVALID_INPUT),
                "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
                reply.status,
                reply.body
            );
            let expected = over_length_message(&value, row.member, row.maximum);
            let message = reply.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_marker_at_its_bound_reaches_the_listing() {
    // The other side of the bound: a marker the member's own maximum admits is handed to the
    // listing, which then answers about the position the marker names rather than about its
    // length. The rows are the shortest marker, one inside the maximum, and the maximum
    // itself.
    let router = router();
    for row in markers() {
        for length in [1, row.maximum - 1, row.maximum] {
            let value = marker_of(length);
            let case = format!("{} with a marker of {length} characters", row.case);
            let reply = call(&router, "GET", &format!("{}{value}", row.uri_prefix), "").await;
            let message = reply.first("Error/Message").unwrap_or_default();
            assert!(
                !message.contains(CONSTRAINT_CLAUSE),
                "case {case:?}: a marker inside the maximum must reach the listing, got \
                 {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_addressing_member_of_one_listing_is_stated_apart_from_its_marker() {
    // The rule's boundary, inside ONE operation: `ListTrafficPolicyInstancesByPolicy` takes a
    // traffic policy id that ADDRESSES the policy it lists the instances of, beside a hosted
    // zone id marker that addresses nothing. A clause about the addressing member is stated
    // at the validation field its identifier type publishes (`resourceId`), and a clause
    // about the marker at the marker's own name — two requests to one listing, differing only
    // in WHICH member is past its bound.
    let router = router();
    let over_long_policy_id = marker_of(37);
    let over_long_marker = marker_of(33);

    let addressing = call(
        &router,
        "GET",
        &format!(
            "/2013-04-01/trafficpolicyinstances/trafficpolicy\
             ?id={over_long_policy_id}&version={FIRST_VERSION}"
        ),
        "",
    )
    .await;
    let expected = over_length_message(&over_long_policy_id, "resourceId", 36);
    let message = addressing.first("Error/Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case \"the policy the listing filters by\": expected {expected:?}, got {message:?}"
    );

    let resuming = call(
        &router,
        "GET",
        &format!(
            "/2013-04-01/trafficpolicyinstances/trafficpolicy\
             ?id={POLICY_ID}&version={FIRST_VERSION}&hostedzoneid={over_long_marker}"
        ),
        "",
    )
    .await;
    let expected = over_length_message(&over_long_marker, "hostedZoneIdMarker", 32);
    let message = resuming.first("Error/Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case \"the marker the listing resumes at\": expected {expected:?}, got {message:?}"
    );
}
