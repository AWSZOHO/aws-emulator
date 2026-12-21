// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Credentials` of a `Task` state whose work is the OPTIMIZED
//! Lambda invocation (`arn:aws:states:::lambda:invoke`), driven over all three services'
//! own wire protocols through the production `MultiServiceRouter` with Step Functions, IAM
//! and Lambda mounted on ONE engine — the shape `core/router/src/lib.rs` mounts them in —
//! so the documents the assume is judged against are the ones IAM's own handlers wrote and
//! the function the task invokes really runs.
//!
//! RULE: a `Task` state carrying `Credentials` makes its integration call under the role
//! `RoleArn` names, and the assume of that role presents an external id — the value
//! `ExternalId` resolved to, or the state machine's own ARN where the member declares none.
//! So, in this order: a resolved external id outside the bound the token service's own
//! `AssumeRole$ExternalId` carries (`@length 2..1224` with `@pattern ^[\w+=,.@:\/-]*$`) is
//! a value no assume could be made with, so the state fails BEFORE the assume with
//! `States.Runtime` and this service's `Credentials` sentence; otherwise the target role's
//! trust policy, judged against the value presented, decides whether the call happens — an
//! assume its trust admits runs the invocation under that role, so the run SUCCEEDS
//! carrying the function's own reply under the integration's `Payload`, and one its trust
//! does not admit fails the task with `States.TaskFailed` and this service's sentence for a
//! target role it could not take on. Neither refusal reports an `output`, because no call
//! was made for it.
//!
//! The rows differ along what the rule generalises over: whether the state DECLARES an
//! external id or leaves the default, what the target role's trust narrows the assume to
//! (nothing, the state machine's own ARN, the declared value, another value), and — for the
//! bound — which end of `AssumeRole$ExternalId` the resolved value falls outside of.
//!
//! The `Credentials` rule over an integration whose work is a STORE is
//! `tests/all/task_credentials_role.rs` and `tests/all/task_credentials_external_id.rs`;
//! this suite is the same rule over the integration whose work is a function that RUNS, so
//! what a successful row reports is the invocation's own answer rather than a write read
//! back. The harness (`Chain`) is `tests/all/lambda_task_control_flow.rs`'s, which mounts
//! Lambda beside this service: `tests/all/main.rs` picks every file up as one crate root.

use serde_json::{json, Value};

use crate::execution_data_encryption::xml_element;
use crate::lambda_task_control_flow::Chain;
use crate::state_machine_lifecycle::string;

/// The action the assume Step Functions makes for a `Task` state's `Credentials` is subject
/// to, which the target role's trust has to cover.
const ASSUME_ACTION: &str = "sts:AssumeRole";

/// The action an invocation is subject to: the one Lambda PUBLISHES for `Invoke`, which is
/// not the operation's own name.
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The condition key a trust policy narrows an assume's external id by.
const EXTERNAL_ID_KEY: &str = "sts:ExternalId";

/// The optimized Lambda invocation every row's `Task` names.
const INVOKE_RESOURCE: &str = "arn:aws:states:::lambda:invoke";

/// The one state every definition below carries, so the event its failures name as the
/// state's entry is the execution's second one ([`ENTERED_EVENT_ID`]).
const STATE: &str = "Invoke";

/// The id of the event a one-state execution ENTERS that state at: the start of the
/// execution is the first event of its history, and the entry of its only state the second.
const ENTERED_EVENT_ID: i64 = 2;

/// The statuses a synchronous run reports.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// The ASL errors the two refusals of this rule are classified by: the work the state named
/// is what did not happen, and a `Credentials` no assume could be made with is this
/// service's own run-time failure of the state.
const TASK_FAILED_ERROR: &str = "States.TaskFailed";
const RUNTIME_ERROR: &str = "States.Runtime";

/// The bound the token service's own `AssumeRole$ExternalId` carries, which a resolved
/// external id is held to before any assume is attempted: `@length 2..1224`
/// (`smithy_query(query="shape",shape="externalIdType",model_path="services/
/// service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/
/// com-amazonaws-sts-awssecuritytokenservicev20110615.json")`).
const EXTERNAL_ID_MIN: usize = 2;
/// See [`EXTERNAL_ID_MIN`].
const EXTERNAL_ID_MAX: usize = 1224;

