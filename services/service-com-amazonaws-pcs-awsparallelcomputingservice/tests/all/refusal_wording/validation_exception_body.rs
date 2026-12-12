// SPDX-License-Identifier: CC0-1.0

//! The BODY a request refused on its input constraints is answered with, end to end over the
//! awsJson1_0 wire (`POST /` with `X-Amz-Target: AWSParallelComputingService.<Operation>`)
//! through the same router the emulator serves from.
//!
//! RULE under test: a value outside a constraint the MODEL declares is refused with HTTP 400
//! `ValidationException` whose body carries every member that shape declares
//! (`smithy_query(query="shape",shape="ValidationException,ValidationExceptionField,ValidationExceptionReason")`:
//! `message` and `reason` are `@required`, `fieldList` is a list of
//! `ValidationExceptionField{name, message}`) —
//!
//! * `message`: the count, the inflected count word, then one clause per offending member,
//!   each naming the member path the request carried the value under and the requirement it
//!   failed, and NOTHING of the value itself;
//! * `reason`: `fieldValidationFailed`, the value of the modelled enum that says a field
//!   failed validation;
//! * `fieldList`: one entry per clause, `name` the member path and `message` that clause.
//!
//! So a client deserializing the modelled shape finds every required member, and one that
//! branches on `reason` or walks `fieldList` instead of parsing the sentence is told which
//! member was wrong either way.
//!
//! The rows span what the rule generalises over rather than the three calls the issue named:
//! the constraint CLASS (a `@range` on a number, a `@length` on a list, a `@length` on a
//! string, an absent `@required` member, a `@pattern`), WHICH bound was broken (the floor and
//! the ceiling of each, one past each published bound), the member's DEPTH in the input (a
//! top-level member, one nested two structures down), the operation that carried it, and how
//! many members one request broke — a refusal of two members states the plural envelope and
//! two entries.
//!
//! The bounds are read off the model, not off a recording:
//! `smithy_query(query="shape",shape="UpdateClusterSlurmConfigurationRequest,UpdateComputeNodeGroupSlurmConfigurationRequest,NodeLifecycleStages,SBClientToken,MaxResults")`
//! gives `UpdateClusterSlurmConfigurationRequest$scaleDownIdleTimeInSeconds`
//! `@range(min: 1, max: 10000000)`,
//! `UpdateComputeNodeGroupSlurmConfigurationRequest$scaleDownIdleTimeInSeconds`
//! `@range(min: -1, max: 10000000)`, `NodeLifecycleStages$nodeBootstrapped`
//! `@length(min: 1, max: 20)`, `SBClientToken` `@length(min: 8, max: 100)` and `MaxResults`
//! `@range(min: 1, max: 100)`.
//!
//! Each test builds its own engine, and every row is refused by the constraints the model
//! declares before any handler reads the store — so no row needs a stored cluster and nothing
//! here waits on a clock.

use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::service::wire::CLIENT_ERROR_STATUS;
use service_com_amazonaws_pcs_awsparallelcomputingservice::ops::types::VALIDATION_EXCEPTION_REASON_VALUES;

use crate::cluster_lifecycle::{call, create_cluster, create_compute_node_group, emulator};

/// The `ValidationExceptionReason` a refusal of a member's value states.
const REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The cluster identifier the rows below address. It names no stored cluster on purpose: a
/// value outside a modelled constraint is refused before any handler looks one up, so the
/// refusal under test is the same whether the cluster is there or not.
const CLUSTER: &str = "wording-cluster";

/// The compute node group identifier the update rows address, for the same reason.
const NODE_GROUP: &str = "wording-nodes";

/// The clause a refusal states about one member: the member path, then the requirement its
/// value failed, with no value quoted.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// One `nodeLifecycleActions` carrying `scripts` bootstrap scripts, each admissible on its
/// own, so the only requirement a row can break is the one on the LIST.
fn bootstrap_scripts(scripts: usize) -> Value {
    let entries: Vec<Value> = (0..scripts)
        .map(|index| {
            json!({
                "name": format!("script-{index}"),
                "scriptSource": {"scriptLocation": format!("s3://pcs-scripts/boot-{index}.sh")},
            })
        })
        .collect();
    json!({"stages": {"nodeBootstrapped": entries}})
}

