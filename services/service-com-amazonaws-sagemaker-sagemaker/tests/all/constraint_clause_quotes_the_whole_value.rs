// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the VALUE half of a constraint clause: the bytes the caller
//! submitted, however long they were.
//!
//! The RULE under test: a `ValidationException` clause reports the offending input back —
//! `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>` — and the
//! value between the quotes is the one the request carried, byte for byte, with no ceiling of
//! the server's own on it and no marker in place of the part it did not keep. The framework's
//! own constraint walk stores a byte-bounded prefix closed with `... [<n> bytes]` instead
//! (`vendor/smithy-schema-server/src/constraints.rs`), which is wire text AWS never emits, so
//! a value one character past a modelled `@length` maximum of 256 or more is exactly where the
//! difference showed.
//!
//! The rows span what the rule generalises over: the SIZE of the rejected value (a short one
//! the walk never elided, one character past a 256, a 1023, a 1024 and a 1025 maximum, and one
//! past 8192), the member and its KIND (a name, a description, a filter, a pagination token),
//! the FORM of the value (a plain name, a hyphenated name, an ARN, prose), the operation class
//! (a describe, a delete, two creates, two lists) and how many clauses one value breaks (one,
//! and two for a value outside both a `@length` and a `@pattern`).
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! harness `inference_deployment_lifecycle` declares, so what these tests exercise is what a
//! real SDK client gets.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};
use crate::rejection_fidelity::{clause, length_at_most, pattern_requirement, violations};

/// The two renderings the framework's own walk puts in place of a value it did not keep in
/// full, neither of which AWS ever emits.
const ELISION: [&str; 2] = ["... [", " bytes]"];

/// A name of `length` characters that stays inside a `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,N}$`
/// expression however long it is: alphanumerics separated by single hyphens, and never a
/// hyphen at either end, so what such a value breaks is the `@length` bound alone and not the
/// expression's bounded repetition of ALPHANUMERIC groups.
///
/// What it is for: a value past a `@length` maximum alone, so the refusal carries exactly one
/// clause.
fn hyphenated(length: usize) -> String {
    let mut name: String = (0..length)
        .map(|position| if position % 2 == 0 { 'a' } else { '-' })
        .collect();
    if name.ends_with('-') {
        name.pop();
        name.push('a');
    }
    name
}

/// A `DeletePipeline` client request token inside its modelled `@length 32..128`
/// (`smithy_query(query="operation",operation="DeletePipeline")`), so the only clause such a
/// request can carry is the one about the pipeline name.
const DELETE_TOKEN: &str = "6f1b9b2c7a8d4e5f9013245768abcdef";

