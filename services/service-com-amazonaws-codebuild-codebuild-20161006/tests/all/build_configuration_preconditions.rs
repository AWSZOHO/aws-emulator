// SPDX-License-Identifier: CC0-1.0

//! The preconditions CodeBuild checks on a build CONFIGURATION that the model states no
//! constraint for, driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1, through the harness
//! [`super::project_build_lifecycle`] keeps.
//!
//! Four rules are under test, each one about a request the model's own validating walk
//! admits and the service refuses with `400 InvalidInputException`, leaving nothing behind:
//!
//! * the IMAGE an environment names has to be an image reference — every character one a
//!   reference is written with, and a digest of the width its algorithm's digests have
//!   (`state::environment_image_violation`) — wherever an environment's image is set;
//! * the COMPUTE an environment runs on has to be compute that environment can have: a
//!   machine described by attributes is reserved capacity, which only a fleet holds, so an
//!   environment attached to none takes neither such a compute type nor the
//!   `computeConfiguration` describing it (`state::environment_compute_violation`);
//! * a SECONDARY artifacts destination is addressed by its own `artifactIdentifier`, so
//!   every secondary entry carries one (`state::secondary_artifacts_violation`);
//! * an IDEMPOTENCY TOKEN is held to the ceiling the service enforces
//!   (`state::idempotency_token_violation`), wherever one is carried.
//!
//! The fifth rule here is a READ's: a test-case filter holds ONE status a test case is in,
//! and a filter naming anything else is refused rather than answered with an empty page a
//! caller would read as "no matching cases".
//!
//! Every table spans what its rule generalises over — the form the bad value takes, and the
//! operations and members it arrives on — and carries controls showing what the rule still
//! serves.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::fleet_lifecycle::create_fleet;
use super::project_build_lifecycle::{
    call, create_project, create_project_body, emulator, error_type, listed_ids, REGION,
};

/// Sixty-four hex characters: the width of the `sha256` digest `ProjectEnvironment$image`
/// writes its own example reference with.
fn sha256_hex() -> String {
    "ab01".repeat(16)
}

/// Call `operation`, assert it was refused `400 InvalidInputException`, and hand back the
/// sentence it stated.
async fn invalid_input(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    answer["message"].as_str().unwrap_or_default().to_string()
}

/// An environment carrying `image`, on the compute a project of this suite otherwise runs on.
fn environment_with_image(image: &str) -> Value {
    json!({
        "type": "LINUX_CONTAINER",
        "image": image,
        "computeType": "BUILD_GENERAL1_SMALL",
    })
}

