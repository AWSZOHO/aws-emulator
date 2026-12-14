// SPDX-License-Identifier: CC0-1.0

//! What a stack whose `AWS::StepFunctions::StateMachine` holds its Amazon States Language
//! document in AMAZON S3 deploys, and what it reports when that object cannot be read — end to
//! end over each service's own wire, with Amazon S3 and AWS Step Functions mounted beside
//! CloudFormation on one engine.
//!
//! RULE under test: **a declared property that REFERENCES an Amazon S3 object holding the
//! definition — this type's `DefinitionS3Location`, naming the bucket, the key and the object
//! version — is resolved by reading that object and creating the resource with its bytes as the
//! definition, with `DefinitionSubstitutions` applied to the fetched document exactly as to an
//! inline one, so the state machine Step Functions holds is the one a declaration stating the
//! same text inline would create. An object the read cannot be given fails that resource with
//! what AMAZON S3 answered — that service's own sentence followed by its SDK's diagnostic of the
//! refused call — reported under the `HandlerErrorCode` class for a service that failed, and
//! rolls the stack back.**
//!
//! Why it matters: the reference is the standard way to ship a definition over the inline size
//! limit and the form the SAM transform's own `DefinitionUri` becomes, so a reference nothing
//! reads means no such workflow deploys at all — and the one failure a client does see has to
//! diagnose their object rather than this emulator.
//!
//! The rows differ along what the rule generalises over: WHICH form the reference is written in
//! (the members the type publishes, a nested key, an object version of its own), whether the
//! declaration states substitutions and whether every placeholder is named by one, and — for
//! the failures — WHAT makes the object unreadable (a key the bucket holds nothing under, a
//! bucket that is not there, text that addresses no object at all).
//!
//! Every expected value is either the text this suite staged in Amazon S3, a value the
//! declaration states, or the wording the answering services publish — never read back out of
//! the answer being checked.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::quoted_and_class;
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, router, xml_text,
};
use crate::stack_owned_secret_teardown::poll_to_terminal;
use crate::stack_resource_provisioning::s3;
use crate::step_functions_state_machine_replacement::sfn_json;

/// The role every declared machine runs its executions as, which the type requires.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// The property that references the object holding the definition, and the members it states —
/// the names `AWS::StepFunctions::StateMachine` publishes for them.
const DEFINITION_S3_LOCATION: &str = "DefinitionS3Location";

/// The statuses this suite waits for.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The `HandlerErrorCode` class a provider reports a failure of its OWN read under, a value of
/// the CloudFormation model's own `HandlerErrorCode` enum: the plugin has no mapping for the
/// exception, so the class is the one for a service that failed rather than for a refused
/// request.
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";

/// The SDK's own name for Amazon S3, as the exception an S3 client raises states it.
const S3_SERVICE: &str = "S3";

/// The sentences AMAZON S3 publishes for the two absences below, spelled out here rather than
/// taken from the emulator's own constants so the suite pins the wording and not the
/// implementation. Source: Amazon S3's "Error responses" list — `NoSuchKey` ("The specified key
/// does not exist.", HTTP 404) and `NoSuchBucket` ("The specified bucket does not exist", HTTP
/// 404).
const NO_SUCH_KEY_SENTENCE: &str = "The specified key does not exist.";
const NO_SUCH_BUCKET_SENTENCE: &str = "The specified bucket does not exist";
const ABSENT_STATUS: u16 = 404;

/// The status Step Functions reports a usable state machine in (`StateMachineStatus`: ACTIVE |
/// DELETING).
const ACTIVE: &str = "ACTIVE";

/// How long a poll below waits for an execution to leave `RUNNING`, and how long it pauses
/// between two looks. Generous: what is under test is the OUTCOME, never how fast the host
/// reaches it.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The bucket this suite stages its definitions in.
const BUCKET: &str = "sfn-definitions";

