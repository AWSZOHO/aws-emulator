// SPDX-License-Identifier: CC0-1.0

//! A connector's SSM command configuration is stored only when every output destination
//! it ENABLES is named, and a configuration the service refuses is never written.
//!
//! The rule under test: a `ConnectorSsmCommandConfig` whose `s3OutputEnabled` is on while
//! `outputS3BucketName` names no bucket is refused with the modelled
//! `ValidationException` (HTTP 400), by every operation that stores a connector's
//! configuration — `CreateConnector` and `UpdateConnector` alike — and the refusal leaves
//! the store exactly as it was, so `ListConnectors` and the connector's own later answers
//! report only configurations the service accepted.
//!
//! The configuration axis is a table: which destinations are enabled, which are named,
//! and how far a named bucket goes inside the modelled
//! `ConnectorSsmCommandConfig$outputS3BucketName` pattern `^[a-zA-Z0-9.\-_]{1,255}$`
//! (`smithy_query(query="shape",shape="ConnectorSsmCommandConfig")`). The recorded
//! `UpdateConnector(ssmCommandConfig={s3OutputEnabled:true, cloudWatchOutputEnabled:false})`
//! is one row of it.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives, and reads the
//! service's state back through its own operations.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};

/// The error shape such a refusal resolves to, and the status it carries.
const VALIDATION: (u16, &str) = (400, "ValidationException");

/// The sentence the service words this refusal with: fixed text for the error class,
/// whose only name is the model member that was not supplied.
const MISSING_BUCKET_MESSAGE: &str = "Connector SSM command configuration is missing outputS3BucketName";

/// The `ValidationExceptionReason` such a refusal classifies itself with: no submitted
/// value is malformed, so the reason is the one for everything else.
const MISSING_BUCKET_REASON: &str = "OTHER";

/// The longest bucket name the member's pattern admits — 255 characters.
fn longest_bucket() -> String {
    "b".repeat(255)
}

/// The configuration class, as a table: each row is one `ssmCommandConfig` and whether
/// the service stores it. A row is refused exactly when it enables S3 output without
/// naming a bucket, whatever else it says.
fn command_config_cases() -> Vec<(&'static str, Value, bool)> {
    vec![
        (
            "S3 output on with no bucket — the recorded row",
            json!({"s3OutputEnabled": true, "cloudWatchOutputEnabled": false}),
            false,
        ),
        (
            "S3 output on with no bucket, CloudWatch on and named",
            json!({
                "s3OutputEnabled": true,
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
            false,
        ),
        (
            "S3 output on with no bucket, CloudWatch off but a log group named",
            json!({
                "s3OutputEnabled": true,
                "cloudWatchOutputEnabled": false,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
            false,
        ),
        (
            "S3 output on with a bucket",
            json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "migration-logs",
                "cloudWatchOutputEnabled": false,
            }),
            true,
        ),
        (
            "S3 output on with a single-character bucket — the pattern's minimum",
            json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "b",
                "cloudWatchOutputEnabled": false,
            }),
            true,
        ),
        (
            "S3 output on with a 255-character bucket — the pattern's maximum",
            json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": longest_bucket(),
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
            true,
        ),
        (
            "neither output enabled",
            json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}),
            true,
        ),
        (
            "S3 output off with a bucket named anyway",
            json!({
                "s3OutputEnabled": false,
                "outputS3BucketName": "migration-logs",
                "cloudWatchOutputEnabled": false,
            }),
            true,
        ),
        (
            "CloudWatch output on with no log group — only the S3 destination is required",
            json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": true}),
            true,
        ),
    ]
}

/// The configuration the connector every update case starts from is created with: both
/// outputs off, so a refused update that was nevertheless applied would show.
fn stored_config() -> Value {
    json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false})
}

/// Assert a refusal is the modelled `ValidationException`, worded as the service words
/// this condition, and carrying the error shape in its header as well as its body.
fn assert_missing_bucket_refusal(case: &str, status: u16, error_type: Option<&str>, body: &Value) {
    assert_eq!(
        (status, error_code(body)),
        VALIDATION,
        "case {case:?}: expected {VALIDATION:?}, got {status} with {body:?}"
    );
    assert_eq!(
        error_type,
        Some(VALIDATION.1),
        "case {case:?}: the refusal must resolve its shape in the header too, got \
         {error_type:?}"
    );
    assert_eq!(
        (body["message"].as_str(), body["reason"].as_str()),
        (Some(MISSING_BUCKET_MESSAGE), Some(MISSING_BUCKET_REASON)),
        "case {case:?}: the refusal must state the condition and its reason, got {body:?}"
    );
}

/// `ListConnectors`, answering the element whose `connectorID` is `connector_id`.
async fn listed_connector(mgn: &Mgn, case: &str, connector_id: &str) -> Value {
    let (status, listing) = mgn.call("ListConnectors", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListConnectors expected 200, got {status} with {listing:?}"
    );
    listing["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListConnectors answered no items: {listing:?}"))
        .iter()
        .find(|item| item["connectorID"].as_str() == Some(connector_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: no listed connector is {connector_id:?}: {listing:?}")
        })
        .clone()
}

