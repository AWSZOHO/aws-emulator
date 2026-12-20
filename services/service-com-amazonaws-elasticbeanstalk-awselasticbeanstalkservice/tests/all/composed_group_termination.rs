// SPDX-License-Identifier: CC0-1.0

//! After a `ComposeEnvironments` call there is NO group to tear down.
//!
//! The rule under test: the composition creates no environment for a version
//! label, so the teardown a client runs after it finds nothing — every operation
//! that acts on an environment a manifest named is refused with the service's own
//! not-found statement for the member the request named (`Environment not found
//! with <Name|Id>: <value> in account '<account>'`), exactly as it is for a name
//! nothing ever created.
//!
//! The rows span how such a teardown addresses what it believes was composed: a
//! plain environment name a manifest declared, a name the request's `GroupName`
//! would have completed, and each of them with the resources asked for as well —
//! and the operations span what a client reaches for after a compose:
//! `TerminateEnvironment` and `RestartAppServer`.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder and the XML reader) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest,
};
use crate::harness::{Emulator, SOLUTION_STACK};
use crate::lifecycle::account;

/// The group the composition names.
const GROUP_NAME: &str = "ops";

/// The manifests the composition names, and the environment each one asks for
/// once the group has completed its name — written out rather than recomputed.
const MANIFESTS: [(&str, &str, &str); 2] = [
    ("cgx-v-front", "cgx-front", "cgx-front"),
    ("cgx-v-worker", "cgx-worker+", "cgx-worker-ops"),
];

/// The statement the environment-LIFECYCLE pair of this service words a missing
/// environment with: the member kind the request named it by and its value, in
/// this account. Written out HERE rather than imported from the service, so a
/// change to the handlers' wording fails this suite instead of moving with it.
fn missing_environment(kind: &str, value: &str) -> String {
    format!(
        "Environment not found with {kind}: {value} in account '{}'",
        account()
    )
}

/// The statement every OTHER environment lookup of this service words it with:
/// the input member the caller used and its value. Written out here for the same
/// reason.
fn no_environment_found(member: &str, value: &str) -> String {
    format!("No Environment found for {member} = '{value}'.")
}

/// One row of the teardown table: the operation a client reaches for, the extra
/// members its request carries, and the statement the service words a missing
/// environment with for it.
type TeardownRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, String);

/// RULE: nothing of the group the manifests describe exists, so every call that
/// would tear one of them down is refused for the environment it named.
#[tokio::test]
async fn there_is_no_composed_group_to_tear_down() {
    let case = "the composed group's teardown";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    for (version_label, manifest_name, _) in MANIFESTS {
        given_version(
            &emulator,
            case,
            version_label,
            &[(
                "env.yaml",
                &manifest(manifest_name, Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = MANIFESTS.iter().map(|(label, _, _)| *label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    // Nothing was composed, so the teardown below has nothing to find: the
    // composition answered no environment at all.
    assert!(
        composed_environment_names(&composed).is_empty(),
        "case {case:?}: expected no composed environment, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for (_, _, requested_name) in MANIFESTS {
        // (the operation, the extra members the request carries, the statement it
        // words a missing environment with)
        let rows: [TeardownRow<'_>; 3] = [
            (
                "TerminateEnvironment",
                Vec::new(),
                missing_environment("Name", requested_name),
            ),
            (
                "TerminateEnvironment",
                vec![("TerminateResources", "true")],
                missing_environment("Name", requested_name),
            ),
            (
                "RestartAppServer",
                Vec::new(),
                no_environment_found("EnvironmentName", requested_name),
            ),
        ];
        for (action, extra, expected) in rows {
            let row = format!("{action} for {requested_name:?} carrying {extra:?}");
            let mut params = vec![("EnvironmentName", requested_name)];
            params.extend(extra);
            let refused = emulator.call(action, &params).await;
            assert_eq!(
                refused.status, 400,
                "case {row:?}: expected HTTP 400, got {} and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {row:?}: expected InvalidParameterValue, got body {}",
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                expected,
                "case {row:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
        }
    }
}
