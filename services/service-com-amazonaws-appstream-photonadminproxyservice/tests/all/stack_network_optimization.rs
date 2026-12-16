// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the network optimization configuration a stack carries.
//!
//! Every case drives the awsJson1_1 front door through the shared
//! [`Emulator`](crate::stack_fleet_lifecycle::Emulator) harness, so what is exercised is
//! the dispatch → deserialize → handle → serialize walk.
//!
//! The rule under test, asserted over a TABLE of inputs rather than over one recorded
//! request: a stack's network optimization configuration is whatever the last request
//! settled for it — the create stores what it names, an update replaces it, naming the
//! attribute in `AttributesToDelete` returns the stack to the AWS default — and the
//! member is reported only while the stack HAS one, from the create's own response, from
//! every update's response and from every later `DescribeStacks` alike.
//!
//! Naming the attribute in `AttributesToDelete` and setting it in the same request asks
//! for two outcomes for one field, which is refused as an incorrect combination of
//! parameters and settles nothing.

use serde_json::{json, Value};

use crate::stack_fleet_lifecycle::{assert_error, Emulator};

/// The statuses the configuration accepts, which are `NetworkOptimizerStatus`'s
/// (`smithy_query(query="shape", shape="NetworkOptimizerStatus")`, kept as
/// `NETWORK_OPTIMIZER_STATUS_VALUES` in `src/ops/types/shared_types.rs`).
const STATUSES: &[&str] = &["ENABLED", "DISABLED"];

/// The stack attribute that returns the configuration to the AWS default
/// (`StackAttribute`, kept as `STACK_ATTRIBUTE_VALUES`).
const ATTRIBUTE: &str = "NETWORK_OPTIMIZER_CONFIGURATION";

/// The configuration the given status is carried as.
fn configuration(status: &str) -> Value {
    json!({ "Status": status })
}

/// What `DescribeStacks` reports for `name`, so every rule is checked against the stored
/// record rather than against the response that wrote it.
async fn described(emulator: &Emulator, case: &str, name: &str) -> Value {
    let described = emulator
        .ok(case, "DescribeStacks", json!({ "Names": [name] }))
        .await;
    described["Stacks"][0].clone()
}

#[tokio::test]
async fn a_created_stack_reports_the_configuration_its_request_named() {
    // Rows: each status the model admits, and the create that names none — the stack then
    // reports no member at all, which is how it reports the AWS default.
    let cases: Vec<(String, Option<&str>)> = STATUSES
        .iter()
        .map(|status| (format!("created {status}"), Some(*status)))
        .chain([("created without a configuration".to_string(), None)])
        .collect();

    for (case, status) in cases {
        let emulator = Emulator::new();
        let name = "optimized";
        let mut request = json!({ "Name": name, "Description": "kept" });
        if let Some(status) = status {
            request["NetworkOptimizerConfiguration"] = configuration(status);
        }
        let created = emulator.ok(&case, "CreateStack", request).await;
        let expected = status.map(configuration);

        assert_eq!(
            created["Stack"].get("NetworkOptimizerConfiguration").cloned(),
            expected,
            "case {case:?}: CreateStack must report the configuration the request settled, \
             got {created}"
        );

        // ROUND TRIP: the reader answers from the stored record.
        let stack = described(&emulator, &case, name).await;
        assert_eq!(
            stack.get("NetworkOptimizerConfiguration").cloned(),
            expected,
            "case {case:?}: DescribeStacks must report the stored configuration, got {stack}"
        );
    }
}