/// Assert `name` is a project this account does not hold.
async fn assert_absent(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, read) = call(router, "BatchGetProjects", json!({"names": [name]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from BatchGetProjects, got {status} with {read}"
    );
    assert_eq!(
        read["projectsNotFound"],
        json!([name]),
        "case {case:?}: a refused create must leave no project, got {read}"
    );
}

/// RULE: an image an environment names has to be an image reference a registry could serve —
/// written in the characters a reference is written in, and addressing its image by a digest
/// of that algorithm's own width — wherever an environment's image is set, and a value that
/// is not one is refused with CodeBuild's fixed image-name sentence while nothing is created
/// or started.
///
/// The rows differ along what the rule generalises over: HOW the value misses the form (a
/// digest a character short, a character too long, one in upper case, one naming an algorithm
/// no image is addressed by, no digest at all after the separator, a character outside the
/// set), crossed with WHERE the image arrives (a project's own environment, an update of it,
/// a start's override, a batch start's override).
#[tokio::test]
async fn an_image_that_addresses_no_image_is_refused_wherever_it_is_set() {
    let router = emulator();
    let held = "image-form-project";
    create_project(&router, held, super::project_build_lifecycle::batch_enabled()).await;

    let sha256 = sha256_hex();
    // (case, the image the request names)
    let rejected: Vec<(&str, String)> = vec![
        (
            "a sha256 digest one character short",
            format!("sim2real/cbimg@sha256:{}", &sha256[1..]),
        ),
        (
            "a sha256 digest one character long",
            format!("sim2real/cbimg@sha256:{sha256}a"),
        ),
        (
            "a sha256 digest written in upper case",
            format!("sim2real/cbimg@sha256:{}", sha256.to_uppercase()),
        ),
        (
            "a digest naming an algorithm no image is addressed by",
            format!("sim2real/cbimg@md5:{}", &sha256[..32]),
        ),
        ("no digest after the separator", "sim2real/cbimg@".to_string()),
        (
            "a character outside the set the sentence names",
            "sim2real/cb+img:1".to_string(),
        ),
        ("a space inside the reference", "sim2real/cb img:1".to_string()),
    ];

    for (case, image) in rejected {
        // (where the image arrived, the operation, the request carrying it)
        let arrivals: [(&str, &str, Value); 4] = [
            (
                "a project's own environment",
                "CreateProject",
                create_project_body(
                    "image-form-refused",
                    json!({"environment": environment_with_image(&image)}),
                ),
            ),
            (
                "an update of one",
                "UpdateProject",
                json!({"name": held, "environment": environment_with_image(&image)}),
            ),
            (
                "a start's override",
                "StartBuild",
                json!({"projectName": held, "imageOverride": image.clone()}),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                json!({"projectName": held, "imageOverride": image.clone()}),
            ),
        ];
        for (arrival, operation, body) in arrivals {
            let case = format!("{case} on {arrival}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated,
                "Invalid characters found in the image name. Only alphanumeric characters, \
                 hyphens, underscores, colons, periods, forward slashes, the at symbols and \
                 number signs are supported",
                "case {case:?}: expected CodeBuild's image-name sentence, got {stated:?}"
            );
        }
        assert_absent(&router, case, "image-form-refused").await;
    }

    // Nothing the refused starts asked for happened, and the project they named still runs
    // the image it was created with.
    let listed = call(&router, "ListBuildsForProject", json!({"projectName": held})).await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );
    let stored = super::project_build_lifecycle::stored_project(&router, held).await;
    assert_eq!(
        stored["environment"]["image"],
        json!("aws/codebuild/standard:7.0"),
        "a refused update must leave the stored image alone, got {stored}"
    );

    // The controls: the reference forms the member documents ARE served, on the project and
    // on a start's override alike — a tag, and a digest of either algorithm an image is
    // addressed by.
    let served = [
        "aws/codebuild/standard:7.0".to_string(),
        "public.ecr.aws/docker/library/ubuntu:22.04".to_string(),
        format!("sim2real/cbimg@sha256:{sha256}"),
        format!("sim2real/cbimg@sha512:{}", "ab01".repeat(32)),
    ];
    for (index, image) in served.into_iter().enumerate() {
        let case = format!("the reference {image:?}");
        let name = format!("image-form-served-{index}");
        let created = create_project(
            &router,
            &name,
            json!({"environment": environment_with_image(&image)}),
        )
        .await;
        assert_eq!(
            created["environment"]["image"],
            json!(image),
            "case {case:?}: the created project must run the image it was given, got {created}"
        );
        let (status, answer) = call(
            &router,
            "StartBuild",
            json!({"projectName": held, "imageOverride": image}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a start on that reference must be served, got {status} with {answer}"
        );
    }
}

/// An environment on `compute_type`, carrying the machine description and the fleet the row
/// asks for.
fn environment_on(compute_type: &str, described: bool, fleet_arn: Option<&str>) -> Value {
    let mut environment = json!({
        "type": "LINUX_CONTAINER",
        "image": "aws/codebuild/standard:7.0",
        "computeType": compute_type,
    });
    if let Value::Object(members) = &mut environment {
        if described {
            members.insert(
                "computeConfiguration".to_string(),
                json!({"vCpu": 2, "memory": 4, "disk": 64, "machineType": "GENERAL"}),
            );
        }
        if let Some(fleet_arn) = fleet_arn {
            members.insert("fleet".to_string(), json!({"fleetArn": fleet_arn}));
        }
    }
    environment
}

/// RULE: a machine described by attributes is reserved capacity, which a fleet holds — so an
/// environment attached to no fleet is refused both the compute types such a description names
/// and the description itself, while the same environment ON a fleet is served.
///
/// The rows differ along what the rule generalises over: WHICH attribute-driven compute type
/// is asked for (`state::COMPUTE_TYPES_NEEDING_CONFIGURATION`), whether the request also
/// carries the machine description, and which operation configures the environment.
#[tokio::test]
async fn reserved_capacity_compute_is_refused_on_an_on_demand_environment() {
    let router = emulator();
    let held = "on-demand-project";
    create_project(&router, held, json!({})).await;

    // (case, the environment, the sentence owed)
    let mut rows: Vec<(String, Value, String)> = Vec::new();
    for compute_type in state::COMPUTE_TYPES_NEEDING_CONFIGURATION {
        rows.push((
            format!("{compute_type} with no fleet"),
            environment_on(compute_type, false, None),
            format!("{compute_type} compute type is not available for on-demand project environment"),
        ));
        rows.push((
            format!("{compute_type} with a machine description and no fleet"),
            environment_on(compute_type, true, None),
            "Compute configuration is not available for on-demand project environment".to_string(),
        ));
    }
    // A machine description under a NAMED size is the same refusal: the description is what an
    // on-demand environment cannot carry.
    rows.push((
        "a named size with a machine description and no fleet".to_string(),
        environment_on("BUILD_GENERAL1_SMALL", true, None),
        "Compute configuration is not available for on-demand project environment".to_string(),
    ));

    for (case, environment, owed) in rows {
        for (operation, body) in [
            (
                "CreateProject",
                create_project_body(
                    "on-demand-refused",
                    json!({"environment": environment.clone()}),
                ),
            ),
            (
                "UpdateProject",
                json!({"name": held, "environment": environment.clone()}),
            ),
        ] {
            let case = format!("{case} on {operation}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated, owed,
                "case {case:?}: expected CodeBuild's on-demand sentence, got {stated:?}"
            );
        }
        assert_absent(&router, &case, "on-demand-refused").await;
    }

    // The stored project is untouched by every refused update.
    let stored = super::project_build_lifecycle::stored_project(&router, held).await;
    assert_eq!(
        stored["environment"]["computeType"],
        json!("BUILD_GENERAL1_SMALL"),
        "a refused update must leave the stored compute alone, got {stored}"
    );

    // A start that OVERRIDES the compute of an on-demand project asks for the same
    // unavailable machine, and is refused alike — and no build is started for it.
    let stated = invalid_input(
        &router,
        "a start overriding the compute of an on-demand project",
        "StartBuild",
        json!({"projectName": held, "computeTypeOverride": "ATTRIBUTE_BASED_COMPUTE"}),
    )
    .await;
    assert_eq!(
        stated,
        "ATTRIBUTE_BASED_COMPUTE compute type is not available for on-demand project environment",
        "the start's refusal must be the on-demand sentence, got {stated:?}"
    );
    let listed = call(&router, "ListBuildsForProject", json!({"projectName": held})).await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );

    // The control: the same environments ON a fleet are served, and a build started on such a
    // project runs the compute the fleet holds.
    let fleet = create_fleet(&router, "reserved-capacity-fleet", json!({})).await;
    let fleet_arn = fleet["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateFleet must mint an ARN, got {fleet}"))
        .to_string();
    for (index, compute_type) in state::COMPUTE_TYPES_NEEDING_CONFIGURATION
        .into_iter()
        .enumerate()
    {
        let name = format!("reserved-capacity-project-{index}");
        let created = create_project(
            &router,
            &name,
            json!({"environment": environment_on(compute_type, true, Some(&fleet_arn))}),
        )
        .await;
        assert_eq!(
            created["environment"]["computeType"],
            json!(compute_type),
            "case {compute_type:?}: a fleet-attached project must run the compute it asked \
             for, got {created}"
        );
        let (status, answer) = call(&router, "StartBuild", json!({"projectName": name})).await;
        assert_eq!(
            status, 200,
            "case {compute_type:?}: a build of a fleet-attached project must be started, got \
             {status} with {answer}"
        );
    }
}

