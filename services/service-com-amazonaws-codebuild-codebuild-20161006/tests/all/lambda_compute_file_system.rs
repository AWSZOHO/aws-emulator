// SPDX-License-Identifier: CC0-1.0

//! What a build's commands may WRITE on Lambda compute, driven over the wire the router
//! serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE under test: a build whose compute type runs it on Lambda compute runs in an
//! environment whose file system is READ-ONLY apart from the directory for temporary files,
//! so a command of it that writes, removes or makes a directory anywhere else fails the way a
//! write to a read-only file system fails and the phase carries that failure — while the same
//! command under that directory succeeds, and the build's own source directory is under it, so
//! a build that writes what it builds still builds. Every other compute type runs in an
//! environment whose storage its commands write throughout.
//!
//! The rows differ along what the rule generalises over: which command performs the write (a
//! redirection, the utilities that create, remove and make directories), whether the path is
//! absolute or taken against the directory the commands are in, how deep under the writable
//! directory it sits, and which compute type the project declares — the Lambda sizes the
//! model's `ComputeType` names against the general-purpose compute types that are not
//! Lambda's.
//!
//! Every build of a case is STARTED before any of them is read, so the suite waits for the
//! transition the clock owes them once rather than once per build.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    create_project, emulator, read_until_complete, start_build,
};

/// The compute types that run a build on LAMBDA compute, as the model's `ComputeType` names
/// them (`smithy_query(query="shape",shape="ComputeType")`).
const LAMBDA_COMPUTE_TYPES: [&str; 5] = [
    "BUILD_LAMBDA_1GB",
    "BUILD_LAMBDA_2GB",
    "BUILD_LAMBDA_4GB",
    "BUILD_LAMBDA_8GB",
    "BUILD_LAMBDA_10GB",
];

/// Compute types of the same enumerated type that are NOT Lambda's — the control side of the
/// rows below.
const OTHER_COMPUTE_TYPES: [&str; 2] = ["BUILD_GENERAL1_SMALL", "BUILD_GENERAL1_LARGE"];

/// The environment type a Lambda-compute build declares (`EnvironmentType`), and the one the
/// control rows declare.
const LAMBDA_ENVIRONMENT_TYPE: &str = "LINUX_LAMBDA_CONTAINER";
const CONTAINER_ENVIRONMENT_TYPE: &str = "LINUX_CONTAINER";

/// The ONE directory a Lambda-compute build may write, as a path under it is spelled.
const WRITABLE_DIRECTORY: &str = "/tmp/";

/// `CreateProject` members for a project built on `compute_type`, whose build runs
/// `buildspec`.
fn project_on(compute_type: &str, environment_type: &str, buildspec: &str) -> Value {
    json!({
        "source": {"type": "NO_SOURCE", "buildspec": buildspec},
        "environment": {
            "type": environment_type,
            "image": "aws/codebuild/amazonlinux-x86_64-standard:5.0",
            "computeType": compute_type,
        },
    })
}

/// A buildspec whose `build` phase declares `commands`.
fn buildspec_for(commands: &[&str]) -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n{}",
        commands
            .iter()
            .map(|command| format!("      - '{command}'\n"))
            .collect::<String>()
    )
}

/// One build under way: the case it stands for, its id, and the status it is expected to
/// settle into.
struct Started {
    case: String,
    id: String,
    expected: &'static str,
}

/// Create `project` on `compute_type` running `buildspec` and START its build, so the
/// transition the clock owes every started build of a case falls due alongside the others.
async fn start(
    router: &MultiServiceRouter,
    case: String,
    project: &str,
    compute_type: &str,
    environment_type: &str,
    buildspec: &str,
    expected: &'static str,
) -> Started {
    create_project(
        router,
        project,
        project_on(compute_type, environment_type, buildspec),
    )
    .await;
    let build = start_build(router, json!({"projectName": project})).await;
    let id = build["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartBuild answered no build id"))
        .to_string();
    Started { case, id, expected }
}

/// Look at every started build until it reports itself complete, and assert the status it
/// came to.
async fn assert_settled(router: &MultiServiceRouter, started: Vec<Started>) {
    for build in started {
        let settled = read_until_complete(router, &build.id).await;
        let status = settled["buildStatus"].as_str().unwrap_or_default();
        assert_eq!(
            status, build.expected,
            "case {:?}: expected {}, got {settled}",
            build.case, build.expected
        );
    }
}

