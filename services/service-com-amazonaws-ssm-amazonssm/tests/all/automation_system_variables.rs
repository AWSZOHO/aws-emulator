// SPDX-License-Identifier: CC0-1.0

//! The SYSTEM VARIABLES a runbook reaches its run's context through, resolved into the step
//! that reads them and reported by the step that ran.
//!
//! RULE under test: **the `automation:` and `global:` references a step's inputs carry resolve,
//! before the step runs, to facts of THIS execution — the id it was minted with, the account
//! the call was made for, the Region of the endpoint it arrived at, the partition that Region
//! belongs to, and the current date and date-time in the forms those two variables are
//! documented with (`yyyy-MM-dd` and `yyyy-MM-dd_HH.mm.ss`) — so a runbook that reads them runs
//! to `Success`, its step reports the fully resolved inputs it was handed and the outputs its
//! run produced, and the document's own outputs project the values the script answered with.**
//!
//! The rows differ along what the rule generalises over: WHICH system variable is read, and so
//! what the value it resolves to has to be — an id, an account, a Region, a partition, and the
//! two date forms. The FORMS and the partitions themselves are a table of their own beside the
//! code that binds them (`state::automation::system_variables`); what this suite adds is that
//! those bindings reach a step's inputs through the wire, and that a step whose inputs read
//! them runs rather than failing on a reference nothing resolved.
//!
//! Every call goes through the front door a client uses, through this crate's shared automation
//! helpers ([`crate::automation_step_actions`]); nothing here sleeps for a span, asserts on
//! elapsed time or reaches into the service's state.

use serde_json::json;

use crate::automation_step_actions::{runbook, settled_on_the_clock, started, step, text};
use crate::parameter_store::{router, ACCOUNT, REGION};

/// The one step the runbook below declares.
const STEP: &str = "resolve";

/// The runtime its script declares.
const RUNTIME: &str = "python3.11";

