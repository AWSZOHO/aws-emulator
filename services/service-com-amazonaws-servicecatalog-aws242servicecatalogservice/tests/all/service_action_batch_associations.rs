// SPDX-License-Identifier: CC0-1.0

//! The BATCH self-service-action association operations over the wire, driven as awsJson1_1
//! requests through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: an association between a self-service action and a product version
//! is the (product, version, action) triple stored on that version, whichever operation
//! writes it, so `BatchAssociateServiceActionWithProvisioningArtifact` stores exactly the
//! triples its list names and `ListServiceActionsForProvisioningArtifact` then reports the
//! summary of each associated action;
//! `BatchDisassociateServiceActionFromProvisioningArtifact` removes exactly the triples its
//! list names; an entry neither can carry out is reported back as a
//! `FailedServiceActionAssociation` naming that entry's three ids and the modelled error
//! code for the refusal (`smithy_query query="shape"
//! shape="ServiceActionAssociationErrorCode"`: DUPLICATE_RESOURCE, INTERNAL_FAILURE,
//! LIMIT_EXCEEDED, RESOURCE_NOT_FOUND, THROTTLING, INVALID_PARAMETER) while its siblings in
//! the same call are carried out; and an action a version still carries cannot be deleted,
//! while the same action deleted after the batch removal is served.
//!
//! Each row varies what the rule generalises over: how many entries one call carries, how
//! many actions one version ends up with, how many versions one action reaches, which of
//! the three ids of an entry is wrong, and whether the entry was already carried out. Every
//! assertion is about STORED state: what the listing reports is compared against the
//! summary `DescribeServiceAction` gives for the same action, never against the body of the
//! request that made the association.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_product, emulator, error_code, first_provisioning_artifact_id, message,
};

/// `case` as an `IdempotencyToken`: the modelled pattern is `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`,
/// which a prose case name is not.
fn token(case: &str) -> String {
    case.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// One product and the id of the single version `CreateProduct` minted for it — the pair an
/// association is addressed by.
struct Version {
    product_id: String,
    provisioning_artifact_id: String,
}

/// Seed one product and answer it with its first version.
async fn seed_version(router: &MultiServiceRouter, name: &str) -> Version {
    let product_id = create_product(router, name, &token(name)).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    Version {
        product_id,
        provisioning_artifact_id,
    }
}

/// Create one self-service action of definition type `SSM_AUTOMATION` and answer the id the
/// service minted.
async fn seed_action(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": "AWS-RestartEC2Instance", "Version": "1"},
            "IdempotencyToken": token(name),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed CreateServiceAction({name:?}): expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seed CreateServiceAction({name:?}): no Id in {created}"))
        .to_string()
}

/// One entry of a batch call's `ServiceActionAssociations` list.
fn entry(version: &Version, action_id: &str) -> Value {
    json!({
        "ServiceActionId": action_id,
        "ProductId": version.product_id,
        "ProvisioningArtifactId": version.provisioning_artifact_id,
    })
}

/// Send one batch call and answer its `FailedServiceActionAssociations`, keyed by the
/// action id of each failed entry, as (ErrorCode, ErrorMessage).
async fn batch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    associations: Vec<Value>,
) -> BTreeMap<String, (String, String)> {
    let (status, body) = call(
        router,
        operation,
        &json!({"ServiceActionAssociations": associations}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} answers the per-entry outcome, got {status} with {body}"
    );
    let failed = body["FailedServiceActionAssociations"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {operation} reported no failure list at all: {body}")
        })
        .clone();
    failed
        .iter()
        .map(|failure| {
            let action = failure["ServiceActionId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a failed entry names no action: {failure}")
                })
                .to_string();
            let code = failure["ErrorCode"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a failed entry has no code: {failure}"))
                .to_string();
            let reason = failure["ErrorMessage"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a failed entry has no message: {failure}")
                })
                .to_string();
            (action, (code, reason))
        })
        .collect()
}

