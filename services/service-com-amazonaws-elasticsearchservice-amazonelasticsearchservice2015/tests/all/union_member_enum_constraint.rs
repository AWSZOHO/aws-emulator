// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the value set of the enum a UNION member carries, and for WHEN it
//! is evaluated.
//!
//! RULE: a value outside the set an enumerated member's shape declares is refused as invalid
//! INPUT — the member path, the value as submitted and the whole admitted set — and an input
//! constraint is evaluated BEFORE the request's resources are resolved and before any rule
//! about when that member may be used. It holds for a member of a UNION exactly as it does
//! for a member of a structure, even though no walk ahead of the handler checks one: codegen
//! gives a union's members a bare member schema with no constraint traits, so the check is
//! the handler's (`src/state/request_constraints.rs`) and the clause is the same one the
//! boundary states for a structure's member.
//!
//! `RetentionOptions$RetentionAction` is this model's one such member
//! (`smithy_query(query="shape",shape="RetentionOptions,RetentionAction")`, whose set is
//! `RollbackToPrimaryCluster` and `DeletePrimaryCluster`). The rows vary what the rule
//! generalises over: the operation carrying the union and how deep the union sits in its
//! request (`UpgradeElasticsearchDomain` three members down, `UpdateClone` at the top
//! level), whether the domain the call names exists, and the shape of the rejected value.
//!
//! The control rows are the other two halves of the rule: a value the set ADMITS passes the
//! constraint, so the DOMAIN LOOKUP runs and answers its own refusal for a name nothing
//! created; and against a domain that does exist the operation's own rule about when the
//! action may be used is the one that answers.

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::ops::types::RETENTION_ACTION_VALUES;
use service_common::validation_message::hashed_enum_order;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// A release this service offers an upgrade from, and one it offers as a target, so a row
/// that gets past the constraint under test is refused for the reason the row is about and
/// not for its target version.
const SOURCE_VERSION: &str = "7.10";
const TARGET_VERSION: &str = "OpenSearch_1.3";

/// The set a `RetentionAction` clause lists, as this front door lists an enumerated set —
/// the order it walks its own hash table over the values
/// (`tests/all/enum_value_set_order.rs` is the rule for that order).
fn retention_action_set() -> String {
    format!(
        "Member must satisfy enum value set: [{}]",
        hashed_enum_order(RETENTION_ACTION_VALUES).join(", ")
    )
}

/// `POST /2015-01-01/es/upgradeDomain` with `retention` as the cloned blue/green upgrade's
/// `RetentionOptions`.
async fn upgrade(router: &MultiServiceRouter, name: &str, retention: Value) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/upgradeDomain",
        Some(&json!({
            "DomainName": name,
            "TargetVersion": TARGET_VERSION,
            "DeploymentStrategyOptions": {
                "DeploymentStrategy": "ClonedBlueGreen",
                "ClonedBlueGreenOptions": {"RetentionOptions": retention}
            }
        })),
    )
    .await
}

/// `POST /2015-01-01/es/domain/{name}/clone` with `retention` as its `RetentionOptions`.
async fn update_clone(router: &MultiServiceRouter, name: &str, retention: Value) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        &format!("/2015-01-01/es/domain/{name}/clone"),
        Some(&json!({"RetentionOptions": retention})),
    )
    .await
}

/// Create a domain running [`SOURCE_VERSION`].
async fn create(router: &MultiServiceRouter, name: &str) {
    let created = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({
            "DomainName": name,
            "ElasticsearchVersion": SOURCE_VERSION
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "creating {name:?} must succeed, got {} {}",
        created.status, created.body
    );
}

/// Actions the enum does NOT declare, spanning the ways a value falls outside the set: a
/// plausible action of the same family, a declared value in the wrong case, one with a
/// separator, the empty string, and a value shaped like the union's OTHER member.
fn rejected_actions() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a plausible action the set omits", "KeepPrimaryCluster"),
        ("a declared value in the wrong case", "deleteprimarycluster"),
        ("a declared value with a separator", "Delete-Primary-Cluster"),
        ("the empty string", ""),
        ("a value shaped like the other member", "24"),
    ]
}

