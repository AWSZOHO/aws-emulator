// SPDX-License-Identifier: CC0-1.0

//! The CloudFormation HOOKS a resource operation request of this API invokes, end to end over
//! the wire.
//!
//! RULE: a Hook the account has activated and ENABLED is invoked at `PRE_PROVISION` against
//! each target its `TargetOperations` names — `CLOUD_CONTROL` being the value that puts it on
//! this API's requests — for every action and resource type its `TargetFilters` admit, and the
//! verdict decides the request: a `FAIL`-mode Hook that refuses the resource fails it, so
//! nothing is provisioned anywhere, while a `WARN` one lets it go ahead with the refusal
//! recorded. Every accepted request carries the Hooks operation it ran — "the unique token
//! representing the Hooks operation for the request" (`ProgressEvent$HooksRequestToken`) — the
//! invocations it made are reported as the request's `HooksProgressEvent`, and that same token
//! resolves them in `cloudformation:ListHookResults(TargetType=CLOUD_CONTROL,
//! TargetId=<token>)`.
//!
//! Why a client cares: Hooks are the guardrail mechanism. Without them a proscribed
//! configuration a Hook must veto is provisioned instead, and compliance tooling reading the
//! Hook results of a request finds none and reports the request as unexamined.
//!
//! Every case drives three services through one router: CloudFormation over its awsQuery wire
//! (the stack that ACTIVATES the Hook, and the registry read that reports its invocations),
//! Amazon S3 as a client's own `PutObject` does (so the Guard rules the Hook evaluates are an
//! object a client really staged), and the service that OWNS the resource type (AWS Systems
//! Manager), so a vetoed create is one a client can see created nothing.
//!
//! The rows differ along what the rule generalises over: whether the resource model satisfies
//! the rule set, the Hook's `FailureMode` (`FAIL` and `WARN`), and whether the Hook targets
//! this API's requests at all (a Hook that targets only a stack operation's resources is
//! invoked for none of them). The last test is the same rule for a DELETE, which hands the Hook
//! the model IN FORCE rather than a desired state.
//!
//! Nothing here waits out a span: each request is polled to its terminal status.

use serde_json::{json, Value};

use crate::emulator::{element, progress, text, Emulator, STATUS_FAILED, STATUS_SUCCESS};

/// The resource type every row acts on, which is what the Hook's `TargetNames` selects.
const TYPE_NAME: &str = "AWS::SSM::Parameter";

/// The bucket the rule set is staged in, and the key it is staged under.
const RULES_BUCKET: &str = "cchooks-guard-rules";
const RULES_KEY: &str = "described.guard";

/// The Hook's own type-name alias, which is the name its invocation results are reported under.
const ALIAS: &str = "Private::Enforce::ParameterDescription";

/// The rule set every row evaluates: it selects the parameters of the document the request acts
/// on and requires each of them to carry a description.
///
/// Source for the member: `AWS::SSM::Parameter`'s own `Description` ("information about the
/// parameter").
const RULES: &str = r"
let parameters = Resources.*[ Type == 'AWS::SSM::Parameter' ]

rule parameter_must_be_described when %parameters !empty {
  %parameters {
    Properties.Description exists
  }
}
";

/// The `HookStatus` an invocation that ran and ADMITTED its target reports, and the one an
/// invocation that ran and REFUSED it reports.
const HOOK_SUCCEEDED: &str = "HOOK_COMPLETE_SUCCEEDED";
const HOOK_FAILED: &str = "HOOK_COMPLETE_FAILED";

/// One deployment of a Hook and one request it judges.
struct Row {
    case: &'static str,
    /// The `TargetOperations` the Hook declares.
    target_operations: &'static [&'static str],
    /// The Hook's `FailureMode`.
    failure_mode: &'static str,
    /// Whether the desired state satisfies the rule set.
    compliant: bool,
    /// The `OperationStatus` the request must reach.
    operation_status: &'static str,
    /// The `HookStatus` the request's one invocation must report, or `None` for a request no
    /// Hook of the account targeted.
    hook_status: Option<&'static str>,
    /// Whether Systems Manager must hold the parameter afterwards.
    provisioned: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a compliant create under a FAIL-mode Hook",
        target_operations: &["CLOUD_CONTROL"],
        failure_mode: "FAIL",
        compliant: true,
        operation_status: STATUS_SUCCESS,
        hook_status: Some(HOOK_SUCCEEDED),
        provisioned: true,
    },
    Row {
        case: "a non-compliant create under a FAIL-mode Hook",
        target_operations: &["CLOUD_CONTROL"],
        failure_mode: "FAIL",
        compliant: false,
        operation_status: STATUS_FAILED,
        hook_status: Some(HOOK_FAILED),
        provisioned: false,
    },
    Row {
        case: "a non-compliant create under a WARN-mode Hook",
        target_operations: &["CLOUD_CONTROL"],
        failure_mode: "WARN",
        compliant: false,
        operation_status: STATUS_SUCCESS,
        hook_status: Some(HOOK_FAILED),
        provisioned: true,
    },
    Row {
        case: "a non-compliant create under a Hook that targets a stack's resources only",
        target_operations: &["RESOURCE"],
        failure_mode: "FAIL",
        compliant: false,
        operation_status: STATUS_SUCCESS,
        hook_status: None,
        provisioned: true,
    },
];

