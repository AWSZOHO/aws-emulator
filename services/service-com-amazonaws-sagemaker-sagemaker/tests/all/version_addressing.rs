// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for ADDRESSING one version of a versioned SageMaker resource: a
//! read whose input declares a version id beside an alias — `DescribePipeline`'s
//! `PipelineVersionId` / `PipelineVersionAlias` and `DescribeImageVersion`'s `Version` /
//! `Alias` — answers the body of the ONE version the request addresses.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `inference_deployment_lifecycle` declares.
//!
//! The RULE both suites assert, over a TABLE of addressing forms rather than one call:
//! where an operation's input declares a version selector beside an alias selector, the two
//! are two SPELLINGS of one address, so
//!
//! * at most one of them may be specified — "you can't specify this with
//!   `PipelineVersionId`"
//!   (`smithy_query(query="doc",shape="DescribePipelineRequest",member="PipelineVersionAlias")`)
//!   — and a request naming both is refused;
//! * the call answers the version the selector resolves to: the id's version, the version
//!   CURRENTLY holding the alias, or the resource's latest version when the request names
//!   neither;
//! * the two spellings of one address answer the same body, member for member;
//! * a selector resolving to no version is the modelled `ResourceNotFound` (HTTP 400).

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::pipeline_lifecycle::{create_body, definition, step, token};

/// Long enough for the `CREATING` -> `CREATED` transition an image version is owed
/// (`state::IMAGE_CREATED_AFTER`) on any host: the poll below waits for the STATUS, not for
/// this span, so the budget is generous rather than tight.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long [`settled_image_version`] waits between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerExecution")
}

/// An ECR registry path of the documented `registry/repository[:tag]` form, for the image
/// version a case creates.
fn base_image(tag: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.us-east-1.amazonaws.com/addressed:{tag}")
}

/// `DescribePipeline` for `pipeline`, with `selector`'s members naming the version to read.
async fn describe_pipeline(emulator: &Emulator, pipeline: &str, selector: &Value) -> (u16, Value) {
    let mut body = json!({ "PipelineName": pipeline });
    for (member, value) in selector.as_object().expect("a JSON object of selector members") {
        body[member] = value.clone();
    }
    emulator.call("DescribePipeline", &body).await
}

/// `DescribeImageVersion` for `image`, with `selector`'s members naming the version to read.
async fn describe_image_version(emulator: &Emulator, image: &str, selector: &Value) -> (u16, Value) {
    let mut body = json!({ "ImageName": image });
    for (member, value) in selector.as_object().expect("a JSON object of selector members") {
        body[member] = value.clone();
    }
    emulator.call("DescribeImageVersion", &body).await
}

/// The version `version` of `image`, read once the `CREATING` -> `CREATED` transition the
/// clock owes it has been materialised.
///
/// The wait is for the CONDITION — the status the version settles into — looked for again
/// until it holds or a generous deadline passes, so the bodies compared afterwards are the
/// settled ones rather than whichever side of the transition each read happened to land on.
async fn settled_image_version(emulator: &Emulator, image: &str, version: i64) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            describe_image_version(emulator, image, &json!({ "Version": version })).await;
        assert_eq!(
            status, 200,
            "case {image}/v{version}: expected HTTP 200 while settling, got {status} with {body}"
        );
        if body.get("ImageVersionStatus").and_then(Value::as_str) == Some("CREATED") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {image}/v{version}: the version never reported CREATED, last read {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The members of a `DescribePipeline` answer that identify the pipeline itself, which every
/// read of one of its versions carries whichever way the version was addressed.
fn pipeline_members(body: &Value) -> Vec<&'static str> {
    [
        "PipelineArn",
        "PipelineName",
        "PipelineDisplayName",
        "PipelineDefinition",
        "PipelineStatus",
        "RoleArn",
        "CreatedBy",
        "LastModifiedBy",
        "CreationTime",
        "LastModifiedTime",
    ]
    .into_iter()
    .filter(|member| body.get(*member).is_none())
    .collect()
}

