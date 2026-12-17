// SPDX-License-Identifier: CC0-1.0

//! A BUILD PROJECT as the target of a rule: what a delivery to it does, end to end over the
//! wire through the real `MultiServiceRouter` with CodeBuild mounted beside EventBridge — so
//! the build a delivery starts is read back where a client reads it, through
//! `ListBuildsForProject` and `BatchGetBuilds`, and the batch it did NOT start through
//! `ListBuildBatchesForProject`.
//!
//! The RULE asserted here: a rule target whose `Arn` names a CodeBuild build project is
//! delivered to by starting ONE BUILD of that project — the `codebuild:StartBuild` the
//! target's `RoleArn` has to carry — run with the settings the project holds, and nothing
//! about the project changes which call is made: a project carrying a `buildBatchConfig` is
//! still built one build at a time, because the batch is a DIFFERENT call
//! (`StartBuildBatch`) that no rule makes. So after a matched event the project reports one
//! more build and no build batch at all. A build-project target is one invoked UNDER the
//! target's role ("for EC2 instances, Kinesis data streams, Step Functions state machines and
//! API Gateway APIs, EventBridge relies on IAM roles that you specify in the `RoleARN`
//! argument in `PutTargets`"), so a role whose policies withhold that action, and one
//! `events.amazonaws.com` cannot assume, start nothing.
//!
//! The rows differ along what the rule generalises over: whether the project is
//! batch-enabled and how its batch configuration is shaped, how many events are published and
//! how they are split across `PutEvents` requests, how many projects one rule reaches, which
//! resource of that service the target's ARN names, and why a role bars the delivery.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::SERVICE_PRINCIPAL as CODEBUILD_PRINCIPAL;
use service_com_amazonaws_eventbridge_awsevents::state::{InvocationOutcome, SERVICE_PRINCIPAL};

use crate::target_dispatch::{
    emulator, given_role, given_rule, invocations, publish_details, rpc, Emulator, REGION,
};

/// The action a build-project target's role has to carry, which is the one call a rule makes
/// on a project.
const START_BUILD_ACTION: &str = "codebuild:StartBuild";

/// The call a rule never makes on a project, whatever the project's own configuration says:
/// the row that names it is a control, since a role allowed only this starts nothing.
const START_BUILD_BATCH_ACTION: &str = "codebuild:StartBuildBatch";

/// How long a started build is given to appear in the project's listing before the build that
/// never arrived is a failed assertion, and how long a read waits before looking again. The
/// budget is far longer than the handover needs, so what the assertion depends on is the
/// delivery rather than on how fast the host runs.
const SETTLE_BUDGET: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One CodeBuild call over the wire (`CodeBuild_20161006`, awsJson1_1), answered with its
/// status and body.
async fn codebuild(emulator: &Emulator, operation: &str, body: &Value) -> (u16, Value) {
    rpc(
        emulator,
        "codebuild",
        "CodeBuild_20161006",
        "1.1",
        operation,
        body,
    )
    .await
}

/// One CodeBuild call that must succeed, answered with its body.
async fn codebuild_ok(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answer) = codebuild(emulator, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: codebuild {operation} answered {status} {answer}"
    );
    answer
}

/// The role a project's builds RUN AS, which `CreateProject$serviceRole` has to name: a role
/// of this account that CodeBuild itself can assume. One per emulator, because IAM holds one
/// role per name.
async fn given_build_service_role(emulator: &Emulator) -> String {
    given_role(emulator, "codebuild-runner", CODEBUILD_PRINCIPAL, None).await
}