/// A definition document with `${Key}` placeholders in it, as a CI job publishes one: the
/// comment carries one placeholder and the `Pass` state's result another.
fn staged_document(comment: &str, result: &str) -> String {
    json!({
        "Comment": comment,
        "StartAt": "Done",
        "States": {"Done": {"Type": "Pass", "Result": {"ran": result}, "End": true}},
    })
    .to_string()
}

/// How a row writes its `DefinitionS3Location`.
#[derive(Debug, Clone, Copy)]
enum Reference {
    /// The `{Bucket, Key}` members the type publishes.
    Members,
    /// Those members plus the `Version` of the object to read.
    MembersWithVersion,
}

/// One state machine of the deployed stack.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    /// The name the declaration gives the machine, so the suite addresses exactly the machine
    /// the row declared.
    machine: &'static str,
    /// The key the row's definition is staged under.
    key: &'static str,
    /// The placeholders the staged document carries.
    comment: &'static str,
    result: &'static str,
    reference: Reference,
    /// The substitutions the declaration states, or `None` for a declaration stating none.
    substitutions: Option<Value>,
    /// The definition Step Functions must hold, and the output a run of it must produce.
    expected_comment: &'static str,
    expected_result: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the members the type publishes, every placeholder substituted",
            logical_id: "Substituted",
            machine: "s3-definition-substituted",
            key: "workflows/substituted.asl.json",
            comment: "${Label}",
            result: "${Outcome}",
            reference: Reference::Members,
            substitutions: Some(json!({"Label": "from-the-object", "Outcome": "substituted"})),
            expected_comment: "from-the-object",
            expected_result: "substituted",
        },
        Row {
            // A declaration stating NO substitutions at all: the object's bytes are the
            // definition as they stand.
            case: "a nested key and no substitutions at all",
            logical_id: "Verbatim",
            machine: "s3-definition-verbatim",
            key: "workflows/nested/path/verbatim.asl.json",
            comment: "a definition with no placeholders",
            result: "verbatim",
            reference: Reference::Members,
            substitutions: None,
            expected_comment: "a definition with no placeholders",
            expected_result: "verbatim",
        },
        Row {
            // A placeholder no substitution names is the document's own text, left as it
            // stands — the same rule an inline definition is held to.
            case: "a placeholder no substitution names, left as it stands",
            logical_id: "PartlySubstituted",
            machine: "s3-definition-partly-substituted",
            key: "workflows/partly.asl.json",
            comment: "${Unnamed}",
            result: "${Outcome}",
            reference: Reference::Members,
            substitutions: Some(json!({"Outcome": "partly"})),
            expected_comment: "${Unnamed}",
            expected_result: "partly",
        },
        Row {
            // The reference names an object VERSION, so the definition deployed is the one
            // that version holds rather than whatever the key holds now.
            case: "a reference naming an earlier object version",
            logical_id: "Versioned",
            machine: "s3-definition-versioned",
            key: "workflows/versioned.asl.json",
            comment: "the first version",
            result: "first-version",
            reference: Reference::MembersWithVersion,
            substitutions: None,
            expected_comment: "the first version",
            expected_result: "first-version",
        },
    ]
}

/// The document a row's declaration asks Step Functions to hold: the staged document with the
/// row's substitutions applied.
fn expected_definition(row: &Row) -> String {
    staged_document(row.expected_comment, row.expected_result)
}

