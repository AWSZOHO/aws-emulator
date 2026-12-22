// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS four of its validation refusals.
//!
//! RULE: an error code and an error message are part of the contract: a refusal carries the
//! sentence the service states that check in, its fixed text exactly and its variable parts
//! taken from the request — so a client recognising a condition by the message recognises it
//! here. Three of the four checks below carry NO variable part at all, which is what the rows
//! show: the same sentence answers every input that trips the check, whatever name, behaviour or
//! configuration it named.
//!
//! The sentences are spelled out here rather than read from
//! [`service_com_amazonaws_glue_awsglue::state::messages`]: a suite comparing a response with
//! the very constant that produced it would accept any wording at all.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ml_transforms::{create_body, ROLE as TRANSFORM_ROLE};
use crate::wire::{call, emulator, error_code, error_message, ok};

/// The IAM role every crawler below names.
const CRAWLER_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/AWSGlueServiceRole-test";

/// What Glue answers a crawler write that asks for an incremental crawl beside a schema-change
/// policy stating any behaviour other than `LOG`: the whole sentence is fixed, and it states the
/// rule rather than the request ("Crawl new folders only" is the console's name for the recrawl
/// behaviour the policy is judged against).
const INCREMENTAL_CRAWL_REFUSAL: &str = "The SchemaChangePolicy for \"Crawl new folders only\" \
                                         Amazon S3 target can have only LOG DeleteBehavior value \
                                         and LOG UpdateBehavior value.";

/// What Glue answers a workflow write whose `MaxConcurrentRuns` admits no run: the whole
/// sentence is fixed, states the bound INCLUSIVELY, and ends in a full stop.
const MAX_CONCURRENT_RUNS_REFUSAL: &str =
    "MaxConcurrentRuns should be greater than or equal to 1 if present.";

/// What Glue answers a machine learning transform create naming a task-run security
/// configuration that carries no key: the whole sentence is fixed and names no configuration.
const TASK_RUN_CONFIGURATION_REFUSAL: &str =
    "SecurityConfiguration does not have a valid key in any S3Encryption";

/// What Glue answers a data quality write naming a security configuration whose Data Quality
/// encryption is off: fixed text around the one name the request itself sent.
fn data_quality_encryption_refusal(configuration: &str) -> String {
    format!("Security configuration with name {configuration} has encryption mode disabled")
}

/// Assert `operation` refused `body` with 400, `InvalidInputException` and exactly `expected`.
async fn assert_refused_with(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    expected: &str,
) {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must refuse with 400, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).ends_with("InvalidInputException"),
        "case {case:?}: expected InvalidInputException, got {}",
        error_code(&answer)
    );
    assert_eq!(
        error_message(&answer),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        error_message(&answer)
    );
}

/// Register a security configuration under `name` holding `encryption`.
async fn given_security_configuration(router: &MultiServiceRouter, name: &str, encryption: Value) {
    ok(
        router,
        "CreateSecurityConfiguration",
        &json!({ "Name": name, "EncryptionConfiguration": encryption }),
    )
    .await;
}

/// Every incremental-crawl create is refused in the SAME words, whatever the crawler is called,
/// whichever behaviour of the schema-change policy is the one that is not `LOG`, and whichever
/// target list it crawls.
#[tokio::test]
async fn an_incremental_crawl_that_cannot_log_its_changes_is_refused_in_the_services_words() {
    let router = emulator();

    // (case, the schema-change policy the create states, the targets it crawls)
    let rows: &[(&str, Value, Value)] = &[
        (
            "an update behaviour that writes the schema into the catalog",
            json!({ "UpdateBehavior": "UPDATE_IN_DATABASE", "DeleteBehavior": "LOG" }),
            json!({ "S3Targets": [{ "Path": "s3://incremental-lake/events/" }] }),
        ),
        (
            "a delete behaviour that deprecates the table",
            json!({ "UpdateBehavior": "LOG", "DeleteBehavior": "DEPRECATE_IN_DATABASE" }),
            json!({ "S3Targets": [{ "Path": "s3://incremental-lake/orders/" }] }),
        ),
        (
            "a delete behaviour that removes the table",
            json!({ "DeleteBehavior": "DELETE_FROM_DATABASE" }),
            json!({ "JdbcTargets": [{ "ConnectionName": "warehouse" }] }),
        ),
        (
            "both behaviours applying what the crawl finds",
            json!({
                "UpdateBehavior": "UPDATE_IN_DATABASE",
                "DeleteBehavior": "DELETE_FROM_DATABASE",
            }),
            json!({ "DynamoDBTargets": [{ "Path": "orders" }] }),
        ),
    ];

    for (index, (case, policy, targets)) in rows.iter().enumerate() {
        let name = format!("incremental-crawler-{index}");
        assert_refused_with(
            &router,
            case,
            "CreateCrawler",
            &json!({
                "Name": &name,
                "Role": CRAWLER_ROLE,
                "DatabaseName": "analytics",
                "Targets": targets,
                "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_NEW_FOLDERS_ONLY" },
                "SchemaChangePolicy": policy,
            }),
            INCREMENTAL_CRAWL_REFUSAL,
        )
        .await;
    }

    // The same crawl beside a schema-change policy that only RECORDS what it finds is served,
    // so the sentence above is the refusal of a pair of settings and not of the behaviour.
    ok(
        &router,
        "CreateCrawler",
        &json!({
            "Name": "incremental-logging-crawler",
            "Role": CRAWLER_ROLE,
            "DatabaseName": "analytics",
            "Targets": { "S3Targets": [{ "Path": "s3://incremental-lake/logged/" }] },
            "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_NEW_FOLDERS_ONLY" },
            "SchemaChangePolicy": { "UpdateBehavior": "LOG", "DeleteBehavior": "LOG" },
        }),
    )
    .await;
}

