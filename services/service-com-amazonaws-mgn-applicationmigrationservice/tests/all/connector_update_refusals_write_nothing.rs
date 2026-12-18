// SPDX-License-Identifier: CC0-1.0

//! An `UpdateConnector` the service refuses is answered as the modelled refusal IN FULL
//! and writes nothing.
//!
//! THE RULE UNDER TEST: a request the service refuses leaves the stored record exactly as
//! it was, so every later read of the connector — `ListConnectors` and the operation's own
//! next answer — reports the name and the SSM command configuration the service last
//! ACCEPTED, never one it rejected. Each refusal is stated in full: the modelled status,
//! the shape's bare name in the `x-amzn-errortype` header, the fully qualified shape id in
//! the body's `__type`, the sentence the service words that condition with, and the
//! condition's own discriminating member (`reason` for a `ValidationException`, `code` for
//! a `ConflictException`).
//!
//! The refusal conditions are a table — a configuration enabling S3 output without naming
//! a bucket, a rename onto a name another of the account's connectors holds, and requests
//! carrying both kinds of member at once — and each row is driven against a connector
//! created with each of several configurations the service DOES accept, so what the refusal
//! did not write is visible whatever the stored configuration was. The suite closes each
//! row with a servable update, so a refusal that froze the connector would show too.
//!
//! The error shapes, their `httpError` codes and the members each carries come from
//! `smithy_query(query="shape",shape="ValidationException,ConflictException,ConnectorSsmCommandConfig")`;
//! the `__type` namespace is the one this service's front end states (see the crate's
//! `service::wire`).
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the stored record back
//! through this service's own operations.
//!
//! The harness (`Mgn`) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::Mgn;

/// The namespace this service's front end states its error shapes under in a body's
/// `__type`; the `x-amzn-errortype` header carries the bare name instead.
const WIRE_NAMESPACE: &str = "com.amazon.mgn";

/// Well-formed `ssmInstanceID`s (`@length` 19..20, `@pattern`
/// `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`): one SSM instance runs one connector of
/// an account, so the two connectors each row creates need one each.
const HOLDER_INSTANCE: &str = "i-0123456789abcdefg";
const SUBJECT_INSTANCE: &str = "mi-0123456789abcdefg";

/// The name the connector under test carries, and the name the OTHER connector of the
/// account holds — the one a rename conflicts with.
const SUBJECT_NAME: &str = "subject-connector";
const TAKEN_NAME: &str = "holder-connector";

/// The name the servable update closing each row renames the connector to: a
/// `ConnectorName` no connector of the row holds.
const FREE_NAME: &str = "renamed-connector";

/// One modelled refusal, stated as the wire states it.
struct Refusal {
    /// The shape's `httpError` code.
    status: u16,
    /// The shape's bare name — the header's value, and the tail of the body's `__type`.
    shape: &'static str,
    /// The sentence the service words this condition with: fixed text for the error class.
    message: &'static str,
    /// The member discriminating this condition, and its value.
    member: (&'static str, &'static str),
}

/// The refusal for a command configuration that enables S3 output without naming a bucket:
/// no submitted value is malformed, so the classified `reason` is the one for everything
/// else.
const MISSING_BUCKET: Refusal = Refusal {
    status: 400,
    shape: "ValidationException",
    message: "Connector SSM command configuration is missing outputS3BucketName",
    member: ("reason", "OTHER"),
};

/// The refusal for a name another of the account's connectors holds.
const NAME_TAKEN: Refusal = Refusal {
    status: 409,
    shape: "ConflictException",
    message: "Connector with the same name already exists.",
    member: ("code", "ConnectorNameAlreadyExists"),
};

/// A command configuration the service accepts and stores as submitted: both destinations
/// off, S3 output on with a bucket named, and CloudWatch output on — the configuration axis
/// a refusal must leave alone.
fn stored_configs() -> Vec<(&'static str, Value)> {
    vec![
        (
            "neither destination enabled",
            json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}),
        ),
        (
            "S3 output on with a bucket",
            json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "migration-logs",
                "cloudWatchOutputEnabled": false,
            }),
        ),
        (
            "CloudWatch output on with a log group",
            json!({
                "s3OutputEnabled": false,
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
        ),
    ]
}

/// The refusal class, as a table: the members an `UpdateConnector` carries beside the
/// `connectorID`, and the refusal the service answers them with. A request carrying both
/// kinds of unservable member is answered about the configuration, which is checked ahead
/// of the name.
fn refused_updates() -> Vec<(&'static str, Value, &'static Refusal)> {
    vec![
        (
            "S3 output enabled with no bucket",
            json!({"ssmCommandConfig": {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false}}),
            &MISSING_BUCKET,
        ),
        (
            "S3 output enabled with no bucket while CloudWatch is named",
            json!({
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "cloudWatchOutputEnabled": true,
                    "cloudWatchLogGroupName": "/mgn/connector",
                },
            }),
            &MISSING_BUCKET,
        ),
        (
            "a rename onto a taken name",
            json!({"name": TAKEN_NAME}),
            &NAME_TAKEN,
        ),
        (
            "a rename onto a taken name carrying a servable configuration",
            json!({
                "name": TAKEN_NAME,
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "outputS3BucketName": "other-bucket",
                    "cloudWatchOutputEnabled": false,
                },
            }),
            &NAME_TAKEN,
        ),
        (
            "a rename onto a taken name carrying an unservable configuration",
            json!({
                "name": TAKEN_NAME,
                "ssmCommandConfig": {"s3OutputEnabled": true, "cloudWatchOutputEnabled": false},
            }),
            &MISSING_BUCKET,
        ),
    ]
}

