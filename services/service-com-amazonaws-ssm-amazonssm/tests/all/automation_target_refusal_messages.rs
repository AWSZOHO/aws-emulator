// SPDX-License-Identifier: CC0-1.0

//! How an Automation start refuses a value its runbook does not admit, and a tag target the
//! runbook's own declared resource type cannot be resolved for.
//!
//! Two rules, both end to end through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol"):
//!
//! 1. a value supplied for a parameter whose declaration carries an `allowedPattern` the value
//!    does not match is refused `InvalidAutomationExecutionParametersException` stating the
//!    PARAMETER, the VALUE that was refused and the PATTERN it had to match — whichever member
//!    of the start supplied it;
//! 2. a target that DESCRIBES its resources by tag is resolved through a resource-type filter
//!    built from the type the runbook is typed for ("specify a target type to define the kinds
//!    of resources the document can run on", `CreateDocumentRequest$TargetType`), so a runbook
//!    typed for a resource type that resolution does not support is refused `InvalidTarget`
//!    stating that TYPE — while a runbook that declares a node type, or none at all, has its
//!    tag target resolved and starts whatever that resolution came to.
//!
//! Both are tables, whose rows differ along what the rules generalise over: the pattern, the
//! value and the member that supplied it for the first; the TYPE the runbook declares and the
//! form the tag target is written in for the second.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router_with_engine, REGION};

/// A tag key no resource of the Region carries, so the rows are about the runbook's declared
/// TYPE rather than about what the criterion selected.
const TAG_KEY: &str = "Fleet";

/// The value that tag key is given.
const TAG_VALUE: &str = "blue";

/// Create an Automation runbook of `name`, declaring `parameters` and typed for `target_type`
/// where the row names one, asserting the write succeeded.
async fn runbook(
    router: &MultiServiceRouter,
    name: &str,
    parameters: &Value,
    target_type: Option<&str>,
) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one step, run for whatever the start targets",
        "parameters": parameters,
        "mainSteps": [
            {"name": "only", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    });
    let mut create = json!({
        "Name": name,
        "DocumentType": "Automation",
        "Content": content.to_string(),
    });
    if let Some(target_type) = target_type {
        create["TargetType"] = json!(target_type);
    }
    let (status, created) = call(router, "CreateDocument", &create).await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created}"
    );
}

/// Call one operation, asserting it was served, and answering what it answered.
async fn served(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, response) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be served, got {status} with {response}"
    );
    response
}

/// Let the clock reach the pickup every execution of the Region is waiting for, so a case can
/// read what the start came to without waiting for that span to pass.
fn pick_up(engine: &Arc<engine::InMemoryEngine>) {
    let long_ago = SystemTime::now() - Duration::from_secs(3_600);
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(long_ago);
        }
    }
}

