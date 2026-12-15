// SPDX-License-Identifier: CC0-1.0

//! How a continuous deployment policy write is refused for a member past a bound the API
//! PUBLISHES for that member, and how a stale `If-Match` against one is worded, end to end
//! over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. Two rules:
//!
//! * a member whose value is outside the closed interval the documentation publishes for it —
//!   `ContinuousDeploymentSingleWeightConfig$Weight` "expressed as a decimal number between 0
//!   and 0.15", `SessionStickinessConfig$IdleTTL` and `$MaximumTTL` with "allowed values are
//!   300–3600 seconds" — is refused `InvalidArgument` (HTTP 400) with the sentence that names
//!   the PARAMETER and says which end of its interval the value passed. The submitted value
//!   and the bound are no part of that sentence: the caller sent the value and the API
//!   publishes the bound. The same sentence answers the create and the update, since both
//!   weigh one configuration by one walk, and a refused write stores nothing;
//! * a mutation whose `If-Match` carries a well-formed version token the policy HAS stood at
//!   and moved past is `PreconditionFailed` (HTTP 412) worded as the API FAMILY this resource
//!   belongs to words it — the same sentence on the update and on the delete, since the family
//!   decides the wording rather than the operation — while a well-formed token the policy
//!   never stood at names no version for a precondition to be evaluated against and is
//!   `InvalidIfMatchVersion` (HTTP 400) instead.
//!
//! The rows differ along what those rules generalise over: which member carries the value
//! (the share of traffic and each of the two session TTLs), which END of its interval the
//! value passes, how far past it the value sits, which operation carries the configuration
//! (the create and the update), and — for the precondition — the form the token takes (a
//! superseded token of this policy, another policy's live token, a well-formed token never
//! minted, that token quoted) and the operation it is carried by.
//!
//! The expected sentences are LITERALS here rather than the crate's own constants, so a wrong
//! constant cannot make this suite pass. The wire harness, the configuration writer and the
//! staging distributions are [`crate::distribution_lifecycle`]'s and
//! [`crate::continuous_deployment_policies`]', reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_SESSION_STICKINESS_TTL, MAX_TRAFFIC_WEIGHT, MIN_SESSION_STICKINESS_TTL,
    MIN_TRAFFIC_WEIGHT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::continuous_deployment_policies::{create_policy, get_policy, staged, Policy, Traffic};
use crate::continuous_deployment_policy_update::update_policy;
use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};

/// The sentence a value above the maximum published for a parameter is refused with, with the
/// parameter's own name in it.
fn above_maximum(parameter: &str) -> String {
    format!("The parameter {parameter} is higher than the maximum allowed value.")
}

/// The sentence a value below the minimum published for a parameter is refused with.
fn below_minimum(parameter: &str) -> String {
    format!("The parameter {parameter} is lower than the minimum allowed value.")
}

/// `PreconditionFailed`'s sentence on the surface a continuous deployment policy belongs to.
const PRECONDITIONS_FOR_THIS_OPERATION: &str =
    "The request failed because it didn't meet the preconditions for this operation.";

/// `InvalidIfMatchVersion`'s sentence, as this service states it: the condition OF THE
/// RESOURCE, which a token the policy never stood at reports.
const INVALID_IF_MATCH_VERSION: &str =
    "The If-Match version is missing or not valid for the resource.";

/// A version token that is well formed — `E` + 13 characters of the shape this service mints —
/// but that no policy in a fresh emulator holds.
const UNHELD_VERSION_TOKEN: &str = "E1ABCDEFGHIJKL";

/// `DELETE /2020-05-31/continuous-deployment-policy/{Id}` under the version token `if_match` —
/// the other mutation of this surface that evaluates a precondition.
async fn delete_policy(router: &MultiServiceRouter, id: &str, if_match: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/continuous-deployment-policy/{id}"),
        None,
        Some(if_match),
    )
    .await
}

/// One row: what the configuration does wrong, the traffic configuration that does it, and
/// the sentence the refusal states.
struct Row {
    case: &'static str,
    traffic: Traffic,
    sentence: String,
}

