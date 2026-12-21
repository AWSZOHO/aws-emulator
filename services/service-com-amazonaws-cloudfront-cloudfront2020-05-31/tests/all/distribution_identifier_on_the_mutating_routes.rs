// SPDX-License-Identifier: CC0-1.0

//! What the MUTATING routes addressed by a distribution identifier answer a value they cannot
//! resolve, end to end over HTTP — and that such a request reaches the operation at all.
//!
//! The rule under test: a request whose resource-identifier path label is written outside the
//! alphabet CloudFront writes an entity identifier in is still a request FOR the operation that
//! route binds, so it is answered by that operation's own modelled not-found class — never by the
//! front door's unknown-action refusal, which names no operation and carries no message — and the
//! sentence it carries names the MODEL's own label member and nothing the request supplied:
//! `smithy_query(query="operation",operation="UpdateDistribution,CopyDistribution,\
//! UpdateDistributionWithStagingConfig,CreateMonitoringSubscription,\
//! DeleteMonitoringSubscription")` reports each one's label as a required `@httpLabel` on a plain
//! `string` (no `@pattern`, no `@length`) under a name of its own — `Id` on the distribution's own
//! configuration routes, `PrimaryDistributionId` on the copy route, `DistributionId` on the routes
//! addressed by the distribution a sub-resource is held under — with `NoSuchDistribution` (404) as
//! the one error class covering an identifier that resolves to nothing. One status and one code
//! therefore carry BOTH conditions and the SENTENCE tells them apart: a value of that alphabet
//! names a distribution the account may hold, so one it holds none under is the distribution
//! reported absent, while a value written outside it was never an identifier at all and is the one
//! the route reports it cannot READ.
//!
//! The READING routes of the same family are driven by
//! [`crate::distribution_identifier_reads_its_alphabet`] and
//! [`crate::distribution_identifier_reads_no_form`]; what this suite adds is the half of the family
//! that WRITES — where the label member differs per operation, so one hard-coded sentence cannot
//! serve them all — and it holds each of those routes to leaving the store untouched while it
//! refuses.
//!
//! The rows span what the rule generalises over: both identifier tables of the crate (values
//! written in the alphabet that no distribution answers to, and values written in no identifier
//! alphabet at all), crossed with every mutating route addressed by a distribution identifier, with
//! the live distribution as the positive control.
//!
//! The wire harness, the identifier tables and the create helpers are the crate's own.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_copy::copy_distribution;
use crate::distribution_identifier_readability::{alphabet_rows, live, Live, CALLER_REFERENCE};
use crate::distribution_identifier_reads_its_alphabet::unreadable;
use crate::distribution_lifecycle::{
    call, config, emulator, get_distribution, list_distributions, update_distribution, Answer,
    API_VERSION,
};
use crate::field_level_encryption_identifier_width_and_namespace::in_the_identifier_alphabet;

/// The code every route below answers an identifier it cannot resolve: the one class this
/// family's models bind for both conditions. Never the front door's own unknown-action code,
/// which is what asserting this says.
const NO_SUCH_DISTRIBUTION: &str = "NoSuchDistribution";

/// The sentence `NoSuchDistribution` carries for a distribution the account holds nothing for,
/// spelled out here rather than taken from the crate, so a reworded refusal fails this suite.
const ABSENT_DISTRIBUTION: &str = "The specified distribution does not exist.";

/// One mutating route addressed by a distribution identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// `PUT /2020-05-31/distribution/{Id}/config`.
    UpdateDistribution,
    /// `POST /2020-05-31/distribution/{PrimaryDistributionId}/copy`.
    CopyDistribution,
    /// `PUT /2020-05-31/distribution/{Id}/promote-staging-config`.
    UpdateDistributionWithStagingConfig,
    /// `POST /2020-05-31/distributions/{DistributionId}/monitoring-subscription`.
    CreateMonitoringSubscription,
    /// `DELETE /2020-05-31/distributions/{DistributionId}/monitoring-subscription`.
    DeleteMonitoringSubscription,
}