/// The template that activates the Hook a row declares.
fn hook_template(target_operations: &[&str], failure_mode: &str, actions: &[&str]) -> String {
    json!({
        "Resources": {
            "Hook": {
                "Type": "AWS::CloudFormation::GuardHook",
                "Properties": {
                    "Alias": ALIAS,
                    "ExecutionRole": "arn:aws:iam::000000000000:role/hook-execution",
                    "RuleLocation": { "Uri": format!("s3://{RULES_BUCKET}/{RULES_KEY}") },
                    "FailureMode": failure_mode,
                    "HookStatus": "ENABLED",
                    "TargetOperations": target_operations,
                    "TargetFilters": {
                        "Actions": actions,
                        "InvocationPoints": ["PRE_PROVISION"],
                        "TargetNames": [TYPE_NAME],
                    },
                },
            },
        },
    })
    .to_string()
}

/// Stage the rule set as a client stages the Guard rules a Hook reads, and activate the Hook
/// the row declares.
async fn hook_estate(case: &str, row_template: &str) -> Emulator {
    let emulator = Emulator::with_hook_estate();
    let (status, _) = emulator
        .s3("PUT", &format!("/{RULES_BUCKET}"), "application/xml", b"")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the rules bucket must be created, got {status}"
    );
    let (status, _) = emulator
        .s3(
            "PUT",
            &format!("/{RULES_BUCKET}/{RULES_KEY}"),
            "text/plain",
            RULES.as_bytes(),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the rule set must be staged, got {status}"
    );

    let stack = "cchooks-activation";
    let body = emulator
        .cfn_ok(
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", row_template)],
        )
        .await;
    assert!(
        !element(&body, "StackId").is_empty(),
        "case {case:?}: the Hook stack must be created, got {body}"
    );
    // Wait for the CONDITION — the stack holding the Hook has reached a terminal status — and
    // never for a span.
    let started = ::std::time::Instant::now();
    loop {
        let described = emulator
            .cfn_ok("DescribeStacks", &[("StackName", stack)])
            .await;
        let reached = element(&described, "StackStatus");
        if reached == "CREATE_COMPLETE" {
            break;
        }
        assert!(
            reached.ends_with("_IN_PROGRESS"),
            "case {case:?}: expected the Hook stack to complete, it reached {reached:?}"
        );
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the Hook stack is still {reached:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(100)).await;
    }
    emulator
}

/// The invocation results CloudFormation reports for the Hooks operation `hooks_token`, as the
/// whole answer: every assertion reads the members it is about out of it, so a failure carries
/// what the registry really reported.
async fn hook_results(emulator: &Emulator, hooks_token: &str) -> String {
    emulator
        .cfn_ok(
            "ListHookResults",
            &[("TargetType", "CLOUD_CONTROL"), ("TargetId", hooks_token)],
        )
        .await
}

/// Every `<tag>` text of an awsQuery answer, in the order it reports them.
fn reported_texts(body: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut texts: Vec<String> = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        rest = &rest[start + open.len()..];
        let Some(end) = rest.find(&close) else {
            break;
        };
        let (text, remainder) = rest.split_at(end);
        rest = remainder;
        texts.push(text.to_string());
    }
    texts
}

/// The desired state one row submits.
fn desired_state(name: &str, compliant: bool) -> Value {
    let mut model = json!({ "Name": name, "Type": "String", "Value": "a-value" });
    if compliant {
        model
            .as_object_mut()
            .expect("the model is an object")
            .insert("Description".to_string(), json!("what this parameter is"));
    }
    model
}