/// Every value past a published bound of this configuration: the share of traffic past each
/// end of "between 0 and 0.15", and each session TTL past each end of "300–3600 seconds",
/// one step out and far out.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a weight one step past its ceiling",
            traffic: Traffic::SingleWeight {
                weight: MAX_TRAFFIC_WEIGHT + 0.01,
                stickiness: None,
            },
            sentence: above_maximum("Weight"),
        },
        Row {
            case: "a weight far past its ceiling",
            traffic: Traffic::SingleWeight {
                weight: 1.0,
                stickiness: None,
            },
            sentence: above_maximum("Weight"),
        },
        Row {
            case: "a negative weight, below its floor",
            traffic: Traffic::SingleWeight {
                weight: MIN_TRAFFIC_WEIGHT - 0.01,
                stickiness: None,
            },
            sentence: below_minimum("Weight"),
        },
        Row {
            case: "an IdleTTL one second below its floor",
            traffic: Traffic::SingleWeight {
                weight: 0.1,
                stickiness: Some((
                    MIN_SESSION_STICKINESS_TTL - 1,
                    MAX_SESSION_STICKINESS_TTL,
                )),
            },
            sentence: below_minimum("IdleTTL"),
        },
        Row {
            case: "an IdleTTL past its ceiling",
            traffic: Traffic::SingleWeight {
                weight: 0.1,
                stickiness: Some((
                    MAX_SESSION_STICKINESS_TTL + 1,
                    MAX_SESSION_STICKINESS_TTL,
                )),
            },
            sentence: above_maximum("IdleTTL"),
        },
        Row {
            case: "a MaximumTTL one second past its ceiling",
            traffic: Traffic::SingleWeight {
                weight: 0.1,
                stickiness: Some((
                    MIN_SESSION_STICKINESS_TTL,
                    MAX_SESSION_STICKINESS_TTL + 1,
                )),
            },
            sentence: above_maximum("MaximumTTL"),
        },
        Row {
            case: "a MaximumTTL below its floor",
            traffic: Traffic::SingleWeight {
                weight: 0.1,
                stickiness: Some((
                    MIN_SESSION_STICKINESS_TTL,
                    MIN_SESSION_STICKINESS_TTL - 1,
                )),
            },
            sentence: below_minimum("MaximumTTL"),
        },
    ]
}

/// The configuration a row submits, routing traffic to `dns_names`.
fn config(case: &'static str, dns_names: &[&str], traffic: Traffic) -> Policy {
    Policy {
        case,
        dns_names: dns_names.iter().map(|name| (*name).to_string()).collect(),
        enabled: true,
        traffic,
    }
}

/// A placeholder staging distribution domain name, for a row whose refusal is decided before
/// those names are resolved. [`staged`] replaces it with the domain name of a distribution
/// this account really holds wherever a row has to be STORED.
const PLACEHOLDER_DOMAIN: &str = "d111111abcdef8.cloudfront.net";

/// Assert that `answer` is the refusal `sentence` states, and that it reports nothing of the
/// request or of the bound back.
fn assert_refused(answer: &Answer, case: &str, sentence: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidArgument",
        "case {case}: expected InvalidArgument, got {:?} in {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, sentence,
        "case {case}: expected the sentence {sentence:?}, got {message:?}"
    );
    // The value the request carried and the bound the API publishes are no part of the
    // sentence: a caller sent the one and reads the other in the documentation.
    for echoed in [
        MAX_TRAFFIC_WEIGHT.to_string(),
        MIN_SESSION_STICKINESS_TTL.to_string(),
        MAX_SESSION_STICKINESS_TTL.to_string(),
    ] {
        assert!(
            !message.contains(&echoed),
            "case {case}: the sentence must carry no bound, found {echoed:?} in {message:?}"
        );
    }
}