/// An artifacts destination of the type that stores output in a bucket, carrying `identifier`
/// when the row states one.
fn destination(identifier: Option<&str>) -> Value {
    let mut artifacts = json!({
        "type": "S3",
        "location": "secondary-output-bucket",
        "name": "side-output",
        "packaging": "ZIP",
    });
    if let (Value::Object(members), Some(identifier)) = (&mut artifacts, identifier) {
        members.insert("artifactIdentifier".to_string(), json!(identifier));
    }
    artifacts
}

/// RULE: a secondary artifacts destination is addressed by its own `artifactIdentifier`, so a
/// secondary entry carrying none is refused wherever secondary destinations are set, and
/// nothing is created or started.
///
/// The rows differ along what the rule generalises over: WHICH entry of the list is missing
/// its identifier (the only one, the first of two, the last of two), how it is missing (absent,
/// or nothing but whitespace), and which operation carries the list.
#[tokio::test]
async fn a_secondary_destination_with_no_identifier_is_refused() {
    let router = emulator();
    let held = "secondary-identifier-project";
    create_project(&router, held, super::project_build_lifecycle::batch_enabled()).await;

    // (case, the secondary destinations the request carries)
    let rejected: [(&str, Value); 4] = [
        ("the only entry carrying none", json!([destination(None)])),
        (
            "the first of two carrying none",
            json!([destination(None), destination(Some("second"))]),
        ),
        (
            "the last of two carrying none",
            json!([destination(Some("first")), destination(None)]),
        ),
        (
            "an entry whose identifier is blank",
            json!([destination(Some("   "))]),
        ),
    ];

    for (case, secondary) in rejected {
        // (where the destinations arrived, the operation, the request carrying them)
        let arrivals: [(&str, &str, Value); 4] = [
            (
                "a project's own destinations",
                "CreateProject",
                create_project_body(
                    "secondary-identifier-refused",
                    json!({"secondaryArtifacts": secondary.clone()}),
                ),
            ),
            (
                "an update of them",
                "UpdateProject",
                json!({"name": held, "secondaryArtifacts": secondary.clone()}),
            ),
            (
                "a start's override",
                "StartBuild",
                json!({"projectName": held, "secondaryArtifactsOverride": secondary.clone()}),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                json!({"projectName": held, "secondaryArtifactsOverride": secondary.clone()}),
            ),
        ];
        for (arrival, operation, body) in arrivals {
            let case = format!("{case} on {arrival}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated, "Invalid input: artifactIdentifier is required for secondary artifacts",
                "case {case:?}: expected CodeBuild's secondary-artifacts sentence, got {stated:?}"
            );
        }
        assert_absent(&router, case, "secondary-identifier-refused").await;
    }

    // Nothing was started for the refused starts, and the stored project carries no secondary
    // destination a refused update would have left behind.
    let listed = call(&router, "ListBuildsForProject", json!({"projectName": held})).await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );
    let stored = super::project_build_lifecycle::stored_project(&router, held).await;
    assert_eq!(
        stored["secondaryArtifacts"],
        Value::Null,
        "a refused update must leave the project without secondary destinations, got {stored}"
    );

    // The control: every entry carrying an identifier is served, and the project stores them.
    let served = json!([destination(Some("first")), destination(Some("second"))]);
    let created = create_project(
        &router,
        "secondary-identifier-served",
        json!({"secondaryArtifacts": served}),
    )
    .await;
    let identifiers: Vec<&str> = created["secondaryArtifacts"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["artifactIdentifier"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        identifiers,
        vec!["first", "second"],
        "the created project must store each destination's identifier, got {created}"
    );
}