/// RULE: a value outside a parameter's own `allowedPattern` is refused naming the parameter,
/// the value and the pattern — so a caller can tell WHICH value failed and WHAT it had to
/// match.
///
/// The rows differ along the pattern the runbook declares, the value the start supplies, and
/// the member it supplies it through: the start's own `Parameters` and a `TargetMaps` entry,
/// which is "a key-value mapping of document parameters to target resources" and so supplies
/// the parameter just as `Parameters` does.
#[tokio::test]
async fn a_value_outside_a_parameters_pattern_is_refused_naming_the_pattern() {
    let (router, _engine) = router_with_engine();

    // (case, the allowedPattern the runbook declares, the value the start supplies, whether it
    // supplies it through a target map)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        (
            "a duration outside the pattern, through a target map",
            "^PT[0-9]S$",
            "PT10S",
            true,
        ),
        (
            "the same value through the start's own parameters",
            "^PT[0-9]S$",
            "PT10S",
            false,
        ),
        (
            "a value the pattern's own character class excludes",
            "^[a-z]+$",
            "Blue7",
            false,
        ),
        (
            "a value longer than the pattern's own bound",
            "^.{1,3}$",
            "four",
            true,
        ),
        (
            "a value the anchored pattern only partly matches",
            "^prod-[0-9]+$",
            "prod-7-staging",
            false,
        ),
    ];

    for (position, (case, pattern, value, through_a_map)) in rows.into_iter().enumerate() {
        let name = format!("Patterned-{position}");
        runbook(
            &router,
            &name,
            &json!({"Hold": {"type": "String", "allowedPattern": pattern}}),
            None,
        )
        .await;
        let mut start = json!({"DocumentName": name});
        if through_a_map {
            start["TargetMaps"] = json!([{"Hold": [value]}]);
        } else {
            start["Parameters"] = json!({"Hold": [value]});
        }
        let (status, response) = call(&router, "StartAutomationExecution", &start).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidAutomationExecutionParametersException"),
            "case {case:?}: expected the start to be refused, got {status} with {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("Parameter \"Hold\" has value \"{value}\" not matching \"{pattern}\"."),
            "case {case:?}: expected the refusal to state the parameter, the value and the \
             pattern, got {response}"
        );
    }

    // The control: a value the pattern DOES match is not refused at all.
    let case = "a value inside the pattern";
    runbook(
        &router,
        "PatternedAccepted",
        &json!({"Hold": {"type": "String", "allowedPattern": "^PT[0-9]S$"}}),
        None,
    )
    .await;
    served(
        &router,
        case,
        "StartAutomationExecution",
        &json!({"DocumentName": "PatternedAccepted", "Parameters": {"Hold": ["PT1S"]}}),
    )
    .await;
}

/// RULE: a tag target is resolved through a resource-type filter built from the type the
/// runbook is typed for, so a runbook typed for a resource type that resolution does not
/// support is refused `InvalidTarget` naming that TYPE — while a runbook typed for a managed
/// node, for every resource type, or for none at all has its tag target resolved and is served
/// whatever that resolution came to.
///
/// The rows differ along the type the runbook declares — one of two types outside the supported
/// set, each node type inside it, the `/` that admits every type, and none at all — and along
/// the form the tag target is written in (`tag:<key>` and `tag-key`).
#[tokio::test]
async fn a_tag_target_on_a_runbook_typed_for_another_resource_is_refused_for_that_type() {
    let (router, _engine) = router_with_engine();
    // (case, the TargetType the runbook declares, the target the start names, the type the
    // refusal must name — or None where the start is served instead)
    let rows: Vec<(&str, Option<&str>, Value, Option<&str>)> = vec![
        (
            "a runbook typed for a parameter, targeted by tag key and value",
            Some("/AWS::SSM::Parameter"),
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
            Some("/AWS::SSM::Parameter"),
        ),
        (
            "the same runbook targeted by tag key alone",
            Some("/AWS::SSM::Parameter"),
            json!({"Key": "tag-key", "Values": [TAG_KEY]}),
            Some("/AWS::SSM::Parameter"),
        ),
        (
            "a runbook typed for a bucket",
            Some("/AWS::S3::Bucket"),
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
            Some("/AWS::S3::Bucket"),
        ),
        (
            "a runbook typed for EC2 instances",
            Some("/AWS::EC2::Instance"),
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
            None,
        ),
        (
            "a runbook typed for hybrid-activation managed nodes",
            Some("/AWS::SSM::ManagedInstance"),
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
            None,
        ),
        (
            "a runbook that runs on every type of resource",
            Some("/"),
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
            None,
        ),
        (
            "a runbook that declares no target type at all",
            None,
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
            None,
        ),
    ];

    for (position, (case, target_type, target, unsupported)) in rows.into_iter().enumerate() {
        let name = format!("Typed-{position}");
        runbook(
            &router,
            &name,
            &json!({"Node": {"type": "String"}}),
            target_type,
        )
        .await;
        let start = json!({
            "DocumentName": name,
            "TargetParameterName": "Node",
            "Targets": [target],
        });
        let Some(unsupported) = unsupported else {
            // A type the resolution supports leaves the targets to resolve: no node of the
            // Region carries the tag, so the execution that starts runs for no target at all.
            served(&router, case, "StartAutomationExecution", &start).await;
            continue;
        };
        let (status, response) = call(&router, "StartAutomationExecution", &start).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidTarget"),
            "case {case:?}: expected the start to be refused as an invalid target, got {status} \
             with {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("Unsupported service=/AWS in ResourceTypeFilter - {unsupported}"),
            "case {case:?}: expected the refusal to state the declared type, got {response}"
        );
    }
}

