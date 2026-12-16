// SPDX-License-Identifier: CC0-1.0

//! What a mutation WRITES is what every later read of that resource reports, end to end over
//! HTTP, driven from a client's very FIRST calls.
//!
//! THE RULE UNDER TEST: a mutating operation of this service writes the members its request
//! carries into the resource's stored record and leaves every member it omits as stored, so
//! every later read of that resource — a listing, a lifecycle call that restores it, a
//! single-resource read — serializes the stored record, the members the mutation never touched
//! included. The reads below are chosen so that none of them is the mutation's own answer: a
//! `ListConnectors` after an `UpdateConnector`, the `UnarchiveWave` that ends an archive cycle
//! after an `UpdateWave`, and a `GetNetworkMigrationDefinition` after a partial
//! `UpdateNetworkMigrationDefinition` that names one unrelated member.
//!
//! Every emulator here is a store nothing has called: the account this emulator SERVES is
//! onboarded from the moment its store exists, so the flows below run from a client's first
//! request with no onboarding call ahead of them, exactly as a client drives them. What the
//! account gate refuses, and what withdrawing the record restores, is
//! `served_account_is_onboarded_from_the_start.rs`.
//!
//! The rows differ along what the rule generalises over: WHICH resource is mutated (a
//! connector, a wave, a network migration definition), WHICH members the mutation carries
//! (one, several, none), WHICH direction a boolean moves (off to on and on to off), and WHICH
//! value an untouched enum member holds (each modelled value and the absence).
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the service's state back
//! only through its own operations. The harness (`Mgn`, the account constants) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};

/// The modelled `http.uri` of the network-migration operations, without the leading slash the
/// harness adds (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")`).
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const GET_DEFINITION: &str = "network-migration/GetNetworkMigrationDefinition";
const UPDATE_DEFINITION: &str = "network-migration/UpdateNetworkMigrationDefinition";

/// The value of `member` in `record`, for a message that names what was actually reported.
fn member(record: &Value, member: &str) -> Value {
    record.get(member).cloned().unwrap_or(Value::Null)
}

/// One connector mutation: the case, the `ssmCommandConfig` the create stores and the members
/// the update carries.
///
/// The configurations span the class `ConnectorSsmCommandConfig` describes
/// (`smithy_query(query="shape",shape="ConnectorSsmCommandConfig")`: `s3OutputEnabled` and
/// `cloudWatchOutputEnabled` both `@required`, `outputS3BucketName` and
/// `cloudWatchLogGroupName` optional), in both directions each flag can move.
struct ConnectorCase {
    case: &'static str,
    created_config: Value,
    update: Value,
}

fn connector_cases() -> Vec<ConnectorCase> {
    vec![
        ConnectorCase {
            case: "CloudWatch output turned on and the connector renamed",
            created_config: json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}),
            update: json!({
                "name": "renamed-connector",
                "ssmCommandConfig": {
                    "s3OutputEnabled": false,
                    "cloudWatchOutputEnabled": true,
                    "cloudWatchLogGroupName": "/mgn/connector",
                },
            }),
        },
        ConnectorCase {
            case: "CloudWatch output turned back off",
            created_config: json!({
                "s3OutputEnabled": false,
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
            update: json!({
                "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false},
            }),
        },
        ConnectorCase {
            case: "S3 output turned on with its bucket, both flags on",
            created_config: json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}),
            update: json!({
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "outputS3BucketName": "migration-logs",
                    "cloudWatchOutputEnabled": true,
                    "cloudWatchLogGroupName": "/mgn/connector",
                },
            }),
        },
        ConnectorCase {
            case: "the name alone, leaving the stored configuration as it was",
            created_config: json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "migration-logs",
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
            update: json!({"name": "connector_renamed_2"}),
        },
        ConnectorCase {
            case: "no member beyond the connectorID",
            created_config: json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": true}),
            update: json!({}),
        },
    ]
}

