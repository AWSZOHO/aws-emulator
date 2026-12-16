// SPDX-License-Identifier: CC0-1.0

//! The WHOLE `ResourceStatusReason` a stack records for an `AWS::StepFunctions::StateMachine`
//! the owning service refused at create, read off `DescribeStackEvents` with AWS Step
//! Functions mounted beside CloudFormation on one engine.
//!
//! RULE under test: **a resource whose create the owning service REFUSED fails with a
//! resource-handler message — `Resource handler returned message: "<the exception that
//! service's SDK raised>" (RequestToken: <the token of the request that deployed it>,
//! HandlerErrorCode: <the class that refusal falls in>)` — and the quoted exception is that
//! service's own sentence followed by its SDK's diagnostic of the refused call: the service as
//! that SDK names it, the HTTP status it answered, the id of the call and, for an SDK that
//! words one, how many attempts it made.** The envelope is part of the message whatever the
//! service refused and whatever class the refusal falls in.
//!
//! Why it matters: a deploy tool diagnoses a failed deployment by PARSING this reason — CDK,
//! the CLI wrappers and every check over them recover from it which service refused the
//! resource and with what HTTP status before deciding whether the failure is retryable or a
//! fault in the template. With the diagnostic missing the text is opaque and the failure
//! cannot be attributed to the service that answered it at all.
//!
//! The rows differ along what the rule generalises over: WHICH part of the declaration that
//! service refused (the Amazon States Language definition, the name's characters, a name
//! another state machine already holds), the error code it refused with, and the
//! `HandlerErrorCode` class that code falls in — so no row passes on another's wording. Every
//! expected part is computed from what the row declares; nothing is matched against one
//! recorded id, token or sentence.

use serde_json::json;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_sdk_diagnostic_with_attempts, envelope_parts, is_a_request_id};
use crate::stack_lifecycle::{
    create_stack, member, resource_event_reason, router, settled_stack, xml_text, ACCOUNT_ID,
    REGION,
};
use crate::step_functions_state_machine_replacement::sfn_json;

/// The logical id every row's state machine is declared under.
const MACHINE: &str = "Workflow";

/// The role every declared state machine runs its executions as — well formed, so no row is
/// refused for it.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// A workflow Step Functions accepts, for the row that holds a name with a machine of its own.
const ACCEPTED_DEFINITION: &str =
    r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// The name AWS Step Functions' own SDK client reports that service under, which is what the
/// diagnostic of a refused call states. Pinned here rather than read off the answer under test.
const SFN_SDK_NAME: &str = "Sfn";

/// The HTTP status AWS Step Functions answers each of these refusals with: every error modelled
/// on `CreateStateMachine` below carries `@httpError(400)`
/// (`smithy_query(query="operation",operation="CreateStateMachine")` on that service's model —
/// `InvalidDefinition`, `InvalidName` and `StateMachineAlreadyExists` are all 400).
const REFUSED_STATUS: u16 = 400;

/// One row: a declaration that service refuses, the sentence it opens its refusal with, and the
/// `HandlerErrorCode` class the resource's failure is reported under.
struct Row {
    case: &'static str,
    /// The stack the row is deployed in — one per row, so each failure rolls back on its own.
    stack: &'static str,
    /// The `StateMachineName` the declaration states, or `""` to state none.
    declared_name: &'static str,
    /// The `DefinitionString` the declaration states.
    definition: &'static str,
    /// A name to give a state machine created through Step Functions' OWN API first, so the
    /// row's declaration collides with a machine no stack manages.
    ///
    /// Such a row states `DisableValidation`, which turns CloudFormation's own pre-deployment
    /// existence check off: with that stage on, a declared name the owning service already
    /// holds fails the plan before anything is asked of that service, so the refusal under
    /// test — the one that service answers the create with — would never be made.
    held_name: &'static str,
    /// What that service's own sentence opens with.
    opens_with: &'static str,
    /// The class the refusal falls in.
    class: &'static str,
}

/// The class a refusal of the REQUEST falls in, and the one a name already in use falls in.
const INVALID_REQUEST: &str = "InvalidRequest";
const ALREADY_EXISTS: &str = "AlreadyExists";