/// RULE: a constraint clause quotes the value the request carried in full, whatever its
/// length, whichever member and operation it is about, and however many constraints that one
/// value broke.
#[tokio::test]
async fn a_constraint_clause_quotes_the_whole_submitted_value() {
    let emulator = Emulator::new();

    // Sources for each bound and expression below:
    // `smithy_query(query="shape",shape="ContextNameOrArn")` — `@length 1..256` and
    // `^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:context\/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,119})$`;
    // `smithy_query(query="shape",shape="PipelineName")` — `@length 1..256`;
    // `smithy_query(query="shape",shape="ExperimentEntityNameOrArn")` — `@length 1..256`;
    // `smithy_query(query="shape",shape="EntityDescription")` — `@length 0..1024`;
    // `smithy_query(query="shape",shape="HubDescription")` — `@length 0..1023`;
    // `smithy_query(query="shape",shape="String256")` — `@length 0..256`;
    // `smithy_query(query="shape",shape="NextToken")` — `@length 0..8192`.
    let over_the_name_bound = "a".repeat(257);
    let short_name = "not a context name";
    let hyphenated_pipeline = hyphenated(257);
    let trial_component_prefix =
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:experiment-trial-component/");
    let trial_component_arn = format!(
        "{trial_component_prefix}{}",
        hyphenated(257 - trial_component_prefix.len())
    );
    let group_description = "Model group length edge ".repeat(43)[..1025].to_string();
    let hub_description = "Edge".repeat(256);
    let artifact_type = "t".repeat(257);
    let next_token = "A".repeat(8193);
    let context_expression =
        r"(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:context\/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,119})";

    // (case, operation, body, the whole message the service states)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a context name one character past its maximum, outside its expression too",
            "DescribeContext",
            json!({ "ContextName": over_the_name_bound }),
            violations(&[
                clause(&over_the_name_bound, "contextName", &length_at_most(256)),
                clause(
                    &over_the_name_bound,
                    "contextName",
                    &pattern_requirement(context_expression),
                ),
            ]),
        ),
        (
            "a short context name the walk never elided",
            "DescribeContext",
            json!({ "ContextName": short_name }),
            violations(&[clause(
                short_name,
                "contextName",
                &pattern_requirement(context_expression),
            )]),
        ),
        (
            "a pipeline name one character past its maximum",
            "DeletePipeline",
            json!({
                "PipelineName": hyphenated_pipeline,
                "ClientRequestToken": DELETE_TOKEN,
            }),
            violations(&[clause(
                &hyphenated_pipeline,
                "pipelineName",
                &length_at_most(256),
            )]),
        ),
        (
            "an ARN-form trial component name one character past its maximum",
            "DescribeTrialComponent",
            json!({ "TrialComponentName": trial_component_arn }),
            violations(&[clause(
                &trial_component_arn,
                "trialComponentName",
                &length_at_most(256),
            )]),
        ),
        (
            "a model package group description one character past its maximum",
            "CreateModelPackageGroup",
            json!({
                "ModelPackageGroupName": "length-edge-group",
                "ModelPackageGroupDescription": group_description,
            }),
            violations(&[clause(
                &group_description,
                "modelPackageGroupDescription",
                &length_at_most(1024),
            )]),
        ),
        (
            "a hub description one character past its maximum",
            "CreateHub",
            json!({
                "HubName": "length-edge-hub",
                "HubDescription": hub_description,
            }),
            violations(&[clause(
                &hub_description,
                "hubDescription",
                &length_at_most(1023),
            )]),
        ),
        (
            "an artifact type filter one character past its maximum",
            "ListArtifacts",
            json!({ "ArtifactType": artifact_type }),
            violations(&[clause(
                &artifact_type,
                "artifactType",
                &length_at_most(256),
            )]),
        ),
        (
            "a pagination token one character past its maximum",
            "ListTransformJobs",
            json!({ "NextToken": next_token }),
            violations(&[clause(&next_token, "nextToken", &length_at_most(8192))]),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, refused) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {refused}"
        );
        let stated = message(&refused);
        for marker in ELISION {
            assert!(
                !stated.contains(marker),
                "case {case:?}: a clause carries no {marker:?} marker, got {stated:?}"
            );
        }
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: the bound itself is unchanged by what a clause quotes — a value AT a modelled
/// maximum is inside it and no constraint clause is stated for it at all.
#[tokio::test]
async fn a_value_at_its_maximum_breaks_no_constraint() {
    let emulator = Emulator::new();

    // One character SHORT of each refusal above: the published maximum itself. What each
    // operation then answers is its own business — a reader reports the resource it did not
    // find — so what is asserted is that no clause was stated.
    let context_prefix = format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:context/");
    let context_at_the_bound = format!(
        "{context_prefix}{}",
        hyphenated(256 - context_prefix.len())
    );
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a context name at its maximum",
            "DescribeContext",
            json!({ "ContextName": context_at_the_bound }),
        ),
        (
            "a pipeline name at its maximum",
            "DeletePipeline",
            json!({ "PipelineName": "a".repeat(256), "ClientRequestToken": DELETE_TOKEN }),
        ),
        (
            "a hub description at its maximum",
            "CreateHub",
            json!({ "HubName": "at-the-bound-hub", "HubDescription": "E".repeat(1023) }),
        ),
        (
            "an artifact type filter at its maximum",
            "ListArtifacts",
            json!({ "ArtifactType": "t".repeat(256) }),
        ),
        (
            "a pagination token at its maximum",
            "ListTransformJobs",
            json!({ "NextToken": "A".repeat(8192) }),
        ),
    ];

    for (case, operation, body) in rows {
        let (_, answered) = emulator.call(operation, &body).await;
        let stated = message(&answered);
        assert!(
            !stated.contains("failed to satisfy constraint"),
            "case {case:?}: a value at its maximum is inside it, got {stated:?}"
        );
    }
}
