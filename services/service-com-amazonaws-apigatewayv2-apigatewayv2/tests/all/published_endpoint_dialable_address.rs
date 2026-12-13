// SPDX-License-Identifier: CC0-1.0

//! Is an api's DOCUMENTED `execute-api` host answered for at the address it published? One probe
//! per row, over a real connection to the socket that answers there.
//!
//! The other half of the rule `published_endpoint_documented_host` states the form of — that
//! half holds what an api PUBLISHES and `zz_temp_resolution_probe` that the published value is
//! dialled as given; this one holds what the same address answers for a client that reaches it
//! under AWS's own name:
//!
//! > An api's documented `execute-api` host — "The URI of the API, of the form
//! > `{api-id}.execute-api.{region}.amazonaws.com`" (`Api$ApiEndpoint`), whose three leading
//! > labels are the api's OWN id, the literal `execute-api` and the api's OWN Region — is
//! > answered for by the api's data plane at the address that api published: a request naming
//! > it, with the stage name and route path appended, is served by the api its leading label
//! > names. That address is ONE api's whole endpoint, so a request naming ANOTHER api's
//! > documented host there is refused with the endpoint space's own `403`
//! > `{"message":"Forbidden"}` — the twin is served at the address IT published.
//!
//! The rows are `published_endpoint_documented_host`'s — the Region the api was created in and
//! the operation that minted it — plus, per row, the stage the invoke path names (the reserved
//! `$default` stage that serves the api's root and a named one) and the twin api published
//! beside it, which shows that each address answers for its own api alone.
//!
//! The host forms this addressing admits and refuses at each front door are
//! `execute_api_documented_authority`'s; what the socket decides for a request arriving there is
//! `published_invoke_socket_front_door`'s.

use crate::published_endpoint_documented_host::{
    emulator_served_on_a_port, minted, published_parts, rows, NAMED_STAGE, ROUTE_PATH, SERVED,
    UPSTREAM,
};
use crate::published_invoke_socket_front_door::request;

/// The label every `execute-api` endpoint host carries behind the api's own id, and the zone AWS
/// publishes that endpoint in.
const ENDPOINT_LABEL: &str = "execute-api";
const AWS_ZONE: &str = "amazonaws.com";

/// The status the endpoint space answers a request it cannot place on the api whose whole
/// endpoint the address is: `403` `{"message":"Forbidden"}`.
const FORBIDDEN: u16 = 403;

/// RULE: the api's documented `{api-id}.execute-api.{region}.amazonaws.com` host is answered for
/// by that api's own data plane at the address the api published, whichever Region the api was
/// created in, whichever operation minted it and whichever of its stages the path names — and
/// another api's documented host is refused there, because the address is one api's whole
/// endpoint.
#[tokio::test(flavor = "multi_thread")]
async fn the_documented_host_of_an_api_is_answered_for_at_the_published_address() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator_served_on_a_port();
        let api = minted(&emulator, &row).await;
        let twin = minted(&emulator, &row).await;

        for (which, served, other) in [("the api", &api, &twin), ("its twin", &twin, &api)] {
            // The address the request is MADE to is the one THIS api published; the name it
            // carries is the api's own, as a client that resolves AWS's hosts to this emulator
            // sends it.
            let (dialled, _published) = published_parts(&served.api_endpoint);
            let documented = format!(
                "{}.{ENDPOINT_LABEL}.{}.{AWS_ZONE}",
                served.api_id, row.region
            );
            for (form, path) in [
                ("the stage that serves the api's root", ROUTE_PATH.to_string()),
                (
                    "a named stage appended to the host",
                    format!("/{NAMED_STAGE}{ROUTE_PATH}"),
                ),
            ] {
                let answered = request(case, &dialled, "GET", &path, &documented, &[]).await;
                assert_eq!(
                    answered.status, SERVED,
                    "case {case:?}: expected {which} served under its documented host \
                     {documented:?} at {form} ({path}), got {answered:?}"
                );
                assert_eq!(
                    answered.field("location"),
                    Some(UPSTREAM),
                    "case {case:?}: expected the request sent to the upstream {which}'s route \
                     names under {documented:?} at {form} ({path}), got {answered:?}"
                );
            }
            // The OTHER api's documented host is not this address's to answer: the address is
            // one api's whole endpoint, so the endpoint space refuses it here.
            let elsewhere = format!(
                "{}.{ENDPOINT_LABEL}.{}.{AWS_ZONE}",
                other.api_id, row.region
            );
            let answered = request(case, &dialled, "GET", ROUTE_PATH, &elsewhere, &[]).await;
            assert_eq!(
                answered.status, FORBIDDEN,
                "case {case:?}: expected the address {which} published to refuse another api's \
                 documented host {elsewhere:?}, got {answered:?}"
            );
        }
    }
}