/// What the token service states about an `ExternalId` outside that bound, which is what the
/// task's failure quotes — the whole sentence fixed, echoing no value.
const EXTERNAL_ID_CONSTRAINT: &str =
    "'ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, \
     plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and \
     hyphen (-)";

/// An external id a row declares of its own: inside the bound, and not a value any default
/// could be.
const CUSTOM_ID: &str = "tenant-7:guard";

/// A value no row ever presents, which is what a trust narrowed to it never admits.
const OTHER_ID: &str = "some-other-guard";

/// How long one invocation is given, as the function's own `Timeout`: generous, because what
/// is under test is the identity the call was made under and not how fast a host runs the
/// handler.
const FUNCTION_TIMEOUT: u64 = 120;

/// The function every row's task invokes: it reports a document computed from the event it
/// was handed, which is what a run that really reached the function puts out.
const WORKER_SOURCE: &str = r#"
def handler(event, context):
    return {"ok": True, "saw": sorted(event.keys())}
"#;

/// The role the EXECUTION runs as: it may assume a task role, and nothing else — it carries
/// no invocation grant at all, so an invocation below happens only under a TASK role.
const EXECUTION_ROLE_NAME: &str = "CredentialedExecRole";

/// The trust document that lets THIS service act as a role, which is what an execution role
/// carries.
fn trusts_the_service() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "states.amazonaws.com" },
            "Action": ASSUME_ACTION,
        }],
    })
}

/// The trust document a role a `Task` state's `Credentials` names carries: the execution
/// role is the identity the assume is made as, so it is the principal that role has to trust
/// — narrowed, where `external_id` is given, to the external id that assume has to present.
fn trusts_the_role(principal: &str, external_id: Option<&str>) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": { "AWS": principal },
        "Action": ASSUME_ACTION,
    });
    if let Some(external_id) = external_id {
        statement["Condition"] = json!({ "StringEquals": { EXTERNAL_ID_KEY: external_id } });
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// A policy granting `actions` on `resource` and nothing else.
fn grants(actions: &[&str], resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }],
    })
}

/// An IAM role trusting `trust` and carrying `policy` as its one inline document, by the ARN
/// IAM's own `CreateRole` reported for it.
async fn given_role(chain: &Chain, case: &str, name: &str, trust: &Value, policy: &Value) -> String {
    let created = chain
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", name.to_string()),
                ("AssumeRolePolicyDocument", trust.to_string()),
            ],
        )
        .await;
    chain
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
    // The ARN is IAM's, read out of the answer its own handler wrote rather than built here.
    xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole({name:?}) answers an Arn, got {created}"))
}

/// The definition a row runs: ONE `Task` making the optimized invocation under the role the
/// execution's own input names, carrying the row's `Credentials`.
fn definition(function_arn: &str, external_id: Option<&str>) -> Value {
    let mut credentials = json!({ "RoleArn.$": "$.roleArn" });
    if let Some(declared) = external_id {
        credentials["ExternalId"] = json!(declared);
    }
    json!({
        "StartAt": STATE,
        "States": {
            STATE: {
                "Type": "Task",
                "Resource": INVOKE_RESOURCE,
                "Credentials": credentials,
                "Parameters": {
                    "FunctionName": function_arn,
                    "Payload.$": "$",
                },
                "End": true,
            },
        },
    })
}

/// An EXPRESS state machine over `definition`, by the ARN its create reported.
async fn given_machine(
    chain: &Chain,
    case: &str,
    name: &str,
    definition: &Value,
    role_arn: &str,
) -> String {
    let created = chain
        .sfn(
            case,
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition.to_string(),
                "roleArn": role_arn,
                "type": "EXPRESS",
            }),
        )
        .await;
    string(&created, "stateMachineArn")
}

/// The sentence this service fails a `Task` state with when the execution role may not take
/// on the role that state's `Credentials` named: every word fixed, the two roles its own.
fn unassumable_cause(execution_role: &str, target: &str) -> String {
    format!(
        "The role {execution_role} is not authorized to assume the task state's role, {target}."
    )
}

