// SPDX-License-Identifier: CC0-1.0

//! The deployment-strategy id namespace AppConfig keeps for its OWN strategies, as the two
//! mutating strategy operations answer for it.
//!
//! `DeploymentStrategyId` is `^(^[a-z0-9]{4,7}$|^AppConfig\.[A-Za-z0-9]{9,40}$)$`
//! (`smithy_query(query="shape",shape="DeploymentStrategyId")`): the first alternative is
//! the form `CreateDeploymentStrategy` mints an id in, the second is the namespace
//! AppConfig keeps for its own strategies. The rule under test: a mutation addressing an id
//! in that second namespace is refused as immutable — 400 `BadRequestException` carrying
//! AppConfig's own sentence for the operation — rather than reported as a record this
//! account is missing, whether or not the published catalogue carries an entry under that
//! id; an id of the minted form that nothing holds stays in the 404 not-found class.
//!
//! The tables span what the rule generalises over: the namespace's shortest and longest
//! suffix, a suffix of digits only, a mixed-case suffix, every entry of the published
//! catalogue and a well-formed suffix the catalogue does not publish — each against BOTH
//! mutating operations, since each words its refusal its own way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    deployment_strategy_not_found, is_predefined_strategy_id, PREDEFINED_DEPLOYMENT_STRATEGIES,
};

use super::appconfig_workflow::{instant_deployment_strategy, json_call, router, Answer};

/// The collection the reader and the patch are bound to
/// (`/deploymentstrategies/{DeploymentStrategyId}`).
const STRATEGIES: &str = "/deploymentstrategies";

/// The collection segment the model binds the DELETE to — AppConfig's own misspelling
/// (`DELETE /deployementstrategies/{DeploymentStrategyId}`).
const STRATEGY_DELETES: &str = "/deployementstrategies";

/// One mutating deployment-strategy operation, and the sentence AppConfig words its
/// immutability refusal with.
struct Mutation {
    operation: &'static str,
    method: &'static str,
    collection: &'static str,
    /// The request body, empty for the delete.
    body: Value,
    /// The verb AppConfig puts in the refusal's fixed prefix.
    verb: &'static str,
    /// What follows the echoed id: the delete's sentence ends in a full stop, the patch's
    /// ends at the id.
    terminator: &'static str,
}

/// Both operations that MUTATE a deployment strategy, from
/// `smithy_query(query="operation",operation="DeleteDeploymentStrategy,UpdateDeploymentStrategy")`.
fn mutations() -> [Mutation; 2] {
    [
        Mutation {
            operation: "DeleteDeploymentStrategy",
            method: "DELETE",
            collection: STRATEGY_DELETES,
            body: Value::Null,
            verb: "delete",
            terminator: ".",
        },
        Mutation {
            operation: "UpdateDeploymentStrategy",
            method: "PATCH",
            collection: STRATEGIES,
            body: json!({ "GrowthFactor": 50, "DeploymentDurationInMinutes": 7 }),
            verb: "update",
            terminator: "",
        },
    ]
}

impl Mutation {
    /// Address this mutation at `id`.
    async fn call(&self, router: &MultiServiceRouter, id: &str) -> Answer {
        json_call(
            router,
            self.method,
            &format!("{}/{id}", self.collection),
            &self.body,
        )
        .await
    }

    /// The immutability sentence this operation words for `id`.
    fn immutable_message(&self, id: &str) -> String {
        format!(
            "Cannot {} predefined Deployment Strategy {id}{}",
            self.verb, self.terminator
        )
    }
}

/// `GetDeploymentStrategy`.
async fn get_strategy(router: &MultiServiceRouter, id: &str) -> Answer {
    json_call(router, "GET", &format!("{STRATEGIES}/{id}"), &Value::Null).await
}

/// Whether `ListDeploymentStrategies` reports an entry under `id`.
async fn listed(router: &MultiServiceRouter, case: &str, id: &str) -> bool {
    let answer = json_call(router, "GET", STRATEGIES, &Value::Null).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: ListDeploymentStrategies expected 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|item| item.get("Id").and_then(Value::as_str) == Some(id))
}