/// RULE, the other side of it: a target that NAMES its resources rather than describing them by
/// tag is resolved from the request itself, so the runbook's declared type refuses nothing — a
/// `ParameterValues` target on a runbook typed for a parameter still starts, and fans the
/// runbook out over the values it named.
#[tokio::test]
async fn a_named_value_target_is_not_refused_for_the_runbooks_type() {
    let (router, _engine) = router_with_engine();
    let case = "a ParameterValues target on a runbook typed for a parameter";
    runbook(
        &router,
        "TypedByValue",
        &json!({"Node": {"type": "String"}}),
        Some("/AWS::SSM::Parameter"),
    )
    .await;
    let started = served(
        &router,
        case,
        "StartAutomationExecution",
        &json!({
            "DocumentName": "TypedByValue",
            "TargetParameterName": "Node",
            "Targets": [{"Key": "ParameterValues", "Values": ["one", "two"]}],
        }),
    )
    .await;
    let execution_id = started["AutomationExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let read = served(
        &router,
        case,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        read["AutomationExecution"]["ResolvedTargets"]["ParameterValues"],
        json!(["one", "two"]),
        "case {case:?}: expected the named values to be the resolved targets, got {read}"
    );
}

/// RULE: a rate-controlled start whose targets resolve to NO resource is served — the
/// resolution is what the start runs the runbook for, so a criterion that selects nothing
/// begins an execution that fans out over nothing: it holds no child, no step of its own, and
/// its status is the aggregate of the children it started.
///
/// The rows differ along the criterion that selects nothing: each tag form, and a resource
/// group this emulator registers none of.
#[tokio::test]
async fn a_start_whose_targets_resolve_to_nothing_fans_out_over_nothing() {
    let (router, engine) = router_with_engine();
    runbook(
        &router,
        "ResolvingNothing",
        &json!({"Node": {"type": "String"}}),
        None,
    )
    .await;

    let rows: Vec<(&str, Value)> = vec![
        (
            "a tag key and value nothing carries",
            json!({"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}),
        ),
        (
            "a tag key nothing carries",
            json!({"Key": "tag-key", "Values": [TAG_KEY]}),
        ),
        (
            "a resource group this Region holds none of",
            json!({"Key": "ResourceGroup", "Values": ["absent-group"]}),
        ),
    ];

    for (case, target) in rows {
        let started = served(
            &router,
            case,
            "StartAutomationExecution",
            &json!({
                "DocumentName": "ResolvingNothing",
                "TargetParameterName": "Node",
                "Targets": [target],
            }),
        )
        .await;
        let execution_id = started["AutomationExecutionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        pick_up(&engine);
        let read = served(
            &router,
            case,
            "GetAutomationExecution",
            &json!({"AutomationExecutionId": execution_id}),
        )
        .await;
        let execution = &read["AutomationExecution"];
        assert_eq!(
            (
                execution["AutomationExecutionStatus"].as_str(),
                execution["StepExecutions"].as_array().map(Vec::len),
                &execution["ResolvedTargets"]["ParameterValues"],
            ),
            (Some("Success"), Some(0), &json!([])),
            "case {case:?}: expected an execution that fanned out over nothing, got {read}"
        );
    }
}
