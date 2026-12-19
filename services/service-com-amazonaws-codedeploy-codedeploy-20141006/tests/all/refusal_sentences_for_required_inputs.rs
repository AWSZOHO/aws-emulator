// SPDX-License-Identifier: CC0-1.0

//! The SENTENCES CodeDeploy's client refusals carry, over the wire.
//!
//! RULE: a refusal's message is the sentence the service owns for that error
//! class in that call form — the batch form of a required-input error and the
//! single-resource form are two different sentences — carrying only the variable
//! parts the service's own template names, which are the ids this service
//! assigned the resources involved and never the caller-supplied names.
//!
//! Every case goes through the same front door a client uses — the shared
//! [`Emulator`] harness in `codedeploy_lifecycle` — so the boundary validator,
//! this service's refusal wording and the awsJson1_1 envelope are all exercised,
//! not bypassed.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{all_at_once_config, error_code, seeded_group, Emulator};

/// The `$.message` of a failure body: the sentence the refusal carries.
fn message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected a string $.message, got {body}"))
        .to_string()
}

/// Call `operation`, require HTTP 400 with `code`, and answer the sentence.
async fn refused(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    request: Value,
    code: &str,
) -> String {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body:?}"
    );
    let answered = error_code(&body);
    assert_eq!(
        answered, code,
        "case {case:?}: expected {code}, got {answered} {body:?}"
    );
    message(case, &body)
}

/// A `String` revision whose inline document says `content` — the deprecated
/// inline form (`smithy_query(query="shape",shape="RawString")`: `content`,
/// `sha256`).
fn string_revision(content: &str) -> Value {
    json!({"revisionType": "String", "string": {"content": content}})
}

/// RULE: a required input the request did not give is answered with that error
/// class's FIXED sentence for the call form it was sent to — the batch readers
/// state the minimum their list has to carry, the single-resource operations name
/// the member — with nothing interpolated and none of the constraint validator's
/// clause.
#[tokio::test]
async fn a_required_input_refusal_carries_the_sentence_of_its_call_form() {
    let emulator = Emulator::new();
    let group = seeded_group(&emulator, "refusal-sentences", "Server").await;

    // Rows differ along the call FORM (batch list vs single resource), along the
    // resource the member names, along HOW the input is not given (member
    // absent, empty list, empty string, blank string) and along the layer that
    // refuses it (the boundary validator for a modelled constraint, the handler
    // for a member the model leaves unconstrained).
    let cases: Vec<(&str, Value, &str, &str)> = vec![
        (
            "BatchGetDeployments",
            json!({}),
            "DeploymentIdRequiredException",
            "At least one deployment Id is required",
        ),
        (
            "BatchGetDeployments",
            json!({"deploymentIds": []}),
            "DeploymentIdRequiredException",
            "At least one deployment Id is required",
        ),
        (
            "BatchGetDeployments",
            json!({"deploymentIds": ["   "]}),
            "DeploymentIdRequiredException",
            "At least one deployment Id is required",
        ),
        (
            "BatchGetDeploymentGroups",
            json!({"applicationName": "refusal-sentences"}),
            "DeploymentGroupNameRequiredException",
            "At least one Deployment Group name is required",
        ),
        (
            "BatchGetDeploymentGroups",
            json!({"applicationName": "refusal-sentences", "deploymentGroupNames": []}),
            "DeploymentGroupNameRequiredException",
            "At least one Deployment Group name is required",
        ),
        (
            // The single-resource form of the SAME error class is its own
            // sentence, naming the member rather than a minimum.
            "GetDeploymentGroup",
            json!({"applicationName": "refusal-sentences", "deploymentGroupName": ""}),
            "DeploymentGroupNameRequiredException",
            "Deployment Group name is missing",
        ),
        (
            "GetDeployment",
            json!({}),
            "DeploymentIdRequiredException",
            "DeploymentId is required",
        ),
        (
            "GetDeployment",
            json!({"deploymentId": ""}),
            "DeploymentIdRequiredException",
            "DeploymentId is required",
        ),
        (
            "StopDeployment",
            json!({}),
            "DeploymentIdRequiredException",
            "DeploymentId is required",
        ),
        (
            "ContinueDeployment",
            json!({"deploymentId": "  "}),
            "DeploymentIdRequiredException",
            "DeploymentId is required",
        ),
        (
            "CreateDeploymentConfig",
            json!({}),
            "DeploymentConfigNameRequiredException",
            "Deployment Config name is missing",
        ),
        (
            "CreateDeploymentConfig",
            json!({"deploymentConfigName": "", "computePlatform": "Server"}),
            "DeploymentConfigNameRequiredException",
            "Deployment Config name is missing",
        ),
        (
            "GetDeploymentConfig",
            json!({}),
            "DeploymentConfigNameRequiredException",
            "Deployment Config name is missing",
        ),
        (
            "DeleteDeploymentConfig",
            json!({"deploymentConfigName": ""}),
            "DeploymentConfigNameRequiredException",
            "Deployment Config name is missing",
        ),
        (
            // An inline revision that states no document at all is the
            // malformed-revision refusal, worded as what the call was going to do
            // with the revision: only the call that REGISTERS one states the
            // registering.
            "RegisterApplicationRevision",
            json!({
                "applicationName": "refusal-sentences",
                "revision": string_revision(""),
            }),
            "InvalidRevisionException",
            "Content can not be empty when registering new revision",
        ),
        (
            "CreateDeployment",
            json!({
                "applicationName": "refusal-sentences",
                "deploymentGroupName": group,
                "revision": string_revision(""),
            }),
            "InvalidRevisionException",
            "Content and Sha256 value of the string can't both be empty",
        ),
    ];

    for (operation, request, code, expected) in cases {
        let case = format!("{operation} {request}");
        let answered = refused(&emulator, &case, operation, request, code).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
        assert!(
            !answered.contains("constraint"),
            "case {case:?}: a required-input refusal states the input, not a shape constraint, \
             got {answered:?}"
        );
    }
}

