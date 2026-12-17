// SPDX-License-Identifier: CC0-1.0

//! What a phase's `on-failure` directive does to the phases AFTER it, and the finishing work
//! every build reports — driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE: `phases.<phase>.on-failure` takes `ABORT` or `CONTINUE`. A phase that declares
//! `ABORT` and FAILS ends the build at that phase, whichever phase it is: the later command
//! phases never run and the build packages nothing, so `BatchGetBuilds` reports none of them.
//! A phase that declares `CONTINUE` goes on to the next phase however its command failed. A
//! phase that declares NEITHER keeps the default for its position — a failure in a phase that
//! only PREPARES the build (`install`, `pre_build`) ends it, and a failure from the `build`
//! phase on does not, since the commands have run and what they wrote is in the working tree.
//! Whatever ended the build, CodeBuild still does its own finishing work: the build reports a
//! `FINALIZING` phase that SUCCEEDED before the terminal `COMPLETED` marker, and it reports it
//! even when the build never ran a command at all — a build whose buildspec could not be found
//! fails in `DOWNLOAD_SOURCE` and finalizes there.
//!
//! The rows differ along what the rule generalises over: WHICH phase fails, what its
//! `on-failure` declares (both words and nothing at all), and whether the build got as far as
//! running a command.
//!
//! What a build's terminal status is made of is `buildspec_execution.rs`'s subject, and which
//! phases a build the DEFAULT ended reports is `aborted_build_phases.rs`'s; this suite is the
//! DIRECTIVE's own effect and the finishing phase every build reports.

use serde_json::{json, Value};

use super::project_build_lifecycle::{create_project, emulator, phase_pairs, settled_build};

/// A `CreateProject` source carrying `buildspec` inline, with no input source code of its
/// own — the form that fixes exactly what a build runs.
fn source_with(buildspec: &str) -> Value {
    json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}})
}

/// A buildspec declaring all four command phases, `failing`'s command being `false` with the
/// `on-failure` `directive` names, and every other phase echoing.
fn buildspec(failing: &str, directive: Option<&str>) -> String {
    let mut spec = String::from("version: 0.2\nphases:\n");
    for declared in ["install", "pre_build", "build", "post_build"] {
        spec.push_str(&format!("  {declared}:\n"));
        if declared == failing {
            if let Some(directive) = directive {
                spec.push_str(&format!("    on-failure: {directive}\n"));
            }
        }
        let line = if declared == failing { "false" } else { "echo ran" };
        spec.push_str(&format!("    commands:\n      - {line}\n"));
    }
    spec
}

/// The phases a build reports, as their `phaseType`s in order.
fn reported(build: &Value) -> Vec<String> {
    phase_pairs(build)
        .into_iter()
        .map(|(phase, _)| phase)
        .collect()
}

