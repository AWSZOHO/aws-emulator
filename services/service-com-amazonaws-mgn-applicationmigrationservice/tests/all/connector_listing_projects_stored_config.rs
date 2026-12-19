// SPDX-License-Identifier: CC0-1.0

//! The connector listing projects the connector record the service last ACCEPTED, so a
//! refused `UpdateConnector` changes nothing a later reader sees.
//!
//! THE RULE UNDER TEST: a mutation the service refuses writes nothing, and every read of a
//! connector reports the stored record — therefore `ListConnectors` keeps reporting the SSM
//! command configuration the service accepted, for the connector the refused request named,
//! for every other connector of the account, and on every page of a paged listing alike.
//! A configuration that enables S3 output without naming a bucket is one the service
//! refuses (`ValidationException`, HTTP 400), so it never becomes what the listing reports.
//!
//! What the suites beside this one do NOT cover, and this one does: how the stored
//! configuration came to be is a table — a create that named no `ssmCommandConfig` at all
//! (the recorded shape of the connector whose listing read-back this is about: its
//! `s3OutputEnabled` reads false because nothing ever validly enabled it), a create that
//! named one, and an ACCEPTED update that replaced it — and the read-back is taken through
//! the whole listing, including a listing paged one connector at a time, with a second
//! connector of the account as the bystander a refusal must leave alone.
//!
//! `ListConnectors` (`@http POST /ListConnectors`, 200, `items` of `Connector`), its
//! `maxResults`/`nextToken` cursor and the members of `ConnectorSsmCommandConfig`
//! (`s3OutputEnabled`, `cloudWatchOutputEnabled`, `outputS3BucketName`,
//! `cloudWatchLogGroupName`) come from
//! `smithy_query(query="operation",operation="ListConnectors,UpdateConnector")` and
//! `smithy_query(query="shape",shape="ConnectorSsmCommandConfig")`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the stored record back
//! through this service's own operations.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines, and the
//! page walk is `materialised_members_on_every_answer`'s (`page`, `every_page`).

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};
use crate::materialised_members_on_every_answer::{every_page, page};

/// The status and shape such a refusal resolves to, and the sentence it words the
/// condition with, written out here rather than imported from the service: an assertion
/// that agreed with the implementation's own constant could not tell a wrong one from a
/// right one.
///
/// The refusal a configuration enabling S3 output without a bucket resolves to.
const VALIDATION: (u16, &str) = (400, "ValidationException");

/// The sentence the service words that refusal with: fixed text for the error class, whose
/// only name is the model member that was not supplied.
const MISSING_BUCKET_MESSAGE: &str =
    "Connector SSM command configuration is missing outputS3BucketName";

/// The `ValidationExceptionReason` it classifies itself with: no submitted value is
/// malformed, so the reason is the one for everything else.
const MISSING_BUCKET_REASON: &str = "OTHER";

/// Well-formed `ssmInstanceID`s (`@length` 19..20, `@pattern`
/// `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`): one SSM instance runs one connector of
/// an account, so the subject and the bystander need one each.
const SUBJECT_INSTANCE: &str = "i-0123456789abcdefg";
const BYSTANDER_INSTANCE: &str = "mi-0123456789abcdefg";

/// The `ConnectorName`s the two connectors carry.
const SUBJECT_NAME: &str = "subject-connector";
const BYSTANDER_NAME: &str = "bystander-connector";

/// The configuration the bystander connector is created with and must keep: S3 output on
/// with a bucket named, so a refusal that reached the wrong record would show.
fn bystander_config() -> Value {
    json!({
        "s3OutputEnabled": true,
        "outputS3BucketName": "bystander-bucket",
        "cloudWatchOutputEnabled": false,
    })
}

/// The configuration whose `s3OutputEnabled` both `@required` flags leave off: what a
/// connector created without an `ssmCommandConfig` holds.
fn defaulted_config() -> Value {
    json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false})
}

/// The update the service refuses: S3 output enabled while no bucket is named.
fn unservable_config() -> Value {
    json!({"s3OutputEnabled": true, "cloudWatchOutputEnabled": false})
}

/// How the subject connector's stored configuration came to be, as a table: the
/// `ssmCommandConfig` the create named (`None` for a create that named none), the
/// configuration an ACCEPTED update then stored, and what the listing must report once the
/// refused update has been answered.
struct Row {
    case: &'static str,
    created_with: Option<Value>,
    then_accepted: Option<Value>,
    stored: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create that named no ssmCommandConfig",
            created_with: None,
            then_accepted: None,
            stored: defaulted_config(),
        },
        Row {
            case: "a create that named both destinations off",
            created_with: Some(defaulted_config()),
            then_accepted: None,
            stored: defaulted_config(),
        },
        Row {
            case: "a create that enabled S3 output with a bucket",
            created_with: Some(json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "subject-bucket",
                "cloudWatchOutputEnabled": false,
            })),
            then_accepted: None,
            stored: json!({
                "s3OutputEnabled": true,
                "outputS3BucketName": "subject-bucket",
                "cloudWatchOutputEnabled": false,
            }),
        },
        Row {
            case: "an accepted update that enabled CloudWatch output",
            created_with: None,
            then_accepted: Some(json!({
                "s3OutputEnabled": false,
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            })),
            stored: json!({
                "s3OutputEnabled": false,
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }),
        },
    ]
}

