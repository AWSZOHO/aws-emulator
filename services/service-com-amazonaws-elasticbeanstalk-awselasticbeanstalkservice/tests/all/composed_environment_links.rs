// SPDX-License-Identifier: CC0-1.0

//! The `EnvironmentLinks` a manifest declares wire NOTHING.
//!
//! The rule under test: a link is "defined in the environment's manifest"
//! (`EnvironmentLink`) and is carried by the environment the manifest describes —
//! and the composition that would create that environment is withdrawn, so a
//! manifest set whose members link to each other composes nothing and there is no
//! environment for a link to be reported on. The call is served `200` with an
//! empty `Environments` list, and no read of this account reports an
//! `EnvironmentLink` at all.
//!
//! The rows span how the manifests can name each other: a link to a name a
//! `GroupName` would complete, a link to a plain name, and a manifest that
//! declares several links — none of which brings an environment into being.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, reports,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The group the composition names, which would complete every link target that
/// ends in the placeholder.
const GROUP_NAME: &str = "dev";

/// One manifest of the group: the version label whose bundle carries it, the
/// `EnvironmentName` it declares, and the links it declares as it writes them.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    links: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest linking to a name the group completes",
            version_label: "cel-v-front",
            manifest_name: "cel-front+",
            links: &[("WORKERQUEUE", "cel-worker+")],
        },
        Row {
            case: "a manifest linking to a plain name, and to two environments",
            version_label: "cel-v-worker",
            manifest_name: "cel-worker+",
            links: &[("CACHE", "cel-cache"), ("FRONT", "cel-front+")],
        },
        Row {
            case: "a manifest declaring no link at all",
            version_label: "cel-v-cache",
            manifest_name: "cel-cache",
            links: &[],
        },
    ]
}

/// RULE: a linked manifest set composes no environment, so nothing carries a
/// link.
#[tokio::test]
async fn a_linked_manifest_set_wires_no_environment() {
    let case = "a linked manifest set";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.manifest_name, Some(&stack), None, &[], row.links),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    assert!(
        composed_environment_names(&composed).is_empty(),
        "case {case:?}: expected no composed environment, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );
    assert!(
        !reports(&composed.body, "EnvironmentLinks"),
        "case {case:?}: there is no environment for a link to be reported on, got body {}",
        composed.body
    );

    // And no read reports one either: the application holds no environment, so
    // no link of any manifest reached this account's state.
    let (environments, described) = described_environments(&emulator, case).await;
    assert!(
        environments.is_empty(),
        "case {case:?}: expected the application to hold no environment, got body {}",
        described.body
    );
    assert!(
        !reports(&described.body, "EnvironmentLinks"),
        "case {case:?}: expected no EnvironmentLinks in the read, got body {}",
        described.body
    );
}