/// Both workflow writes state the concurrency floor in the same fixed sentence, whatever ceiling
/// below it the request asked for.
#[tokio::test]
async fn a_ceiling_below_one_run_is_refused_in_the_services_words_on_both_writes() {
    let router = emulator();
    ok(&router, "CreateWorkflow", &json!({ "Name": "tuned" })).await;

    // The ceilings that admit no run: zero, the negative values the member can carry and the
    // smallest integer it can hold (`MaxConcurrentRuns` is a `NullableInteger` the model
    // constrains no range on).
    for requested in [0, -1, -1_000, i32::MIN] {
        let case = format!("a ceiling of {requested}");
        assert_refused_with(
            &router,
            &case,
            "CreateWorkflow",
            &json!({ "Name": format!("refused-{requested}"), "MaxConcurrentRuns": requested }),
            MAX_CONCURRENT_RUNS_REFUSAL,
        )
        .await;
        assert_refused_with(
            &router,
            &case,
            "UpdateWorkflow",
            &json!({ "Name": "tuned", "MaxConcurrentRuns": requested }),
            MAX_CONCURRENT_RUNS_REFUSAL,
        )
        .await;
    }
}

/// A transform create naming a task-run security configuration that carries no key is refused in
/// the same fixed sentence, whatever the configuration is called and however it fails to name a
/// key.
#[tokio::test]
async fn a_keyless_task_run_configuration_is_refused_in_the_services_words() {
    let router = emulator();

    // (case, the configuration's name, the encryption configuration it holds)
    let rows: &[(&str, &str, Value)] = &[
        (
            "Amazon S3 encryption naming no key",
            "keyless",
            json!({ "S3Encryption": [{ "S3EncryptionMode": "SSE-S3" }] }),
        ),
        (
            // `KmsKeyArn` is `^$|arn:aws[a-z0-9-]*:kms:`, so the empty value its pattern also
            // admits names no key.
            "a key that is the empty value the pattern admits",
            "ml.security-configuration_2",
            json!({ "S3Encryption": [{ "S3EncryptionMode": "SSE-KMS", "KmsKeyArn": "" }] }),
        ),
        (
            "an encryption configuration holding nothing at all",
            "a-very-long-security-configuration-name-for-one-transform",
            json!({}),
        ),
    ];

    for (index, (case, configuration, encryption)) in rows.iter().enumerate() {
        given_security_configuration(&router, configuration, encryption.clone()).await;
        assert_refused_with(
            &router,
            case,
            "CreateMLTransform",
            &create_body(
                &format!("keyless-transform-{index}"),
                json!({
                    "Role": TRANSFORM_ROLE,
                    "TransformEncryption": {
                        "TaskRunSecurityConfigurationName": configuration,
                    },
                }),
            ),
            TASK_RUN_CONFIGURATION_REFUSAL,
        )
        .await;
    }
}

/// A ruleset create naming a security configuration whose Data Quality encryption is off is
/// refused with the fixed text around the name the request itself sent, whatever that name is.
#[tokio::test]
async fn an_unencrypted_data_quality_configuration_is_refused_in_the_services_words() {
    let router = emulator();

    // The names differ along the forms `NameString` (`length 1..255`) admits: a word, a name
    // carrying the separators a client uses, and one at length.
    for (index, configuration) in [
        "unencrypted",
        "dq.security-configuration_2",
        "a-very-long-security-configuration-name-for-one-ruleset",
    ]
    .into_iter()
    .enumerate()
    {
        given_security_configuration(
            &router,
            configuration,
            json!({ "DataQualityEncryption": { "DataQualityEncryptionMode": "DISABLED" } }),
        )
        .await;
        let ruleset = format!("unencrypted-ruleset-{index}");
        assert_refused_with(
            &router,
            configuration,
            "CreateDataQualityRuleset",
            &json!({
                "Name": &ruleset,
                "Ruleset": "Rules = [ ColumnCount = 3 ]",
                "DataQualitySecurityConfiguration": configuration,
            }),
            &data_quality_encryption_refusal(configuration),
        )
        .await;
    }
}
