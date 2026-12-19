// SPDX-License-Identifier: CC0-1.0

//! Two builds of ONE project, started together, whose declared artifacts land at the SAME
//! destination key.
//!
//! RULE: a build is a terminal-state resource whatever else is running — however many builds
//! of one project are started at the same instant, and whatever destination key they share,
//! each of them reaches a terminal `buildStatus`, reports `buildComplete` true, mints the
//! report run its buildspec's `reports` section declared, and leaves the object its
//! `artifacts` section declared in the store. A destination composes its key from what the
//! project states (`path`, `namespaceType`, `name`), so two builds of one project that state
//! no namespace write to the one key between them: the second build's upload replaces the
//! first's object rather than failing, and neither build is held by the other.
//!
//! The rows differ along what the rule generalises over: how many builds are started
//! together, and whether their declared artifacts share one key or take a key each (the
//! namespaced form, `namespaceType: BUILD_ID`, which puts each build's id in its key).
//!
//! The store is read through Amazon S3's own listing over the in-process callback — the seam
//! the build's upload itself travels over — using the client
//! [`crate::artifact_upload_authorization`] builds for that, so what this suite asserts on is
//! what really arrived.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, keys_held};
use super::build_log_delivery::{codebuild, project_body, role_stating, settled_build};

/// The file every build below writes, and the one path its `artifacts` section declares.
const PRODUCED_FILE: &str = "result.txt";

/// The `name` the destination gives its object — "the name of the output artifact object" —
/// stated so the key a row composes is the row's own rather than the project name CodeBuild
/// falls back to.
const OUTPUT_NAME: &str = "shared";

/// One emulator carrying IAM, Amazon S3 and CodeBuild over ONE shared engine: the role the
/// builds run as is IAM's, the destination they write to is the object store's, and the builds
/// are this service's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// A buildspec whose build phase writes the test-result document and the artifact file, and
/// declares both — the report run under `reports` and the file under `artifacts`.
fn buildspec(report_group_arn: &str) -> String {
    let document = "<testsuite name=\"suite\"><testcase classname=\"pkg.Case\" name=\"passes\" \
                    time=\"1\"/></testsuite>";
    // The specification travels in its JSON form, which YAML 1.2 reads as well: the document
    // the build writes carries quotes of its own, which a hand-written YAML scalar would have
    // to escape.
    json!({
        "version": 0.2,
        "phases": {"build": {"commands": [
            "mkdir -p results",
            format!("printf '%s' '{document}' > results/junit.xml"),
            format!("printf '%s' sealed > {PRODUCED_FILE}"),
        ]}},
        "artifacts": {"files": [PRODUCED_FILE]},
        "reports": {report_group_arn: {
            "files": ["junit.xml"],
            "base-directory": "results",
            "file-format": "JUNITXML",
        }},
    })
    .to_string()
}

/// Create the report group a build's `reports` section declares its run against, and answer
/// the ARN CodeBuild holds it under.
async fn report_group(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = codebuild(
        router,
        case,
        "CreateReportGroup",
        &json!({
            "name": name,
            "type": "TEST",
            "exportConfig": {"exportConfigType": "NO_EXPORT"},
        }),
    )
    .await;
    created["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the report group must be minted, got {created}"))
        .to_string()
}

/// RULE: every build of one project started together reaches a terminal status, mints its
/// report run and leaves its object in the store — whether the destination gives them one key
/// between them or a key each.
#[tokio::test(flavor = "multi_thread")]
async fn builds_started_together_each_settle_and_land_their_artifact() {
    // (case, how many builds start together, the destination's `namespaceType` if stated,
    //  how many keys the store must then hold)
    let rows: [(&str, usize, Option<&str>, usize); 3] = [
        ("one build, the control", 1, None, 1),
        ("two builds sharing one key", 2, None, 1),
        ("two builds whose keys carry their build id", 2, Some("BUILD_ID"), 2),
    ];

    for (index, (case, builds, namespace, keys)) in rows.into_iter().enumerate() {
        // A fresh emulator per row: a row's store must not depend on the one before.
        let router = emulator();
        let bucket = format!("together-artifacts-{index}");
        create_bucket(case, &router, &bucket).await;
        // The role every build runs as, permitted what the run performs: the upload is
        // authorized against it, and WHICH permission each step needs is the subject of
        // `artifact_upload_authorization.rs` rather than of this suite.
        let role = role_stating(
            &router,
            &format!("together-role-{index}"),
            json!([{"Effect": "Allow", "Action": "*", "Resource": "*"}]),
        )
        .await;
        let group = report_group(&router, case, &format!("together-reports-{index}")).await;

        let project = format!("together-project-{index}");
        let mut artifacts = json!({
            "type": "S3",
            "location": bucket.clone(),
            "name": OUTPUT_NAME,
        });
        if let (Value::Object(members), Some(namespace)) = (&mut artifacts, namespace) {
            members.insert("namespaceType".to_string(), json!(namespace));
        }
        let created = codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(&group),
                json!({"artifacts": artifacts}),
            ),
        )
        .await;
        assert_eq!(
            created["project"]["name"],
            json!(project),
            "case {case:?}: the project must be created, got {created}"
        );

        // Started TOGETHER, so neither build waits for the other to be asked for: the futures
        // are driven at once rather than one after the other.
        let started: Vec<Value> = started_together(&router, case, &project, builds).await;
        for (position, settled) in started.iter().enumerate() {
            assert_eq!(
                settled["buildStatus"],
                json!("SUCCEEDED"),
                "case {case:?}, build {position}: expected a terminal SUCCEEDED, got {settled}"
            );
            assert_eq!(
                settled["buildComplete"],
                json!(true),
                "case {case:?}, build {position}: a build that ended reports itself complete, \
                 got {settled}"
            );
            assert_eq!(
                settled["currentPhase"],
                json!("COMPLETED"),
                "case {case:?}, build {position}: a build that ended sits in its terminal \
                 phase, got {settled}"
            );
            assert_eq!(
                settled["reportArns"].as_array().map(Vec::len),
                Some(1),
                "case {case:?}, build {position}: the report run its buildspec declared must be \
                 minted, got {settled}"
            );
        }

        let held = keys_held(case, &router, &bucket).await;
        assert_eq!(
            held.len(),
            keys,
            "case {case:?}: expected {keys} key(s) in the store, got {held:?}"
        );
        for key in &held {
            assert!(
                key.ends_with(PRODUCED_FILE),
                "case {case:?}: every key must be the object the artifacts declared, got {held:?}"
            );
        }
    }
}

/// Start `builds` builds of `project` at the same instant and settle every one of them.
///
/// The starts are driven together rather than in sequence: a build held by another would leave
/// the second start waiting, which is the condition this suite is about. One build is the
/// control, so the only counts this takes are one and two.
async fn started_together(
    router: &MultiServiceRouter,
    case: &str,
    project: &str,
    builds: usize,
) -> Vec<Value> {
    match builds {
        1 => vec![settled_build(router, case, project).await],
        _ => {
            let (first, second) = tokio::join!(
                settled_build(router, case, project),
                settled_build(router, case, project),
            );
            vec![first, second]
        }
    }
}
