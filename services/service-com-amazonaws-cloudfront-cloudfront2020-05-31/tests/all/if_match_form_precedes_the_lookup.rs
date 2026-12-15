// SPDX-License-Identifier: CC0-1.0

//! WHEN an `If-Match` header is read, relative to the resource the request addresses, end to
//! end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: the FORM of an `If-Match` header is a property of the HEADER the request carried and
//! of nothing else — no version of any resource could make a value that is no version token
//! valid — so a conditional call of a route whose recorded contract judges the header first
//! answers it BEFORE it resolves the resource the path addresses: `InvalidIfMatchVersion`
//! (HTTP 400) under the one sentence this service states that condition with, whatever the
//! store holds for that identifier. A header that
//! CAN name a version is the other way round: the identifier is resolved first, so one no
//! stored resource answers to is that resource reported absent (HTTP 404), and only a request
//! that gets past both reaches the comparison against the stored version.
//!
//! Which is what a caller needs the two refusals to tell apart: "re-read the ETag and retry"
//! and "the resource is gone" are different recoveries, and a request whose header no version
//! could make usable has to be told about the header.
//!
//! WHERE each ordering holds is each operation's own recorded contract, and this suite states
//! it per route rather than assuming one ordering for the service: the Anycast static IP list
//! update resolves its TARGET first, so an identifier it can read that no list answers to is
//! the absent list under every header form — a version token states which version THAT list
//! stands at, and a list that does not exist stands at none — while the two routes beside it
//! answer a header that names no version on the header itself.
//!
//! The rows span what the rule generalises over: three operations of three different resource
//! kinds (an Anycast static IP list, a connection function and a distribution tenant), two
//! HTTP methods, and the shapes "no version token" takes on the wire — an empty header, a bare
//! word, the token alphabet in lower case, a token too short and one too long, a quoted and a
//! weak value, and the `*` HTTP itself uses for "any version", which CloudFront's own version
//! namespace has no value for. Each row is driven against an identifier of that kind's own
//! readable form that the store holds nothing under, so a refusal on the header can be told
//! apart from a refusal on the identifier — and the control row of every operation, the same
//! request under a header that IS a version token, is the absent resource instead.
//!
//! RULE, the other half: a header that CAN name a version leaves the answer to the
//! IDENTIFIER, so the same request under a readable token is the resource reported absent —
//! except where the operation's own recorded contract states the version of the resource it
//! addresses as part of naming it, and an identifier nothing answers to therefore stands at
//! no version the header could name (the connection function publish).
//!
//! The other half of each operation's contract — the resource that EXISTS, answered on the
//! comparison with its stored version — is each operation's own suite:
//! [`crate::anycast_ip_list_update`], [`crate::connection_function_publish`] and
//! [`crate::distribution_tenant_update`], whose writers this suite drives rather than growing
//! a copy of them.

use smithy_server_runtime::MultiServiceRouter;

use crate::anycast_ip_list_update::update_anycast_ip_list;
use crate::connection_function_publish::publish_connection_function;
use crate::distribution_lifecycle::{emulator, Answer};
use crate::distribution_tenant_update::{update_tenant, update_xml};

/// The sentence `InvalidIfMatchVersion` carries, spelled out here rather than taken from the
/// crate, so a reworded refusal fails this suite.
const INVALID_IF_MATCH_SENTENCE: &str = "The If-Match version is missing or not valid for the resource.";

/// The sentence an absent Anycast static IP list is reported with, spelled out here for the
/// same reason.
const ANYCAST_IP_LIST_ABSENT_SENTENCE: &str = "The specified Anycast IP list does not exist";

/// The code every one of these operations models for an entity it cannot find
/// (`smithy_query(query="operation",operation="UpdateAnycastIpList,PublishConnectionFunction,\
/// UpdateDistributionTenant")` — `EntityNotFound`, HTTP 404).
const NOT_FOUND_CODE: &str = "EntityNotFound";

/// A value that IS a version token of the shape this service writes one in (`E` followed by
/// 13 characters of the identifier alphabet), so what the row below shows is the identifier
/// being resolved rather than the header being refused.
const READABLE_TOKEN: &str = "E1A2B3C4D5E6F7";

/// One conditional operation this suite drives, each on a resource kind of its own.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// `PUT /2020-05-31/anycast-ip-list/{Id}`.
    AnycastIpListUpdate,
    /// `POST /2020-05-31/connection-function/{Id}/publish`.
    ConnectionFunctionPublish,
    /// `PUT /2020-05-31/distribution-tenant/{Id}`.
    DistributionTenantUpdate,
}

