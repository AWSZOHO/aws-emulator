// SPDX-License-Identifier: CC0-1.0

//! How a request that addresses an INDEX the table it names does not carry is worded,
//! driven end to end over the wire.
//!
//! The rule under test: a request whose selector is a table and an index of it that the
//! table does not carry is refused with `ResourceNotFoundException` ("The operation tried to
//! access a nonexistent table or index" — `smithy_query(query="shape",
//! shape="ResourceNotFoundException")`), and each name stands after the label of the member
//! that carried it: the fixed text `Requested resource not found: Index: `, the `IndexName`
//! the request named, ` not found for table: `, and the table it was looked for on. One
//! sentence, whichever operation the selector reached.
//!
//! The rows below span what the rule generalises over: the operation that answers it
//! (reading a contributor-insights setting, writing one, and scaling an index's capacity,
//! for which the request states the index either for the group or for one replica of it),
//! why the name does not resolve (a name no table defines, a name defined on ANOTHER table,
//! and a carried name differing only in case), and the characters the index name itself
//! carries (`IndexName` is `@length(min: 3, max: 255) @pattern("^[a-zA-Z0-9_.-]+$")`).
//!
//! Every request goes over the wire (`POST /` with `X-Amz-Target:
//! DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call_in, emulator, error_code, message, ok_in, table_when, REGION};

/// The table the rows address, which carries exactly one index.
const TABLE: &str = "IndexWording.Carried";

/// Another table, whose index name the rows name on [`TABLE`] to show the lookup is scoped
/// to the table the request names.
const OTHER_TABLE: &str = "IndexWording.Elsewhere";

/// The index [`TABLE`] carries: every character class `IndexName`'s pattern admits.
const CARRIED_INDEX: &str = "By-Status_v.1";

/// The index [`OTHER_TABLE`] carries, which [`TABLE`] does not.
const FOREIGN_INDEX: &str = "ByOwner";

/// The Region [`TABLE`]'s replication group spans beside [`REGION`], so the
/// capacity-scaling surface — which is stated over a global table — has a group to read.
const REPLICA_REGION: &str = "eu-west-1";

/// The sentence a request naming `index` on `table` earns, as AWS words it.
fn index_not_found(table: &str, index: &str) -> String {
    format!("Requested resource not found: Index: {index} not found for table: {table}")
}

/// One provisioned table carrying one global secondary index, so the capacity-scaling
/// surface has an index kind it can address.
async fn create_active_table(router: &MultiServiceRouter, name: &str, index: &str) {
    ok_in(
        router,
        REGION,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "Id", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "Id", "AttributeType": "S"},
                {"AttributeName": "Status", "AttributeType": "S"},
            ],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
            "GlobalSecondaryIndexes": [{
                "IndexName": index,
                "KeySchema": [{"AttributeName": "Status", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
                "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
            }],
        }),
    )
    .await;
    // Poll for the condition the rows need — the table and the index it carries both past
    // the transient status a create starts them in — rather than waiting a fixed time.
    table_when(router, name, REGION, name, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && table["GlobalSecondaryIndexes"][0]["IndexStatus"] == json!("ACTIVE")
    })
    .await;
}

/// Replicate `name` into [`REPLICA_REGION`], so its replication group spans two Regions —
/// the scope `UpdateTableReplicaAutoScaling` is stated over.
async fn replicate(router: &MultiServiceRouter, name: &str) {
    ok_in(
        router,
        REGION,
        "UpdateTable",
        json!({
            "TableName": name,
            "ReplicaUpdates": [{"Create": {"RegionName": REPLICA_REGION}}],
        }),
    )
    .await;
    table_when(router, name, REGION, name, |table| {
        table["Replicas"]
            .as_array()
            .is_some_and(|replicas| replicas.iter().all(|replica| {
                replica["ReplicaStatus"] == json!("ACTIVE")
            }))
            && table["TableStatus"] == json!("ACTIVE")
    })
    .await;
}

/// One `AutoScalingSettingsUpdate` body, which an index-scaling entry has to carry for the
/// entry to state any work at all.
fn settings_update() -> Value {
    json!({
        "MinimumUnits": 1,
        "MaximumUnits": 2,
        "ScalingPolicyUpdate": {
            "TargetTrackingScalingPolicyConfiguration": {
                "TargetValue": 70.0,
                "ScaleInCooldown": 60,
                "ScaleOutCooldown": 120,
                "DisableScaleIn": false,
            },
        },
    })
}

/// The request each operation states the selector (`TABLE`, `index`) in.
fn request_for(operation: &str, index: &str) -> Value {
    match operation {
        "DescribeContributorInsights" => json!({"TableName": TABLE, "IndexName": index}),
        "UpdateContributorInsights" => json!({
            "TableName": TABLE,
            "IndexName": index,
            "ContributorInsightsAction": "ENABLE",
        }),
        "UpdateTableReplicaAutoScaling" => json!({
            "TableName": TABLE,
            "GlobalSecondaryIndexUpdates": [{
                "IndexName": index,
                "ProvisionedWriteCapacityAutoScalingUpdate": settings_update(),
            }],
        }),
        // The same operation stating the index for ONE replica of the group rather than for
        // the group as a whole.
        _ => json!({
            "TableName": TABLE,
            "ReplicaUpdates": [{
                "RegionName": REPLICA_REGION,
                "ReplicaGlobalSecondaryIndexUpdates": [{
                    "IndexName": index,
                    "ProvisionedReadCapacityAutoScalingUpdate": settings_update(),
                }],
            }],
        }),
    }
}

#[tokio::test]
async fn an_index_the_table_does_not_carry_is_refused_naming_the_index_then_the_table() {
    let router = emulator();
    create_active_table(&router, TABLE, CARRIED_INDEX).await;
    create_active_table(&router, OTHER_TABLE, FOREIGN_INDEX).await;
    replicate(&router, TABLE).await;

    for (why, index) in [
        ("a name no table defines", "No.Such-Index_1"),
        ("a name defined on another table", FOREIGN_INDEX),
        (
            "the carried name in another case",
            &CARRIED_INDEX.to_lowercase(),
        ),
        ("the shortest name the pattern admits", "a-1"),
        ("the longest name the pattern admits", &"i".repeat(255)),
    ] {
        for operation in [
            "DescribeContributorInsights",
            "UpdateContributorInsights",
            "UpdateTableReplicaAutoScaling",
            "UpdateTableReplicaAutoScaling/replica",
        ] {
            let named = operation
                .split_once('/')
                .map_or(operation, |(operation, _)| operation);
            let (status, body) =
                call_in(&router, REGION, named, request_for(operation, index)).await;
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (
                    400,
                    "ResourceNotFoundException".to_string(),
                    index_not_found(TABLE, index)
                ),
                "case {why:?} on {operation}: expected the index named before the table, got \
                 {status} with {body}"
            );
        }
    }

    // The index the table DOES carry resolves on every one of those operations, so the
    // refusals above are about the name each request stated and not about the surface.
    for operation in [
        "DescribeContributorInsights",
        "UpdateContributorInsights",
        "UpdateTableReplicaAutoScaling",
        "UpdateTableReplicaAutoScaling/replica",
    ] {
        let named = operation
            .split_once('/')
            .map_or(operation, |(operation, _)| operation);
        let (status, body) =
            call_in(&router, REGION, named, request_for(operation, CARRIED_INDEX)).await;
        assert_eq!(
            status, 200,
            "case the carried index on {operation}: it resolves, got {status} with {body}"
        );
    }
}
