// SPDX-License-Identifier: CC0-1.0

//! WHICH limits an account holds a provisioned rate for before it adjusts
//! anything, driven through the router exactly as an SDK drives it (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category" and refuses a request that adjusts nothing, which is
//! one asking for the rate the ACCOUNT holds as provisioned for the identified
//! limit. A limit whose rate this API provisions is provisioned on the account
//! from the start, at the rate its category includes — `LimitType` reports that
//! rate both as "the default (free) limit value … the rate included at no
//! additional cost" and as "the rate that Amazon Cognito currently enforces for
//! your account" (this service's model) — so the first request for it adjusts
//! nothing and is refused `InvalidParameterException`. A limit Amazon Cognito
//! moves through a Service Quotas increase instead — "managed login user pools
//! don't support adjustments to the `UserAuthentication` or `UserFederation`
//! categories. To increase these limits, submit a Service Quotas increase
//! request" (`UpdateProvisionedLimit` in the same model) — is provisioned on the
//! account by nothing, so it holds no provisioned rate and the first request for
//! any rate of its range stores it.
//!
//! What this suite adds to the ones beside it is the DISTINCTION itself, which
//! no read publishes: every limit reads back at the rate its category includes,
//! so the two states are told apart only by what the first request for that rate
//! answers. The rows are every API category this account holds, each with the
//! standing this suite writes out from the model sentence above rather than
//! reading it off the service, and every row ends with the account holding the
//! published rate — so the request after it is refused whichever state the row
//! started in. The control, which keeps the rule from being satisfied by
//! refusing everything, is in the second test: a rate a granted Service Quotas
//! increase opened is stored for every limit and read back.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, and the
//! refusal sentence is the one `provisioned_limits.rs` words, both reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::log_delivery_configuration::{error_code, error_message};
use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, provision, rate_in_force, read_back,
    rendered, router_and_engine, unprovisioned, GRANTED_INCREASE,
};
use super::provisioned_limits::SAME_AS_PROVISIONED_MESSAGE;

/// Whether this account holds a PROVISIONED rate for each API category's limit
/// before any adjustment of it, written out here rather than read off the
/// service so that the rows assert the rule instead of restating the code: the
/// two categories a Service Quotas increase moves (`UpdateProvisionedLimit` in
/// this service's model) hold none, and every other category's limit — the ones
/// this API provisions — is held at the rate it includes.
const STANDING: &[(&str, bool)] = &[
    ("UserAuthentication", false),
    ("UserFederation", false),
    ("UserCreation", true),
    ("UserRead", true),
    ("UserUpdate", true),
    ("UserAccountRecovery", true),
    ("UserResourceRead", true),
];

/// The catalogue entry for `name`, which every reader of a limit renders it
/// from.
fn category(name: &str) -> &'static cognito_idp::state::ApiCategory {
    cognito_idp::state::API_CATEGORIES
        .iter()
        .find(|candidate| candidate.name == name)
        .unwrap_or_else(|| panic!("case {name:?}: the service must publish this limit"))
}

#[tokio::test]
async fn the_first_request_for_the_published_rate_is_refused_where_the_account_holds_it() {
    for (name, held) in STANDING {
        // One account per row, each freshly mounted, so the request really is
        // this account's first for the limit.
        let (router, _engine) = router_and_engine();
        let category = category(name);
        let case = format!(
            "{name} asked for the rate it publishes as its first request (held {held})"
        );

        // The read is the same in either standing: the limit publishes the rate
        // its category includes, as the rate included at no additional cost and
        // as the rate in force.
        let published = read_back(&router, &case, name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit no adjustment has moved publishes the rate its category \
             includes, got {published}"
        );
        let current = rate_in_force(&case, &published);

        let (status, payload) = provision(&router, name, current).await;
        if *held {
            assert_eq!(
                (
                    status,
                    error_code(&payload),
                    error_message(&payload).to_string()
                ),
                (
                    400,
                    "InvalidParameterException",
                    SAME_AS_PROVISIONED_MESSAGE.to_string()
                ),
                "case {case:?}: the account holds that rate already, so the request adjusts \
                 nothing, got {status} with {payload}"
            );
        } else {
            assert_eq!(
                (status, payload.get("Limit")),
                (200, Some(&rendered(category, current))),
                "case {case:?}: the account holds no rate for the limit, so the request \
                 provisions it and answers the whole limit at it, got {status} with {payload}"
            );
        }

        // Either answer leaves the limit standing exactly where the read found
        // it, with every member it published before.
        let after = read_back(&router, &format!("{case} (afterwards)"), name).await;
        assert_eq!(
            after, published,
            "case {case:?}: the limit must stand at {current}, got {after}"
        );

        // And either way the account now holds that rate, so the request after
        // it adjusts nothing in every row.
        assert_refused_as_no_op(
            &router,
            &format!("{case} (asked for again)"),
            category,
            current,
            &published,
        )
        .await;
    }
}

#[tokio::test]
async fn every_limit_takes_an_adjustment_to_a_rate_the_account_does_not_hold() {
    // The control for the rows above: whatever an account holds for a limit, a
    // rate of the range it does NOT hold is an adjustment and is stored, read
    // back and then refused when it is repeated — so the refusals above are
    // about the value repeating the rate the account holds rather than about the
    // operation refusing writes. A granted Service Quotas increase — the only
    // thing that moves the account's ceiling — is what opens a range holding
    // such a rate.
    for (name, held) in STANDING {
        let (router, engine) = router_and_engine();
        let category = category(name);
        let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        let requested = (category.free_rate + ceiling) / 2;
        let case = format!("{name} adjusted to {requested} (ceiling {ceiling}, held {held})");

        assert_stored(&router, &case, category, requested).await;
        assert_refused_as_no_op(
            &router,
            &format!("{case}, repeated"),
            category,
            requested,
            &rendered(category, requested),
        )
        .await;
    }
}