/// A member past a published bound is refused naming the parameter and the end of its
/// interval the value passed — on the CREATE path, which weighs the configuration before it
/// resolves anything about the account.
#[tokio::test]
async fn a_create_past_a_published_bound_names_the_parameter_and_the_bound() {
    let router = emulator();

    for row in rows() {
        // The create weighs the configuration before the staging distribution domain names
        // are resolved, so a refused row needs no distribution of its own.
        let body = config(row.case, &[PLACEHOLDER_DOMAIN], row.traffic).xml();
        let answer = create_policy(&router, &body).await;
        assert_refused(&answer, row.case, &row.sentence);
    }
}

/// The same rule on the UPDATE path, over a policy this account really holds: the refusal is
/// worded identically, and it writes nothing — the stored configuration and its version token
/// are what they were, so the update lands as soon as the configuration is within every
/// bound.
#[tokio::test]
async fn an_update_past_a_published_bound_names_the_parameter_and_changes_nothing() {
    let router = emulator();
    let mut staged_rows = staged(
        &router,
        "bounds",
        vec![config(
            "a policy at the published ceiling",
            &[PLACEHOLDER_DOMAIN],
            Traffic::SingleWeight {
                weight: MAX_TRAFFIC_WEIGHT,
                stickiness: Some((MIN_SESSION_STICKINESS_TTL, MAX_SESSION_STICKINESS_TTL)),
            },
        )],
    )
    .await;
    let subject = staged_rows.pop().expect("one staged row");
    let created = create_policy(&router, &subject.xml()).await;
    assert_eq!(
        created.status, 201,
        "case the policy under test: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let etag = created.header("etag").to_string();

    for row in rows() {
        // The policy keeps its OWN staging distribution domain names, so the only thing the
        // update does wrong is the member under test.
        let body = Policy {
            case: row.case,
            dns_names: subject.dns_names.clone(),
            enabled: true,
            traffic: row.traffic,
        }
        .xml();
        let answer = update_policy(&router, &id, &body, Some(&etag)).await;
        assert_refused(&answer, row.case, &row.sentence);

        // Nothing was written: the record still answers with the configuration it was
        // created with, at the version it was created at.
        let read = get_policy(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected the policy to stay readable, got {} with {}",
            row.case, read.status, read.raw
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {}: a refused update must leave the version token, got {}",
            row.case,
            read.raw
        );
        let config_node = read
            .root()
            .at("ContinuousDeploymentPolicyConfig")
            .unwrap_or_else(|| panic!("case {}: the read carries no configuration", row.case));
        subject.assert_matches(config_node, "after a refused update");
    }

    // A configuration within every bound still lands, so the refusals above left the record
    // usable.
    let accepted = update_policy(&router, &id, &subject.xml(), Some(&etag)).await;
    assert_eq!(
        accepted.status, 200,
        "case a configuration within every bound: expected HTTP 200, got {} with {}",
        accepted.status, accepted.raw
    );
}

/// A value AT either end of a published interval is inside it: the bounds are closed, so the
/// rows above are about passing them rather than about reaching them.
#[tokio::test]
async fn a_value_at_either_end_of_a_published_interval_is_accepted() {
    let router = emulator();
    let table = vec![
        config(
            "the weight at its floor",
            &[PLACEHOLDER_DOMAIN],
            Traffic::SingleWeight {
                weight: MIN_TRAFFIC_WEIGHT,
                stickiness: None,
            },
        ),
        config(
            "the weight at its ceiling",
            &[PLACEHOLDER_DOMAIN],
            Traffic::SingleWeight {
                weight: MAX_TRAFFIC_WEIGHT,
                stickiness: None,
            },
        ),
        config(
            "the session TTLs at their floor",
            &[PLACEHOLDER_DOMAIN],
            Traffic::SingleWeight {
                weight: 0.1,
                stickiness: Some((MIN_SESSION_STICKINESS_TTL, MIN_SESSION_STICKINESS_TTL)),
            },
        ),
        config(
            "the session TTLs at their ceiling",
            &[PLACEHOLDER_DOMAIN],
            Traffic::SingleWeight {
                weight: 0.1,
                stickiness: Some((MAX_SESSION_STICKINESS_TTL, MAX_SESSION_STICKINESS_TTL)),
            },
        ),
    ];
    // Each accepted row names a staging distribution this account really holds, since a
    // create that passes the bounds goes on to resolve those names.
    let rows = staged(&router, "atbounds", table).await;

    for row in &rows {
        let created = create_policy(&router, &row.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {}: expected HTTP 201 at the published bound, got {} with {}",
            row.case, created.status, created.raw
        );
    }
}

/// A version token the policy HAS stood at and moved past is the failed precondition, worded
/// by the API family this resource belongs to — the same sentence whichever mutation of it
/// carries the token; a well-formed token the policy never stood at is the version that is not
/// valid for the resource, whichever form it takes — and the mutation lands with the version
/// the policy is really at.
#[tokio::test]
async fn a_stale_if_match_on_a_policy_is_worded_by_its_api_family() {
    let router = emulator();
    let mut staged_rows = staged(
        &router,
        "precondition",
        vec![
            config(
                "the policy under test",
                &[PLACEHOLDER_DOMAIN],
                Traffic::SingleWeight {
                    weight: 0.1,
                    stickiness: None,
                },
            ),
            config(
                "another policy of this account",
                &["d222222abcdef8.cloudfront.net"],
                Traffic::None,
            ),
        ],
    )
    .await;
    let other = staged_rows.pop().expect("two staged rows");
    let subject = staged_rows.pop().expect("two staged rows");

    let other_created = create_policy(&router, &other.xml()).await;
    assert_eq!(
        other_created.status, 201,
        "case the other policy: expected HTTP 201, got {} with {}",
        other_created.status, other_created.raw
    );
    let created = create_policy(&router, &subject.xml()).await;
    assert_eq!(
        created.status, 201,
        "case the policy under test: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let first_etag = created.header("etag").to_string();

    // One accepted update supersedes the create's token, so the policy has a token of its own
    // that is no longer current.
    let updated = update_policy(&router, &id, &subject.xml(), Some(&first_etag)).await;
    assert_eq!(
        updated.status, 200,
        "case the first update: expected HTTP 200, got {} with {}",
        updated.status, updated.raw
    );
    let current_etag = updated.header("etag").to_string();

    // Each row: the token, and whether it is one THIS policy has stood at — which is what
    // decides whether the refusal is the failed precondition or the version that is not valid
    // for the resource.
    for (form, token, held_by_this_policy) in [
        ("the policy's own superseded token", first_etag.clone(), true),
        (
            "another policy's live token",
            other_created.header("etag").to_string(),
            false,
        ),
        (
            "a well-formed token never minted",
            UNHELD_VERSION_TOKEN.to_string(),
            false,
        ),
        (
            "that token quoted as an entity tag",
            format!("\"{UNHELD_VERSION_TOKEN}\""),
            false,
        ),
    ] {
        let (expected_status, expected_code, expected_message) = if held_by_this_policy {
            (412, "PreconditionFailed", PRECONDITIONS_FOR_THIS_OPERATION)
        } else {
            (400, "InvalidIfMatchVersion", INVALID_IF_MATCH_VERSION)
        };
        for (operation, answer) in [
            (
                "UpdateContinuousDeploymentPolicy",
                update_policy(&router, &id, &subject.xml(), Some(&token)).await,
            ),
            (
                "DeleteContinuousDeploymentPolicy",
                delete_policy(&router, &id, &token).await,
            ),
        ] {
            let case = format!("{operation} with {form}");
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
            let message = answer.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message, expected_message,
                "case {case}: expected {expected_message:?}, got {message:?}"
            );
            assert!(
                !message.contains(UNHELD_VERSION_TOKEN),
                "case {case}: the sentence must carry no version token, got {message:?}"
            );
        }
    }

    // Every refusal above changed nothing, so the delete lands with the version the policy is
    // really at.
    let removed = delete_policy(&router, &id, &current_etag).await;
    assert_eq!(
        removed.status, 204,
        "case the delete at the current version: expected HTTP 204, got {} with {}",
        removed.status, removed.raw
    );
}
