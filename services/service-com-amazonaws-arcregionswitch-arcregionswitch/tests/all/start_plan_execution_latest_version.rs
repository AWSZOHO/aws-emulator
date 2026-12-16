// SPDX-License-Identifier: CC0-1.0

//! What `StartPlanExecution`'s `latestVersion` selects, over the wire.
//!
//! THE RULE UNDER TEST: `latestVersion` says which version of the plan the execution runs
//! and is documented as a boolean value, so the service reads it as one — asking for the
//! latest version, or carrying the member not at all, runs the version that is latest when
//! the execution starts, which is the version the execution is pinned to and every read of
//! it reports; a value that is not a boolean, and a value that declines the latest version
//! without a specific version to run instead (which `StartPlanExecutionRequest` carries no
//! member for), are both refused `IllegalArgumentException` (400) and start nothing.
//!
//! The first table spans what the rule generalises over: both boolean values, in either
//! case, and every other form a string can take — empty, a number, a version number, a word
//! and a boolean with a space around it. The second case spans the versions themselves: the
//! same plan at two revisions, so the version an execution runs is observably the one that
//! was latest when it started rather than the plan's current one.

use serde_json::json;

use crate::switch_support::{
    error_code, error_message, get_execution, plan_with_steps, poll_until_state, role_arn,
    unperformable_step, workflow_of, Emulator,
};

/// What a row expects of the start the value produces.
#[derive(Debug, PartialEq, Eq)]
enum Expected {
    /// The start is served and runs the version latest at that moment.
    Served,
    /// The start is refused because the value declines the latest version and the request
    /// names no version to run instead.
    NoSpecificVersion,
    /// The start is refused because the value is not a boolean at all.
    NotABoolean,
}

/// One row of the `latestVersion` table: the value the request carries (`None` carries the
/// member not at all) and what the service does with it.
struct Supplied {
    case: &'static str,
    value: Option<&'static str>,
    expected: Expected,
}

/// The values a boolean travels as are `true` and `false` — what
/// `smithy_query(query="doc", shape="StartPlanExecutionRequest", member="latestVersion",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`
/// documents the member as carrying ("A boolean value indicating whether to use the latest
/// version of the plan. If set to false, you must specify a specific version."). Every
/// other row is a string that is not one of them.
const SUPPLIED: &[Supplied] = &[
    Supplied {
        case: "no latestVersion at all",
        value: None,
        expected: Expected::Served,
    },
    Supplied {
        case: "the latest version asked for",
        value: Some("true"),
        expected: Expected::Served,
    },
    Supplied {
        case: "the same boolean in another case",
        value: Some("True"),
        expected: Expected::Served,
    },
    Supplied {
        case: "the latest version declined",
        value: Some("false"),
        expected: Expected::NoSpecificVersion,
    },
    Supplied {
        case: "the same boolean in upper case",
        value: Some("FALSE"),
        expected: Expected::NoSpecificVersion,
    },
    Supplied {
        case: "an empty value",
        value: Some(""),
        expected: Expected::NotABoolean,
    },
    Supplied {
        case: "a number standing in for a boolean",
        value: Some("1"),
        expected: Expected::NotABoolean,
    },
    Supplied {
        case: "a plan version number",
        value: Some("2"),
        expected: Expected::NotABoolean,
    },
    Supplied {
        case: "a word that is not a boolean",
        value: Some("yes"),
        expected: Expected::NotABoolean,
    },
    Supplied {
        case: "a boolean with a trailing space",
        value: Some("true "),
        expected: Expected::NotABoolean,
    },
];

