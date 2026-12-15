// SPDX-License-Identifier: CC0-1.0

//! WHAT `UpdateProvisionedLimit` answers a request built from the value a read
//! PUBLISHED, driven through the router exactly as an SDK drives it (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so a
//! request whose `RequestedLimitValue` equals the rate `GetProvisionedLimit`
//! publishes as the limit's `ProvisionedLimitValue` — "the rate that Amazon
//! Cognito currently enforces for your account" (`LimitType` in the same model) —
//! is stored the FIRST time, because an account holds no provisioned rate until
//! an adjustment of its own provisions one, and is refused
//! `InvalidParameterException` from then on, because it repeats the rate the
//! account now holds; either way the limit keeps publishing exactly what it
//! published before.
//!
//! What this suite adds to the ones beside it is that the answer FOLLOWS the
//! published value: every row reads the limit over the wire and sends that very
//! value back rather than naming an integer of its own, so a gate decided on a
//! rate the service does not publish, or one that keeps refusing a rate an
//! adjustment has since moved, answers these rows differently.
//!
//! The rows span what the rule generalises over: the limit (every API category
//! this account holds, whose published rates differ), where the published rate
//! came from (the account's first adjustment, at the rate the category includes,
//! and each of three rates a later adjustment put in force), and how many times
//! the published value is sent back. The control, which keeps the rule from being
//! satisfied by refusing everything, is in every row: a rate the limit does not
//! stand at is stored and read back.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, provisioned_at_its_included_rate,
    rate_in_force, read_back, rendered, router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// How many times the published value is sent back: more than once, so the
/// refusal is asserted beyond the first attempt — none of which moves the limit,
/// so the state the next attempt is decided against is the same one.
const ATTEMPTS: usize = 3;

#[tokio::test]
async fn the_published_rate_is_refused_once_the_account_has_provisioned_it() {
    // The flow of a reconciler, a console apply or an IaC convergence loop that
    // has made no call of its own yet: read the limit, then ask for exactly the
    // rate the read published. The account has provisioned nothing, so that
    // request PROVISIONS the published rate — and from then on every request for
    // that rate is refused, as often as it is sent, with the limit publishing
    // exactly what it published before. One account per row, each freshly
    // mounted.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} on an account no write has touched", category.name);

        let published = read_back(&router, &case, category.name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit nothing has adjusted publishes the rate the category \
             includes, got {published}"
        );
        let in_force = rate_in_force(&case, &published);

        // The first request for the published rate is the adjustment that
        // provisions it, and it leaves the limit publishing that same rate.
        provisioned_at_its_included_rate(&router, &case, category).await;
        let after = read_back(&router, &format!("{case} (after the apply)"), category.name).await;
        assert_eq!(
            after, published,
            "case {case:?}: provisioning the published rate must leave the limit publishing it, \
             got {after}"
        );

        for attempt in 1..=ATTEMPTS {
            assert_refused_as_no_op(
                &router,
                &format!("{case} (attempt {attempt} of {ATTEMPTS})"),
                category,
                in_force,
                &published,
            )
            .await;
        }
    }
}

#[tokio::test]
async fn the_gate_follows_the_published_rate_as_adjustments_move_it() {
    // The same rule measured against every rate the published value can take:
    // each step reads the limit, is refused the rate the read published, and then
    // moves the limit to the next rate — which the step after it sends back
    // instead. The rate a step moves the limit to is the control: it is inside
    // the account's range and the limit does not stand there, so it is stored
    // with the whole limit at that rate, which is what keeps the refusals above
    // about the published value rather than about one fixed rate.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, engine) = router_and_engine();
        // A granted Service Quotas increase is the only thing that opens room
        // above the rate the category includes, so it is what gives these rows
        // a rate to move the limit to.
        let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        // The rows below are all about the rate the limit stands at, so it is
        // first provisioned at the rate it includes — which leaves it publishing
        // exactly that rate.
        provisioned_at_its_included_rate(
            &router,
            &format!("{} before the steps", category.name),
            category,
        )
        .await;

        // Where each step moves the limit after sending the published rate back:
        // one step above the rate the category includes, the midpoint of the
        // account's range, the account's ceiling, and back down to the included
        // rate.
        let moves = [
            ("one step above the included rate", category.free_rate + 1),
            ("the midpoint of the range", (category.free_rate + ceiling) / 2),
            ("the account's ceiling", ceiling),
            ("back down to the included rate", category.free_rate),
        ];

        for (position, next) in moves {
            let case = format!(
                "{} published, then moved to {next} ({position}, ceiling {ceiling})",
                category.name
            );

            // The rate in force is read off the service rather than tracked
            // here, so the request is built from the very value a client sees.
            let published = read_back(&router, &case, category.name).await;
            let in_force = rate_in_force(&case, &published);
            assert_eq!(
                published,
                rendered(category, in_force),
                "case {case:?}: the read must publish the whole limit at the rate in force, got \
                 {published}"
            );
            assert_refused_as_no_op(
                &router,
                &format!("{case} (the published rate sent back)"),
                category,
                in_force,
                &published,
            )
            .await;
            assert_ne!(
                in_force, next,
                "case {case:?}: the rate this step moves the limit to must not be the one \
                 already in force, got {in_force}"
            );

            // The control: the rate the limit does NOT stand at MOVES it, so it
            // is stored and published afterwards.
            assert_stored(&router, &format!("{case} (the adjustment)"), category, next).await;
        }
    }
}