/// Create `bucket`, asserting Amazon S3 took the write.
async fn create_bucket(case: &str, router: &MultiServiceRouter, bucket: &str) {
    let created = s3(router, "PUT", &format!("/{bucket}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected Amazon S3 to create {bucket:?}, got {} with {:?}",
        created.status,
        created.body
    );
}

/// Turn versioning on for `bucket`, so an object staged in it carries a version id of its own.
async fn enable_versioning(case: &str, router: &MultiServiceRouter, bucket: &str) {
    let body = b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>";
    let answered = s3(router, "PUT", &format!("/{bucket}?versioning"), body).await;
    assert!(
        (200..300).contains(&answered.status),
        "case {case:?}: expected Amazon S3 to enable versioning on {bucket:?}, got {} with {:?}",
        answered.status,
        answered.body
    );
}

/// Stage `document` under `key` and answer the version id Amazon S3 reports for the write.
async fn stage(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    document: &str,
) -> Option<String> {
    let staged = s3(
        router,
        "PUT",
        &format!("/{bucket}/{key}"),
        document.as_bytes(),
    )
    .await;
    assert!(
        (200..300).contains(&staged.status),
        "case {case:?}: expected Amazon S3 to hold {key:?} in {bucket:?}, got {} with {:?}",
        staged.status,
        staged.body
    );
    staged.header("x-amz-version-id")
}

/// One row's resource declaration, as the template carries it.
fn declaration(row: &Row, version: Option<&str>) -> Value {
    let mut location = Map::new();
    location.insert("Bucket".to_string(), json!(BUCKET));
    location.insert("Key".to_string(), json!(row.key));
    if matches!(row.reference, Reference::MembersWithVersion) {
        let version = version.expect("the row's object was staged in a versioned bucket");
        location.insert("Version".to_string(), json!(version));
    }
    let mut properties = Map::new();
    properties.insert("StateMachineName".to_string(), json!(row.machine));
    properties.insert("RoleArn".to_string(), json!(ROLE_ARN));
    properties.insert(
        DEFINITION_S3_LOCATION.to_string(),
        Value::Object(location),
    );
    if let Some(substitutions) = &row.substitutions {
        properties.insert("DefinitionSubstitutions".to_string(), substitutions.clone());
    }
    json!({
        "Type": "AWS::StepFunctions::StateMachine",
        "Properties": Value::Object(properties),
    })
}

/// The physical id the stack publishes for `logical_id`, which for this type is the machine's
/// ARN.
async fn physical_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResource({logical_id}) answered {status} with {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// What Step Functions reports for `arn` right now.
async fn described(case: &str, router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, document) = sfn_json(
        router,
        "DescribeStateMachine",
        &json!({"stateMachineArn": arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStateMachine({arn}) answered {status} with {document}"
    );
    document
}

/// Start an execution against `arn`, poll until it leaves `RUNNING`, and answer the record it
/// settled in. Waits for the CONDITION: each attempt looks again.
async fn ran(case: &str, router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, started) = sfn_json(router, "StartExecution", &json!({"stateMachineArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartExecution({arn}) answered {status} with {started}"
    );
    let execution = started
        .get("executionArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected StartExecution to report an executionArn, got {started}")
        })
        .to_string();
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, record) = sfn_json(
            router,
            "DescribeExecution",
            &json!({"executionArn": execution}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeExecution({execution}) answered {status} with {record}"
        );
        if record.get("status").and_then(Value::as_str) != Some("RUNNING") {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to reach a terminal status, got {record}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a `DefinitionS3Location` is resolved by reading the object it addresses, the
/// declaration's substitutions are applied to the document that read served, and the machine
/// Step Functions holds runs that workflow.
#[tokio::test]
async fn a_definition_staged_in_s3_is_deployed_substituted_and_runs() {
    let router = router();
    let stack = "sfn-definition-from-s3";
    let rows = rows();

    create_bucket("the staged definitions", &router, BUCKET).await;
    enable_versioning("the staged definitions", &router, BUCKET).await;

    let mut resources = Map::new();
    for row in &rows {
        let version = stage(
            row.case,
            &router,
            BUCKET,
            row.key,
            &staged_document(row.comment, row.result),
        )
        .await;
        if matches!(row.reference, Reference::MembersWithVersion) {
            // A SECOND version under the same key, written after the one the declaration
            // names: a reference that honours the version reads the first, so the definition
            // deployed cannot be whatever the key holds now.
            stage(
                row.case,
                &router,
                BUCKET,
                row.key,
                &staged_document("the second version", "second-version"),
            )
            .await;
        }
        resources.insert(
            row.logical_id.to_string(),
            declaration(row, version.as_deref()),
        );
    }
    let template = json!({"Resources": Value::Object(resources)}).to_string();

    let (status, body) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "expected CreateStack to be accepted, got {status} with {body}"
    );
    let settled = poll_to_terminal(&router, "the deployment", stack).await;
    let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        reached, CREATE_COMPLETE,
        "expected the create to complete, got {reached:?} in {settled}"
    );

    for row in &rows {
        let case = row.case;
        let arn = physical_id(case, &router, stack, row.logical_id).await;
        let machine = described(case, &router, &arn).await;
        assert_eq!(
            machine.get("definition").and_then(Value::as_str),
            Some(expected_definition(row).as_str()),
            "case {case:?}: expected the staged document with the declared substitutions \
             applied, got {machine}"
        );
        assert_eq!(
            machine.get("status").and_then(Value::as_str),
            Some(ACTIVE),
            "case {case:?}: expected the machine to be usable, got {machine}"
        );

        let record = ran(case, &router, &arn).await;
        assert_eq!(
            record.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected a run of the deployed workflow to succeed, got {record}"
        );
        let output: Value = record
            .get("output")
            .and_then(Value::as_str)
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or(Value::Null);
        assert_eq!(
            output,
            json!({"ran": row.expected_result}),
            "case {case:?}: expected the run to produce what the staged definition states, got \
             {record}"
        );
    }
}

/// One failure row: what makes the object unreadable, and what the resource must report.
struct Failure {
    case: &'static str,
    stack: &'static str,
    machine: &'static str,
    /// The reference the declaration states.
    location: fn() -> Value,
    /// The sentence the quoted exception must open with, and the status Amazon S3 answered —
    /// `None` for a failure no read of that service reached, which the provider words itself.
    answered: Option<(&'static str, u16)>,
    /// The whole quoted exception, for a failure the provider words itself.
    worded: Option<&'static str>,
}

fn failures() -> Vec<Failure> {
    vec![
        Failure {
            case: "a key the bucket holds nothing under",
            stack: "sfn-definition-missing-key",
            machine: "s3-definition-missing-key",
            location: || json!({"Bucket": BUCKET, "Key": "workflows/absent.asl.json"}),
            answered: Some((NO_SUCH_KEY_SENTENCE, ABSENT_STATUS)),
            worded: None,
        },
        Failure {
            case: "a bucket that is not there",
            stack: "sfn-definition-missing-bucket",
            machine: "s3-definition-missing-bucket",
            location: || json!({"Bucket": "no-such-definitions", "Key": "workflows/w.asl.json"}),
            answered: Some((NO_SUCH_BUCKET_SENTENCE, ABSENT_STATUS)),
            worded: None,
        },
        Failure {
            case: "text that addresses no object at all",
            stack: "sfn-definition-unaddressed",
            machine: "s3-definition-unaddressed",
            location: || json!("workflows/w.asl.json"),
            answered: None,
            // The sentence this service words about a member carrying text that references no
            // readable object, naming the member it is about.
            worded: Some(
                "DefinitionS3Location must reference a valid S3 object to which you have access.",
            ),
        },
    ]
}

/// Hold what the read reported to the shape an Amazon S3 client raises — that service's own
/// sentence, then its SDK's diagnostic of the refused call (the name it gives the service, the
/// HTTP status, the two ids an S3 answer carries and the attempts the SDK made) — and answer the
/// sentence.
fn asserted_s3_exception(case: &str, reported: &str, status: u16) -> String {
    const DIAGNOSTIC: &str = " (Service: ";
    const ATTEMPTS: &str = ") (SDK Attempt Count: ";
    let (sentence, diagnostic) = reported.rsplit_once(DIAGNOSTIC).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the SDK diagnostic after Amazon S3's own sentence, got \
             {reported:?}"
        )
    });
    let (envelope, attempts) = diagnostic.split_once(ATTEMPTS).unwrap_or_else(|| {
        panic!("case {case:?}: expected the attempt count this SDK words, got {reported:?}")
    });
    let fields: Vec<&str> = envelope.split(", ").collect();
    assert_eq!(
        fields.len(),
        4,
        "case {case:?}: expected the service, the status and both ids an Amazon S3 answer \
         carries, got {envelope:?}"
    );
    assert_eq!(
        fields[0], S3_SERVICE,
        "case {case:?}: expected the SDK's own name for Amazon S3, got {:?}",
        fields[0]
    );
    assert_eq!(
        fields[1],
        format!("Status Code: {status}"),
        "case {case:?}: expected the status Amazon S3 answered, got {:?}",
        fields[1]
    );
    for (field, label) in [(fields[2], "Request ID: "), (fields[3], "Extended Request ID: ")] {
        let id = field.strip_prefix(label).unwrap_or_else(|| {
            panic!("case {case:?}: expected a {label:?} in the diagnostic, got {field:?}")
        });
        assert!(
            !id.is_empty() && id.chars().all(|held| held.is_ascii_alphanumeric()),
            "case {case:?}: expected the opaque id an Amazon S3 answer carries, got {id:?}"
        );
    }
    let counted = attempts
        .strip_suffix(')')
        .and_then(|counted| counted.parse::<u32>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a whole attempt count, got {attempts:?}")
        });
    assert!(
        counted >= 1,
        "case {case:?}: expected at least the one attempt the SDK was asked for, got {counted}"
    );
    sentence.to_string()
}

