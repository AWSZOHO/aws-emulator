// SPDX-License-Identifier: CC0-1.0

//! The REST API deletions this service has ACCEPTED and not yet finished: which APIs are
//! still being removed, what each one carried when its delete was accepted, and how long
//! that removal takes.
//!
//! `DeleteRestApi` answers 202 — "the request has been accepted for processing but the
//! processing has not been completed" — so the call does not report a finished delete: it
//! reports one the control plane has taken on. The API's own records go the moment the
//! delete is accepted, which is what makes every read of them answer their
//! missing-resource refusal straight away, while the removal itself is still travelling
//! through the control plane for the span below.
//!
//! What that span is FOR is the one thing a client can observe about it: a call made
//! inside it that names the API by id — from a record OUTSIDE the API's own tree, which
//! outlives it — is admitted, because the state that call resolved the id against still
//! held the API. The record it writes then outlives the API it names, which is the
//! orphaned reference the delete's own refusal exists to prevent and that a caller racing
//! the two calls gets instead.
//!
//! So what is kept here is what such a call has to be resolved against: the API id, the
//! STAGE NAMES it carried, and the instant the removal is through. A stage the API never
//! had is refused inside the window exactly as it is outside it — the racing call reached
//! state that held the API's stages, not state that had stopped checking them.
//!
//! And ONE thing is kept past that window: the API id itself, as an `execute-api` ENDPOINT
//! this plane has served ([`ComAmazonawsApigatewayBackplanecontrolserviceState::removed_rest_api_endpoint`]).
//! That address is one a CLIENT holds — a caller polls the invoke URL it was handed until it
//! stops serving — so it outlives the API and what it answers from then on is this plane's to
//! give. It is a growth site a caller drives, so it carries a cap like every other record of
//! this store ([`MAX_REMOVED_REST_API_ENDPOINTS`]), the longest-gone endpoint forgotten first.

use std::collections::{BTreeMap, BTreeSet};

use super::ComAmazonawsApigatewayBackplanecontrolserviceState;

/// How long the removal `DeleteRestApi` accepts takes to complete.
///
/// API Gateway documents no duration for it — the 202 says the delete is accepted, not how
/// long it travels — so the span is the emulator's own: the three seconds this emulator gives
/// a transition the clock owes, which is long enough that a call racing the delete still
/// meets the removal in flight however loaded the host is, and short enough that nothing a
/// caller does waits on it.
pub const REST_API_DELETION_SPAN: ::std::time::Duration = ::std::time::Duration::from_secs(3);

/// One accepted removal still in flight: what the API carried when the delete was accepted,
/// and when that removal is through.
#[derive(Debug, Clone)]
pub struct AcceptedRestApiDeletion {
    /// The instant the removal completes, after which the id resolves to nothing at all.
    pub done_at: ::std::time::Instant,
    /// The names of the stages the API carried when the delete was accepted — what a call
    /// racing the delete resolves a `stage` against, because that call reached state that
    /// still held them.
    pub stages: BTreeSet<String>,
}

/// The removals in flight, as the state field holds them, keyed by the API id.
pub type RestApiDeletionsInFlight = BTreeMap<String, AcceptedRestApiDeletion>;

/// The `execute-api` endpoints of REMOVED APIs this plane still answers for, as the state
/// field holds them: the API id, and the rank its removal was recorded at — which is what
/// decides WHICH entry is forgotten when the cap below is reached.
pub type RemovedRestApiEndpoints = BTreeMap<String, u64>;

/// How many removed APIs' endpoints this plane keeps answering for.
///
/// API Gateway publishes no quota for it — an endpoint it has published keeps answering — so
/// the cap is this emulator's own resource guard, like every other bound of this store, and it
/// is set to the account's own API quota ([`super::MAX_REST_APIS`]): the endpoints of as many
/// removed APIs as the account may hold live ones at once. Past it the longest-gone endpoint is
/// forgotten, so the record never grows with the deletes an account makes.
pub const MAX_REMOVED_REST_API_ENDPOINTS: usize = super::MAX_REST_APIS;

impl ComAmazonawsApigatewayBackplanecontrolserviceState {
    /// Record that the removal of the API `rest_api_id`, which carried the stages `stages`,
    /// has been ACCEPTED, due to complete [`REST_API_DELETION_SPAN`] from now.
    ///
    /// Called by the delete itself, with the API's records already gone: what is kept is the
    /// id, the stage names and the instant its removal is through, which is what a call
    /// racing the delete is resolved against. Bounded by the removals in flight — every
    /// entry whose span has passed is forgotten here — so it never grows with the deletes an
    /// account makes.
    pub fn accept_rest_api_delete(&mut self, rest_api_id: &str, stages: BTreeSet<String>) {
        let now = ::std::time::Instant::now();
        self.rest_api_deletions_in_flight
            .retain(|_, accepted| now < accepted.done_at);
        self.rest_api_deletions_in_flight.insert(
            rest_api_id.to_string(),
            AcceptedRestApiDeletion {
                done_at: now + REST_API_DELETION_SPAN,
                stages,
            },
        );
        // The API's own invoke ENDPOINT outlives it: a client holds that address and keeps
        // calling it, so the id stays on record for the data plane to answer there — with
        // nothing of an API behind it from now on ([`Self::removed_rest_api_endpoint`]).
        let rank = self.next_sequence();
        self.removed_rest_api_endpoints
            .insert(rest_api_id.to_string(), rank);
        // Capped like every other record of this store: the longest-gone endpoint is the one
        // forgotten, so the record is bounded however many APIs an account creates and deletes.
        while self.removed_rest_api_endpoints.len() > MAX_REMOVED_REST_API_ENDPOINTS {
            let longest_gone = self
                .removed_rest_api_endpoints
                .iter()
                .min_by_key(|(_, rank)| **rank)
                .map(|(api_id, _)| api_id.clone());
            let Some(api_id) = longest_gone else { break };
            self.removed_rest_api_endpoints.remove(&api_id);
        }
    }

