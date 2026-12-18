// SPDX-License-Identifier: CC0-1.0

//! The SOURCE DIRECTORY a build's commands run in, driven over the wire the router serves
//! through the harness [`super::project_build_lifecycle`] owns.
//!
//! The rule under test: the build environment publishes `CODEBUILD_SRC_DIR` as the ABSOLUTE
//! path of the primary source directory — "the directory path that CodeBuild uses for the
//! build" — it is the SAME path in every phase of the build, it is the directory the
//! commands start in, and a path a command writes RELATIVE to nothing lands under it.
//!
//! What the build itself reports is read back through its `env/exported-variables`, so the
//! assertions are made on the values the build's own commands observed rather than on
//! anything this test computed.

use serde_json::{json, Value};

use crate::project_build_lifecycle::{
    create_project, emulator, read_until_complete, start_build, COMMAND_PHASES,
};

/// The variables the buildspec exports, one per phase that runs commands plus the two the
/// build phase reads back off the tree.
fn exported(build: &Value) -> Vec<(String, String)> {
    build["exportedEnvironmentVariables"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|variable| {
            (
                variable["name"].as_str().unwrap_or_default().to_string(),
                variable["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The value exported under `name`, or the empty string when the build exported none.
fn value_of(build: &Value, name: &str) -> String {
    exported(build)
        .into_iter()
        .find(|(exported, _)| exported == name)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// RULE: every phase of a build is given the same absolute source directory, that directory
/// is the one its commands are in, and a relative write lands in it.
#[tokio::test]
async fn every_phase_is_given_the_same_absolute_source_directory() {
    let router = emulator();
    // One exported variable per phase that runs commands, so the comparison spans the whole
    // build rather than one phase: `COMMAND_PHASES` is the buildspec's own phase list, each
    // entry pairing the phase a build REPORTS with the key a buildspec declares it under.
    let mut phases = serde_json::Map::new();
    let mut names: Vec<String> = Vec::new();
    for (index, (_, buildspec_key)) in COMMAND_PHASES.iter().enumerate() {
        let name = format!("SRC_{index}");
        let working = format!("PWD_{index}");
        let mut commands = vec![
            format!("export {name}=\"$CODEBUILD_SRC_DIR\""),
            format!("export {working}=\"$(pwd)\""),
        ];
        // The build phase moves the session into a directory of its own and writes a file by
        // a RELATIVE path, so the phase after it states whether either travelled with it.
        if *buildspec_key == "build" {
            commands.push("mkdir -p moved".to_string());
            commands.push("cd moved".to_string());
            commands.push("printf '%s' landed > relative.txt".to_string());
        }
        // The last phase reads the relative write back, through the source directory the
        // environment published to it.
        if *buildspec_key == "post_build" {
            commands.push(
                "export RELATIVE=\"$(cat \"$CODEBUILD_SRC_DIR/moved/relative.txt\")\""
                    .to_string(),
            );
            names.push("RELATIVE".to_string());
        }
        phases.insert((*buildspec_key).to_string(), json!({ "commands": commands }));
        names.push(name);
        names.push(working);
    }

    let buildspec = json!({
        "version": 0.2,
        "env": {"exported-variables": names.clone()},
        "phases": Value::Object(phases),
    })
    .to_string();
    create_project(
        &router,
        "source-directory",
        json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}}),
    )
    .await;
    let started = start_build(&router, json!({"projectName": "source-directory"})).await;
    let id = started["id"].as_str().expect("a build id").to_string();
    let settled = read_until_complete(&router, &id).await;

    assert_eq!(
        settled["buildStatus"],
        json!("SUCCEEDED"),
        "the build reading its own source directory must succeed, got {settled}"
    );

    // Every phase was given the same directory, and it is absolute.
    let source_directories: Vec<String> = names
        .iter()
        .filter(|name| name.starts_with("SRC_"))
        .map(|name| value_of(&settled, name))
        .collect();
    let first = source_directories.first().cloned().unwrap_or_default();
    assert!(
        first.starts_with('/') && first.len() > 1,
        "expected an absolute source directory, got {first:?} from {settled}"
    );
    for (index, held) in source_directories.iter().enumerate() {
        assert_eq!(
            held, &first,
            "phase {index}: expected the same source directory {first:?}, got {held:?}"
        );
    }

    // It is the directory the commands are IN: every phase up to the one that moves the
    // session into a directory of its own runs in the source directory itself.
    for (index, (reported, buildspec_key)) in COMMAND_PHASES.iter().enumerate() {
        if *buildspec_key == "post_build" {
            // The phase after the one that moved: the session carries the directory its own
            // `cd` left it in, which is a directory UNDER the source directory.
            let held = value_of(&settled, &format!("PWD_{index}"));
            assert!(
                held.starts_with(&format!("{first}/")),
                "phase {reported:?}: expected a directory under {first:?}, got {held:?}"
            );
            continue;
        }
        let held = value_of(&settled, &format!("PWD_{index}"));
        assert_eq!(
            held, first,
            "phase {reported:?}: expected the commands to run in {first:?}, got {held:?}"
        );
    }

    // The relative write landed in the source directory, under the directory the build had
    // moved into.
    assert_eq!(
        value_of(&settled, "RELATIVE"),
        "landed",
        "expected the relative write to land under the source directory, got {settled}"
    );
}