/// The names of the state machines Step Functions holds right now.
async fn machine_names(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let (status, listed) = sfn_json(router, "ListStateMachines", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListStateMachines answered {status} with {listed}"
    );
    listed
        .get("stateMachines")
        .and_then(Value::as_array)
        .map(|machines| {
            machines
                .iter()
                .filter_map(|machine| machine.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a reference the provider could not read fails the resource with what AMAZON S3
/// answered — that service's own sentence with its SDK's diagnostic of the refused call — under
/// the `HandlerErrorCode` class for a service that failed, rolling the stack back with no state
/// machine created.
#[tokio::test]
async fn an_unreadable_definition_object_fails_the_resource_with_what_amazon_s3_answered() {
    let router = router();
    create_bucket("the staged definitions", &router, BUCKET).await;

    for failure in failures() {
        let case = failure.case;
        let logical_id = "Workflow";
        let template = json!({
            "Resources": {
                logical_id: {
                    "Type": "AWS::StepFunctions::StateMachine",
                    "Properties": {
                        "StateMachineName": failure.machine,
                        "RoleArn": ROLE_ARN,
                        DEFINITION_S3_LOCATION: (failure.location)(),
                    },
                },
            },
        })
        .to_string();

        let (status, body) = create_stack(&router, failure.stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to be accepted, got {status} with {body}"
        );
        let settled = poll_to_terminal(&router, case, failure.stack).await;
        let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed read to roll the stack back, got {reached:?} in \
             {settled}"
        );

        let reason =
            resource_event_reason(&router, failure.stack, logical_id, CREATE_FAILED).await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, GENERAL_SERVICE_EXCEPTION,
            "case {case:?}: expected the class the plugin reports an exception it cannot map \
             under, got {class:?} in {reason:?}"
        );
        match (failure.answered, failure.worded) {
            (Some((sentence, status)), _) => {
                let reported = asserted_s3_exception(case, &quoted, status);
                assert_eq!(
                    reported, sentence,
                    "case {case:?}: expected Amazon S3's own sentence, got {reported:?}"
                );
            }
            (None, Some(worded)) => assert_eq!(
                quoted, worded,
                "case {case:?}: expected the sentence this service words about a member that \
                 references no readable object, got {quoted:?}"
            ),
            (None, None) => panic!("case {case:?}: the row states what the failure must report"),
        }

        let held = machine_names(case, &router).await;
        assert!(
            !held.iter().any(|name| name == failure.machine),
            "case {case:?}: expected no state machine to have been created, Step Functions holds \
             {held:?}"
        );
    }
}