/// The sentence this service fails a `Task` state with when the `Credentials` it resolved
/// could not be used to start the task: the state names itself around the resolved members,
/// stated as JSON in name order, and the constraint they broke.
fn unusable_credentials_cause(external_id: &str, role_arn: &str) -> String {
    let resolved = json!({ "ExternalId": external_id, "RoleArn": role_arn });
    format!(
        "An error occurred while executing the state '{STATE}' (entered at the event id \
         #{ENTERED_EVENT_ID}). The Credentials '{resolved}' could not be used to start the \
         Task: [{EXTERNAL_ID_CONSTRAINT}]"
    )
}

/// What the target role's trust narrows the assume to.
#[derive(Clone, Copy)]
enum Narrowed {
    /// Nothing at all: the trust states no `Condition`.
    Nothing,
    /// The state machine's own ARN, which is the value the assume presents by default.
    TheStateMachine,
    /// The value the row declares of its own.
    TheDeclared,
    /// A value no row ever presents.
    Another,
}

/// What a row expects of the run.
#[derive(Clone, Copy)]
enum Expected {
    /// The invocation happened: the run's output carries the function's own answer.
    Invoked,
    /// The assume was refused: the task failed and no call was made.
    AssumeRefused,
    /// The resolved external id is outside the token service's own bound, so the state failed
    /// before the assume.
    UnusableCredentials,
}

/// One row: what the state declares as its external id, what the target role's trust narrows
/// the assume to, and what the run must then do.
struct Row {
    case: &'static str,
    /// The `ExternalId` the state declares, or `None` for a state that declares none — whose
    /// assume presents the state machine's own ARN.
    declared: Option<String>,
    narrowed: Narrowed,
    expected: Expected,
}

/// The rows: the two axes of the rule crossed — whether the state declares an external id,
/// and what the trust narrows the assume to — plus each end of the bound the resolved value
/// is held to and a character its pattern excludes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no ExternalId declared, against a trust that narrows the assume to nothing",
            declared: None,
            narrowed: Narrowed::Nothing,
            expected: Expected::Invoked,
        },
        Row {
            case: "no ExternalId declared, against a trust narrowed to the state machine's \
                   own ARN, which is the default the assume presents",
            declared: None,
            narrowed: Narrowed::TheStateMachine,
            expected: Expected::Invoked,
        },
        Row {
            case: "no ExternalId declared, against a trust narrowed to another value",
            declared: None,
            narrowed: Narrowed::Another,
            expected: Expected::AssumeRefused,
        },
        Row {
            case: "a declared ExternalId the trust is narrowed to",
            declared: Some(CUSTOM_ID.to_string()),
            narrowed: Narrowed::TheDeclared,
            expected: Expected::Invoked,
        },
        Row {
            case: "a declared ExternalId REPLACES the default, so a trust narrowed to the \
                   state machine's own ARN no longer admits the assume",
            declared: Some(CUSTOM_ID.to_string()),
            narrowed: Narrowed::TheStateMachine,
            expected: Expected::AssumeRefused,
        },
        Row {
            case: "the shortest ExternalId the bound admits",
            declared: Some("a".repeat(EXTERNAL_ID_MIN)),
            narrowed: Narrowed::TheDeclared,
            expected: Expected::Invoked,
        },
        Row {
            case: "one character, under the minimum of the bound",
            declared: Some("a".to_string()),
            narrowed: Narrowed::Nothing,
            expected: Expected::UnusableCredentials,
        },
        Row {
            case: "the longest ExternalId the bound admits",
            declared: Some("a".repeat(EXTERNAL_ID_MAX)),
            narrowed: Narrowed::TheDeclared,
            expected: Expected::Invoked,
        },
        Row {
            case: "one character past the maximum of the bound",
            declared: Some("a".repeat(EXTERNAL_ID_MAX + 1)),
            narrowed: Narrowed::Nothing,
            expected: Expected::UnusableCredentials,
        },
        Row {
            case: "a character the bound's own pattern does not admit",
            declared: Some("tenant 7".to_string()),
            narrowed: Narrowed::Nothing,
            expected: Expected::UnusableCredentials,
        },
    ]
}