/// The short error code of a refusal, with any shape namespace stripped.
fn code(answer: &Answer) -> String {
    answer
        .error_code()
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The ids this suite drives the namespace rule over, each paired with the case it is.
fn reserved_namespace_ids() -> Vec<(String, String)> {
    // The suffix bounds of the namespace alternative (`[A-Za-z0-9]{9,40}`), a suffix of
    // digits only and a mixed-case one: forms the alternative admits beyond the ones the
    // catalogue happens to publish.
    let mut ids = vec![
        (
            "the shortest suffix the namespace admits".to_string(),
            "AppConfig.Abcdefghi".to_string(),
        ),
        (
            "the longest suffix the namespace admits".to_string(),
            format!("AppConfig.{}", "Z9".repeat(20)),
        ),
        (
            "a suffix of digits only".to_string(),
            "AppConfig.123456789".to_string(),
        ),
        (
            "a mixed-case suffix the catalogue does not publish".to_string(),
            "AppConfig.NotPublished42".to_string(),
        ),
    ];
    // Every entry of the published catalogue, so the rule is asserted on entries no
    // recorded request names.
    ids.extend(
        PREDEFINED_DEPLOYMENT_STRATEGIES
            .iter()
            .map(|predefined| (format!("published entry {}", predefined.id), predefined.id.to_string())),
    );
    ids
}

/// Every id in AppConfig's reserved namespace is immutable to both mutating operations,
/// whether or not the published catalogue carries an entry under it, and a refused mutation
/// leaves the catalogue exactly as it found it.
#[tokio::test]
async fn an_id_in_the_reserved_namespace_is_refused_as_immutable() {
    let router = router();

    for (case, id) in reserved_namespace_ids() {
        assert!(
            is_predefined_strategy_id(&id),
            "case {case:?}: the row must name an id inside the reserved namespace, got {id:?}"
        );

        for mutation in mutations() {
            let operation = mutation.operation;
            let case = format!("{case} under {operation}");
            let before = get_strategy(&router, &id).await;
            let was_listed = listed(&router, &case, &id).await;

            let refused = mutation.call(&router, &id).await;
            assert_eq!(
                refused.status,
                400,
                "case {case:?}: expected 400, got {} / {}",
                refused.status,
                String::from_utf8_lossy(&refused.body)
            );
            assert_eq!(
                code(&refused),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {:?}",
                refused.error_code()
            );
            let expected = mutation.immutable_message(&id);
            let message = refused.string("Message").unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected message {expected:?}, got {message:?}"
            );

            // The refusal wrote nothing: the reader and the listing answer exactly what
            // they answered before the mutation was asked for.
            let after = get_strategy(&router, &id).await;
            assert_eq!(
                after.status, before.status,
                "case {case:?}: a refused mutation must change nothing, expected \
                 GetDeploymentStrategy {}, got {} / {}",
                before.status,
                after.status,
                String::from_utf8_lossy(&after.body)
            );
            assert_eq!(
                after.json(),
                before.json(),
                "case {case:?}: a refused mutation must change nothing, expected {}, got {}",
                before.json(),
                after.json()
            );
            assert_eq!(
                listed(&router, &case, &id).await,
                was_listed,
                "case {case:?}: a refused mutation must not change whether the catalogue \
                 reports {id:?}"
            );
        }
    }
}

/// An id of the MINTED form that nothing holds is a different class: it is reported as a
/// record this account does not have, so the namespace refusal is about the namespace and
/// not about every id a lookup misses on.
#[tokio::test]
async fn an_id_outside_the_reserved_namespace_is_still_not_found() {
    let router = router();

    // Both ends of the minted alternative (`^[a-z0-9]{4,7}$`), and a strategy this account
    // created and then deleted.
    let removed = instant_deployment_strategy(&router, "namespace-control-removed").await;
    let delete = &mutations()[0];
    let removal = delete.call(&router, &removed).await;
    assert_eq!(
        removal.status,
        204,
        "case \"a strategy this account created\": DeleteDeploymentStrategy expected 204, \
         got {} / {}",
        removal.status,
        String::from_utf8_lossy(&removal.body)
    );

    let rows = [
        ("the shortest minted id nothing holds".to_string(), "ab12".to_string()),
        ("the longest minted id nothing holds".to_string(), "zzz9999".to_string()),
        ("a strategy a delete already removed".to_string(), removed),
    ];

    for (case, id) in rows {
        assert!(
            !is_predefined_strategy_id(&id),
            "case {case:?}: the row must name an id outside the reserved namespace, got {id:?}"
        );
        for mutation in mutations() {
            let operation = mutation.operation;
            let case = format!("{case} under {operation}");
            let refused = mutation.call(&router, &id).await;
            assert_eq!(
                refused.status,
                404,
                "case {case:?}: expected 404, got {} / {}",
                refused.status,
                String::from_utf8_lossy(&refused.body)
            );
            assert_eq!(
                code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {:?}",
                refused.error_code()
            );
            let expected = deployment_strategy_not_found(&id);
            let message = refused.string("Message").unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected message {expected:?}, got {message:?}"
            );
        }
    }
}

/// The control: a strategy this account created is still patchable and still deletable, so
/// the refusals above are about which id namespace the path names.
#[tokio::test]
async fn a_strategy_this_account_created_is_still_mutable() {
    let router = router();
    let case = "a strategy this account created";
    let id = instant_deployment_strategy(&router, "namespace-control-mutable").await;

    let patched = mutations()[1].call(&router, &id).await;
    assert_eq!(
        patched.status,
        200,
        "case {case:?}: UpdateDeploymentStrategy expected 200, got {} / {}",
        patched.status,
        String::from_utf8_lossy(&patched.body)
    );
    assert_eq!(
        patched.json().get("GrowthFactor").and_then(Value::as_f64),
        Some(50.0),
        "case {case:?}: the patch must be reported back, got {}",
        patched.json()
    );
    let reread = get_strategy(&router, &id).await;
    assert_eq!(
        reread.json().get("GrowthFactor").and_then(Value::as_f64),
        Some(50.0),
        "case {case:?}: GetDeploymentStrategy must report the patched record, got {}",
        reread.json()
    );

    let deleted = mutations()[0].call(&router, &id).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: DeleteDeploymentStrategy expected 204, got {} / {}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
    assert!(
        !listed(&router, case, &id).await,
        "case {case:?}: the catalogue must no longer report {id:?} after the delete"
    );
}