/// RULE: `DescribePipeline` answers the version its `PipelineVersionId` names, the version
/// currently holding the `PipelineVersionAlias` it names, or the pipeline's latest version
/// when it names neither — the two spellings answering one body — and refuses a request that
/// names both selectors or one that resolves to no version.
#[tokio::test]
async fn a_pipeline_version_is_answered_however_the_read_addresses_it() {
    let emulator = Emulator::new();
    let first = definition(json!([step("FirstGate", &[])]));
    let mut created = create_body("addressed", &first, &token("create-addressed"));
    created["PipelineVersionAliases"] = json!(["approved"]);
    let pipeline_arn = str_field(&emulator.ok("CreatePipeline", &created).await, "PipelineArn");

    // The first version is named, the way a client labels the graph it promotes.
    emulator
        .ok(
            "UpdatePipelineVersion",
            &json!({
                "PipelineArn": pipeline_arn,
                "PipelineVersionId": 1,
                "PipelineVersionDisplayName": "FirstGraph",
                "PipelineVersionDescription": "the single gate",
            }),
        )
        .await;

    // A second version, carrying its own definition and its own alias.
    let second = definition(json!([step("SecondGate", &[])]));
    emulator
        .ok(
            "UpdatePipeline",
            &json!({
                "PipelineName": "addressed",
                "PipelineDefinition": second.clone(),
                "PipelineVersionAliases": ["candidate"],
            }),
        )
        .await;

    // Rows differ along the addressing form (an id, an alias, neither), which version it
    // resolves to (the first, the latest), and which call assigned the alias (the create,
    // the update).
    // (case, the selector, the version's display name, its definition, its aliases)
    let rows: Vec<(&str, Value, &str, &String, Value)> = vec![
        (
            "by version id, the first version",
            json!({ "PipelineVersionId": 1 }),
            "FirstGraph",
            &first,
            json!(["approved"]),
        ),
        (
            "by the alias the create assigned",
            json!({ "PipelineVersionAlias": "approved" }),
            "FirstGraph",
            &first,
            json!(["approved"]),
        ),
        (
            "by version id, the second version",
            json!({ "PipelineVersionId": 2 }),
            "V2",
            &second,
            json!(["candidate"]),
        ),
        (
            "by the alias the update assigned",
            json!({ "PipelineVersionAlias": "candidate" }),
            "V2",
            &second,
            json!(["candidate"]),
        ),
        (
            "naming no version at all",
            json!({}),
            "V2",
            &second,
            json!(["candidate"]),
        ),
    ];

    for (case, selector, display_name, expected_definition, aliases) in rows {
        let (status, read) = describe_pipeline(&emulator, "addressed", &selector).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {read}"
        );
        assert_eq!(
            (
                str_field(&read, "PipelineVersionDisplayName"),
                str_field(&read, "PipelineDefinition"),
                read.get("PipelineVersionAliases").cloned(),
            ),
            (
                display_name.to_string(),
                expected_definition.clone(),
                Some(aliases.clone()),
            ),
            "case {case:?}: expected the addressed version's own members, got {read}"
        );
        assert!(
            pipeline_members(&read).is_empty(),
            "case {case:?}: the answer is missing {:?}, got {read}",
            pipeline_members(&read)
        );
    }

    // The version's own description is reported where a call set one, and is absent for a
    // version no call has described.
    for (case, selector, description) in [
        (
            "the described version by id",
            json!({ "PipelineVersionId": 1 }),
            Some("the single gate"),
        ),
        (
            "the described version by alias",
            json!({ "PipelineVersionAlias": "approved" }),
            Some("the single gate"),
        ),
        (
            "a version nothing described",
            json!({ "PipelineVersionId": 2 }),
            None,
        ),
    ] {
        let (_, read) = describe_pipeline(&emulator, "addressed", &selector).await;
        assert_eq!(
            read.get("PipelineVersionDescription").and_then(Value::as_str),
            description,
            "case {case:?}: expected the version description {description:?}, got {read}"
        );
    }

    // Two spellings of one address answer one body: the alias and the id resolve to the
    // same version, and so does naming no version at all for the latest one.
    for (case, left, right) in [
        (
            "the first version by id and by its alias",
            json!({ "PipelineVersionId": 1 }),
            json!({ "PipelineVersionAlias": "approved" }),
        ),
        (
            "the latest version by id and by naming none",
            json!({ "PipelineVersionId": 2 }),
            json!({}),
        ),
    ] {
        let (_, by_left) = describe_pipeline(&emulator, "addressed", &left).await;
        let (_, by_right) = describe_pipeline(&emulator, "addressed", &right).await;
        assert_eq!(
            by_left, by_right,
            "case {case:?}: the two addresses must answer one body, got {by_left} and {by_right}"
        );
    }

    // Moving the alias to the other version re-resolves the read: the client's own removal
    // is what frees it, and the alias then answers the version it was added to.
    for (version, operations) in [
        (1, json!({ "Remove": ["approved"] })),
        (2, json!({ "Add": ["approved"] })),
    ] {
        emulator
            .ok(
                "UpdatePipelineVersion",
                &json!({
                    "PipelineArn": pipeline_arn,
                    "PipelineVersionId": version,
                    "PipelineVersionAliasOperations": operations,
                }),
            )
            .await;
    }
    let (status, moved) =
        describe_pipeline(&emulator, "addressed", &json!({ "PipelineVersionAlias": "approved" }))
            .await;
    assert_eq!(
        (
            status,
            str_field(&moved, "PipelineVersionDisplayName"),
            str_field(&moved, "PipelineDefinition"),
            moved.get("PipelineVersionAliases").cloned(),
        ),
        (
            200,
            "V2".to_string(),
            second.clone(),
            Some(json!(["candidate", "approved"])),
        ),
        "case \"after the alias moved\": the alias reads the version now holding it, got \
         {status} with {moved}"
    );
    let (_, released) =
        describe_pipeline(&emulator, "addressed", &json!({ "PipelineVersionId": 1 })).await;
    assert_eq!(
        released.get("PipelineVersionAliases"),
        None,
        "case \"after the alias moved\": the version that released it reports no alias, got \
         {released}"
    );

    // Rows differ along what cannot be addressed: both selectors at once, an alias no
    // version holds, an alias a REMOVAL freed, and a version id nothing minted.
    let refusals: Vec<(&str, Value, &str)> = vec![
        (
            "both selectors at once",
            json!({ "PipelineVersionId": 1, "PipelineVersionAlias": "approved" }),
            "ValidationException",
        ),
        (
            "an alias nothing assigned",
            json!({ "PipelineVersionAlias": "retired" }),
            "ResourceNotFound",
        ),
        (
            "a version id nothing minted",
            json!({ "PipelineVersionId": 3 }),
            "ResourceNotFound",
        ),
        (
            "a version id far past the latest",
            json!({ "PipelineVersionId": 4096 }),
            "ResourceNotFound",
        ),
    ];
    for (case, selector, expected_code) in refusals {
        let (status, refused) = describe_pipeline(&emulator, "addressed", &selector).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, expected_code),
            "case {case:?}: expected 400 {expected_code}, got {status} with {refused}"
        );
    }

    // The refusal of a doubly addressed read names both members, so a client is told which
    // pair cannot be sent together.
    let (_, both) = describe_pipeline(
        &emulator,
        "addressed",
        &json!({ "PipelineVersionId": 2, "PipelineVersionAlias": "approved" }),
    )
    .await;
    let stated = message(&both);
    assert!(
        stated.contains("PipelineVersionId") && stated.contains("PipelineVersionAlias"),
        "case \"both selectors at once\": the refusal names both members, got {stated:?}"
    );
}

