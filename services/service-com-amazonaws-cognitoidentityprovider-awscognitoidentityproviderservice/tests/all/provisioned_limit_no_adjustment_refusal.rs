// SPDX-License-Identifier: CC0-1.0

//! What `UpdateProvisionedLimit` answers a request that asks for the rate the
//! identified limit is ALREADY enforced at, driven through the router exactly as
//! an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: a request whose `RequestedLimitValue` is the rate the
//! identified limit is already enforced at adjusts nothing, so it is refused
//! `InvalidParameterException` (HTTP 400) with the one sentence that states that
//! relation — a sentence that interpolates no category, no rate and no bound —
//! and stores nothing, whatever brought the limit to that rate. The rate a limit
//! is enforced at is the one `GetProvisionedLimit` publishes as its
//! `ProvisionedLimitValue`, "the rate that Amazon Cognito currently enforces for
//! your account" (`LimitType` in this service's model), which is the rate an
//! adjustment stored, or the rate the limit's category includes at no additional
//! cost while no adjustment has moved it. Every other rate of the account's
//! range — "the value must be between the default limit and your account-level
//! maximum limit in Service Quotas" (`UpdateProvisionedLimit` in the same model)
//! — moves the limit and is stored.
//!
//! What this suite adds to the ones beside it is HOW the limit came to stand
//! where it stands: the rows drive the gate on a limit no adjustment has moved,
//! on one an adjustment raised, and on one an adjustment raised and then brought
//! back DOWN to the rate its category includes — three different histories that
//! leave the limit standing at a published rate, two of them at the very rate an
//! untouched limit publishes. A gate decided on whether an adjustment has
//! happened, rather than on the rate in force, answers the first row differently
//! from the third though both publish the same rate.
//!
//! The rows span what the rule generalises over: every API category this account
//! holds (whose included rates differ), each of those three histories, and
//! repeated sends of the published value. Every row's control — which keeps the
//! rule from being satisfied by refusing everything — is the adjustment to the
//! rate beside the one in force, which is stored and read back.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, rate_in_force, read_back, rendered,
    router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// How many times a row sends the published value back: more than once, so the
/// refusal is asserted beyond the first send — none of them moves the limit, so
/// every send is measured against the same state.
const SENDS: usize = 3;

/// How a row brought the limit to the rate it publishes.
#[derive(Debug, Clone, Copy)]
enum History {
    /// No adjustment at all: the limit stands at the rate its category includes.
    Untouched,
    /// One adjustment, to a rate above the one the category includes.
    RaisedOnce,
    /// Two adjustments: up, and then back down to the rate the category
    /// includes — so the limit publishes what an untouched one publishes while
    /// the account has adjusted it twice.
    RaisedThenReleased,
}

#[tokio::test]
async fn the_rate_a_limit_is_enforced_at_is_refused_however_the_limit_came_to_stand_there() {
    for history in [
        History::Untouched,
        History::RaisedOnce,
        History::RaisedThenReleased,
    ] {
        for category in cognito_idp::state::API_CATEGORIES {
            // One account per row, freshly mounted, so the row's history is the
            // whole history of the limit.
            let (router, engine) = router_and_engine();
            let case = format!("{} {history:?}", category.name);

            // A granted Service Quotas increase is the only thing that opens the
            // account's range above the rate a category includes, so it is what
            // lets a row adjust the limit at all — and what gives every row a
            // control rate beside the one in force.
            let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
            let raised = (category.free_rate + ceiling) / 2;

            let expected = match history {
                History::Untouched => unprovisioned(category),
                History::RaisedOnce => {
                    assert_stored(&router, &format!("{case} (raised)"), category, raised).await;
                    rendered(category, raised)
                }
                History::RaisedThenReleased => {
                    assert_stored(&router, &format!("{case} (raised)"), category, raised).await;
                    assert_stored(
                        &router,
                        &format!("{case} (released)"),
                        category,
                        category.free_rate,
                    )
                    .await;
                    rendered(category, category.free_rate)
                }
            };

            // The rate the row sends back is read off the service rather than
            // named here, so the request carries the very value a client sees.
            let published = read_back(&router, &case, category.name).await;
            assert_eq!(
                published, expected,
                "case {case:?}: the limit must publish the rate this history left in force, got \
                 {published}"
            );
            let in_force = rate_in_force(&case, &published);

            for send in 1..=SENDS {
                assert_refused_as_no_op(
                    &router,
                    &format!("{case} (send {send} of {SENDS} of the published rate {in_force})"),
                    category,
                    in_force,
                    &published,
                )
                .await;
            }

            // The control: the rate beside the one in force is inside the
            // account's range and the limit does not stand there, so it is an
            // adjustment and is stored — and from then on IT is the rate the
            // refusal answers.
            let beside = if in_force < ceiling {
                in_force + 1
            } else {
                in_force - 1
            };
            assert_stored(
                &router,
                &format!("{case} (adjusted to {beside}, beside the rate in force)"),
                category,
                beside,
            )
            .await;
            assert_refused_as_no_op(
                &router,
                &format!("{case} (the adjusted rate {beside} sent back)"),
                category,
                beside,
                &rendered(category, beside),
            )
            .await;
        }
    }
}
