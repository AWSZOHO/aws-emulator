// SPDX-License-Identifier: CC0-1.0

//! The DIRECTORIES a build's own commands make in its working tree, driven over the wire the
//! router serves through the harness [`super::project_build_lifecycle`] owns.
//!
//! The rule under test: a build's commands run in a working tree of their own, so a directory
//! one of them MAKES is a directory of that tree from that moment — the commands after it
//! enter it (`cd`), ask about it (`test -d`) and write into it by a relative path — and so is
//! the source directory the build starts in, with every directory it is reached through. A
//! path nothing made and nothing lies under is still no directory, so `cd` into one fails the
//! command exactly as a shell does.
//!
//! Every row is one build of its own, because what is asserted is the status the build's
//! phase ends in: a command the environment performed answers zero and the phase SUCCEEDS,
//! and a command that failed ends the phase with CodeBuild's own context for it.

use serde_json::json;

use crate::project_build_lifecycle::{
    create_project, emulator, read_until_complete, start_build,
};

/// The command lines the rows run, as ONE phase's command list: each row is the whole list,
/// so a row's own commands are the only thing that decides its build.
type Row = (&'static str, Vec<&'static str>, &'static str);

/// The rows, differing along what the rule generalises over: whether the directory was made
/// or only has a file under it, how deep it is, whether its name carries a space, which
/// spelling names it, and the paths that are no directory at all.
fn rows() -> Vec<Row> {
    vec![
        (
            "a directory the build makes, then enters and writes into",
            vec![
                "mkdir -p out",
                "test -d out",
                "cd out",
                "printf '%s' built > app.txt",
                "cat app.txt",
            ],
            "SUCCEEDED",
        ),
        (
            "a nested directory made in one call",
            vec![
                "mkdir -p deep/er/est",
                "test -d deep/er",
                "cd deep/er/est",
                "printf '%s' nested > leaf.txt",
                "cd ../../..",
                "cat deep/er/est/leaf.txt",
            ],
            "SUCCEEDED",
        ),
        (
            "a directory whose name carries a space",
            vec![
                "mkdir -p \"a directory\"",
                "cd \"a directory\"",
                "printf '%s' spaced > \"a file.txt\"",
                "cat \"a file.txt\"",
            ],
            "SUCCEEDED",
        ),
        (
            "the source directory the build starts in, named absolutely",
            vec![
                "cd \"$CODEBUILD_SRC_DIR\"",
                "mkdir -p \"$CODEBUILD_SRC_DIR/made\"",
                "test -d \"$CODEBUILD_SRC_DIR/made\"",
            ],
            "SUCCEEDED",
        ),
        (
            "the directory the source directory is reached through",
            vec!["cd ..", "cd \"$OLDPWD\"", "pwd"],
            "SUCCEEDED",
        ),
        (
            // A directory exists as long as a file lies under it, made or not: a build that
            // only wrote a file has the directory of that file.
            "a directory only a file lies under",
            vec!["printf '%s' kept > held/file.txt", "test -d held", "cd held"],
            "SUCCEEDED",
        ),
        (
            "a path nothing holds, which is no directory",
            vec!["cd nothing-is-here"],
            "FAILED",
        ),
        (
            "a path the tree holds a file at, which is no directory either",
            vec!["printf '%s' plain > file.txt", "cd file.txt"],
            "FAILED",
        ),
    ]
}

/// RULE: the directories a build's commands make are directories of its working tree, and a
/// path that is no directory still fails the command that names it.
#[tokio::test]
async fn a_build_runs_in_the_directories_its_own_commands_make() {
    for (index, (case, commands, outcome)) in rows().into_iter().enumerate() {
        let router = emulator();
        let project = format!("tree-directories-{index:02}");
        let buildspec = json!({
            "version": 0.2,
            "phases": {"build": {"commands": commands.clone()}},
        })
        .to_string();
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}}),
        )
        .await;
        let started = start_build(&router, json!({"projectName": project.clone()})).await;
        let id = started["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartBuild must mint a build, got {started}"))
            .to_string();
        let settled = read_until_complete(&router, &id).await;

        assert_eq!(
            settled["buildStatus"],
            json!(outcome),
            "case {case:?}: expected the build to end {outcome}, got {settled}"
        );
        let build_phase = settled["phases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|phase| phase["phaseType"] == json!("BUILD"))
            .unwrap_or_else(|| panic!("case {case:?}: expected a BUILD phase, got {settled}"));
        assert_eq!(
            build_phase["phaseStatus"],
            json!(outcome),
            "case {case:?}: the phase its commands ran in must report {outcome}, got \
             {build_phase}"
        );
    }
}