/// Assert that an answer is `refusal`, stated in full: the status, the shape in the header
/// AND as the fully qualified id in the body, the sentence, and the discriminating member.
fn assert_refusal(case: &str, refusal: &Refusal, status: u16, error_type: Option<&str>, body: &Value) {
    assert_eq!(
        status, refusal.status,
        "case {case:?}: expected HTTP {}, got {status} with {body:?}",
        refusal.status
    );
    assert_eq!(
        error_type,
        Some(refusal.shape),
        "case {case:?}: the header must name the error shape {:?}, got {error_type:?}",
        refusal.shape
    );
    let qualified = format!("{WIRE_NAMESPACE}#{}", refusal.shape);
    assert_eq!(
        body["__type"].as_str(),
        Some(qualified.as_str()),
        "case {case:?}: the body must state {qualified:?} in __type, got {:?}",
        body["__type"]
    );
    assert_eq!(
        body["message"].as_str(),
        Some(refusal.message),
        "case {case:?}: the refusal must word the condition, got {:?}",
        body["message"]
    );
    let (name, value) = refusal.member;
    assert_eq!(
        body[name].as_str(),
        Some(value),
        "case {case:?}: the refusal must carry {name}={value:?}, got {:?}",
        body[name]
    );
}

/// The connector `connector_id` names, as `ListConnectors` reports it.
async fn listed(mgn: &Mgn, case: &str, connector_id: &str) -> Value {
    let (status, page) = mgn
        .call(
            "ListConnectors",
            &json!({"filters": {"connectorIDs": [connector_id]}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListConnectors expected 200, got {status} with {page:?}"
    );
    page["items"][0].clone()
}

/// Create one connector, asserting the create was served, and answer its `connectorID`.
async fn create(mgn: &Mgn, case: &str, name: &str, instance: &str, config: &Value) -> String {
    let (status, created) = mgn
        .call(
            "CreateConnector",
            &json!({"name": name, "ssmInstanceID": instance, "ssmCommandConfig": config}),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateConnector {name:?} expected 201, got {status} with {created:?}"
    );
    created["connectorID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create answered no connectorID: {created:?}"))
        .to_string()
}

/// RULE: every refused `UpdateConnector` is answered as the modelled refusal in full and
/// writes nothing — the stored name and command configuration stay the ones the service
/// last accepted, on the listing and on the operation's own next answer alike — while an
/// update the service accepts is still applied.
#[tokio::test]
async fn a_refused_connector_update_is_stated_in_full_and_writes_nothing() {
    for (config_case, stored) in stored_configs() {
        for (refusal_case, members, refusal) in refused_updates() {
            let case = format!("{refusal_case} onto a connector with {config_case}");
            let mgn = Mgn::new();
            mgn.initialize().await;

            // The other connector of the account: the one holding the name a rename row
            // conflicts with.
            create(
                &mgn,
                &case,
                TAKEN_NAME,
                HOLDER_INSTANCE,
                &json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}),
            )
            .await;
            let subject = create(&mgn, &case, SUBJECT_NAME, SUBJECT_INSTANCE, &stored).await;

            let mut request = members.clone();
            request["connectorID"] = json!(subject);
            let (status, error_type, body) = mgn
                .call_reporting_error_type("UpdateConnector", &request)
                .await;
            assert_refusal(&case, refusal, status, error_type.as_deref(), &body);

            // What the refusal did NOT write, read back through the listing...
            let after = listed(&mgn, &case, &subject).await;
            assert_eq!(
                (after["name"].as_str(), &after["ssmCommandConfig"]),
                (Some(SUBJECT_NAME), &stored),
                "case {case:?}: the listed connector must keep the name and configuration \
                 the service accepted, got {after:?}"
            );

            // ...and through the operation's own next answer, which reads the stored record
            // back: a request naming no member leaves it exactly as it was.
            let (status, unchanged) = mgn
                .call("UpdateConnector", &json!({"connectorID": subject}))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: an update naming no member expected 200, got {status} with \
                 {unchanged:?}"
            );
            assert_eq!(
                (unchanged["name"].as_str(), &unchanged["ssmCommandConfig"]),
                (Some(SUBJECT_NAME), &stored),
                "case {case:?}: the update's answer must project the stored record, got \
                 {unchanged:?}"
            );

            // The refusal froze nothing: a servable update is still applied and read back.
            let (status, renamed) = mgn
                .call(
                    "UpdateConnector",
                    &json!({"connectorID": subject, "name": FREE_NAME}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a servable rename expected 200, got {status} with {renamed:?}"
            );
            let after = listed(&mgn, &case, &subject).await;
            assert_eq!(
                (after["name"].as_str(), &after["ssmCommandConfig"]),
                (Some(FREE_NAME), &stored),
                "case {case:?}: the servable rename must reach every later read, got \
                 {after:?}"
            );
        }
    }
}