impl Route {
    /// An identifier written in the form this route CAN read that the store holds nothing
    /// under: the namespace-labelled form an Anycast IP list and a distribution tenant are
    /// addressed in, and a connection function id inside the length its member declares.
    fn readable_unknown_id(self) -> &'static str {
        match self {
            Route::AnycastIpListUpdate => "ipl-7f3c1a9b2d4e6f80",
            Route::ConnectionFunctionPublish => "cf-probe-if-match-order",
            Route::DistributionTenantUpdate => "dt_probeIfMatchOrder",
        }
    }

    /// What this route answers an identifier it can read that the store holds nothing under,
    /// when the header carries NO version at all: `(status, code, message)`.
    ///
    /// The two routes that judge the header first answer on the header. The Anycast static IP
    /// list update does not: its recorded contract resolves the target first, so the absent
    /// list is the answer under every header form.
    fn under_a_header_naming_no_version(self) -> (u16, &'static str, &'static str) {
        match self {
            Route::AnycastIpListUpdate => {
                (404, NOT_FOUND_CODE, ANYCAST_IP_LIST_ABSENT_SENTENCE)
            }
            Route::ConnectionFunctionPublish | Route::DistributionTenantUpdate => {
                (400, "InvalidIfMatchVersion", INVALID_IF_MATCH_SENTENCE)
            }
        }
    }

    /// What this route answers an identifier it can read that the store holds nothing under,
    /// when the header DOES name a version: `(status, code)`.
    ///
    /// For the two updates the identifier is resolved and the resource is reported absent. The
    /// publish is the one route whose recorded contract answers on the header: its `If-Match`
    /// states the version the addressed connection function stands at, and an identifier
    /// nothing answers to stands at none, so no version the header carries is valid for it.
    fn under_a_readable_token(self) -> (u16, &'static str) {
        match self {
            Route::ConnectionFunctionPublish => (400, "InvalidIfMatchVersion"),
            Route::AnycastIpListUpdate | Route::DistributionTenantUpdate => {
                (404, NOT_FOUND_CODE)
            }
        }
    }

    /// Drive this route under `if_match`, through the owning suite's own writer.
    async fn call(self, router: &MultiServiceRouter, if_match: &str) -> Answer {
        let id = self.readable_unknown_id();
        match self {
            Route::AnycastIpListUpdate => {
                update_anycast_ip_list(router, id, Some(if_match), Some("ipv4"), None).await
            }
            Route::ConnectionFunctionPublish => {
                publish_connection_function(router, id, if_match).await
            }
            Route::DistributionTenantUpdate => {
                update_tenant(router, id, &update_xml(""), Some(if_match)).await
            }
        }
    }
}

/// Every route this suite covers, so each rule below is asserted on all of them.
fn routes() -> [Route; 3] {
    [
        Route::AnycastIpListUpdate,
        Route::ConnectionFunctionPublish,
        Route::DistributionTenantUpdate,
    ]
}

/// The shapes "the header carries no version token" takes on the wire. A header this service
/// strips before reading — a quoted entity tag, and the weak-comparison prefix — is stripped
/// here too, so what is left is still no version token.
fn headers_naming_no_version() -> Vec<(&'static str, String)> {
    vec![
        ("an empty header", String::new()),
        ("a bare word", "not-a-version".to_string()),
        (
            "the token alphabet in lower case",
            READABLE_TOKEN.to_lowercase(),
        ),
        ("a token too short", "E123".to_string()),
        (
            "a token one character too long",
            format!("{READABLE_TOKEN}0"),
        ),
        ("a quoted bare word", "\"not-a-version\"".to_string()),
        ("a weak bare word", "W/\"not-a-version\"".to_string()),
        ("the any-version form", "*".to_string()),
        (
            "a token carrying a separator",
            "E1A2B3-C4D5E6F7".to_string(),
        ),
    ]
}

/// RULE: a header that names no version at all is refused on the HEADER — 400
/// `InvalidIfMatchVersion` with the one sentence this service states for it — even though the
/// identifier the request addresses names no stored resource, on the routes whose recorded
/// contract judges the header before the lookup; on the route that resolves its target first
/// the same rows are the absent resource (404), because no stored version exists for the
/// header to be judged against.
#[tokio::test]
async fn a_header_naming_no_version_is_answered_by_the_routes_own_ordering() {
    let router = emulator();

    for route in routes() {
        let (expected_status, expected_code, expected_message) =
            route.under_a_header_naming_no_version();
        for (header_case, header) in headers_naming_no_version() {
            let case = format!("{route:?} under {header_case}");
            let answer = route.call(&router, &header).await;
            assert_eq!(
                answer.status, expected_status,
                "case {case}: expected HTTP {expected_status}, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                expected_code,
                "case {case}: expected {expected_code}, got {:?} in {}",
                answer.error_code(),
                answer.raw
            );
            assert_eq!(
                answer.root().find_text("Message").unwrap_or_default(),
                expected_message,
                "case {case}: expected the sentence this refusal carries, got {}",
                answer.raw
            );
        }
    }
}

/// RULE, the other half: a header that CAN name a version leaves the answer to the route's own
/// contract for an identifier the store holds nothing under — the resource reported absent,
/// and on the publish the version that identifier stands at none of.
#[tokio::test]
async fn a_header_naming_a_version_is_answered_by_the_routes_own_contract() {
    let router = emulator();

    for route in routes() {
        let (expected_status, expected_code) = route.under_a_readable_token();
        let case = format!("{route:?} under a readable version token");
        let answer = route.call(&router, READABLE_TOKEN).await;
        assert_eq!(
            answer.status, expected_status,
            "case {case}: expected HTTP {expected_status}, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            expected_code,
            "case {case}: expected {expected_code}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
    }
}