#[tokio::test]
async fn a_cloud_control_request_invokes_the_hooks_of_the_account_and_region() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = hook_estate(
            case,
            &hook_template(row.target_operations, row.failure_mode, &["CREATE"]),
        )
        .await;

        let name = format!("/cchooks/parameter-{index}");
        let (status, body) = emulator
            .create(TYPE_NAME, &desired_state(&name, row.compliant), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the request to be accepted, got {status} {body:?}"
        );
        let event = progress(&body);

        // Every accepted request carries the Hooks operation it ran, whether or not a Hook of
        // the account targeted it.
        let hooks_token = text(&event, "HooksRequestToken");
        assert!(
            !hooks_token.is_empty(),
            "case {case:?}: expected the request to carry a Hooks request token, got {event:?}"
        );
        assert_ne!(
            hooks_token,
            text(&event, "RequestToken"),
            "case {case:?}: expected the Hooks operation to have a token of its own, got \
             {event:?}"
        );

        let terminal = emulator
            .reaching(&text(&event, "RequestToken"), &[row.operation_status])
            .await;
        assert_eq!(
            text(&terminal, "OperationStatus"),
            row.operation_status,
            "case {case:?}: expected the request to reach {:?}, got {terminal:?}",
            row.operation_status
        );

        // What the Hooks operation amounts to: one invocation per Hook that targeted the
        // request, reported by this API and resolvable by the same token in the registry.
        let (_, status_body) = emulator.status(&text(&event, "RequestToken")).await;
        let reported = status_body
            .get("HooksProgressEvent")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let results = hook_results(&emulator, &hooks_token).await;
        match row.hook_status {
            Some(expected) => {
                assert_eq!(
                    reported.len(),
                    1,
                    "case {case:?}: expected one reported Hook invocation, got {reported:?}"
                );
                assert_eq!(
                    text(&reported[0], "HookTypeName"),
                    ALIAS,
                    "case {case:?}: expected the invocation to name the activated Hook, got \
                     {reported:?}"
                );
                assert_eq!(
                    text(&reported[0], "HookStatus"),
                    expected,
                    "case {case:?}: expected the invocation to report {expected:?}, got \
                     {reported:?}"
                );
                assert_eq!(
                    text(&reported[0], "FailureMode"),
                    row.failure_mode,
                    "case {case:?}: expected the invocation to report the Hook's failure mode, \
                     got {reported:?}"
                );
                assert_eq!(
                    reported_texts(&results, "Status"),
                    vec![expected.to_string()],
                    "case {case:?}: expected the registry to resolve one invocation under the \
                     Hooks request token reporting {expected:?}, got {results}"
                );
                assert_eq!(
                    reported_texts(&results, "TypeName"),
                    vec![ALIAS.to_string()],
                    "case {case:?}: expected the registry to name the Hook, got {results}"
                );
            }
            None => {
                assert!(
                    reported.is_empty(),
                    "case {case:?}: expected a request no Hook targeted to report no \
                     invocation, got {reported:?}"
                );
                assert!(
                    reported_texts(&results, "Status").is_empty(),
                    "case {case:?}: expected the registry to resolve no invocation under the \
                     Hooks request token, got {results}"
                );
            }
        }

        // ...and the resource itself: a vetoed create provisioned nothing anywhere, which is
        // what the service that OWNS the type is asked.
        let (status, held) = emulator
            .ssm("GetParameter", json!({ "Name": name.clone() }))
            .await;
        match row.provisioned {
            true => assert_eq!(
                status, 200,
                "case {case:?}: expected Systems Manager to hold the parameter, got {status} \
                 {held:?}"
            ),
            false => assert_ne!(
                status, 200,
                "case {case:?}: expected a vetoed create to have provisioned nothing, got \
                 {held:?}"
            ),
        }
    }
}

#[tokio::test]
async fn a_delete_hands_the_hook_the_model_in_force() {
    let case = "a delete of a resource the Hook admits";
    let emulator = hook_estate(
        case,
        &hook_template(&["CLOUD_CONTROL"], "FAIL", &["CREATE", "DELETE"]),
    )
    .await;

    // A compliant create first, so the resource the delete acts on is one the Hook admitted.
    let name = "/cchooks/deleted-parameter";
    let created = emulator
        .create_ok(TYPE_NAME, &desired_state(name, true), None)
        .await;
    emulator.settled(&text(&created, "RequestToken")).await;

    let (status, body) = emulator.delete(TYPE_NAME, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete to be accepted, got {status} {body:?}"
    );
    let event = progress(&body);
    let hooks_token = text(&event, "HooksRequestToken");
    assert!(
        !hooks_token.is_empty(),
        "case {case:?}: expected the delete to carry a Hooks request token, got {event:?}"
    );
    emulator.settled(&text(&event, "RequestToken")).await;

    // The Hook was handed the model IN FORCE as the resource's properties — a delete asks for
    // no state — so the rule set that requires a description ADMITTED it, which the invocation
    // the registry resolves under the delete's own Hooks token reports.
    let results = hook_results(&emulator, &hooks_token).await;
    assert_eq!(
        reported_texts(&results, "Status"),
        vec![HOOK_SUCCEEDED.to_string()],
        "case {case:?}: expected one invocation under the delete's Hooks token, reporting that \
         the Hook admitted the model in force, got {results}"
    );
}