/// RULE: a continuation token this service never issued is refused with the fixed
/// sentence the listing that was called owns for that error class — one sentence
/// per listing, with the token itself, which is opaque, interpolated nowhere.
#[tokio::test]
async fn an_unissued_continuation_token_is_refused_with_its_listings_sentence() {
    /// What every listing but the revision one states.
    const INVALID_NEXT_TOKEN: &str =
        "Invalid continuation token. The token does not correspond to a valid request.";
    /// What the application-revision listing states: the bare sentence.
    const INVALID_NEXT_TOKEN_FOR_REVISIONS: &str = "Invalid continuation token";

    let emulator = Emulator::new();
    let group = seeded_group(&emulator, "token-sentences", "Server").await;

    // Rows differ along the operation whose listing the token was presented to
    // (every `@paginated` operation this service serves on state a client can
    // reach, per the crate root's `OPERATIONS.md`), including one whose listing
    // is empty, and along the SHAPE of the token: a value that is no token at
    // all, one that only looks like one, and one that is well formed but names
    // an item this listing does not carry.
    let tokens: &[&str] = &["not-a-token-this-service-issued", "p", "pZZZZ", "p6e6f6e65"];
    let listings: &[(&str, Value, &str)] = &[
        ("ListApplications", json!({}), INVALID_NEXT_TOKEN),
        (
            "ListApplicationRevisions",
            json!({"applicationName": "token-sentences"}),
            INVALID_NEXT_TOKEN_FOR_REVISIONS,
        ),
        ("ListDeploymentConfigs", json!({}), INVALID_NEXT_TOKEN),
        (
            "ListDeploymentGroups",
            json!({"applicationName": "token-sentences"}),
            INVALID_NEXT_TOKEN,
        ),
        (
            "ListDeployments",
            json!({"applicationName": "token-sentences", "deploymentGroupName": group}),
            INVALID_NEXT_TOKEN,
        ),
        ("ListOnPremisesInstances", json!({}), INVALID_NEXT_TOKEN),
        ("ListGitHubAccountTokenNames", json!({}), INVALID_NEXT_TOKEN),
    ];

    for (operation, base, expected) in listings {
        for token in tokens {
            let mut request = base.clone();
            request["nextToken"] = json!(token);
            let case = format!("{operation} with token {token:?}");
            let answered = refused(
                &emulator,
                &case,
                operation,
                request,
                "InvalidNextTokenException",
            )
            .await;
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}

/// RULE: a value the service will not accept is refused with the sentence that
/// error class owns for the fact the value failed — the LIMIT for a name past
/// its modelled maximum, and the value itself for a filter outside its modelled
/// value set — rather than with the constraint validator's echo of the member
/// path and the constraint expression.
#[tokio::test]
async fn an_unacceptable_value_states_the_fact_it_failed() {
    let emulator = Emulator::new();
    seeded_group(&emulator, "value-sentences", "Server").await;

    // `DeploymentGroupName` is modelled len 1..100
    // (`smithy_query(query="operation",operation="BatchGetDeploymentGroups")`),
    // so 100 characters is the last accepted length and 101 the first refused
    // one.
    let at_the_bound = "g".repeat(100);
    let past_the_bound = "g".repeat(101);

    let cases: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a batch naming a group one character past the maximum",
            "BatchGetDeploymentGroups",
            json!({
                "applicationName": "value-sentences",
                "deploymentGroupNames": [past_the_bound.clone()],
            }),
            "InvalidDeploymentGroupNameException",
            "Deployment Group names have a maximum length of 100.".to_string(),
        ),
        (
            "a batch whose SECOND entry is past the maximum",
            "BatchGetDeploymentGroups",
            json!({
                "applicationName": "value-sentences",
                "deploymentGroupNames": ["value-sentences-dg", past_the_bound.clone()],
            }),
            "InvalidDeploymentGroupNameException",
            "Deployment Group names have a maximum length of 100.".to_string(),
        ),
        (
            "a single-resource read of a name past the maximum",
            "GetDeploymentGroup",
            json!({
                "applicationName": "value-sentences",
                "deploymentGroupName": past_the_bound.clone(),
            }),
            "InvalidDeploymentGroupNameException",
            "Deployment Group names have a maximum length of 100.".to_string(),
        ),
        (
            "a deployed-state filter outside the value set",
            "ListApplicationRevisions",
            json!({"applicationName": "value-sentences", "deployed": "everything"}),
            "InvalidDeployedStateFilterException",
            "Invalid deployed state filter \"everything\"".to_string(),
        ),
        (
            // The value set is case-sensitive, so a value that differs only in
            // case is outside it and is stated as the caller sent it.
            "a deployed-state filter that differs only in case",
            "ListApplicationRevisions",
            json!({"applicationName": "value-sentences", "deployed": "Include"}),
            "InvalidDeployedStateFilterException",
            "Invalid deployed state filter \"Include\"".to_string(),
        ),
        (
            "a sort column the listing does not sort on",
            "ListApplicationRevisions",
            json!({"applicationName": "value-sentences", "sortBy": "revisionName"}),
            "InvalidSortByException",
            "Invalid column to sort by: \"revisionName\"".to_string(),
        ),
        (
            "a sort order outside the value set",
            "ListApplicationRevisions",
            json!({"applicationName": "value-sentences", "sortOrder": "sideways"}),
            "InvalidSortOrderException",
            "Invalid sort order: \"sideways\"".to_string(),
        ),
    ];

    for (case, operation, request, code, expected) in cases {
        let answered = refused(&emulator, case, operation, request, code).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
        assert!(
            !answered.contains("failed to satisfy"),
            "case {case:?}: the error states the fact the value failed, not the constraint \
             validator's clause, got {answered:?}"
        );
    }

    // At the bound, the length is not what the call is refused for: the name is
    // read, and the answer is about the group this application holds under it.
    let (status, body) = emulator
        .call(
            "GetDeploymentGroup",
            json!({
                "applicationName": "value-sentences",
                "deploymentGroupName": at_the_bound,
            }),
        )
        .await;
    assert_eq!(
        error_code(&body),
        "DeploymentGroupDoesNotExistException",
        "case a name AT the maximum: expected the read to look the name up, got {status} {body:?}"
    );

    // And every value the filter's set holds is accepted.
    // (`smithy_query(query="shape",shape="ListStateFilterAction")`: include |
    // exclude | ignore.)
    for deployed in ["include", "exclude", "ignore"] {
        let (status, body) = emulator
            .call(
                "ListApplicationRevisions",
                json!({"applicationName": "value-sentences", "deployed": deployed}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case the deployed filter {deployed:?}: expected the listing to serve it, got \
             {status} {body:?}"
        );
    }
}

/// RULE: a listing FILTER the request specified but left empty is refused with
/// the sentence stating that the filter was specified and says nothing — one
/// sentence per filter, naming the filter rather than echoing the value.
#[tokio::test]
async fn an_empty_listing_filter_is_refused_with_the_sentence_naming_it() {
    let emulator = Emulator::new();
    seeded_group(&emulator, "filter-sentences", "Server").await;

    // Rows differ along WHICH filter of the listing is empty, along whether the
    // other filter stands beside it, and along the error class each filter owns
    // (`smithy_query(query="operation",operation="ListApplicationRevisions")`:
    // InvalidBucketNameFilterException / InvalidKeyPrefixFilterException /
    // BucketNameFilterRequiredException).
    let cases: &[(&str, Value, &str, &str)] = &[
        (
            "an empty bucket filter",
            json!({"applicationName": "filter-sentences", "s3Bucket": ""}),
            "InvalidBucketNameFilterException",
            "S3 bucket name filter is specified but missing",
        ),
        (
            "an empty bucket filter beside a key prefix",
            json!({
                "applicationName": "filter-sentences",
                "s3Bucket": "",
                "s3KeyPrefix": "prod/",
            }),
            "InvalidBucketNameFilterException",
            "S3 bucket name filter is specified but missing",
        ),
        (
            "an empty key prefix filter",
            json!({
                "applicationName": "filter-sentences",
                "s3Bucket": "artifacts",
                "s3KeyPrefix": "",
            }),
            "InvalidKeyPrefixFilterException",
            "S3 object key prefix filter is specified but missing",
        ),
        (
            "a key prefix filter with no bucket to filter within",
            json!({"applicationName": "filter-sentences", "s3KeyPrefix": "prod/"}),
            "BucketNameFilterRequiredException",
            "S3 object key prefix filter specified without specifying bucket name",
        ),
    ];

    for (case, request, code, expected) in cases {
        let answered = refused(
            &emulator,
            case,
            "ListApplicationRevisions",
            request.clone(),
            code,
        )
        .await;
        assert_eq!(
            &answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
    }
}

/// RULE: the refusal of a deployment configuration something still uses names the
/// configuration and the holder of the reference by the IDS this service assigned
/// them, so the reference that blocks the delete is identifiable — never by the
/// caller-supplied names.
#[tokio::test]
async fn a_configuration_in_use_is_refused_by_the_ids_of_both_ends() {
    let emulator = Emulator::new();

    // Rows differ along the compute platform the configuration and the group that
    // holds it are on, and along how many groups hold the reference: one, and two
    // of the same application.
    let cases: &[(&str, &str, &str, usize)] = &[
        ("held-server", "Server", "cfg-held-server", 1),
        ("held-lambda", "Lambda", "cfg-held-lambda", 1),
        ("held-twice", "Server", "cfg-held-twice", 2),
    ];

    for (application, platform, config, holders) in cases {
        let config_id = emulator
            .ok(
                "CreateDeploymentConfig",
                json!({
                    "deploymentConfigName": config,
                    "computePlatform": platform,
                }),
            )
            .await["deploymentConfigId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !config_id.is_empty(),
            "case {config:?}: expected a minted deploymentConfigId"
        );
        seeded_group(&emulator, application, platform).await;

        // Every holder is a deployment group of this application that NAMES the
        // configuration; its own id is what the refusal has to report.
        let mut holder_ids: Vec<String> = Vec::new();
        for holder in 0..*holders {
            let name = format!("{application}-holder-{holder}");
            let created = emulator
                .ok(
                    "CreateDeploymentGroup",
                    {
                        let mut request = json!({
                            "applicationName": application,
                            "deploymentGroupName": name,
                            "serviceRoleArn": "arn:aws:iam::123456789012:role/CodeDeployRole",
                            "deploymentConfigName": config,
                        });
                        crate::codedeploy_lifecycle::require_platform_members(
                            platform,
                            &mut request,
                        );
                        request
                    },
                )
                .await;
            let id = created["deploymentGroupId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !id.is_empty(),
                "case {config:?}: expected a minted deploymentGroupId, got {created:?}"
            );
            holder_ids.push(id);
        }

        let case = format!("{config} held by {holders} group(s)");
        let answered = refused(
            &emulator,
            &case,
            "DeleteDeploymentConfig",
            json!({"deploymentConfigName": config}),
            "DeploymentConfigInUseException",
        )
        .await;
        // The sentence names ONE of the references that block the delete, and
        // every one of them is a group of this application, so the expectation is
        // the set of them rather than a guess at which the store reports.
        let expected: Vec<String> = holder_ids
            .iter()
            .map(|holder| {
                format!("Deployment configuration {config_id} is in use by Deployment Group {holder}")
            })
            .collect();
        assert!(
            expected.contains(&answered),
            "case {case:?}: expected one of {expected:?}, got {answered:?}"
        );
        assert!(
            !answered.contains(config),
            "case {case:?}: the sentence names the configuration by its id, not by the name the \
             caller sent, got {answered:?}"
        );

        // The reference goes away, and with it the refusal: the delete the
        // sentence pointed at is the one that was blocked. The replacement is a
        // configuration of the group's own compute platform.
        let replacement = all_at_once_config(platform).unwrap_or("CodeDeployDefault.AllAtOnce");
        for holder in 0..*holders {
            emulator
                .ok(
                    "UpdateDeploymentGroup",
                    json!({
                        "applicationName": application,
                        "currentDeploymentGroupName": format!("{application}-holder-{holder}"),
                        "deploymentConfigName": replacement,
                    }),
                )
                .await;
        }
        let (status, body) = emulator
            .call(
                "DeleteDeploymentConfig",
                json!({"deploymentConfigName": config}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a configuration no group names any more must be deletable, got \
             {status} {body:?}"
        );
    }
}