/// Create one connector, asserting the create was served, and answer its `connectorID`.
async fn create(
    mgn: &Mgn,
    case: &str,
    name: &str,
    instance: &str,
    config: Option<&Value>,
) -> String {
    let mut request = json!({"name": name, "ssmInstanceID": instance});
    if let Some(config) = config {
        request["ssmCommandConfig"] = config.clone();
    }
    let (status, created) = mgn.call("CreateConnector", &request).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateConnector {name:?} expected 201, got {status} with {created:?}"
    );
    created["connectorID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create answered no connectorID: {created:?}"))
        .to_string()
}

/// Every connector `ListConnectors` reports, as `(connectorID, ssmCommandConfig)` pairs,
/// collected over however many pages `max_results` splits the listing into — a page size of
/// `None` asks for the whole listing in one answer. The page walk is
/// `materialised_members_on_every_answer`'s `every_page`, which follows the `nextToken` the
/// operation issues and checks each page honours the size asked for.
async fn listed_configs(mgn: &Mgn, case: &str, max_results: Option<usize>) -> Vec<(String, Value)> {
    let items = match max_results {
        None => page(mgn, case, "ListConnectors", &json!({})).await,
        Some(size) => every_page(mgn, case, "ListConnectors", &json!({}), size).await,
    };
    items
        .into_iter()
        .map(|item| {
            let id = item["connectorID"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed connector has no id: {item:?}"))
                .to_string();
            (id, item["ssmCommandConfig"].clone())
        })
        .collect()
}

/// The configuration the listing reports for `connector_id`.
fn config_of(case: &str, listed: &[(String, Value)], connector_id: &str) -> Value {
    listed
        .iter()
        .find(|(id, _)| id == connector_id)
        .map(|(_, config)| config.clone())
        .unwrap_or_else(|| panic!("case {case:?}: no listed connector is {connector_id:?}"))
}

/// RULE: a refused `UpdateConnector` writes nothing, so `ListConnectors` keeps reporting the
/// SSM command configuration the service last accepted — for the connector the request
/// named, for the account's other connectors, and on every page of a paged listing —
/// however that stored configuration came to be.
#[tokio::test]
async fn the_connector_listing_reports_the_configuration_the_service_accepted() {
    for row in rows() {
        let case = row.case;
        let mgn = Mgn::new();
        mgn.initialize().await;

        let bystander = create(
            &mgn,
            case,
            BYSTANDER_NAME,
            BYSTANDER_INSTANCE,
            Some(&bystander_config()),
        )
        .await;
        let subject = create(
            &mgn,
            case,
            SUBJECT_NAME,
            SUBJECT_INSTANCE,
            row.created_with.as_ref(),
        )
        .await;
        if let Some(accepted) = row.then_accepted.as_ref() {
            let (status, updated) = mgn
                .call(
                    "UpdateConnector",
                    &json!({"connectorID": subject, "ssmCommandConfig": accepted}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a servable UpdateConnector expected 200, got {status} with \
                 {updated:?}"
            );
        }

        // The configuration the service accepted, as the listing reports it before anything
        // is refused: the baseline a refusal must not move.
        let before = listed_configs(&mgn, case, None).await;
        assert_eq!(
            config_of(case, &before, &subject),
            row.stored,
            "case {case:?}: the listing must report the accepted configuration, got {before:?}"
        );

        let (status, error_type, refused) = mgn
            .call_reporting_error_type(
                "UpdateConnector",
                &json!({"connectorID": subject, "ssmCommandConfig": unservable_config()}),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            VALIDATION,
            "case {case:?}: an update enabling S3 output with no bucket expected \
             {VALIDATION:?}, got {status} with {refused:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some(VALIDATION.1),
            "case {case:?}: the refusal must name its shape in the header too, got \
             {error_type:?}"
        );
        assert_eq!(
            (refused["message"].as_str(), refused["reason"].as_str()),
            (Some(MISSING_BUCKET_MESSAGE), Some(MISSING_BUCKET_REASON)),
            "case {case:?}: the refusal must state the condition and its reason, got \
             {refused:?}"
        );

        // Nothing the listing reports moved: not the subject, not the bystander, and not
        // which connectors are listed — on the whole listing and page by page alike.
        for page_size in [None, Some(1), Some(2)] {
            let after = listed_configs(&mgn, case, page_size).await;
            assert_eq!(
                after.len(),
                2,
                "case {case:?} at page size {page_size:?}: the refusal must leave both \
                 connectors listed exactly once, got {after:?}"
            );
            assert_eq!(
                config_of(case, &after, &subject),
                row.stored,
                "case {case:?} at page size {page_size:?}: the listed connector must keep \
                 the configuration the service accepted, got {after:?}"
            );
            assert_eq!(
                config_of(case, &after, &bystander),
                bystander_config(),
                "case {case:?} at page size {page_size:?}: the refusal must leave the \
                 account's other connector alone, got {after:?}"
            );
        }
    }
}