/// Every mutating route of this family.
const ROUTES: &[Route] = &[
    Route::UpdateDistribution,
    Route::CopyDistribution,
    Route::UpdateDistributionWithStagingConfig,
    Route::CreateMonitoringSubscription,
    Route::DeleteMonitoringSubscription,
];

/// The `MonitoringSubscription` document the monitoring create submits: a well-formed payload, so
/// what the call is answered with is decided by the identifier in its path and nothing else.
fn monitoring_subscription_xml() -> String {
    format!(
        "<MonitoringSubscription xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <RealtimeMetricsSubscriptionConfig>\
         <RealtimeMetricsSubscriptionStatus>Enabled</RealtimeMetricsSubscriptionStatus>\
         </RealtimeMetricsSubscriptionConfig>\
         </MonitoringSubscription>"
    )
}

impl Route {
    /// The model's own name for the member THIS operation carries the distribution's identifier
    /// in — the one variable part of the sentence an identifier that cannot be read earns.
    fn member(self) -> &'static str {
        match self {
            Self::UpdateDistribution | Self::UpdateDistributionWithStagingConfig => "Id",
            Self::CopyDistribution => "PrimaryDistributionId",
            Self::CreateMonitoringSubscription | Self::DeleteMonitoringSubscription => {
                "DistributionId"
            }
        }
    }

    /// Address `id` through this operation. No `If-Match` is sent, so a conditional route is
    /// never refused for a precondition before it has resolved the identifier, and every request
    /// document is well formed: what each call is answered with is decided by the identifier in
    /// its path and nothing else. `reference` keeps the caller reference of each attempt its own.
    async fn send(self, router: &MultiServiceRouter, id: &str, reference: &str) -> Answer {
        match self {
            Self::UpdateDistribution => {
                let submitted = config("the configuration this update submits", reference);
                update_distribution(router, id, &submitted.update_xml(), None).await
            }
            Self::CopyDistribution => {
                copy_distribution(router, id, reference, None, Some("true"), None).await
            }
            Self::UpdateDistributionWithStagingConfig => {
                call(
                    router,
                    "PUT",
                    &format!("/{API_VERSION}/distribution/{id}/promote-staging-config"),
                    None,
                    None,
                )
                .await
            }
            Self::CreateMonitoringSubscription => {
                call(
                    router,
                    "POST",
                    &format!("/{API_VERSION}/distributions/{id}/monitoring-subscription"),
                    Some(&monitoring_subscription_xml()),
                    None,
                )
                .await
            }
            Self::DeleteMonitoringSubscription => {
                call(
                    router,
                    "DELETE",
                    &format!("/{API_VERSION}/distributions/{id}/monitoring-subscription"),
                    None,
                    None,
                )
                .await
            }
        }
    }
}

/// Assert one refusal: the status, the code — which is also what says the request reached the
/// operation rather than the front door's unknown-action fallback — the exact sentence, and that
/// nothing of the submitted identifier reached the wire.
fn assert_refusal(answer: &Answer, case: &str, id: &str, expected: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case}: expected HTTP 404, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        NO_SUCH_DISTRIBUTION,
        "case {case}: expected code {NO_SUCH_DISTRIBUTION}, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case}: expected the sentence {expected:?}, got {message:?}"
    );
    // Both sentences are fixed text, so nothing of the submitted value reaches the wire. Read of
    // a value long enough for its presence to mean something: a single character of the alphabet
    // occurs in the envelope's own element names.
    if id.len() >= 8 {
        assert!(
            !answer.raw.contains(id),
            "case {case}: the refusal echoed {id:?} back in {}",
            answer.raw
        );
    }
}