/// RULE: on Lambda compute a command that writes outside the one writable directory fails and
/// the same command under it succeeds; on every other compute type both succeed.
#[tokio::test]
async fn a_lambda_compute_build_writes_only_under_the_writable_directory() {
    let router = emulator();

    // (case, the commands, whether a Lambda-compute build of them SUCCEEDS)
    let rows: [(&str, Vec<&str>, bool); 12] = [
        (
            "a redirection into the writable directory",
            vec!["echo written > /tmp/probe.txt", "cat /tmp/probe.txt"],
            true,
        ),
        (
            "a redirection deep under the writable directory",
            vec![
                "mkdir -p /tmp/nested/deeper",
                "echo written > /tmp/nested/deeper/probe.txt",
                "cat /tmp/nested/deeper/probe.txt",
            ],
            true,
        ),
        (
            "a redirection into the directory the commands are in",
            vec!["echo written > probe.txt", "cat probe.txt"],
            true,
        ),
        (
            "a file created under the writable directory",
            vec!["touch /tmp/created.txt", "cat /tmp/created.txt"],
            true,
        ),
        (
            "a file removed under the writable directory",
            vec!["echo written > /tmp/gone.txt", "rm /tmp/gone.txt"],
            true,
        ),
        (
            "a redirection to an absolute path outside it",
            vec!["echo written > /outside.txt"],
            false,
        ),
        (
            "a redirection into another absolute directory",
            vec!["echo written > /codebuild/outside.txt"],
            false,
        ),
        (
            "an appending redirection outside it",
            vec!["echo written >> /outside-appended.txt"],
            false,
        ),
        (
            "a file created outside it",
            vec!["touch /outside-created.txt"],
            false,
        ),
        (
            "a directory made outside it",
            vec!["mkdir -p /outside-directory"],
            false,
        ),
        (
            "a write under it whose diagnostics go to the null device",
            vec!["echo written > /tmp/quiet.txt 2>/dev/null", "cat /tmp/quiet.txt"],
            true,
        ),
        (
            "a write outside it whose diagnostics go to the null device",
            vec!["echo written > /outside-quiet.txt 2>/dev/null"],
            false,
        ),
    ];

    let mut started: Vec<Started> = Vec::new();
    for (index, (case, commands, lambda_succeeds)) in rows.iter().enumerate() {
        let buildspec = buildspec_for(commands);
        let refused = if *lambda_succeeds {
            "SUCCEEDED"
        } else {
            "FAILED"
        };
        // The smallest and the largest Lambda size the model names: the compute is the same,
        // so both answer alike.
        for compute_type in [LAMBDA_COMPUTE_TYPES[0], LAMBDA_COMPUTE_TYPES[4]] {
            started.push(
                start(
                    &router,
                    format!("{case} on {compute_type}"),
                    &format!("lambda-{index}-{}", compute_type.to_lowercase()),
                    compute_type,
                    LAMBDA_ENVIRONMENT_TYPE,
                    &buildspec,
                    refused,
                )
                .await,
            );
        }
        // The control: the same commands on compute types that are not Lambda's, whose
        // storage the build's commands write throughout.
        for compute_type in OTHER_COMPUTE_TYPES {
            started.push(
                start(
                    &router,
                    format!("{case} on {compute_type}"),
                    &format!("general-{index}-{}", compute_type.to_lowercase()),
                    compute_type,
                    CONTAINER_ENVIRONMENT_TYPE,
                    &buildspec,
                    "SUCCEEDED",
                )
                .await,
            );
        }
    }
    assert_settled(&router, started).await;
}

/// RULE: every Lambda size the model names is the same compute, so a build of each refuses a
/// write outside the writable directory and takes one under it.
#[tokio::test]
async fn every_lambda_size_refuses_a_write_outside_the_writable_directory() {
    let router = emulator();

    let mut started: Vec<Started> = Vec::new();
    for compute_type in LAMBDA_COMPUTE_TYPES {
        let named = compute_type.to_lowercase();
        started.push(
            start(
                &router,
                format!("a write outside it on {compute_type}"),
                &format!("size-outside-{named}"),
                compute_type,
                LAMBDA_ENVIRONMENT_TYPE,
                &buildspec_for(&["echo written > /outside.txt"]),
                "FAILED",
            )
            .await,
        );
        started.push(
            start(
                &router,
                format!("a write under it on {compute_type}"),
                &format!("size-inside-{named}"),
                compute_type,
                LAMBDA_ENVIRONMENT_TYPE,
                &buildspec_for(&["echo written > /tmp/probe.txt", "cat /tmp/probe.txt"]),
                "SUCCEEDED",
            )
            .await,
        );
    }
    assert_settled(&router, started).await;
}