/// What the value one system variable resolves to has to be.
#[derive(Debug, Clone, Copy)]
enum Form {
    /// The id of the execution being read.
    ExecutionId,
    /// A value fixed for this endpoint: the account, the Region, the partition.
    Fixed(&'static str),
    /// The calendar day, `yyyy-MM-dd`.
    Date,
    /// The day and the time of day, `yyyy-MM-dd_HH.mm.ss`.
    DateTime,
}

/// One row: the output the script answers the variable under, the reference the step's input
/// carries, and the form its value has to take.
struct Row {
    output: &'static str,
    reference: &'static str,
    form: Form,
}

/// Whether `value` is `digits` ASCII digits.
fn digits(value: &str, digits: usize) -> bool {
    value.len() == digits && value.chars().all(|character| character.is_ascii_digit())
}

/// Whether `value` is the `yyyy-MM-dd` calendar day the `DATE` variable carries.
fn is_date(value: &str) -> bool {
    let fields: Vec<&str> = value.split('-').collect();
    matches!(fields.as_slice(), [year, month, day]
        if digits(year, 4) && digits(month, 2) && digits(day, 2))
}

/// Whether `value` is the `yyyy-MM-dd_HH.mm.ss` day and time the `DATE_TIME` variable carries.
fn is_date_time(value: &str) -> bool {
    let Some((date, time)) = value.split_once('_') else {
        return false;
    };
    let fields: Vec<&str> = time.split('.').collect();
    is_date(date)
        && matches!(fields.as_slice(), [hour, minute, second]
            if digits(hour, 2) && digits(minute, 2) && digits(second, 2))
}

/// RULE: every system variable a step's inputs read resolves to a fact of the execution reading
/// it, in the form that variable carries, and the step runs with the resolved values.
#[tokio::test]
async fn a_step_that_reads_the_system_variables_runs_with_them_resolved() {
    let rows: [Row; 6] = [
        Row {
            output: "execution",
            reference: "{{automation:EXECUTION_ID}}",
            form: Form::ExecutionId,
        },
        Row {
            output: "account",
            reference: "{{global:ACCOUNT_ID}}",
            form: Form::Fixed(ACCOUNT),
        },
        Row {
            output: "region",
            reference: "{{global:REGION}}",
            form: Form::Fixed(REGION),
        },
        Row {
            output: "partition",
            reference: "{{global:AWS_PARTITION}}",
            // The partition the Region this endpoint serves belongs to.
            form: Form::Fixed("aws"),
        },
        Row {
            output: "dateForm",
            reference: "{{global:DATE}}",
            form: Form::Date,
        },
        Row {
            output: "dateTimeForm",
            reference: "{{global:DATE_TIME}}",
            form: Form::DateTime,
        },
    ];

    // ONE runbook reads every row, which is how a runbook reaching its run's context reads
    // them: the script answers the payload it was handed back, so what each output carries is
    // what the reference resolved to.
    let mut payload = json!({});
    let mut declared = Vec::new();
    let mut projected = Vec::new();
    for row in &rows {
        payload[row.output] = json!(row.reference);
        declared.push(json!({
            "Name": row.output,
            "Selector": format!("$.Payload.{}", row.output),
            "Type": "String",
        }));
        projected.push(format!("{STEP}.{}", row.output));
    }
    let name = "SystemVariables";
    let router = router();
    runbook(
        &router,
        name,
        &json!({
            "schemaVersion": "0.3",
            "description": "read the automation's own context",
            "outputs": projected,
            "mainSteps": [{
                "name": STEP,
                "action": "aws:executeScript",
                "inputs": {
                    "Runtime": RUNTIME,
                    "Handler": "handler",
                    "Script": "def handler(events, context):\n    return dict(events)\n",
                    "InputPayload": payload,
                },
                "outputs": declared,
            }],
        }),
    )
    .await;

    let case = "a step whose payload reads every system variable";
    let id = started(&router, case, &json!({"DocumentName": name})).await;
    let execution = settled_on_the_clock(&router, case, &id).await;
    assert_eq!(
        text(&execution, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected a runbook that reads the system variables to run, got \
         {execution}"
    );

    let reported = step(&execution, STEP);
    assert!(
        !reported["ExecutionStartTime"].is_null(),
        "case {case:?}: expected the step the walk started to report when it started, got \
         {reported}"
    );
    // What the step was HANDED: the inputs as they were resolved, with nothing left to
    // resolve in them.
    let inputs = reported["Inputs"].to_string();
    assert!(
        !inputs.contains("{{"),
        "case {case:?}: expected every reference to be resolved in the step's inputs, got \
         {inputs}"
    );
    // And what its RUN reported of itself, beside the outputs the step declared.
    assert_eq!(
        reported["Outputs"]["ExecutedRuntime"],
        json!([RUNTIME]),
        "case {case:?}: expected the step to report the runtime its script ran in, got {reported}"
    );
    assert_eq!(
        reported["Outputs"]["IsRuntimeAutoUpgraded"],
        json!(["false"]),
        "case {case:?}: expected the step to report that it ran the runtime it declared, got \
         {reported}"
    );
    for own in ["OutputPayload", "ScriptExecutionId"] {
        assert!(
            reported["Outputs"][own][0]
                .as_str()
                .is_some_and(|value| !value.is_empty()),
            "case {case:?}: expected the step to report {own}, got {reported}"
        );
    }

    let mut day: Option<String> = None;
    for Row {
        output,
        reference,
        form,
    } in &rows
    {
        let case = format!("{reference} read into {output}");
        let value = reported["Outputs"][output][0]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // The document's own outputs project the same value the step produced.
        assert_eq!(
            execution["Outputs"][format!("{STEP}.{output}")],
            json!([value.clone()]),
            "case {case:?}: expected the document to project what the step answered, got \
             {execution}"
        );
        assert!(
            !value.contains("{{"),
            "case {case:?}: expected a resolved value, got {value:?}"
        );
        match form {
            Form::ExecutionId => assert_eq!(
                value, id,
                "case {case:?}: expected the id of the execution reading it, got {value:?}"
            ),
            Form::Fixed(expected) => assert_eq!(
                &value, expected,
                "case {case:?}: expected {expected:?}, got {value:?}"
            ),
            Form::Date => {
                assert!(
                    is_date(&value),
                    "case {case:?}: expected a yyyy-MM-dd day, got {value:?}"
                );
                day = Some(value.clone());
            }
            Form::DateTime => {
                assert!(
                    is_date_time(&value),
                    "case {case:?}: expected a yyyy-MM-dd_HH.mm.ss day and time, got {value:?}"
                );
                // The two date variables are read off the ONE instant the step was resolved
                // at, so the day and time opens with the day.
                if let Some(day) = day.as_deref() {
                    assert!(
                        value.starts_with(&format!("{day}_")),
                        "case {case:?}: expected the day and time to open with the day {day}, \
                         got {value:?}"
                    );
                }
            }
        }
    }
}