/// RULE: a test-case filter holds ONE status a test case is in
/// (`state::TEST_CASE_FILTER_STATUSES`), so a filter naming anything else is refused — ahead
/// of the lookup of the report, naming the kind of value and quoting the status exactly as the
/// request wrote it — rather than answered with an empty page.
///
/// The rows differ along what the rule generalises over: the FORM the value takes (two
/// statuses at once in either order, a status a case is in written in another case, one with a
/// trailing space, a prefix of one, a status of another resource, the empty string).
#[tokio::test]
async fn a_test_case_filter_naming_anything_but_one_status_is_refused() {
    let router = emulator();
    // A report ARN of this account in the form a run of this service is addressed by, held by
    // nothing: the filter is judged before the report is looked up, which is what the rows
    // show, and the control below shows what the lookup then answers.
    let report_arn = state::report_arn(
        REGION,
        "filtered-cases",
        "00000000-0000-4000-8000-000000000000",
    );

    let rejected = [
        "FAILED,SKIPPED",
        "SKIPPED,FAILED",
        "FAILED, SKIPPED",
        "failed",
        "FAILED ",
        "FAIL",
        "DELETING",
        "",
    ];
    for status in rejected {
        assert!(
            !state::TEST_CASE_FILTER_STATUSES.contains(&status),
            "case {status:?}: the row must be a value no test case is in"
        );
        let case = format!("a filter naming {status:?}");
        let stated = invalid_input(
            &router,
            &case,
            "DescribeTestCases",
            json!({"reportArn": report_arn, "filter": {"status": status}}),
        )
        .await;
        assert_eq!(
            stated,
            format!("Invalid test case filter status type: {status}"),
            "case {case:?}: expected CodeBuild's test-case filter sentence, got {stated:?}"
        );
    }

    // The controls: every status a test case IS in gets past the filter and is answered on the
    // report instead — as a filter stating only a keyword, and no filter at all, are.
    let mut served: Vec<Value> = state::TEST_CASE_FILTER_STATUSES
        .into_iter()
        .map(|status| json!({"status": status}))
        .collect();
    served.push(json!({"keyword": "suite"}));
    served.push(json!({}));
    for filter in served {
        let case = format!("the filter {filter}");
        let (status, answer) = call(
            &router,
            "DescribeTestCases",
            json!({"reportArn": report_arn, "filter": filter}),
        )
        .await;
        assert_eq!(
            (status, error_type(&answer)),
            (400, "ResourceNotFoundException".to_string()),
            "case {case:?}: an accepted filter must be answered on the report, got {status} \
             with {answer}"
        );
    }
}