/// RULE: the directory a Lambda-compute build's commands run in — the one CodeBuild publishes
/// as `CODEBUILD_SRC_DIR` — is under the one directory such a build may write, because a build
/// that could not write its own source directory could install nothing and produce nothing; a
/// build on any other compute type keeps the source directory of that environment.
///
/// Read back through the build's own record: the buildspec EXPORTS the variable, so what is
/// asserted is the value the build's session really held.
#[tokio::test]
async fn a_lambda_compute_builds_source_directory_is_writable() {
    let router = emulator();

    // The buildspec exports the directory CodeBuild publishes to the build's commands, and
    // writes a file by a path taken against it — which only a writable directory takes.
    let buildspec = "version: 0.2\nenv:\n  exported-variables:\n    - CODEBUILD_SRC_DIR\n\
                     phases:\n  build:\n    commands:\n      \
                     - 'echo built > in-source-dir.txt'\n      - 'cat in-source-dir.txt'\n";

    // (case, the compute type, the environment type, whether its source directory is under the
    // writable directory)
    let rows: [(&str, &str, &str, bool); 3] = [
        (
            "the smallest Lambda compute",
            LAMBDA_COMPUTE_TYPES[0],
            LAMBDA_ENVIRONMENT_TYPE,
            true,
        ),
        (
            "the largest Lambda compute",
            LAMBDA_COMPUTE_TYPES[4],
            LAMBDA_ENVIRONMENT_TYPE,
            true,
        ),
        (
            "a compute type that is not Lambda's",
            OTHER_COMPUTE_TYPES[0],
            CONTAINER_ENVIRONMENT_TYPE,
            false,
        ),
    ];

    let mut started: Vec<(String, String, bool)> = Vec::new();
    for (index, (case, compute_type, environment_type, under_the_writable_directory)) in
        rows.iter().enumerate()
    {
        let project = format!("src-dir-{index}");
        let build = start(
            &router,
            (*case).to_string(),
            &project,
            compute_type,
            environment_type,
            buildspec,
            "SUCCEEDED",
        )
        .await;
        started.push((
            build.case.clone(),
            build.id.clone(),
            *under_the_writable_directory,
        ));
    }

    for (case, id, under_the_writable_directory) in started {
        let settled = read_until_complete(&router, &id).await;
        assert_eq!(
            settled["buildStatus"].as_str().unwrap_or_default(),
            "SUCCEEDED",
            "case {case:?}: a build writing its own source directory succeeds, got {settled}"
        );
        let exported = settled["exportedEnvironmentVariables"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|variable| variable["name"] == json!("CODEBUILD_SRC_DIR"))
            .map(|variable| variable["value"].as_str().unwrap_or_default().to_string())
            .unwrap_or_default();
        assert_eq!(
            exported.starts_with(WRITABLE_DIRECTORY),
            under_the_writable_directory,
            "case {case:?}: expected the source directory under {WRITABLE_DIRECTORY} = \
             {under_the_writable_directory}, got {exported:?}"
        );
    }
}

/// RULE: what the build ENVIRONMENT itself put in the tree is there to be READ on Lambda
/// compute too — the files of the image the build runs in are read-only to it rather than
/// absent — so a command that reads one succeeds while a command that writes over it fails.
#[tokio::test]
async fn a_lambda_compute_build_reads_the_image_it_runs_in() {
    let router = emulator();

    // (case, the commands, the status the build comes to)
    let rows: [(&str, Vec<&str>, &'static str); 4] = [
        (
            "a file of the image read",
            vec!["cat /etc/os-release"],
            "SUCCEEDED",
        ),
        (
            "the same file written over",
            vec!["echo replaced > /etc/os-release"],
            "FAILED",
        ),
        (
            "the same file removed",
            vec!["rm /etc/os-release"],
            "FAILED",
        ),
        (
            "the same file read after the write that failed",
            vec!["echo replaced > /etc/os-release || cat /etc/os-release"],
            "SUCCEEDED",
        ),
    ];

    let mut started: Vec<Started> = Vec::new();
    for (index, (case, commands, expected)) in rows.iter().enumerate() {
        started.push(
            start(
                &router,
                (*case).to_string(),
                &format!("image-read-{index}"),
                LAMBDA_COMPUTE_TYPES[0],
                LAMBDA_ENVIRONMENT_TYPE,
                &buildspec_for(commands),
                expected,
            )
            .await,
        );
    }
    assert_settled(&router, started).await;
}