const ROWS: &[Row] = &[
    Row {
        case: "a Pass state declaring both Next and End",
        stack: "sfn-reason-next-and-end",
        declared_name: "",
        definition: r#"{"StartAt":"Only","States":{"Only":{"Type":"Pass","Next":"Only","End":true}}}"#,
        held_name: "",
        opens_with: "Invalid State Machine Definition",
        class: INVALID_REQUEST,
    },
    Row {
        case: "a Wait state declaring two of its mutually exclusive fields",
        stack: "sfn-reason-wait-fields",
        declared_name: "",
        definition: r#"{"StartAt":"Hold","States":{"Hold":{"Type":"Wait","Seconds":1,"Timestamp":"2030-01-01T00:00:00Z","End":true}}}"#,
        held_name: "",
        opens_with: "Invalid State Machine Definition",
        class: INVALID_REQUEST,
    },
    Row {
        case: "a name carrying a character the service will not take",
        stack: "sfn-reason-invalid-name",
        declared_name: "sfn reason invalid name",
        definition: ACCEPTED_DEFINITION,
        held_name: "",
        opens_with: "Invalid Name",
        class: INVALID_REQUEST,
    },
    Row {
        case: "a name a state machine of that service already holds",
        stack: "sfn-reason-name-in-use",
        declared_name: "sfn-reason-name-in-use-workflow",
        // A different workflow under the same name, so the create is a collision rather than
        // that operation's own idempotent repeat.
        definition: r#"{"StartAt":"Other","States":{"Other":{"Type":"Pass","End":true}}}"#,
        held_name: "sfn-reason-name-in-use-workflow",
        opens_with: "State Machine Already Exists",
        class: ALREADY_EXISTS,
    },
];

/// The template a row is deployed by: one state machine, declaring what the row states.
fn template(row: &Row) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert("DefinitionString".to_string(), json!(row.definition));
    properties.insert("RoleArn".to_string(), json!(ROLE_ARN));
    if !row.declared_name.is_empty() {
        properties.insert("StateMachineName".to_string(), json!(row.declared_name));
    }
    json!({
        "Resources": {
            MACHINE: {
                "Type": "AWS::StepFunctions::StateMachine",
                "Properties": properties,
            },
        },
    })
    .to_string()
}

/// Create a state machine through Step Functions' own API, so the name it holds is one no
/// stack of this Region manages.
async fn hold_the_name(router: &MultiServiceRouter, case: &str, name: &str) {
    let (code, answered) = sfn_json(
        router,
        "CreateStateMachine",
        &json!({
            "name": name,
            "definition": ACCEPTED_DEFINITION,
            "roleArn": ROLE_ARN,
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected Step Functions to create the state machine holding {name:?}, \
         got {code} {answered}"
    );
    assert_eq!(
        answered.get("stateMachineArn").and_then(|arn| arn.as_str()),
        Some(format!("arn:aws:states:{REGION}:{ACCOUNT_ID}:stateMachine:{name}").as_str()),
        "case {case:?}: expected the ARN that service mints for {name:?}, got {answered}"
    );
}

/// RULE: see the suite header — the reason a refused state machine records is a
/// resource-handler message whose quoted exception carries the SDK's own diagnostic of the
/// refused call.
#[tokio::test]
async fn a_refused_state_machine_records_a_resource_handler_message() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        if !row.held_name.is_empty() {
            hold_the_name(&router, case, row.held_name).await;
        }

        // The existence check is CloudFormation's own, and a row whose name that service
        // already holds has to get PAST it for the create to be made at all.
        let extra = match row.held_name.is_empty() {
            true => Vec::new(),
            false => vec![member("DisableValidation", "true")],
        };
        let (code, body) = create_stack(&router, row.stack, &template(row), &extra).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused resource to roll the stack back, got {settled}"
        );

        let reason =
            resource_event_reason(&router, row.stack, MACHINE, resource_status::CREATE_FAILED)
                .await;
        // The whole reason is a resource-handler message: a quoted exception, the token of the
        // request that deployed the resource, and the class the failure is filed under.
        let (quoted, token, class) = envelope_parts(case, &reason);
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the reason to carry the deploying request's own token, got \
             {token:?} in {reason:?}"
        );
        assert_eq!(
            class, row.class,
            "case {case:?}: expected the class that refusal falls in, got {class:?} in {reason:?}"
        );
        // ...and the quoted exception is the service's sentence plus its SDK's diagnostic of
        // the call, which is the part a client parses to attribute the failure.
        assert!(
            quoted.starts_with(row.opens_with),
            "case {case:?}: expected the quoted exception to open with that service's own \
             sentence {:?}, got {quoted:?}",
            row.opens_with
        );
        assert_sdk_diagnostic_with_attempts(case, &quoted, SFN_SDK_NAME, REFUSED_STATUS);
    }
}