/// RULE: a `RetentionAction` outside the model's set is refused with the standard constraint
/// report naming the member, the value and the set — on both operations that carry the
/// union, and whether or not the domain the call names exists.
#[tokio::test]
async fn an_action_outside_the_enum_is_refused_as_invalid_input() {
    let router = router();
    create(&router, "retention-enum-domain").await;

    for (label, action) in rejected_actions() {
        // (operation, the answer, the member path the clause names)
        let calls = [
            (
                "UpgradeElasticsearchDomain on a domain that exists",
                upgrade(
                    &router,
                    "retention-enum-domain",
                    json!({"RetentionAction": action}),
                )
                .await,
                "deploymentStrategyOptions.clonedBlueGreenOptions.retentionOptions.retentionAction",
            ),
            (
                "UpgradeElasticsearchDomain on a domain nothing created",
                upgrade(
                    &router,
                    "retention-enum-absent",
                    json!({"RetentionAction": action}),
                )
                .await,
                "deploymentStrategyOptions.clonedBlueGreenOptions.retentionOptions.retentionAction",
            ),
            (
                "UpdateClone on a domain that exists",
                update_clone(
                    &router,
                    "retention-enum-domain",
                    json!({"RetentionAction": action}),
                )
                .await,
                "retentionOptions.retentionAction",
            ),
            (
                "UpdateClone on a domain nothing created",
                update_clone(
                    &router,
                    "retention-enum-absent",
                    json!({"RetentionAction": action}),
                )
                .await,
                "retentionOptions.retentionAction",
            ),
        ];
        for (operation, answer, member) in calls {
            let case = format!("{operation}: {label} ({action:?})");
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected 400, got {} {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_type.contains("ValidationException"),
                "case {case:?}: expected ValidationException, got {:?} / {}",
                answer.error_type,
                answer.body
            );
            let message = answer.text(&case, "/message");
            let expected = format!(
                "1 validation error detected: Value '{action}' at '{member}' failed to satisfy \
                 constraint: {}",
                retention_action_set()
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE, the other half: a value the set ADMITS passes the constraint, so the DOMAIN LOOKUP
/// runs and a name nothing created is reported as the resource it is — not as a validation
/// failure of the payload.
#[tokio::test]
async fn an_admitted_action_on_an_absent_domain_answers_not_found() {
    let router = router();

    // Every value the enum declares, against names that differ in shape but are all inside
    // `DomainName`'s own syntax, so the refusal under test is the lookup's.
    for action in RETENTION_ACTION_VALUES {
        for name in ["no-such-domain", "absent-domain-with-longer-nm"] {
            let case = format!("{action} against {name:?}");
            let answer = upgrade(&router, name, json!({"RetentionAction": action})).await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: expected 404, got {} {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_type.contains("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {:?} / {}",
                answer.error_type,
                answer.body
            );
            let message = answer.text(&case, "/message");
            let expected = format!("Domain not found: {name}");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE, the last half: against a domain that DOES exist an admitted action gets past both
/// the constraint and the lookup, so the operation's own rule about when the action may be
/// used is the one that answers.
#[tokio::test]
async fn an_admitted_action_on_a_domain_reaches_the_operations_own_rule() {
    let router = router();
    create(&router, "retention-rule-domain").await;

    for action in RETENTION_ACTION_VALUES {
        let case = format!("{action} at the start of an upgrade");
        let answer = upgrade(
            &router,
            "retention-rule-domain",
            json!({"RetentionAction": action}),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answer.status, answer.body
        );
        let message = answer.text(&case, "/message");
        assert!(
            !message.contains("validation error detected"),
            "case {case:?}: the operation's own rule is not a constraint report, got {message:?}"
        );
        assert!(
            message.contains("RetentionInHours"),
            "case {case:?}: the rule names the setting the start accepts, got {message:?}"
        );
    }
}

/// The set as this surface states it is the one AWS publishes for the shape, listed the way
/// this front door lists an enumerated set — asserted whole, so a change to either the
/// values or the order fails here rather than only inside a message.
#[test]
fn the_stated_retention_action_set_is_the_models_own() {
    assert_eq!(
        retention_action_set(),
        "Member must satisfy enum value set: [DeletePrimaryCluster, RollbackToPrimaryCluster]",
        "expected the model's two actions in the published order, got {}",
        retention_action_set()
    );
}