/// The ids `ListServiceActionsForProvisioningArtifact` reports for `version`, over as many
/// pages as the cursor hands back.
async fn listed_ids(router: &MultiServiceRouter, case: &str, version: &Version) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut page_token: Option<String> = None;
    // One more look than the set can hold at the page size asked for, so a cursor that did
    // not advance is caught here rather than looping forever.
    for _ in 0..=8 {
        let mut request = json!({
            "ProductId": version.product_id,
            "ProvisioningArtifactId": version.provisioning_artifact_id,
            "PageSize": 2,
        });
        if let Some(cursor) = &page_token {
            request["PageToken"] = json!(cursor);
        }
        let (status, body) = call(
            router,
            "ListServiceActionsForProvisioningArtifact",
            &request,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the listing, got {status} with {body}"
        );
        for summary in body["ServiceActionSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing reported no list: {body}"))
        {
            let id = summary["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a summary carries no Id: {summary}"))
                .to_string();
            // Every reported summary is the one the action's own reader reports for it:
            // the listing projects stored actions, not the request that associated them.
            assert_eq!(
                summary,
                &described_summary(router, case, &id).await,
                "case {case:?}: the listing must report the stored action's own summary"
            );
            assert!(
                ids.insert(id),
                "case {case:?}: the walk reported an action twice: {body}"
            );
        }
        match body["NextPageToken"].as_str() {
            Some(cursor) => page_token = Some(cursor.to_string()),
            None => return ids,
        }
    }
    panic!("case {case:?}: the walk never reached a page without a NextPageToken");
}