/// Assert the refusals above wrote nothing: the account still holds exactly the one distribution
/// the fixture created, and it reads back at the identifier it was created under.
async fn assert_store_untouched(router: &MultiServiceRouter, live: &Live, case: &str) {
    let listed = list_distributions(router, "").await;
    assert_eq!(
        listed.root().text_at("Quantity"),
        Some("1"),
        "case {case}: expected the account to still hold exactly the one distribution, got {}",
        listed.raw
    );
    let read = get_distribution(router, &live.distribution_id).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected the live distribution to still read back with HTTP 200, got {} \
         with {}",
        read.status, read.raw
    );
}

/// RULE: a value written outside the alphabet CloudFront writes an identifier in was never an
/// identifier it issued, so every MUTATING route addressed by a distribution identifier answers
/// the operation's own not-found class under the sentence that names the model's own member —
/// `Id`, `PrimaryDistributionId` or `DistributionId`, whichever member that route binds — and
/// stores nothing.
#[tokio::test]
async fn a_value_in_no_identifier_alphabet_is_the_identifier_the_route_cannot_read() {
    let router = emulator();
    let live = live(&router).await;

    for route in ROUTES {
        let expected = format!("{} format is invalid", route.member());
        for (row, (case, id)) in unreadable(&live.distribution_id, CALLER_REFERENCE)
            .into_iter()
            .enumerate()
        {
            assert!(
                !in_the_identifier_alphabet(&id),
                "case {case}: this row is meant to be written outside the identifier alphabet, \
                 got {id:?}"
            );
            let case = format!("{route:?} with {case} ({id:?})");
            let reference = format!("unreadable-{}-{row}", route.member());
            let answer = route.send(&router, &id, &reference).await;
            assert_refusal(&answer, &case, &id, &expected);
        }
    }

    assert_store_untouched(&router, &live, "after the unreadable identifiers").await;
}

/// RULE, the other side of the split: a value WRITTEN as an identifier of CloudFront's mint could
/// have been issued, and which one was is a property of the store alone, so every such value the
/// account holds no distribution under is the distribution reported ABSENT — the same status and
/// code under the class's own fixed sentence, on every one of those routes.
#[tokio::test]
async fn an_identifier_of_the_mint_no_distribution_answers_to_is_the_absent_distribution() {
    let router = emulator();
    let live = live(&router).await;

    for route in ROUTES {
        for (row, (case, id)) in alphabet_rows(&live.distribution_id, &live.control_id)
            .into_iter()
            .enumerate()
        {
            assert!(
                in_the_identifier_alphabet(&id),
                "case {case}: this row is meant to be written in the identifier alphabet, got \
                 {id:?}"
            );
            let case = format!("{route:?} with {case} ({id:?})");
            let reference = format!("absent-{}-{row}", route.member());
            let answer = route.send(&router, &id, &reference).await;
            assert_refusal(&answer, &case, &id, ABSENT_DISTRIBUTION);
        }
    }

    assert_store_untouched(&router, &live, "after the absent identifiers").await;
}

/// RULE, as the positive control: the identifier the distribution really IS held under is written
/// in that alphabet and resolved by every one of those routes, so none of them reports the
/// distribution it has to address as absent or unreadable.
#[tokio::test]
async fn the_identifier_the_distribution_is_held_under_is_resolved_by_every_mutating_route() {
    let router = emulator();
    let live = live(&router).await;

    for route in ROUTES {
        let case = format!("{route:?} with the identifier the distribution is held under");
        let reference = format!("live-{}", route.member());
        let answer = route
            .send(&router, &live.distribution_id, &reference)
            .await;
        assert_ne!(
            answer.error_code(),
            NO_SUCH_DISTRIBUTION,
            "case {case}: expected the route to resolve the distribution, got {} with {}",
            answer.status,
            answer.raw
        );
    }

    // And the distribution is still readable at that identifier after every call above.
    let read = get_distribution(&router, &live.distribution_id).await;
    assert_eq!(
        read.status, 200,
        "case the live distribution: expected HTTP 200, got {} with {}",
        read.status, read.raw
    );
}
