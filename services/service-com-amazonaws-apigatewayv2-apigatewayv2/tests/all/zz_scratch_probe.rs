// SPDX-License-Identifier: CC0-1.0

//! Does the address an api PUBLISHES resolve to that api at this emulator's own FRONT DOOR, as
//! well as on the socket serving it? One in-process probe per row, over the value `ApiEndpoint`
//! carries.
//!
//! The front-door half of the rule `published_endpoint_documented_host` states the form of, and
//! `zz_temp_resolution_probe` drives over a real connection:
//!
//! > The value an api publishes as its `ApiEndpoint` names ONE api in its AUTHORITY and carries
//! > no path of this emulator's own, so EVERY path under that authority is that api's invoke
//! > path. An address this emulator published for one api therefore answers as that api's data
//! > plane however a request reaches this process — dialled on the socket that serves it, or
//! > arriving at this emulator's own front door naming it — and it answers for no other api.
//!
//! The rows differ along what the rule generalises over: which path is addressed (the stage that
//! serves the api's root, a named stage, a route under it, a query string), which api of the
//! account the authority belongs to (so neither api is the only one resolved), and the addresses
//! that are NO api's own — this emulator's own control-plane endpoint, and an authority nothing
//! is published at.

use crate::api_lifecycle::as_str;
use crate::published_endpoint_documented_host::{
    emulator_served_on_a_port, minted, published_parts, rows, MintedBy, Row, NAMED_STAGE,
    ROUTE_PATH, SERVED, UPSTREAM,
};
use crate::websocket_handshake_data_plane::send;

/// The answer the endpoint space owes a request it can place on no api at all.
const NOT_FOUND: u16 = 404;

/// The error code the front door answers when NO service claims a request.
const UNKNOWN_SERVICE: &str = "UnknownService";

/// RULE: a request arriving at this emulator's front door NAMING an api's published authority is
/// placed on that api, with the whole path it carries read as the invoke path — and an authority
/// no api of the account published places a request on no api.
#[tokio::test]
async fn a_request_naming_a_published_authority_is_placed_on_that_api() {
    let case = "two apis of one account, each holding its own published endpoint";
    let emulator = emulator_served_on_a_port();
    let api = minted(
        &emulator,
        &Row {
            case,
            region: rows()[0].region,
            minted_by: MintedBy::Create,
        },
    )
    .await;
    let twin = minted(
        &emulator,
        &Row {
            case,
            region: rows()[0].region,
            minted_by: MintedBy::Create,
        },
    )
    .await;

    // The paths a client composes under the published value: the route under the stage that
    // serves the api's root, the same route under a named stage, and either with a query string.
    let paths: &[(&str, String)] = &[
        ("the route under the api's root stage", ROUTE_PATH.to_string()),
        (
            "the route under a named stage",
            format!("/{NAMED_STAGE}{ROUTE_PATH}"),
        ),
        (
            "the route with a query string",
            format!("{ROUTE_PATH}?limit=2"),
        ),
    ];
    for (which, minted) in [("the api", &api), ("its twin", &twin)] {
        let (authority, _path) = published_parts(&minted.api_endpoint);
        for (form, path) in paths {
            let answered = send(&emulator, &authority, "GET", path, &[]).await;
            assert_ne!(
                answered.error_type.as_deref(),
                Some(UNKNOWN_SERVICE),
                "case {case:?}: an address this emulator published must be claimed by the \
                 service that published it, but {authority}{path} is claimed by no service: {}",
                answered.summary()
            );
            assert_eq!(
                answered.status,
                SERVED,
                "case {case:?}: expected {which} served at {form} ({path}) under its published \
                 authority {authority:?}, got {}",
                answered.summary()
            );
            assert_eq!(
                answered.location.as_deref(),
                Some(UPSTREAM),
                "case {case:?}: expected the request sent to the upstream {which}'s route names \
                 at {form} ({path}), got {}",
                answered.summary()
            );
        }
    }

    // The two authorities are two apis' own: each resolves to the api it was published for, and
    // the id the api reports is the one the control plane holds for it.
    for (which, minted) in [("the api", &api), ("its twin", &twin)] {
        let fetched = send(
            &emulator,
            "127.0.0.1:9297",
            "GET",
            &format!("/_aws/execute-api/{}/", minted.api_id),
            &[],
        )
        .await;
        assert_eq!(
            fetched.status,
            NOT_FOUND,
            "case {case:?}: {which}'s root serves no route of its own, so the endpoint answers \
             its own 404 there, got {}",
            fetched.summary()
        );
    }

    // An authority NO api published is no api's data plane: this emulator's own control-plane
    // endpoint places a data-plane path on nothing, and so does an address nothing answers at —
    // including a loopback spelling that is not one api's published authority.
    for unpublished in ["127.0.0.1:9297", "localhost:9297", "127.0.0.1:1"] {
        let answered = send(&emulator, unpublished, "GET", ROUTE_PATH, &[]).await;
        assert_ne!(
            answered.status,
            SERVED,
            "case {case:?}: expected no api served at {unpublished}{ROUTE_PATH}, which is no \
             api's own address, got {}",
            answered.summary()
        );
    }

    // And the address one api published answers for no OTHER api, whatever path a client writes
    // under it: a target carrying the reserved data-plane marker of the TWIN is route-path text
    // there, so it reaches a path of the api the address belongs to — which serves nothing at it
    // — and never the twin's route.
    for (which, minted, other) in [
        ("the api", &api, &twin),
        ("its twin", &twin, &api),
    ] {
        let (authority, _path) = published_parts(&minted.api_endpoint);
        for target in [
            format!("/_aws/execute-api/{}{ROUTE_PATH}", other.api_id),
            format!("/_aws/execute-api/{}/prod{ROUTE_PATH}", other.api_id),
            format!("/_aws/execute-api/{}{ROUTE_PATH}", minted.api_id),
        ] {
            let answered = send(&emulator, &authority, "GET", &target, &[]).await;
            assert_eq!(
                answered.status,
                NOT_FOUND,
                "case {case:?}: expected {which}'s own address to serve nothing at {target} — \
                 the marker names no api under an address that IS one api's whole endpoint — \
                 got {}",
                answered.summary()
            );
            assert_eq!(
                answered.location.as_deref(),
                None,
                "case {case:?}: no route of another api may answer at {which}'s address \
                 ({target}), got {}",
                answered.summary()
            );
        }
    }

    // And what the control plane reports for each api is the value its own address carries, so a
    // client reading `GetApi` dials the address that serves that api.
    for (which, minted) in [("the api", &api), ("its twin", &twin)] {
        let (status, fetched) = crate::api_lifecycle::call_at_host(
            &emulator,
            "127.0.0.1:9297",
            rows()[0].region,
            "GET",
            &format!("/v2/apis/{}", minted.api_id),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetApi must answer 200 for {which}, got {status} {fetched}"
        );
        assert_eq!(
            as_str(&fetched, "apiEndpoint"),
            minted.api_endpoint,
            "case {case:?}: expected GetApi to report {which}'s published endpoint, got {fetched}"
        );
    }
}
