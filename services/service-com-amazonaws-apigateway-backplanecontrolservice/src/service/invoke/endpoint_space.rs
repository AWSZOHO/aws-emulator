// SPDX-License-Identifier: CC0-1.0

//! The `execute-api` ENDPOINT this plane answers for an api id that resolves to NO api of
//! this service: the address a client keeps calling once the REST API behind it is gone.
//!
//! An api's invoke endpoint is an address the CLIENT holds — the URL a developer hands a
//! caller, which a teardown-then-verify flow polls until it stops serving — so it outlives
//! the api's own records. What that address answers from then on is this plane's to give:
//! nothing of an api is read for it, which is exactly the state an api or a stage this
//! endpoint does not serve is in, so it earns the same gateway refusal they do —
//! [`super::FORBIDDEN`], `403` with `{"message":"Forbidden"}`, rendered by the one funnel
//! every refusal of this plane reaches. Leaving the address unclaimed instead hands it to the
//! front door, and a caller then reads the EMULATOR declining to place a request where API
//! Gateway refuses one: a different status class and a different sentence, which is what a
//! client's retry, alarm and CDN rules branch on.
//!
//! So the CLAIM is what this module decides ([`addresses_a_removed_api`], asked by
//! [`super::claims`] once the resolution has found no api): the request is claimed for an id
//! this plane has SERVED and holds no api for, and the serving then resolves no api for it
//! and answers that refusal ([`super::serving`]).
//!
//! Narrowed to an id this plane has served, because the `execute-api` endpoint space is
//! SHARED: an API Gateway V2 api is reached at the same host shape and behind the same
//! reserved marker, and its own service answers an id of ITS endpoint space. Claiming every
//! unresolvable id here would take those addresses from the service that serves them, so an
//! id this plane never held is left exactly as it was — which is also why a deleted api's id
//! stays on record (`crate::state::removed_rest_api_endpoint`).
//!
//! Only the two addressings that NAME AN ENDPOINT are read, the same two the endpoint's
//! address is written in: the host `RestApi$disableExecuteApiEndpoint` documents
//! (`{api-id}.execute-api.{region}.amazonaws.com`), and this emulator's own rewriting of that
//! host behind the reserved marker ([`super::split_execute_api_prefix`]), which is the address
//! a client that resolves nothing else was handed. The addressings that name no endpoint — a
//! bare stage path, a custom domain name — carry no api id at all, so nothing of them is read
//! here.

use super::{
    addresses_connections, api_id_of_host, endpoint_of_host, split_execute_api_prefix, Addressed,
};

/// Whether `addressed` is the `execute-api` endpoint of a REST API this plane has served and
/// holds no api for any more — the claim stated in the module docs.
pub(super) fn addresses_a_removed_api(
    store: &crate::state::ComAmazonawsApigatewayBackplanecontrolserviceState,
    addressed: &Addressed<'_>,
) -> bool {
    endpoint_api_id(addressed).is_some_and(|api_id| store.removed_rest_api_endpoint(api_id))
}

/// The api id the ENDPOINT `addressed` names, or `None` for an address that names no endpoint
/// of the `execute-api` space at all.
///
/// The precedence is [`super::resolve`]'s own, so the id read here is the id the serving
/// resolves: the `@connections` path space belongs to ApiGatewayManagementApi on either host
/// and is none of this plane's; an interface VPC endpoint's own DNS name names the ENDPOINT
/// rather than the api, which travels in the [`super::API_ID_HEADER`]; and otherwise the
/// reserved marker is read ahead of the host's own first label.
fn endpoint_api_id<'r>(addressed: &Addressed<'r>) -> Option<&'r str> {
    if addresses_connections(addressed.path) {
        return None;
    }
    if addressed.host.and_then(endpoint_of_host).is_some() {
        return addressed.api_id_header;
    }
    split_execute_api_prefix(addressed.path)
        .map(|(api_id, _invoke_path)| api_id)
        .or_else(|| addressed.host.and_then(api_id_of_host))
}