/// A project called `name` running as `service_role` and carrying `extra`'s members, with the
/// smallest configuration this service accepts otherwise; answers the ARN a rule's target
/// names it by.
async fn given_project(
    emulator: &Emulator,
    case: &str,
    name: &str,
    service_role: &str,
    extra: Value,
) -> String {
    let mut body = json!({
        "name": name,
        "source": { "type": "NO_SOURCE", "buildspec": "version: 0.2" },
        "artifacts": { "type": "NO_ARTIFACTS" },
        "environment": {
            "type": "LINUX_CONTAINER",
            "image": "aws/codebuild/standard:7.0",
            "computeType": "BUILD_GENERAL1_SMALL",
        },
        "serviceRole": service_role,
    });
    if let (Value::Object(target), Value::Object(members)) = (&mut body, extra) {
        target.extend(members);
    }
    let created = codebuild_ok(emulator, case, "CreateProject", &body).await;
    created["project"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateProject reports an ARN, got {created}"))
        .to_string()
}

/// The ARN a rule's target names the project `name` by, in the Region every call here is
/// signed for.
fn project_arn(name: &str) -> String {
    engine::emulator_arn("codebuild", REGION, &format!("project/{name}"))
}

/// The build ids `ListBuildsForProject` reports for `project`, as a client reads them.
async fn builds_of(emulator: &Emulator, case: &str, project: &str) -> Vec<String> {
    let body = codebuild_ok(
        emulator,
        case,
        "ListBuildsForProject",
        &json!({ "projectName": project }),
    )
    .await;
    body["ids"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: ListBuildsForProject reports an ids list, got {body}")
        })
        .iter()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The builds of `project`, read again until at least `expected` of them are there or the
/// budget runs out: a delivery is owed by the handover rather than by the read, so the
/// condition is what the wait is bounded by.
async fn builds_settling_to(
    emulator: &Emulator,
    case: &str,
    project: &str,
    expected: usize,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let ids = builds_of(emulator, case, project).await;
        if ids.len() >= expected || Instant::now() >= deadline {
            return ids;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The batch builds `ListBuildBatchesForProject` reports for `project`: the half of the
/// contract that must stay EMPTY, since a rule starts no batch.
async fn batches_of(emulator: &Emulator, case: &str, project: &str) -> Vec<String> {
    let body = codebuild_ok(
        emulator,
        case,
        "ListBuildBatchesForProject",
        &json!({ "projectName": project }),
    )
    .await;
    body["ids"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: ListBuildBatchesForProject reports an ids list, got {body}")
        })
        .iter()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The builds `BatchGetBuilds` reports for `ids`, which is where what a started build HOLDS
/// is read.
async fn records_of(emulator: &Emulator, case: &str, ids: &[String]) -> Vec<Value> {
    if ids.is_empty() {
        return Vec::new();
    }
    let body = codebuild_ok(emulator, case, "BatchGetBuilds", &json!({ "ids": ids })).await;
    body["builds"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: BatchGetBuilds reports a builds list, got {body}"))
}

/// Every reported build belongs to the project, names it by its ARN, and carries a build
/// number — a build a rule started is the project's own build and nothing invented beside it.
fn assert_builds_belong_to(case: &str, project: &str, arn: &str, builds: &[Value]) {
    for build in builds {
        assert_eq!(
            build["projectName"].as_str(),
            Some(project),
            "case {case:?}: a started build names the project it builds, got {build}"
        );
        assert!(
            build["id"]
                .as_str()
                .is_some_and(|id| id.starts_with(&format!("{project}:"))),
            "case {case:?}: a build's id opens with the project it belongs to, got {build}"
        );
        assert!(
            build["buildNumber"].as_i64().is_some_and(|number| number >= 1),
            "case {case:?}: a started build carries a build number, got {build}"
        );
        assert!(
            build["arn"]
                .as_str()
                .is_some_and(|value| value.starts_with(&format!(
                    "arn:aws:codebuild:{REGION}:{}:build/",
                    engine::emulator_account_id()
                ))),
            "case {case:?}: a build's ARN names the build resource of {arn}, got {build}"
        );
    }
}

/// Publish `entries` matching events in ONE `PutEvents` request — the request number is only
/// what keeps each entry's detail distinct.
async fn publish_entries(emulator: &Emulator, request: usize, entries: usize) {
    let details: Vec<String> = (0..entries)
        .map(|entry| format!("{{\"orderId\":\"A-{request}-{entry}\"}}"))
        .collect();
    publish_details(emulator, &details).await;
}

/// One row of the table below: the case, the members the project is created with, whether
/// those members make it batch-enabled, the entry count of each `PutEvents` request, and the
/// builds expected after each of those requests.
type BuildRow = (
    &'static str,
    Value,
    bool,
    &'static [usize],
    &'static [usize],
);

/// A published event starts ONE BUILD of the target's project and NO batch — over a table
/// whose rows differ along the project's batch configuration and along how many events are
/// published in how many requests.
#[tokio::test]
async fn a_build_project_target_starts_one_plain_build_per_matched_event() {
    let batch_role = format!(
        "arn:aws:iam::{}:role/service-role/batch",
        engine::emulator_account_id()
    );
    // (case, the project's extra CreateProject members, whether it is batch-enabled, the
    //  entry count of each PutEvents request, the builds expected after each request)
    let rows: [BuildRow; 5] = [
        (
            // A project with no batch configuration at all: the plain arm.
            "a project that configures no batch",
            json!({}),
            false,
            &[1],
            &[1],
        ),
        (
            // The recorded shape of the defect: a BATCH-ENABLED project, whose target still
            // starts a plain build and no batch.
            "a batch-enabled project",
            json!({
                "buildBatchConfig": {
                    "serviceRole": batch_role,
                    "combineArtifacts": true,
                    "timeoutInMins": 120,
                    "restrictions": { "maximumBuildsAllowed": 4 },
                },
            }),
            true,
            &[1],
            &[1],
        ),
        (
            // The same project configuration stated at its sparsest: the batch is still not
            // what a rule starts.
            "a batch-enabled project that restricts nothing",
            json!({ "buildBatchConfig": { "serviceRole": batch_role } }),
            true,
            &[1],
            &[1],
        ),
        (
            // Several entries in ONE request: every matched entry is its own handover, so
            // every one of them starts its own build.
            "several entries of one request",
            json!({}),
            false,
            &[3],
            &[3],
        ),
        (
            // The same events split across requests, on a batch-enabled project: the count
            // follows the handovers and nothing is combined into a batch.
            "events split across requests on a batch-enabled project",
            json!({
                "buildBatchConfig": {
                    "serviceRole": batch_role,
                    "restrictions": { "maximumBuildsAllowed": 2 },
                },
            }),
            true,
            &[1, 2],
            &[1, 3],
        ),
    ];

    for (case, extra, batch_enabled, requests, expected) in rows {
        assert_eq!(
            requests.len(),
            expected.len(),
            "case {case:?}: the row states one expectation per request, got {} and {}",
            requests.len(),
            expected.len()
        );
        let emulator = emulator();
        let service_role = given_build_service_role(&emulator).await;
        let project = "built-by-events";
        let arn = given_project(&emulator, case, project, &service_role, extra).await;

        // The row's own premise: a batch-enabled project really did store the
        // configuration, so a case that observes no batch is observing the call and not a
        // project that could never have had one.
        let stored = codebuild_ok(
            &emulator,
            case,
            "BatchGetProjects",
            &json!({ "names": [project] }),
        )
        .await;
        assert_eq!(
            !stored["projects"][0]["buildBatchConfig"].is_null(),
            batch_enabled,
            "case {case:?}: expected batch-enabled {batch_enabled}, got {stored}"
        );

        let role = given_role(
            &emulator,
            "events-to-codebuild",
            SERVICE_PRINCIPAL,
            Some(START_BUILD_ACTION),
        )
        .await;
        given_rule(
            &emulator,
            "to-the-project",
            json!([{ "Id": "build", "Arn": arn, "RoleArn": role }]),
        )
        .await;

        for (request, (entries, expected_builds)) in requests.iter().zip(expected).enumerate() {
            publish_entries(&emulator, request, *entries).await;
            let ids = builds_settling_to(&emulator, case, project, *expected_builds).await;
            assert_eq!(
                ids.len(),
                *expected_builds,
                "case {case:?}: after request {} of {entries} entr(ies) expected \
                 {expected_builds} build(s), got {} ({:?})",
                request + 1,
                ids.len(),
                invocations(&emulator)
            );
            assert_builds_belong_to(
                case,
                project,
                &arn,
                &records_of(&emulator, case, &ids).await,
            );
            // The negative half of the contract, asserted after every request: a rule
            // starts no batch build, whatever the project configures.
            let batches = batches_of(&emulator, case, project).await;
            assert!(
                batches.is_empty(),
                "case {case:?}: a rule starts no build batch, got {batches:?}"
            );
        }

        // Every handover reached the project's API and was accepted: one per published
        // entry, with nothing dead-lettered.
        let recorded = invocations(&emulator);
        let published: usize = requests.iter().sum();
        assert_eq!(
            recorded.len(),
            published,
            "case {case:?}: expected one handover per published entry ({published}), got \
             {recorded:?}"
        );
        for (_, _, outcome) in &recorded {
            assert_eq!(
                *outcome,
                InvocationOutcome::Invoked,
                "case {case:?}: the project accepted the event, got {recorded:?}"
            );
        }
    }
}

/// One row of the role table below: the case, the role's trusted service principal, the
/// action its policy allows, the resource the target's ARN names instead of the held
/// project's, and whether a build is expected.
type RoleRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    bool,
);

/// What the role and the ARN decide: a build-project target is invoked UNDER the target's
/// role, so a role whose policies withhold `codebuild:StartBuild` — including one allowed
/// only the BATCH call — and one `events.amazonaws.com` cannot assume start nothing, and a
/// target naming a project this account does not hold, or a resource of that service that is
/// not a project at all, starts nothing either. The grant row is the control: the same rule,
/// the same event, and a build appears.
#[tokio::test]
async fn a_build_project_target_is_delivered_to_under_the_targets_role() {
    // (case, the role's trusted service principal, the action its policy allows, the
    //  resource the target's ARN names, whether a build is expected)
    let rows: [RoleRow; 7] = [
        (
            "a role trusting EventBridge that allows the build",
            SERVICE_PRINCIPAL,
            Some(START_BUILD_ACTION),
            None,
            true,
        ),
        (
            "a role allowed only the batch call",
            SERVICE_PRINCIPAL,
            Some(START_BUILD_BATCH_ACTION),
            None,
            false,
        ),
        (
            "a role whose policies state nothing",
            SERVICE_PRINCIPAL,
            None,
            None,
            false,
        ),
        (
            "a role EventBridge cannot assume",
            CODEBUILD_PRINCIPAL,
            Some(START_BUILD_ACTION),
            None,
            false,
        ),
        (
            "a target naming a project this account does not hold",
            SERVICE_PRINCIPAL,
            Some(START_BUILD_ACTION),
            Some("project/no-such-project"),
            false,
        ),
        (
            // A resource of the same service that is not a project: a BUILD is not
            // something an event is delivered to.
            "a target naming a build rather than a project",
            SERVICE_PRINCIPAL,
            Some(START_BUILD_ACTION),
            Some("build/role-governed:1"),
            false,
        ),
        (
            "a target naming a report group",
            SERVICE_PRINCIPAL,
            Some(START_BUILD_ACTION),
            Some("report-group/role-governed-reports"),
            false,
        ),
    ];

    for (case, principal, allowed, other_resource, expect_a_build) in rows {
        let emulator = emulator();
        let service_role = given_build_service_role(&emulator).await;
        let project = "role-governed";
        let held = given_project(&emulator, case, project, &service_role, json!({})).await;
        let arn = match other_resource {
            Some(resource) => engine::emulator_arn("codebuild", REGION, resource),
            None => held,
        };
        let role = given_role(&emulator, "events-to-codebuild", principal, allowed).await;
        given_rule(
            &emulator,
            "to-the-project",
            json!([{ "Id": "build", "Arn": arn, "RoleArn": role }]),
        )
        .await;

        publish_details(&emulator, &[r#"{"orderId":"A-1"}"#.to_string()]).await;

        let recorded = invocations(&emulator);
        assert_eq!(
            recorded.len(),
            1,
            "case {case:?}: expected one handover, got {recorded:?}"
        );
        let delivered = matches!(recorded[0].2, InvocationOutcome::Invoked);
        assert_eq!(
            delivered, expect_a_build,
            "case {case:?}: expected the handover to be accepted: {expect_a_build}, got \
             {recorded:?}"
        );

        let expected = usize::from(expect_a_build);
        let ids = builds_settling_to(&emulator, case, project, expected).await;
        assert_eq!(
            ids.len(),
            expected,
            "case {case:?}: expected {expected} build(s) of the project, got {} ({recorded:?})",
            ids.len()
        );
        assert_builds_belong_to(
            case,
            project,
            &arn,
            &records_of(&emulator, case, &ids).await,
        );
        let batches = batches_of(&emulator, case, project).await;
        assert!(
            batches.is_empty(),
            "case {case:?}: a rule starts no build batch, got {batches:?}"
        );
    }
}

/// One rule naming TWO projects: each target is its own handover, so each project gets a
/// build of its own and neither gets the other's — which is what tells a delivery apart from
/// a fan-out that starts one build for the rule.
#[tokio::test]
async fn a_rule_targeting_two_projects_builds_each_of_them() {
    let case = "two build projects on one rule";
    let emulator = emulator();
    let service_role = given_build_service_role(&emulator).await;
    let first = given_project(&emulator, case, "first-project", &service_role, json!({})).await;
    let second = given_project(&emulator, case, "second-project", &service_role, json!({})).await;
    let role = given_role(
        &emulator,
        "events-to-codebuild",
        SERVICE_PRINCIPAL,
        Some(START_BUILD_ACTION),
    )
    .await;
    given_rule(
        &emulator,
        "to-both-projects",
        json!([
            { "Id": "first", "Arn": first, "RoleArn": role },
            { "Id": "second", "Arn": second, "RoleArn": role },
        ]),
    )
    .await;

    publish_details(&emulator, &[r#"{"orderId":"A-1"}"#.to_string()]).await;

    for project in ["first-project", "second-project"] {
        let ids = builds_settling_to(&emulator, case, project, 1).await;
        assert_eq!(
            ids.len(),
            1,
            "case {case:?}: expected one build of {project}, got {} ({:?})",
            ids.len(),
            invocations(&emulator)
        );
        assert_builds_belong_to(
            case,
            project,
            &project_arn(project),
            &records_of(&emulator, case, &ids).await,
        );
        let batches = batches_of(&emulator, case, project).await;
        assert!(
            batches.is_empty(),
            "case {case:?}: a rule starts no build batch of {project}, got {batches:?}"
        );
    }
}