/// RULE: an idempotency token is held to the ceiling the service enforces
/// (`state::MAX_IDEMPOTENCY_TOKEN_LENGTH`) wherever one is carried — a longer token is refused
/// with the sentence naming that ceiling, and the work the request asked for is not done.
///
/// The rows differ along what the rule generalises over: HOW far past the ceiling the token is
/// (one character, far past it), and WHICH operation carries it — every operation of this
/// service whose input models such a token.
#[tokio::test]
async fn an_idempotency_token_past_the_ceiling_is_refused_wherever_one_is_carried() {
    let router = emulator();
    let held = "token-length-project";
    create_project(&router, held, super::project_build_lifecycle::batch_enabled()).await;
    // An identifier in the form a build and a batch build of this service are addressed by:
    // the token is judged before the record is looked up, so a retry needs no held record to
    // show the rule, and the controls below show what the lookup then answers.
    let retried = format!("{held}:00000000-0000-4000-8000-000000000000");

    /// The request `base` with `token` as its idempotency token.
    fn with_token(base: &Value, token: &str) -> Value {
        let mut body = base.clone();
        if let Value::Object(members) = &mut body {
            members.insert("idempotencyToken".to_string(), json!(token));
        }
        body
    }

    // Every operation of this service that takes an idempotency token, with the rest of a
    // request it would otherwise serve.
    let operations: [(&str, Value); 5] = [
        ("StartBuild", json!({"projectName": held})),
        ("StartBuildBatch", json!({"projectName": held})),
        ("RetryBuild", json!({"id": retried})),
        ("RetryBuildBatch", json!({"id": retried})),
        ("StartSandbox", json!({"projectName": held})),
    ];

    for (case, length) in [
        ("one character past the ceiling", state::MAX_IDEMPOTENCY_TOKEN_LENGTH + 1),
        ("far past the ceiling", state::MAX_IDEMPOTENCY_TOKEN_LENGTH * 4),
    ] {
        let token = "t".repeat(length);
        for (operation, base) in &operations {
            let case = format!("{case} on {operation}");
            let stated =
                invalid_input(&router, &case, operation, with_token(base, &token)).await;
            assert_eq!(
                stated, "Max idempotency token length is 64",
                "case {case:?}: expected CodeBuild's token-length sentence, got {stated:?}"
            );
        }
        // No build was started by any of them: the refusal is not a build that merely is not
        // reported.
        let listed = call(&router, "ListBuildsForProject", json!({"projectName": held})).await;
        assert!(
            listed_ids(&listed.1).is_empty(),
            "case {case:?}: a refused start must start no build, got {}",
            listed.1
        );
    }

    // The controls: a token AT the ceiling, one below it and a short one are no bad input on
    // any of them — each call is answered on what it asked for rather than on its token.
    for (case, length) in [
        ("one character below the ceiling", state::MAX_IDEMPOTENCY_TOKEN_LENGTH - 1),
        ("exactly at the ceiling", state::MAX_IDEMPOTENCY_TOKEN_LENGTH),
    ] {
        let token = "t".repeat(length);
        for (operation, base) in &operations {
            let case = format!("{case} on {operation}");
            let (status, answer) = call(&router, operation, with_token(base, &token)).await;
            assert_ne!(
                answer["message"].as_str().unwrap_or_default(),
                "Max idempotency token length is 64",
                "case {case:?}: a token within the ceiling must not be refused for its length, \
                 got {status} with {answer}"
            );
        }
    }

    // And a build IS started for a token within the ceiling: the rule refuses a token past it,
    // not the member itself. Started on a project of its own, so the count is this call's.
    let served_project = "token-length-served-project";
    create_project(&router, served_project, json!({})).await;
    let token = "t".repeat(state::MAX_IDEMPOTENCY_TOKEN_LENGTH);
    let (status, answer) = call(
        &router,
        "StartBuild",
        json!({"projectName": served_project, "idempotencyToken": token}),
    )
    .await;
    assert_eq!(
        status, 200,
        "a start carrying a token at the ceiling must be served, got {status} with {answer}"
    );
    let listed = call(
        &router,
        "ListBuildsForProject",
        json!({"projectName": served_project}),
    )
    .await;
    assert_eq!(
        listed_ids(&listed.1).len(),
        1,
        "the served start must have started exactly one build, got {}",
        listed.1
    );
}