    /// Whether `rest_api_id` names an `execute-api` endpoint of this account that no longer
    /// resolves to a REST API: this plane served that id and holds no API for it any more.
    ///
    /// The endpoint is the address a client was handed, which is why it is answered after the
    /// API is gone rather than left to nobody; an id this plane never served is no endpoint of
    /// it at all, whoever else may serve one at the same shape.
    pub fn removed_rest_api_endpoint(&self, rest_api_id: &str) -> bool {
        !self.rest_apis.contains_key(rest_api_id)
            && self.removed_rest_api_endpoints.contains_key(rest_api_id)
    }

    /// The accepted removal of the API `rest_api_id` while it is still in flight — so a call
    /// naming that id has met an accepted delete rather than an id this account never held.
    pub fn rest_api_deletion_in_flight(
        &self,
        rest_api_id: &str,
    ) -> Option<&AcceptedRestApiDeletion> {
        self.rest_api_deletions_in_flight
            .get(rest_api_id)
            .filter(|accepted| ::std::time::Instant::now() < accepted.done_at)
    }

    /// Whether a `BasePathMapping` may be pointed at the API `rest_api_id`: it resolves to a
    /// stored API, or to one whose accepted removal is still in flight
    /// ([`Self::rest_api_deletion_in_flight`]).
    ///
    /// The one reading of "the string identifier of the associated RestApi" the two
    /// operations that create and repoint that mapping share, so a reference written while a
    /// delete travels is admitted the same way whichever of them wrote it.
    pub fn rest_api_referenceable(&self, rest_api_id: &str) -> bool {
        self.rest_apis.contains_key(rest_api_id)
            || self.rest_api_deletion_in_flight(rest_api_id).is_some()
    }

    /// Whether that mapping may name `stage` of the API `rest_api_id`: a stage of the stored
    /// API, or one the API carried when its accepted removal was taken on.
    ///
    /// The stage half of the same reading: a mapping names "the name of the API's stage that
    /// you want to use for this mapping", so a name no stage of the API answers to is refused
    /// whether the removal is in flight or not — what the window changes is which state the
    /// name is resolved against, never whether it is resolved.
    pub fn rest_api_stage_referenceable(&self, rest_api_id: &str, stage: &str) -> bool {
        if let Some(api) = self.rest_apis.get(rest_api_id) {
            return api.stages.contains_key(stage);
        }
        self.rest_api_deletion_in_flight(rest_api_id)
            .is_some_and(|accepted| accepted.stages.contains(stage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the endpoint of every API this plane has removed is on record — the address
    /// outlives the API — and the record is BOUNDED, the longest-gone endpoint forgotten once
    /// the cap is reached. The id of an API this plane still holds, and one it never held, are
    /// no removed endpoint of it.
    #[test]
    fn a_removed_apis_endpoint_is_recorded_until_the_cap_forgets_the_longest_gone() {
        let mut state = ComAmazonawsApigatewayBackplanecontrolserviceState::default();
        // One id per removal, in the order the removals are accepted, over a count that
        // crosses the cap — so the rows span an endpoint just recorded, one well inside the
        // record, and the oldest ones the cap has to forget.
        let removed: Vec<String> = (0..MAX_REMOVED_REST_API_ENDPOINTS + 5)
            .map(|n| format!("api{n:07}"))
            .collect();
        for (n, api_id) in removed.iter().enumerate() {
            state.accept_rest_api_delete(api_id, BTreeSet::new());
            let held = n + 1;
            assert_eq!(
                state.removed_rest_api_endpoints.len(),
                held.min(MAX_REMOVED_REST_API_ENDPOINTS),
                "case {api_id:?}: expected the record capped at \
                 {MAX_REMOVED_REST_API_ENDPOINTS}, got {}",
                state.removed_rest_api_endpoints.len()
            );
        }
        // The endpoints still on record are the last `MAX_REMOVED_REST_API_ENDPOINTS` removed;
        // every earlier one has been forgotten, which is the bound doing its work.
        let forgotten = removed.len() - MAX_REMOVED_REST_API_ENDPOINTS;
        for (n, api_id) in removed.iter().enumerate() {
            let expected = n >= forgotten;
            assert_eq!(
                state.removed_rest_api_endpoint(api_id),
                expected,
                "case {api_id:?} (removal {n}): expected the endpoint on record={expected}, \
                 got {}",
                state.removed_rest_api_endpoint(api_id)
            );
        }
        // An id this plane never served is no endpoint of it, and neither is one it STILL
        // holds an API for: the record answers for an address whose API is gone.
        let live = "api9999999";
        state
            .rest_apis
            .insert(live.to_string(), crate::state::RestApiEntry::default());
        state.accept_rest_api_delete(live, BTreeSet::new());
        for (case, api_id, expected) in [
            ("an id this plane never served", "nosuchapi0", false),
            ("an id whose API the store still holds", live, false),
        ] {
            assert_eq!(
                state.removed_rest_api_endpoint(api_id),
                expected,
                "case {case:?}: expected removed_rest_api_endpoint={expected}, got {}",
                state.removed_rest_api_endpoint(api_id)
            );
        }
    }
}