/// RULE: a `Task` state's `Credentials` decide WHO the optimized Lambda invocation is made
/// as — the assume presents the declared external id or the state machine's own ARN, a
/// resolved value outside the token service's own bound fails the state before any assume,
/// and the target role's trust decides the call against the value presented.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_credentialed_lambda_task_runs_under_the_role_its_assume_took_on() {
    let setup = "the function and the execution role every row shares";
    let chain = Chain::with_iam();
    let function_arn = chain
        .given_function_of(
            "credentialed-worker",
            WORKER_SOURCE,
            Some(FUNCTION_TIMEOUT),
        )
        .await;
    let execution_role = given_role(
        &chain,
        setup,
        EXECUTION_ROLE_NAME,
        &trusts_the_service(),
        // The one thing this role may do. It carries NO invocation grant, which is what
        // every row below rests on: a call made as IT would be refused.
        &grants(&[ASSUME_ACTION], "*"),
    )
    .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // One machine per row, so the `Credentials` the row declares are the ones the state
        // carries and the default external id is this machine's own ARN.
        let machine = given_machine(
            &chain,
            case,
            &format!("credentialed-lambda-{index}"),
            &definition(&function_arn, row.declared.as_deref()),
            &execution_role,
        )
        .await;
        // The value the trust narrows the assume to, which is only known once the machine
        // exists for the row that narrows it to the machine's own ARN.
        let trusted: Option<String> = match row.narrowed {
            Narrowed::Nothing => None,
            Narrowed::TheStateMachine => Some(machine.clone()),
            Narrowed::TheDeclared => Some(
                row.declared
                    .clone()
                    .expect("a row narrowed to its declared id declares one"),
            ),
            Narrowed::Another => Some(OTHER_ID.to_string()),
        };
        let task_role = given_role(
            &chain,
            case,
            &format!("CredentialedTaskRole{index}"),
            &trusts_the_role(&execution_role, trusted.as_deref()),
            &grants(&[INVOKE_ACTION], &function_arn),
        )
        .await;

        let answered = chain
            .sfn(
                case,
                "StartSyncExecution",
                &json!({
                    "stateMachineArn": machine,
                    "input": json!({ "roleArn": task_role }).to_string(),
                }),
            )
            .await;

        match row.expected {
            Expected::Invoked => {
                assert_eq!(
                    answered["status"].as_str(),
                    Some(SUCCEEDED),
                    "case {case:?}: an assume the trust admits must run the invocation under \
                     the task role, got {answered}"
                );
                let output: Value = answered["output"]
                    .as_str()
                    .map(|text| {
                        serde_json::from_str(text).unwrap_or_else(|why| {
                            panic!("case {case:?}: the output must be JSON, got {text:?} ({why})")
                        })
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a run that invoked must report its output, got \
                             {answered}"
                        )
                    });
                assert_eq!(
                    output["Payload"]["ok"].as_bool(),
                    Some(true),
                    "case {case:?}: the output must carry the function's own answer, got {output}"
                );
            }
            Expected::AssumeRefused => {
                assert_eq!(
                    (
                        answered["status"].as_str(),
                        answered["error"].as_str(),
                        answered["cause"].as_str(),
                    ),
                    (
                        Some(FAILED),
                        Some(TASK_FAILED_ERROR),
                        Some(unassumable_cause(&execution_role, &task_role).as_str()),
                    ),
                    "case {case:?}: an assume the trust does not admit must fail the task with \
                     this service's own sentence, got {answered}"
                );
                assert_eq!(
                    answered.get("output"),
                    None,
                    "case {case:?}: a call that was never made reports no output, got {answered}"
                );
            }
            Expected::UnusableCredentials => {
                let declared = row
                    .declared
                    .as_deref()
                    .expect("a row outside the bound declares the value it is outside of");
                assert_eq!(
                    (
                        answered["status"].as_str(),
                        answered["error"].as_str(),
                        answered["cause"].as_str(),
                    ),
                    (
                        Some(FAILED),
                        Some(RUNTIME_ERROR),
                        Some(unusable_credentials_cause(declared, &task_role).as_str()),
                    ),
                    "case {case:?}: an external id outside the token service's own bound must \
                     fail the state before the assume, got {answered}"
                );
                assert_eq!(
                    answered.get("output"),
                    None,
                    "case {case:?}: a state that failed before the assume reports no output, \
                     got {answered}"
                );
            }
        }
    }
}