#[tokio::test]
async fn an_update_replaces_the_configuration_and_the_attribute_clears_it() {
    // Rows: every ordered pair of "what the stack was created with" and "what the update
    // names", including a stack created without one and an update to the same status it
    // already had.
    let created_with: Vec<Option<&str>> = STATUSES
        .iter()
        .map(|status| Some(*status))
        .chain([None])
        .collect();

    for before in created_with {
        for after in STATUSES {
            let case = format!(
                "created {} then updated to {after}",
                before.unwrap_or("nothing")
            );
            let emulator = Emulator::new();
            let name = "reoptimized";
            let mut create = json!({ "Name": name });
            if let Some(before) = before {
                create["NetworkOptimizerConfiguration"] = configuration(before);
            }
            emulator.ok(&case, "CreateStack", create).await;

            let updated = emulator
                .ok(
                    &case,
                    "UpdateStack",
                    json!({
                        "Name": name,
                        "NetworkOptimizerConfiguration": configuration(after),
                    }),
                )
                .await;
            assert_eq!(
                updated["Stack"].get("NetworkOptimizerConfiguration").cloned(),
                Some(configuration(after)),
                "case {case:?}: UpdateStack must report the configuration it set, got {updated}"
            );
            let stack = described(&emulator, &case, name).await;
            assert_eq!(
                stack.get("NetworkOptimizerConfiguration").cloned(),
                Some(configuration(after)),
                "case {case:?}: DescribeStacks must report the updated configuration, got \
                 {stack}"
            );

            // An update that names no configuration leaves the stored one alone.
            let untouched = emulator
                .ok(
                    &case,
                    "UpdateStack",
                    json!({ "Name": name, "Description": "unrelated" }),
                )
                .await;
            assert_eq!(
                untouched["Stack"]
                    .get("NetworkOptimizerConfiguration")
                    .cloned(),
                Some(configuration(after)),
                "case {case:?}: an update that omits the member must leave it alone, got \
                 {untouched}"
            );

            // Naming the attribute returns the stack to the AWS default: the member is
            // ABSENT from the answer, not present and empty.
            let cleared = emulator
                .ok(
                    &case,
                    "UpdateStack",
                    json!({ "Name": name, "AttributesToDelete": [ATTRIBUTE] }),
                )
                .await;
            assert_eq!(
                cleared["Stack"].get("NetworkOptimizerConfiguration"),
                None,
                "case {case:?}: clearing the attribute must leave no member, got {cleared}"
            );
            let stack = described(&emulator, &case, name).await;
            assert_eq!(
                stack.get("NetworkOptimizerConfiguration"),
                None,
                "case {case:?}: DescribeStacks must report no member either, got {stack}"
            );

            // What was cleared can be set again.
            let reset = emulator
                .ok(
                    &case,
                    "UpdateStack",
                    json!({
                        "Name": name,
                        "NetworkOptimizerConfiguration": configuration(after),
                    }),
                )
                .await;
            assert_eq!(
                reset["Stack"].get("NetworkOptimizerConfiguration").cloned(),
                Some(configuration(after)),
                "case {case:?}: a cleared configuration must be settable again, got {reset}"
            );
        }
    }
}

#[tokio::test]
async fn setting_and_deleting_the_configuration_at_once_is_refused() {
    for status in STATUSES {
        let case = format!("{ATTRIBUTE} set to {status} and deleted at once");
        let emulator = Emulator::new();
        let name = "conflicted";
        emulator
            .ok(
                &case,
                "CreateStack",
                json!({
                    "Name": name,
                    "NetworkOptimizerConfiguration": configuration(status),
                }),
            )
            .await;

        assert_error(
            &emulator,
            &case,
            "UpdateStack",
            json!({
                "Name": name,
                "NetworkOptimizerConfiguration": configuration(status),
                "AttributesToDelete": [ATTRIBUTE],
            }),
            400,
            "InvalidParameterCombinationException",
        )
        .await;

        // The refused update settled nothing: the stack still carries what it was created
        // with.
        let stack = described(&emulator, &case, name).await;
        assert_eq!(
            stack.get("NetworkOptimizerConfiguration").cloned(),
            Some(configuration(status)),
            "case {case:?}: a refused update must store nothing, got {stack}"
        );
    }
}