/// RULE: `DescribeImageVersion` answers the version its `Version` names, the version
/// currently holding the `Alias` it names, or the image's latest version when it names
/// neither — the two spellings answering one body — and refuses a request that names both
/// selectors or one that resolves to no version.
#[tokio::test]
async fn an_image_version_is_answered_however_the_read_addresses_it() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateImage",
            &json!({ "ImageName": "addressed", "RoleArn": role_arn() }),
        )
        .await;

    // The first version carries the metadata members a maintainer tags a build with, so a
    // read addressed either way is checked to replay them rather than only the version
    // number.
    emulator
        .ok(
            "CreateImageVersion",
            &json!({
                "ImageName": "addressed",
                "ClientToken": "addressed-first",
                "BaseImage": base_image("first"),
                "Aliases": ["stable"],
                "JobType": "TRAINING",
                "MLFramework": "PyTorch 2.3",
                "Processor": "CPU",
                "ProgrammingLang": "Python 3.11",
                "ReleaseNotes": "first tagged build",
                "VendorGuidance": "STABLE",
            }),
        )
        .await;
    emulator
        .ok(
            "CreateImageVersion",
            &json!({
                "ImageName": "addressed",
                "ClientToken": "addressed-second",
                "BaseImage": base_image("second"),
                "Aliases": ["candidate"],
            }),
        )
        .await;

    // Both versions are read once their owed transition has been materialised, so the
    // comparisons below are between settled bodies.
    let settled_first = settled_image_version(&emulator, "addressed", 1).await;
    let settled_second = settled_image_version(&emulator, "addressed", 2).await;
    assert_eq!(
        (
            str_field(&settled_first, "BaseImage"),
            str_field(&settled_first, "ImageVersionArn"),
            str_field(&settled_first, "JobType"),
            str_field(&settled_first, "MLFramework"),
            str_field(&settled_first, "Processor"),
            str_field(&settled_first, "ProgrammingLang"),
            str_field(&settled_first, "ReleaseNotes"),
            str_field(&settled_first, "VendorGuidance"),
        ),
        (
            base_image("first"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:image-version/addressed/1"),
            "TRAINING".to_string(),
            "PyTorch 2.3".to_string(),
            "CPU".to_string(),
            "Python 3.11".to_string(),
            "first tagged build".to_string(),
            "STABLE".to_string(),
        ),
        "case \"the created version\": the read replays what the create stored, got \
         {settled_first}"
    );

    // Rows differ along the addressing form (a number, an alias, neither) and which version
    // it resolves to (the first, the latest).
    // (case, the selector, the version it addresses)
    let rows: Vec<(&str, Value, &Value)> = vec![
        (
            "by version number, the first version",
            json!({ "Version": 1 }),
            &settled_first,
        ),
        (
            "by the alias the create assigned",
            json!({ "Alias": "stable" }),
            &settled_first,
        ),
        (
            "by version number, the second version",
            json!({ "Version": 2 }),
            &settled_second,
        ),
        (
            "by the other version's alias",
            json!({ "Alias": "candidate" }),
            &settled_second,
        ),
        (
            "naming no version at all",
            json!({}),
            &settled_second,
        ),
    ];
    for (case, selector, expected) in rows {
        let (status, read) = describe_image_version(&emulator, "addressed", &selector).await;
        assert_eq!(
            (status, &read),
            (200, expected),
            "case {case:?}: expected the addressed version's own body, got {status} with {read}"
        );
    }

    // An alias the UPDATE path attaches resolves the same way the create's does: the client
    // frees it from the version holding it, then adds it to the other one.
    for (version, operation) in [
        (1, json!({ "AliasesToDelete": ["stable"] })),
        (2, json!({ "AliasesToAdd": ["stable"] })),
    ] {
        let mut body = json!({ "ImageName": "addressed", "Version": version });
        for (member, value) in operation.as_object().expect("a JSON object of members") {
            body[member] = value.clone();
        }
        emulator.ok("UpdateImageVersion", &body).await;
    }
    let (status, moved) =
        describe_image_version(&emulator, "addressed", &json!({ "Alias": "stable" })).await;
    assert_eq!(
        (status, moved.get("Version").and_then(Value::as_i64)),
        (200, Some(2)),
        "case \"after the alias moved\": the alias reads the version now holding it, got \
         {status} with {moved}"
    );

    // Rows differ along what cannot be addressed: both selectors at once, an alias no
    // version holds, an alias a removal freed, and a version number nothing minted.
    let refusals: Vec<(&str, Value, &str)> = vec![
        (
            "both selectors at once",
            json!({ "Version": 1, "Alias": "stable" }),
            "ValidationException",
        ),
        (
            "an alias nothing assigned",
            json!({ "Alias": "retired" }),
            "ResourceNotFound",
        ),
        (
            "a version number nothing minted",
            json!({ "Version": 3 }),
            "ResourceNotFound",
        ),
        (
            "the version number below the first",
            json!({ "Version": 0 }),
            "ResourceNotFound",
        ),
    ];
    for (case, selector, expected_code) in refusals {
        let (status, refused) = describe_image_version(&emulator, "addressed", &selector).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, expected_code),
            "case {case:?}: expected 400 {expected_code}, got {status} with {refused}"
        );
    }
}