/// The whole table, each row against its own plan so a served row's execution holds only
/// its own plan.
#[tokio::test]
async fn latest_version_is_read_as_a_boolean_and_decides_what_a_start_runs() {
    let emulator = Emulator::new();
    for (
        index,
        Supplied {
            case,
            value,
            expected,
        },
    ) in SUPPLIED.iter().enumerate()
    {
        let plan_arn = plan_with_steps(
            &emulator,
            case,
            &format!("lv{index}"),
            vec![unperformable_step("Flip")],
        )
        .await;
        let mut request = json!({
            "planArn": plan_arn,
            "targetRegion": "us-west-2",
            "action": "activate",
        });
        if let Some(value) = value {
            request["latestVersion"] = json!(value);
        }
        let (status, body) = emulator.call("StartPlanExecution", &request).await;

        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the start served, got {status} with {body}"
                );
                // The version it runs is the plan's only version so far, and the execution
                // reports that same version when it is read back.
                assert_eq!(
                    body["planVersion"],
                    json!("1"),
                    "case {case:?}: expected the version latest at the start, got {body}"
                );
                let execution_id = body["executionId"].as_str().unwrap_or_default().to_string();
                let execution = get_execution(&emulator, case, &plan_arn, &execution_id).await;
                assert_eq!(
                    execution["version"],
                    json!("1"),
                    "case {case:?}: expected the execution to report the version it runs, got \
                     {execution}"
                );
            }
            Expected::NoSpecificVersion | Expected::NotABoolean => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "IllegalArgumentException"),
                    "case {case:?}: expected 400 IllegalArgumentException, got {status} with \
                     {body}"
                );
                let sentence = if *expected == Expected::NoSpecificVersion {
                    format!(
                        "The latestVersion is false for the {plan_arn} and no specific version \
                         was specified. Please provide latestVersion 'true' to execute the \
                         latest version of the plan."
                    )
                } else {
                    format!(
                        "The latestVersion is not a boolean value for the {plan_arn}. Please \
                         provide 'true' or 'false' for latestVersion."
                    )
                };
                let message = error_message(&body);
                assert_eq!(
                    message, sentence,
                    "case {case:?}: expected the service's own sentence, got {message:?}"
                );
                // A refused start records nothing.
                let (status, page) = emulator
                    .call("ListPlanExecutions", &json!({"planArn": plan_arn}))
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: ListPlanExecutions expected 200, got {status} with {page}"
                );
                assert_eq!(
                    page["items"],
                    json!([]),
                    "case {case:?}: a refused start must record no execution, got {}",
                    page["items"]
                );
            }
        }
    }
}

/// The version an execution runs is the one that was latest when IT started: a later write
/// of the plan moves the plan's own version and leaves the finished execution reporting the
/// version it ran, and the next start runs the new one.
#[tokio::test]
async fn an_execution_runs_the_version_that_was_latest_when_it_started() {
    let case = "one plan at two revisions";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "versioned",
        vec![unperformable_step("Flip")],
    )
    .await;

    let (status, first) = emulator
        .call(
            "StartPlanExecution",
            &json!({
                "planArn": plan_arn,
                "targetRegion": "us-west-2",
                "action": "activate",
                "latestVersion": "true",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first start expected 200, got {status} with {first}"
    );
    assert_eq!(
        first["planVersion"],
        json!("1"),
        "case {case:?}: expected the plan's first version, got {first}"
    );
    let first_id = first["executionId"].as_str().unwrap_or_default().to_string();
    // The steps of this plan drive another service's resources, which this emulator does
    // not run, so the execution reaches a state it never leaves and releases the plan.
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &first_id,
        &["failed", "completedWithExceptions", "completed", "canceled"],
    )
    .await;

    // A write of the plan makes a new version.
    let (status, updated) = emulator
        .call(
            "UpdatePlan",
            &json!({
                "arn": plan_arn,
                "executionRole": role_arn("ArcRegionSwitchRole"),
                "workflows": [workflow_of("activate", vec![unperformable_step("Flip")])],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdatePlan expected 200, got {status} with {updated}"
    );
    assert_eq!(
        updated["plan"]["version"],
        json!("2"),
        "case {case:?}: expected the write to make a new version, got {updated}"
    );

    // The finished execution still reports the version it ran, not the plan's current one.
    let execution = get_execution(&emulator, case, &plan_arn, &first_id).await;
    assert_eq!(
        execution["version"],
        json!("1"),
        "case {case:?}: expected the execution pinned to the version it ran, got {execution}"
    );

    // The next start runs the version that is latest now, asked for by carrying no
    // `latestVersion` at all.
    let (status, second) = emulator
        .call(
            "StartPlanExecution",
            &json!({
                "planArn": plan_arn,
                "targetRegion": "us-east-1",
                "action": "activate",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the second start expected 200, got {status} with {second}"
    );
    assert_eq!(
        second["planVersion"],
        json!("2"),
        "case {case:?}: expected the version latest at the second start, got {second}"
    );
    let second_id = second["executionId"].as_str().unwrap_or_default().to_string();
    let execution = get_execution(&emulator, case, &plan_arn, &second_id).await;
    assert_eq!(
        execution["version"],
        json!("2"),
        "case {case:?}: expected the second execution to report the new version, got \
         {execution}"
    );
}
