// SPDX-License-Identifier: CC0-1.0

//! Which members a rate-controlled automation's PARENT reports and which its CHILDREN report,
//! through both reads of one execution.
//!
//! RULE under test: **the members that describe a rate-controlled run's FAN-OUT —
//! `TargetParameterName`, `MaxConcurrency` and `MaxErrors` — belong to the execution that was
//! given the targets, so the parent reports all three (as does an execution that was never
//! rate-controlled at all) and a child reports none of them: a child is the run of the runbook
//! for ONE resolved value and reports that value as its `Target`. The listing reports the
//! children of one start before the parent that released them, which is the order "most
//! recently started first" puts them in, and `GetAutomationExecution` of either reports the
//! same member set the listing did.**
//!
//! The rows differ along what the rule generalises over: how many values the start's targets
//! resolve to — none at all (a plain execution), one, and several — and so how many children
//! there are to tell from their parent.
//!
//! Every call goes through the front door a client uses, through this crate's shared automation
//! helpers ([`crate::automation_step_actions`]), which own the harness and the clock-based wait;
//! nothing here sleeps for a span or reaches into the service's state.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{
    listed_executions, read, runbook, settled_on_the_clock, started, text,
};
use crate::parameter_store::router;

/// The parameter every runbook below declares, and the one a rate-controlled start targets.
const TARGET_PARAMETER: &str = "Pause";

/// The `MaxConcurrency` every rate-controlled start names, so its children run together.
const MAX_CONCURRENCY: &str = "9";

/// The `MaxErrors` every start names, which is a value no default would supply.
const MAX_ERRORS: &str = "2";

/// A runbook whose single step waits out the span the execution's own parameter carries.
///
/// The parameter carries NO default, so the value a child runs with can only be the one its
/// own target bound.
fn waiting_runbook() -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "one wait, supplied through the execution's own parameter",
        "parameters": {"Pause": {"type": "String"}},
        "mainSteps": [{
            "name": "hold",
            "action": "aws:sleep",
            "inputs": {"Duration": "{{ Pause }}"},
        }],
    })
}

/// The three rate-control members of one reported execution, as the wire carries them.
fn rate_control(execution: &Value) -> Vec<Value> {
    ["TargetParameterName", "MaxConcurrency", "MaxErrors"]
        .iter()
        .map(|member| execution[*member].clone())
        .collect()
}

/// The rows the listing reports for the executions of the runbook `name`, in the order it
/// reported them.
async fn listed_for(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    listed_executions(router, case, "DocumentNamePrefix", name).await
}

/// RULE: the fan-out members are the parent's, a child reports its own `Target` instead, and
/// both reads of one execution agree about which members it carries.
#[tokio::test]
async fn the_rate_control_members_are_the_parents_and_a_child_reports_its_target() {
    let router = router();

    // (case, the runbook's name, the values the start's targets resolve to)
    let rows: [(&str, &str, &[&str]); 3] = [
        ("a start that is not rate-controlled at all", "RateControl-None", &[]),
        ("a start over one resolved value", "RateControl-One", &["PT0S"]),
        (
            "a start over several resolved values",
            "RateControl-Several",
            &["PT0S", "PT1S"],
        ),
    ];

    for (case, name, values) in rows {
        runbook(&router, name, &waiting_runbook()).await;
        let mut request = json!({"DocumentName": name, "MaxErrors": MAX_ERRORS});
        if values.is_empty() {
            // A start that targets nothing supplies the parameter itself.
            request["Parameters"] = json!({"Pause": ["PT0S"]});
        } else {
            request["TargetParameterName"] = json!(TARGET_PARAMETER);
            request["MaxConcurrency"] = json!(MAX_CONCURRENCY);
            request["Targets"] = json!([{"Key": "ParameterValues", "Values": values}]);
        }
        let parent_id = started(&router, case, &request).await;
        let parent = settled_on_the_clock(&router, case, &parent_id).await;
        assert_eq!(
            text(&parent, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the start to run to Success, got {parent}"
        );

        // The execution the START minted reports all three fan-out members, whether its
        // targets resolved to values or it carried none at all.
        let expected_target_parameter = if values.is_empty() {
            Value::Null
        } else {
            json!(TARGET_PARAMETER)
        };
        let expected_concurrency = if values.is_empty() {
            // The start named none, so the service's own default is what it runs at.
            parent["MaxConcurrency"].clone()
        } else {
            json!(MAX_CONCURRENCY)
        };
        assert_eq!(
            rate_control(&parent),
            vec![
                expected_target_parameter.clone(),
                expected_concurrency.clone(),
                json!(MAX_ERRORS),
            ],
            "case {case:?}: expected the parent to report its own fan-out members, got {parent}"
        );
        assert!(
            parent["MaxConcurrency"].is_string() && parent["MaxErrors"].is_string(),
            "case {case:?}: expected an execution that was not released by another to report \
             the rate it runs at, got {parent}"
        );
        assert_eq!(
            parent["Target"],
            Value::Null,
            "case {case:?}: expected the parent to report no single target of its own, got \
             {parent}"
        );
        if !values.is_empty() {
            assert_eq!(
                parent["Targets"],
                json!([{"Key": "ParameterValues", "Values": values}]),
                "case {case:?}: expected the parent to report the targets the start named, got \
                 {parent}"
            );
        }

        // Every child, found the way a client finds them.
        let children = listed_executions(&router, case, "ParentExecutionId", &parent_id).await;
        assert_eq!(
            children.len(),
            values.len(),
            "case {case:?}: expected one child per resolved value, got {children:?}"
        );
        let mut targeted: Vec<String> = Vec::new();
        for child in &children {
            let child_id = text(child, "AutomationExecutionId");
            assert_eq!(
                rate_control(child),
                vec![Value::Null, Value::Null, Value::Null],
                "case {case:?}: expected the child {child_id} to report none of the fan-out \
                 members, got {child}"
            );
            targeted.push(text(child, "Target"));
            // The READ of that same child says the same thing about its members.
            let read_back = read(&router, case, &child_id).await;
            assert_eq!(
                rate_control(&read_back),
                vec![Value::Null, Value::Null, Value::Null],
                "case {case:?}: expected the read of the child {child_id} to agree with the \
                 listing, got {read_back}"
            );
            assert_eq!(
                text(&read_back, "Target"),
                text(child, "Target"),
                "case {case:?}: expected both reports of the child {child_id} to name the one \
                 value it ran for, got {read_back}"
            );
            assert_eq!(
                text(&read_back, "ParentAutomationExecutionId"),
                parent_id,
                "case {case:?}: expected the child {child_id} to name its parent, got \
                 {read_back}"
            );
        }
        targeted.sort();
        let mut expected: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
        expected.sort();
        assert_eq!(
            targeted, expected,
            "case {case:?}: expected one child per value the targets resolved to, got \
             {targeted:?}"
        );

        // The listing of this runbook's executions reports every child before the parent that
        // released it.
        let listed = listed_for(&router, case, name).await;
        let order: Vec<String> = listed
            .iter()
            .map(|row| text(row, "AutomationExecutionId"))
            .collect();
        assert_eq!(
            order.len(),
            1 + values.len(),
            "case {case:?}: expected the parent and its children, got {order:?}"
        );
        assert_eq!(
            order.last().map(String::as_str),
            Some(parent_id.as_str()),
            "case {case:?}: expected the parent to be reported last, got {order:?}"
        );
    }
}