/// Assert the whole modelled body of one refusal: the sentence over `clauses`, the reason,
/// and one `fieldList` entry per clause.
fn assert_modelled_refusal(case: &str, status: u16, refused: &Value, clauses: &[(String, String)]) {
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some("ValidationException")),
        "case {case:?}: expected the modelled validation refusal, got {status} with {refused}"
    );
    let stated: Vec<&str> = clauses.iter().map(|(_, clause)| clause.as_str()).collect();
    let expected = match stated.len() {
        1 => format!("1 validation error detected: {}", stated[0]),
        many => format!("{many} validation errors detected: {}", stated.join("; ")),
    };
    assert_eq!(
        refused["message"].as_str(),
        Some(expected.as_str()),
        "case {case:?}: expected {expected:?}, got {refused}"
    );
    let reason = refused["reason"].as_str();
    assert_eq!(
        reason,
        Some(REASON_FIELD_VALIDATION_FAILED),
        "case {case:?}: expected the field-validation reason, got {refused}"
    );
    assert!(
        reason.is_some_and(|reason| VALIDATION_EXCEPTION_REASON_VALUES.contains(&reason)),
        "case {case:?}: expected a value the modelled ValidationExceptionReason declares \
         ({VALIDATION_EXCEPTION_REASON_VALUES:?}), got {refused}"
    );
    let expected_fields: Value = clauses
        .iter()
        .map(|(member, clause)| json!({"name": member, "message": clause}))
        .collect();
    assert_eq!(
        refused["fieldList"], expected_fields,
        "case {case:?}: expected one fieldList entry per clause, got {refused}"
    );
}

#[tokio::test]
async fn a_refused_member_is_stated_with_its_reason_and_its_field_list() {
    // (case, operation, request, the member the clause names, the requirement it states)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "an idle time under the floor the cluster's range declares",
            "UpdateCluster",
            json!({
                "clusterIdentifier": CLUSTER,
                "slurmConfiguration": {"scaleDownIdleTimeInSeconds": 0},
            }),
            "slurmConfiguration.scaleDownIdleTimeInSeconds",
            "Member must have value greater than or equal to 1".to_string(),
        ),
        (
            "an idle time over the ceiling the cluster's range declares",
            "UpdateCluster",
            json!({
                "clusterIdentifier": CLUSTER,
                "slurmConfiguration": {"scaleDownIdleTimeInSeconds": 10_000_001},
            }),
            "slurmConfiguration.scaleDownIdleTimeInSeconds",
            "Member must have value less than or equal to 10000000".to_string(),
        ),
        (
            "an idle time over the ceiling the node group's range declares",
            "UpdateComputeNodeGroup",
            json!({
                "clusterIdentifier": CLUSTER,
                "computeNodeGroupIdentifier": NODE_GROUP,
                "slurmConfiguration": {"scaleDownIdleTimeInSeconds": 10_000_001},
            }),
            "slurmConfiguration.scaleDownIdleTimeInSeconds",
            "Member must have value less than or equal to 10000000".to_string(),
        ),
        (
            // The node group's own floor is -1, not the cluster's 1: the requirement is the
            // bound THIS member declares.
            "an idle time under the floor the node group's range declares",
            "UpdateComputeNodeGroup",
            json!({
                "clusterIdentifier": CLUSTER,
                "computeNodeGroupIdentifier": NODE_GROUP,
                "slurmConfiguration": {"scaleDownIdleTimeInSeconds": -2},
            }),
            "slurmConfiguration.scaleDownIdleTimeInSeconds",
            "Member must have value greater than or equal to -1".to_string(),
        ),
        (
            "more bootstrap scripts than the stage's length admits",
            "CreateComputeNodeGroup",
            {
                let mut body = create_compute_node_group(CLUSTER, NODE_GROUP);
                body["nodeLifecycleActions"] = bootstrap_scripts(21);
                body
            },
            "nodeLifecycleActions.stages.nodeBootstrapped",
            "Member must have length less than or equal to 20".to_string(),
        ),
        (
            "no bootstrap script at all, under the stage's floor",
            "CreateComputeNodeGroup",
            {
                let mut body = create_compute_node_group(CLUSTER, NODE_GROUP);
                body["nodeLifecycleActions"] = bootstrap_scripts(0);
                body
            },
            "nodeLifecycleActions.stages.nodeBootstrapped",
            "Member must have length greater than or equal to 1".to_string(),
        ),
        (
            "a client token under the floor its length declares",
            "UpdateCluster",
            json!({"clusterIdentifier": CLUSTER, "clientToken": "t".repeat(7)}),
            "clientToken",
            "Member must have length greater than or equal to 8".to_string(),
        ),
        (
            "a page size over the ceiling its range declares",
            "ListClusters",
            json!({"maxResults": 101}),
            "maxResults",
            "Member must have value less than or equal to 100".to_string(),
        ),
        (
            "an absent required member",
            "UpdateCluster",
            json!({"slurmConfiguration": {"scaleDownIdleTimeInSeconds": 600}}),
            "clusterIdentifier",
            "Member must not be null".to_string(),
        ),
    ];

    for (case, operation, request, member, requirement) in rows {
        let router = emulator();
        let (status, refused) = call(&router, operation, &request).await;
        // An absent member is stated as the null it was, which is a fact of the request's
        // shape rather than a value the caller sent.
        let stated = if requirement == "Member must not be null" {
            format!("Value null at '{member}' failed to satisfy constraint: {requirement}")
        } else {
            clause(member, &requirement)
        };
        assert_modelled_refusal(
            case,
            status,
            &refused,
            &[(member.to_string(), stated)],
        );
    }
}