/// RULE: `UpdateConnector` writes `name` and the whole `ssmCommandConfig` structure into the
/// connector's stored record, so the `ListConnectors` that follows reports the updated values
/// and keeps every member the update did not name.
#[tokio::test]
async fn an_updated_connector_is_reported_by_the_listing_that_follows() {
    for ConnectorCase {
        case,
        created_config,
        update,
    } in connector_cases()
    {
        // A store nothing has called: the create below is the client's first request.
        let mgn = Mgn::new();

        let (status, created) = mgn
            .call(
                "CreateConnector",
                &json!({
                    "name": "first-connector",
                    "ssmInstanceID": "i-0123456789abcdefg",
                    "ssmCommandConfig": created_config,
                    "tags": {"env": "dev"},
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateConnector expected 201, got {status} with {created:?}"
        );
        let connector_id = member(&created, "connectorID");

        // What the connector must report once the update has been applied: the member the
        // request carried, or the created value for one it did not.
        let expected_name = update
            .get("name")
            .cloned()
            .unwrap_or_else(|| member(&created, "name"));
        let expected_config = update
            .get("ssmCommandConfig")
            .cloned()
            .unwrap_or_else(|| member(&created, "ssmCommandConfig"));

        let mut request = update.clone();
        request["connectorID"] = connector_id.clone();
        let (status, updated) = mgn.call("UpdateConnector", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateConnector expected 200, got {status} with {updated:?}"
        );

        // The LISTING, not the update's own answer, is what the rule is read off.
        let (status, listed) = mgn.call("ListConnectors", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListConnectors expected 200, got {status} with {listed:?}"
        );
        let items = listed["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: the account holds exactly the one connector it created, got {listed:?}"
        );
        let item = &items[0];
        assert_eq!(
            member(item, "name"),
            expected_name,
            "case {case:?}: the listed connector must carry the stored name {expected_name:?}, \
             got {:?}",
            member(item, "name")
        );
        assert_eq!(
            member(item, "ssmCommandConfig"),
            expected_config,
            "case {case:?}: the listed connector must carry the stored command config \
             {expected_config:?}, got {:?}",
            member(item, "ssmCommandConfig")
        );
        for untouched in ["connectorID", "arn", "ssmInstanceID", "tags"] {
            assert_eq!(
                member(item, untouched),
                member(&created, untouched),
                "case {case:?}: {untouched} must be what the create stored, got {:?}",
                member(item, untouched)
            );
        }
    }
}

/// The class an `UpdateWave` request spans: which members it carries and how far each goes
/// inside the modelled `WaveName` (1..256) and `WaveDescription` (0..600) constraints
/// (`smithy_query(query="operation",operation="UpdateWave")`).
fn wave_update_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the name and the description together",
            json!({"name": "second-wave", "description": "second planning wave"}),
        ),
        ("the name alone", json!({"name": "renamed-wave"})),
        (
            "the description alone",
            json!({"description": "second planning wave"}),
        ),
        (
            "an empty description — the modelled minimum length",
            json!({"description": ""}),
        ),
        (
            "a 256-character name and a 600-character description — the modelled maxima",
            json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
        ),
        (
            "the caller's own account named explicitly",
            json!({"name": "explicit-account-wave", "accountID": EMULATOR_ACCOUNT}),
        ),
        ("no member beyond the waveID", json!({})),
    ]
}