/// RULE: a failing phase that declares `on-failure: ABORT` ends the build there, one that
/// declares `CONTINUE` goes on, and one that declares neither keeps the default for its
/// position — and every one of those builds still reports its finishing work.
#[tokio::test]
async fn on_failure_decides_which_phases_a_failed_build_reports() {
    let router = emulator();

    /// One row: the case, the phase whose command fails, what its `on-failure` declares, and
    /// the phases the build must report AFTER the failing one (the upload among them).
    type Row = (&'static str, &'static str, Option<&'static str>, Vec<&'static str>);

    let rows: Vec<Row> = vec![
        (
            "ABORT in the build phase skips the phases after it",
            "build",
            Some("ABORT"),
            vec![],
        ),
        (
            "CONTINUE in the build phase runs them",
            "build",
            Some("CONTINUE"),
            vec!["POST_BUILD", "UPLOAD_ARTIFACTS"],
        ),
        (
            "no directive in the build phase keeps the default for its position",
            "build",
            None,
            vec!["POST_BUILD", "UPLOAD_ARTIFACTS"],
        ),
        (
            "ABORT in the post_build phase skips the upload",
            "post_build",
            Some("ABORT"),
            vec![],
        ),
        (
            "CONTINUE in the post_build phase still reaches the upload",
            "post_build",
            Some("CONTINUE"),
            vec!["UPLOAD_ARTIFACTS"],
        ),
        (
            "ABORT in a phase that prepares the build ends it there",
            "pre_build",
            Some("ABORT"),
            vec![],
        ),
        (
            "CONTINUE in a phase that prepares the build runs every later phase",
            "pre_build",
            Some("CONTINUE"),
            vec!["BUILD", "POST_BUILD", "UPLOAD_ARTIFACTS"],
        ),
        (
            "no directive in a phase that prepares the build ends it there",
            "install",
            None,
            vec![],
        ),
    ];

    for (index, (case, failing, directive, after)) in rows.iter().enumerate() {
        let project = format!("on-failure-proj-{index}");
        create_project(&router, &project, source_with(&buildspec(failing, *directive))).await;
        let build = settled_build(&router, &project, json!({})).await;
        let pairs = phase_pairs(&build);
        let phases = reported(&build);
        let failing_phase = failing.to_ascii_uppercase();

        assert_eq!(
            build["buildStatus"],
            json!("FAILED"),
            "case {case:?}: a phase that failed fails the build, got {build}"
        );
        assert_eq!(
            pairs
                .iter()
                .find(|(phase, _)| *phase == failing_phase)
                .and_then(|(_, status)| status.clone()),
            Some("FAILED".to_string()),
            "case {case:?}: expected {failing_phase} to be reported FAILED, got {pairs:?}"
        );
        // The phases the build went on to RAN, each reported with its own outcome.
        for phase in after {
            assert_eq!(
                pairs
                    .iter()
                    .find(|(reported, _)| reported == phase)
                    .and_then(|(_, status)| status.clone()),
                Some("SUCCEEDED".to_string()),
                "case {case:?}: expected {phase} to have run after the failure, got {pairs:?}"
            );
        }
        // And the ones the build never attempted are absent — neither failed nor succeeded.
        let never = ["INSTALL", "PRE_BUILD", "BUILD", "POST_BUILD", "UPLOAD_ARTIFACTS"]
            .into_iter()
            .skip_while(|phase| *phase != failing_phase)
            .skip(1)
            .filter(|phase| !after.contains(phase));
        for phase in never {
            assert!(
                !phases.contains(&phase.to_string()),
                "case {case:?}: {phase} was never attempted, so it must not be reported, got \
                 {pairs:?}"
            );
        }
        // Whatever ended it, the build's own finishing work is reported before the marker.
        assert_eq!(
            pairs
                .iter()
                .find(|(phase, _)| phase == "FINALIZING")
                .and_then(|(_, status)| status.clone()),
            Some("SUCCEEDED".to_string()),
            "case {case:?}: expected FINALIZING to have succeeded, got {pairs:?}"
        );
        assert_eq!(
            phases.last().map(String::as_str),
            Some("COMPLETED"),
            "case {case:?}: a settled build ends in the terminal marker, got {pairs:?}"
        );
    }
}

/// RULE: a build that never ran a command finalizes too — the phase that could not prepare it
/// is followed by `FINALIZING` and then the terminal marker, with nothing in between.
///
/// The rows differ along what the rule generalises over: WHY the build could not be prepared —
/// a source tree that carries no buildspec file, a specification that is not a document, and a
/// `runtime-versions` selection naming a runtime no image has.
#[tokio::test]
async fn a_build_that_ran_no_command_still_reports_its_finishing_work() {
    let router = emulator();

    // (case, the project's source)
    let rows: [(&str, Value); 3] = [
        (
            "a source whose tree carries no buildspec file",
            json!({"source": {"type": "CODEPIPELINE"}}),
        ),
        (
            "a specification that is not a document",
            source_with("version: 0.2\n\tphases: [oops"),
        ),
        (
            "a runtime selection no build image can satisfy",
            source_with(
                "version: 0.2\nphases:\n  install:\n    runtime-versions:\n      \
                 cobol: 85\n    commands:\n      - echo never\n",
            ),
        ),
    ];

    for (index, (case, source)) in rows.into_iter().enumerate() {
        let project = format!("finalizing-proj-{index}");
        create_project(&router, &project, source).await;
        let build = settled_build(&router, &project, json!({})).await;
        let pairs = phase_pairs(&build);
        let phases = reported(&build);

        assert_eq!(
            build["buildStatus"],
            json!("FAILED"),
            "case {case:?}: a build that could not be prepared is FAILED, got {build}"
        );
        assert_eq!(
            pairs,
            vec![
                ("SUBMITTED".to_string(), Some("SUCCEEDED".to_string())),
                ("QUEUED".to_string(), Some("SUCCEEDED".to_string())),
                ("PROVISIONING".to_string(), Some("SUCCEEDED".to_string())),
                ("DOWNLOAD_SOURCE".to_string(), Some("FAILED".to_string())),
                ("FINALIZING".to_string(), Some("SUCCEEDED".to_string())),
                ("COMPLETED".to_string(), None),
            ],
            "case {case:?}: expected the phases of a build that ran no command, got {phases:?}"
        );
    }
}