#[tokio::test]
async fn two_refused_members_state_two_clauses_and_two_fields() {
    let router = emulator();
    // One request breaking the bounds of two members at once: the count prefix counts the
    // clauses, the clauses are joined in the order the walk reports them, and `fieldList`
    // names both members.
    let (status, refused) = call(
        &router,
        "UpdateComputeNodeGroup",
        &json!({
            "clusterIdentifier": CLUSTER,
            "computeNodeGroupIdentifier": NODE_GROUP,
            "clientToken": "t".repeat(7),
            "slurmConfiguration": {"scaleDownIdleTimeInSeconds": 10_000_001},
        }),
    )
    .await;
    let expected = [
        (
            "slurmConfiguration.scaleDownIdleTimeInSeconds".to_string(),
            clause(
                "slurmConfiguration.scaleDownIdleTimeInSeconds",
                "Member must have value less than or equal to 10000000",
            ),
        ),
        (
            "clientToken".to_string(),
            clause(
                "clientToken",
                "Member must have length greater than or equal to 8",
            ),
        ),
    ];
    assert_modelled_refusal(
        "two members broken by one request",
        status,
        &refused,
        &expected,
    );
}

#[tokio::test]
async fn a_pattern_refusal_carries_the_same_members() {
    let router = emulator();
    // The one class whose requirement is neither a size nor a magnitude, so its clause keeps
    // the value the request carried: the modelled members are the same three, and the
    // `fieldList` entry states exactly the clause the sentence states.
    let submitted = "not-an-instance-profile-arn";
    let mut request = create_compute_node_group(CLUSTER, NODE_GROUP);
    request["iamInstanceProfileArn"] = json!(submitted);
    let (status, refused) = call(&router, "CreateComputeNodeGroup", &request).await;
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some("ValidationException")),
        "expected the modelled validation refusal, got {status} with {refused}"
    );
    let message = refused["message"].as_str().unwrap_or_default().to_string();
    assert!(
        message.starts_with(&format!(
            "1 validation error detected: Value '{submitted}' at 'iamInstanceProfileArn' failed \
             to satisfy constraint: Member must satisfy regular expression pattern: "
        )),
        "expected the clause to name the member and the expression it had to satisfy, got \
         {message:?}"
    );
    assert_eq!(
        refused["reason"].as_str(),
        Some(REASON_FIELD_VALIDATION_FAILED),
        "expected the field-validation reason, got {refused}"
    );
    let stated = message
        .split_once("detected: ")
        .map(|(_, clause)| clause.to_string())
        .unwrap_or_default();
    assert_eq!(
        refused["fieldList"],
        json!([{"name": "iamInstanceProfileArn", "message": stated}]),
        "expected one fieldList entry stating the clause the sentence states, got {refused}"
    );
}

#[tokio::test]
async fn a_request_that_breaks_no_constraint_is_not_refused_as_invalid() {
    let router = emulator();
    // The modelled body is stated for a refused request and for nothing else: a request
    // inside every constraint is answered by its own operation, and one naming a cluster that
    // is not there is answered by the refusal that fits — never as a validation failure.
    let (status, created) = call(&router, "CreateCluster", &create_cluster(CLUSTER, "SMALL")).await;
    assert_eq!(
        status, 200,
        "a request inside every constraint must be served, got {status} with {created}"
    );
    assert!(
        created["cluster"]["id"].as_str().is_some(),
        "the create must report the cluster it minted, got {created}"
    );
    let (status, refused) = call(
        &router,
        "GetComputeNodeGroup",
        &json!({"clusterIdentifier": CLUSTER, "computeNodeGroupIdentifier": NODE_GROUP}),
    )
    .await;
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some("ResourceNotFoundException")),
        "a resource that is not there must be refused as absent, got {status} with {refused}"
    );
}