/// RULE: `UpdateWave` writes into the wave's stored record, so the `UnarchiveWave` that ends an
/// archive cycle serializes the stored wave — the updated name and description included — and
/// the listing agrees with it.
#[tokio::test]
async fn an_updated_wave_is_reported_by_the_unarchive_that_restores_it() {
    for (case, update) in wave_update_cases() {
        // A store nothing has called: the create below is the client's first request.
        let mgn = Mgn::new();

        let (status, created) = mgn
            .call(
                "CreateWave",
                &json!({
                    "name": "first-wave",
                    "description": "first planning wave",
                    "tags": {"env": "dev"},
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateWave expected 201, got {status} with {created:?}"
        );
        let wave_id = member(&created, "waveID");

        let expected_name = update
            .get("name")
            .cloned()
            .unwrap_or_else(|| member(&created, "name"));
        let expected_description = update
            .get("description")
            .cloned()
            .unwrap_or_else(|| member(&created, "description"));

        let mut request = update.clone();
        request["waveID"] = wave_id.clone();
        let (status, answered) = mgn.call("UpdateWave", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateWave expected 200, got {status} with {answered:?}"
        );

        let (status, archived) = mgn.call("ArchiveWave", &json!({"waveID": wave_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ArchiveWave expected 200, got {status} with {archived:?}"
        );

        // The UNARCHIVE's own body is the read under test: it must serialize the stored wave.
        let (status, restored) = mgn.call("UnarchiveWave", &json!({"waveID": wave_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UnarchiveWave expected 200, got {status} with {restored:?}"
        );
        assert_eq!(
            member(&restored, "name"),
            expected_name,
            "case {case:?}: the unarchive must report the stored name {expected_name:?}, got {:?}",
            member(&restored, "name")
        );
        assert_eq!(
            member(&restored, "description"),
            expected_description,
            "case {case:?}: the unarchive must report the stored description \
             {expected_description:?}, got {:?}",
            member(&restored, "description")
        );
        assert_eq!(
            member(&restored, "isArchived"),
            json!(false),
            "case {case:?}: the unarchived wave is active again, got {:?}",
            member(&restored, "isArchived")
        );
        for untouched in ["waveID", "arn", "creationDateTime", "tags"] {
            assert_eq!(
                member(&restored, untouched),
                member(&created, untouched),
                "case {case:?}: {untouched} must be what the create stored, got {:?}",
                member(&restored, untouched)
            );
        }

        // And the listing serves the same record, so the unarchive reported state rather than
        // a body of its own making.
        let (status, listed) = mgn.call("ListWaves", &json!({})).await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::as_slice)),
            (200, Some([restored.clone()].as_slice())),
            "case {case:?}: ListWaves must report the record the unarchive answered, got \
             {status} with {listed:?}"
        );
    }
}

/// The `TargetDeployment` values the model declares for the member
/// (`smithy_query(query="shape",shape="TargetDeployment")`: `MULTI_ACCOUNT` | `SINGLE_ACCOUNT`),
/// and the absence — a create that names none leaves the service maintaining its own value.
fn target_deployments() -> Vec<(&'static str, Option<&'static str>)> {
    vec![
        ("the create names SINGLE_ACCOUNT", Some("SINGLE_ACCOUNT")),
        ("the create names MULTI_ACCOUNT", Some("MULTI_ACCOUNT")),
        ("the create names no deployment at all", None),
    ]
}

/// The deployment a definition created without one is maintained under, spelled here as the
/// modelled value rather than read from the implementation, so this row fails if the service
/// quietly starts maintaining another one. `SINGLE_ACCOUNT` is the value that needs nothing
/// beyond the account the definition itself lives in, and the one the recordings report.
const MAINTAINED_TARGET_DEPLOYMENT: &str = "SINGLE_ACCOUNT";

/// RULE: a member an update OMITS keeps the value the definition holds and is still serialized,
/// so a partial `UpdateNetworkMigrationDefinition` and the `GetNetworkMigrationDefinition` that
/// follows both report the definition's `targetDeployment`.
#[tokio::test]
async fn a_partial_definition_update_keeps_the_deployment_mode_on_every_read() {
    for (case, named) in target_deployments() {
        let mgn = Mgn::new();

        let mut create = json!({
            "name": "hub-and-spoke-plan",
            "targetS3Configuration": {
                "s3Bucket": "migration-artifacts",
                "s3BucketOwner": EMULATOR_ACCOUNT,
            },
            "targetNetwork": {"topology": "ISOLATED_VPC"},
        });
        if let Some(named) = named {
            create["targetDeployment"] = json!(named);
        }
        let (status, created) = mgn.call(CREATE_DEFINITION, &create).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the create expected 201, got {status} with {created:?}"
        );
        let expected = json!(named.unwrap_or(MAINTAINED_TARGET_DEPLOYMENT));
        assert_eq!(
            member(&created, "targetDeployment"),
            expected,
            "case {case:?}: the create must report targetDeployment {expected:?}, got {:?}",
            member(&created, "targetDeployment")
        );
        let definition_id = member(&created, "networkMigrationDefinitionID");

        // An update naming ONE unrelated member: the deployment mode is not in the request.
        let (status, updated) = mgn
            .call(
                UPDATE_DEFINITION,
                &json!({
                    "networkMigrationDefinitionID": definition_id,
                    "description": "one region after the edit",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update expected 200, got {status} with {updated:?}"
        );
        assert_eq!(
            member(&updated, "targetDeployment"),
            expected,
            "case {case:?}: the update must still report targetDeployment {expected:?}, got {:?}",
            member(&updated, "targetDeployment")
        );

        let (status, read) = mgn
            .call(
                GET_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read expected 200, got {status} with {read:?}"
        );
        assert_eq!(
            member(&read, "targetDeployment"),
            expected,
            "case {case:?}: the read-back must report targetDeployment {expected:?}, got {:?}",
            member(&read, "targetDeployment")
        );
        assert_eq!(
            member(&read, "description"),
            json!("one region after the edit"),
            "case {case:?}: the read-back must report the member the update named, got {:?}",
            member(&read, "description")
        );
    }
}