/// An `UpdateConnector` carrying a configuration the service refuses writes NOTHING: the
/// connector keeps the configuration it was created with, and every later read of it —
/// the listing and the connector's own next update answer — reports that one.
#[tokio::test]
async fn a_refused_command_config_update_leaves_the_stored_configuration_alone() {
    for (case, config, accepted) in command_config_cases() {
        if accepted {
            continue;
        }
        let mgn = Mgn::new();
        mgn.initialize().await;

        let (status, created) = mgn
            .call(
                "CreateConnector",
                &json!({
                    "name": "first-connector",
                    "ssmInstanceID": "i-0123456789abcdefg",
                    "ssmCommandConfig": stored_config(),
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateConnector expected 201, got {status} with {created:?}"
        );
        let connector_id = created["connectorID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answered no connectorID"))
            .to_string();

        let (status, error_type, refused) = mgn
            .call_reporting_error_type(
                "UpdateConnector",
                &json!({"connectorID": connector_id, "ssmCommandConfig": config}),
            )
            .await;
        assert_missing_bucket_refusal(case, status, error_type.as_deref(), &refused);

        // The listing projects stored state, so this is what the refusal did NOT write.
        let listed = listed_connector(&mgn, case, &connector_id).await;
        assert_eq!(
            listed["ssmCommandConfig"],
            stored_config(),
            "case {case:?}: the listed connector must keep the configuration it was \
             created with, got {:?}",
            listed["ssmCommandConfig"]
        );

        // The connector's own later answer reads back the same stored configuration.
        let (status, renamed) = mgn
            .call(
                "UpdateConnector",
                &json!({"connectorID": connector_id, "name": "renamed-connector"}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a servable update expected 200, got {status} with {renamed:?}"
        );
        assert_eq!(
            renamed["ssmCommandConfig"],
            stored_config(),
            "case {case:?}: a later update must answer the stored configuration, got {:?}",
            renamed["ssmCommandConfig"]
        );
    }
}

/// A `CreateConnector` carrying a configuration the service refuses mints nothing: no
/// connector is listed, and the name and SSM instance the refused request named are
/// still free for a create that is servable.
#[tokio::test]
async fn a_refused_command_config_create_mints_no_connector() {
    for (case, config, accepted) in command_config_cases() {
        if accepted {
            continue;
        }
        let mgn = Mgn::new();
        mgn.initialize().await;

        let request = json!({
            "name": "first-connector",
            "ssmInstanceID": "i-0123456789abcdefg",
            "ssmCommandConfig": config,
        });
        let (status, error_type, refused) = mgn
            .call_reporting_error_type("CreateConnector", &request)
            .await;
        assert_missing_bucket_refusal(case, status, error_type.as_deref(), &refused);

        let (status, listing) = mgn.call("ListConnectors", &json!({})).await;
        assert_eq!(
            (status, listing["items"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {case:?}: a refused create must leave no connector listed, got {status} \
             with {listing:?}"
        );

        // Nothing was reserved either: the same name and instance still create.
        let mut servable = request.clone();
        servable["ssmCommandConfig"] = stored_config();
        let (status, created) = mgn.call("CreateConnector", &servable).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the name and instance of a refused create must still be free, \
             got {status} with {created:?}"
        );
    }
}

/// Every configuration the service accepts is stored as submitted and reported by the
/// create's answer, by `ListConnectors` and by a later `UpdateConnector` that carries one.
#[tokio::test]
async fn an_accepted_command_config_is_stored_by_create_and_by_update() {
    for (case, config, accepted) in command_config_cases() {
        if !accepted {
            continue;
        }
        let mgn = Mgn::new();
        mgn.initialize().await;

        let (status, created) = mgn
            .call(
                "CreateConnector",
                &json!({
                    "name": "created-connector",
                    "ssmInstanceID": "i-0123456789abcdefg",
                    "ssmCommandConfig": config,
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateConnector expected 201, got {status} with {created:?}"
        );
        assert_eq!(
            created["ssmCommandConfig"], config,
            "case {case:?}: the create must answer the configuration it stored, got {:?}",
            created["ssmCommandConfig"]
        );
        let created_id = created["connectorID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answered no connectorID"))
            .to_string();
        let listed = listed_connector(&mgn, case, &created_id).await;
        assert_eq!(
            listed["ssmCommandConfig"], config,
            "case {case:?}: the listing must report the stored configuration, got {:?}",
            listed["ssmCommandConfig"]
        );

        // The same configuration through the UPDATE path, onto a connector created with
        // neither output enabled.
        let (status, other) = mgn
            .call(
                "CreateConnector",
                &json!({
                    "name": "updated-connector",
                    "ssmInstanceID": "mi-0123456789abcdefg",
                    "ssmCommandConfig": stored_config(),
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: the second CreateConnector expected 201, got {status} with \
             {other:?}"
        );
        let updated_id = other["connectorID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answered no connectorID"))
            .to_string();
        let (status, updated) = mgn
            .call(
                "UpdateConnector",
                &json!({"connectorID": updated_id, "ssmCommandConfig": config}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateConnector expected 200, got {status} with {updated:?}"
        );
        assert_eq!(
            updated["ssmCommandConfig"], config,
            "case {case:?}: the update must answer the configuration it stored, got {:?}",
            updated["ssmCommandConfig"]
        );
        let listed = listed_connector(&mgn, case, &updated_id).await;
        assert_eq!(
            listed["ssmCommandConfig"], config,
            "case {case:?}: the listing must report what the update stored, got {:?}",
            listed["ssmCommandConfig"]
        );
    }
}