/// The `ServiceActionSummary` `DescribeServiceAction` reports for `action_id`.
async fn described_summary(router: &MultiServiceRouter, case: &str, action_id: &str) -> Value {
    let (status, body) = call(router, "DescribeServiceAction", &json!({"Id": action_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from DescribeServiceAction({action_id}), got {status} with \
         {body}"
    );
    body["ServiceActionDetail"]["ServiceActionSummary"].clone()
}

/// One row of the batch-association table: how many entries the call carries and how many
/// of them name the version under test.
struct BatchCase {
    case: &'static str,
    /// How many actions this row associates with its version, in one call.
    actions: usize,
}

/// The rows: the smallest list the model admits (`ServiceActionAssociations` is
/// `@length 1..50`), two entries in one call — the case the recording covers — and a longer
/// list, so the rule holds for more than one association on the same version.
const BATCH_CASES: &[BatchCase] = &[
    BatchCase {
        case: "one action in one call",
        actions: 1,
    },
    BatchCase {
        case: "two actions in one call",
        actions: 2,
    },
    BatchCase {
        case: "five actions in one call",
        actions: 5,
    },
];

#[tokio::test]
async fn a_batch_association_is_the_association_the_listing_reports() {
    let router = emulator();

    for case in BATCH_CASES {
        let version = seed_version(&router, case.case).await;
        // Before any association the version carries nothing: a listing that answered an
        // action here would not be reading stored state.
        assert!(
            listed_ids(&router, case.case, &version).await.is_empty(),
            "case {:?}: a version with no association must list no action",
            case.case
        );

        // One entry per action, associated ONE AT A TIME in the first row and all in one
        // call in the others: the stored set is the same either way.
        let mut action_ids = Vec::new();
        for index in 0..case.actions {
            action_ids.push(seed_action(&router, &format!("{}-{index}", token(case.case))).await);
        }
        let entries: Vec<Value> = action_ids
            .iter()
            .map(|action_id| entry(&version, action_id))
            .collect();
        let failed = batch(
            &router,
            case.case,
            "BatchAssociateServiceActionWithProvisioningArtifact",
            entries.clone(),
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {:?}: every entry of this call can be carried out, got {failed:?}",
            case.case
        );

        let expected: BTreeSet<String> = action_ids.iter().cloned().collect();
        assert_eq!(
            listed_ids(&router, case.case, &version).await,
            expected,
            "case {:?}: the listing must report exactly the associated actions",
            case.case
        );

        // Repeating the same call carries nothing out: every entry is the triple already
        // stored, which is the duplicate, and the stored set is unchanged.
        let failed = batch(
            &router,
            case.case,
            "BatchAssociateServiceActionWithProvisioningArtifact",
            entries.clone(),
        )
        .await;
        assert_eq!(
            failed
                .iter()
                .map(|(action, (code, _))| (action.clone(), code.clone()))
                .collect::<BTreeMap<String, String>>(),
            action_ids
                .iter()
                .map(|action| (action.clone(), "DUPLICATE_RESOURCE".to_string()))
                .collect::<BTreeMap<String, String>>(),
            "case {:?}: a triple already stored is the duplicate, per entry",
            case.case
        );
        assert_eq!(
            listed_ids(&router, case.case, &version).await,
            expected,
            "case {:?}: a refused entry must leave the stored set alone",
            case.case
        );

        // Removing them all again leaves the version carrying nothing, and removing them a
        // second time finds no association to remove.
        let failed = batch(
            &router,
            case.case,
            "BatchDisassociateServiceActionFromProvisioningArtifact",
            entries.clone(),
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {:?}: every stored triple can be removed, got {failed:?}",
            case.case
        );
        assert!(
            listed_ids(&router, case.case, &version).await.is_empty(),
            "case {:?}: every association removed must leave no action",
            case.case
        );
        let failed = batch(
            &router,
            case.case,
            "BatchDisassociateServiceActionFromProvisioningArtifact",
            entries,
        )
        .await;
        assert_eq!(
            failed
                .iter()
                .map(|(action, (code, _))| (action.clone(), code.clone()))
                .collect::<BTreeMap<String, String>>(),
            action_ids
                .iter()
                .map(|action| (action.clone(), "RESOURCE_NOT_FOUND".to_string()))
                .collect::<BTreeMap<String, String>>(),
            "case {:?}: a triple the store does not hold is the not-found, per entry",
            case.case
        );
    }
}

#[tokio::test]
async fn one_version_of_one_product_carries_its_own_associations() {
    let router = emulator();
    let first = seed_version(&router, "batch-first").await;
    let second = seed_version(&router, "batch-second").await;
    let shared = seed_action(&router, "batch-shared-action").await;
    let only_first = seed_action(&router, "batch-first-action").await;

    // One call carrying entries for TWO versions, one action reaching both of them: the
    // association is the triple, so each version ends up carrying exactly its own entries.
    let failed = batch(
        &router,
        "two versions in one call",
        "BatchAssociateServiceActionWithProvisioningArtifact",
        vec![
            entry(&first, &shared),
            entry(&first, &only_first),
            entry(&second, &shared),
        ],
    )
    .await;
    assert!(
        failed.is_empty(),
        "case \"two versions in one call\": every entry can be carried out, got {failed:?}"
    );
    assert_eq!(
        listed_ids(&router, "two versions in one call", &first).await,
        BTreeSet::from([shared.clone(), only_first.clone()]),
        "case \"two versions in one call\": the first version carries both its actions"
    );
    assert_eq!(
        listed_ids(&router, "two versions in one call", &second).await,
        BTreeSet::from([shared.clone()]),
        "case \"two versions in one call\": the second version carries only the shared action"
    );

    // Removing the shared action from ONE version leaves the other version's association
    // standing: what was removed is that one triple.
    let failed = batch(
        &router,
        "remove from one version",
        "BatchDisassociateServiceActionFromProvisioningArtifact",
        vec![entry(&first, &shared)],
    )
    .await;
    assert!(
        failed.is_empty(),
        "case \"remove from one version\": the stored triple can be removed, got {failed:?}"
    );
    assert_eq!(
        listed_ids(&router, "remove from one version", &first).await,
        BTreeSet::from([only_first]),
        "case \"remove from one version\": only the removed triple is gone"
    );
    assert_eq!(
        listed_ids(&router, "remove from one version", &second).await,
        BTreeSet::from([shared]),
        "case \"remove from one version\": another version's association must survive"
    );
}

#[tokio::test]
async fn an_entry_naming_a_resource_this_account_does_not_hold_fails_on_its_own() {
    let router = emulator();
    let version = seed_version(&router, "batch-partial").await;
    let other = seed_version(&router, "batch-partial-other").await;
    let action_id = seed_action(&router, "batch-partial-action").await;
    let good = entry(&version, &action_id);

    // Rows: each of the three ids of an entry in turn names nothing this account holds, and
    // each row is sent in ONE call beside an entry that CAN be carried out.
    let rows: [(&str, Value); 4] = [
        (
            "unknown action",
            json!({
                "ServiceActionId": "act-zzzzzzzzzzzzz",
                "ProductId": version.product_id,
                "ProvisioningArtifactId": version.provisioning_artifact_id,
            }),
        ),
        (
            "unknown product",
            json!({
                "ServiceActionId": action_id,
                "ProductId": "prod-zzzzzzzzzzzzz",
                "ProvisioningArtifactId": version.provisioning_artifact_id,
            }),
        ),
        (
            "unknown version",
            json!({
                "ServiceActionId": action_id,
                "ProductId": version.product_id,
                "ProvisioningArtifactId": "pa-zzzzzzzzzzzzz",
            }),
        ),
        (
            "another product's version",
            json!({
                "ServiceActionId": action_id,
                "ProductId": version.product_id,
                "ProvisioningArtifactId": other.provisioning_artifact_id,
            }),
        ),
    ];

    for (row, bad) in rows {
        // The sibling entry is carried out and the bad one is reported back, so one entry
        // cannot fail the others.
        let failed = batch(
            &router,
            row,
            "BatchAssociateServiceActionWithProvisioningArtifact",
            vec![bad.clone(), good.clone()],
        )
        .await;
        assert_eq!(
            failed.len(),
            1,
            "case {row:?}: exactly the bad entry is reported back, got {failed:?}"
        );
        let reported = failed
            .values()
            .next()
            .unwrap_or_else(|| panic!("case {row:?}: no failure reported"));
        assert_eq!(
            reported.0, "RESOURCE_NOT_FOUND",
            "case {row:?}: expected the not-found code, got {reported:?}"
        );
        assert!(
            !reported.1.is_empty(),
            "case {row:?}: a reported failure names what it could not find, got {reported:?}"
        );
        assert_eq!(
            listed_ids(&router, row, &version).await,
            BTreeSet::from([action_id.clone()]),
            "case {row:?}: the sibling entry must have been carried out"
        );

        // ...and the version is left as it was for the next row.
        let failed = batch(
            &router,
            row,
            "BatchDisassociateServiceActionFromProvisioningArtifact",
            vec![good.clone()],
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {row:?}: the stored triple can be removed, got {failed:?}"
        );
    }
}

#[tokio::test]
async fn an_action_a_version_carries_cannot_be_deleted_until_it_is_released() {
    let router = emulator();
    let version = seed_version(&router, "batch-delete").await;
    let action_id = seed_action(&router, "batch-delete-action").await;
    let associations = vec![entry(&version, &action_id)];

    let failed = batch(
        &router,
        "in use",
        "BatchAssociateServiceActionWithProvisioningArtifact",
        associations.clone(),
    )
    .await;
    assert!(
        failed.is_empty(),
        "case \"in use\": the association must be stored, got {failed:?}"
    );

    // An action a version still carries is in use, which is what the delete refuses on.
    let (status, refused) = call(&router, "DeleteServiceAction", &json!({"Id": action_id})).await;
    assert_eq!(
        status, 400,
        "case \"in use\": an associated action must not be deleted, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceInUseException",
        "case \"in use\": expected ResourceInUseException, got {refused}"
    );
    assert!(
        message(&refused).contains(&action_id),
        "case \"in use\": the refusal names the action it is about, got {refused}"
    );
    // The refused delete kept the action: its own reader still answers for it.
    let summary = described_summary(&router, "in use", &action_id).await;
    assert_eq!(
        summary["Id"].as_str(),
        Some(action_id.as_str()),
        "case \"in use\": a refused delete must keep the action"
    );

    // Released from the version, the same delete is served with an empty body, and the
    // action is then gone from every reader of it.
    let failed = batch(
        &router,
        "released",
        "BatchDisassociateServiceActionFromProvisioningArtifact",
        associations,
    )
    .await;
    assert!(
        failed.is_empty(),
        "case \"released\": the association must be removed, got {failed:?}"
    );
    let (status, deleted) = call(&router, "DeleteServiceAction", &json!({"Id": action_id})).await;
    assert_eq!(
        status, 200,
        "case \"released\": a released action must be deleted, got {status} with {deleted}"
    );
    assert_eq!(
        deleted,
        json!({}),
        "case \"released\": the modelled output carries no member, got {deleted}"
    );
    let (status, gone) = call(&router, "DescribeServiceAction", &json!({"Id": action_id})).await;
    assert_eq!(
        status, 400,
        "case \"released\": the deleted action must resolve to nothing, got {status} with {gone}"
    );
    assert_eq!(
        error_code(&gone),
        "ResourceNotFoundException",
        "case \"released\": expected ResourceNotFoundException, got {gone}"
    );
}
