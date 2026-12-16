// SPDX-License-Identifier: CC0-1.0

//! What a stack does with a CHANGED declaration of an `AWS::Lambda::Version`.
//!
//! RULE: a declaration that restates a property the resource type states CREATE-ONLY asks for a
//! DIFFERENT resource, so the deployment creates one and re-points the logical id at the
//! identifier the owning service minted, leaving the resource it supersedes where it is when
//! the declaration's `UpdateReplacePolicy` is `Retain`; a declaration that restates a property
//! which is a CALL OF ITS OWN on the resource that exists is applied by making that call again,
//! and a call the owning service refuses fails the resource with THAT service's own refusal
//! quoted in CloudFormation's `Resource handler returned message: "…" (RequestToken: …,
//! HandlerErrorCode: …)` envelope — never in words of the emulator's own. A function version is
//! such a resource: `PublishVersion` "creates a version from the current code and configuration
//! of a function" and AWS Lambda publishes no call that edits the snapshot it took, so the
//! members the publish is made of are create-only while `RuntimePolicy` and
//! `ProvisionedConcurrencyConfig` are `PutRuntimeManagementConfig` and
//! `PutProvisionedConcurrencyConfig` on the version already published.
//!
//! Why it matters: a published version is how a deployment pins the code an alias invokes, and
//! re-describing one, moving its runtime management mode or giving it provisioned concurrency
//! are everyday changes. Answered as a change the emulator cannot apply, the resource fails
//! with a sentence naming the emulator, the stack rolls back, and neither the new version nor
//! the new configuration ever reaches AWS Lambda.
//!
//! The rows differ along what the rule generalises over: WHICH property the update restates —
//! the create-only description the publish carries, and each of the two that are calls of their
//! own — whether the function the version is cut from is changed by the same deployment, and
//! whether the call the restated property makes is one AWS Lambda accepts or refuses. The last
//! row is the control: a declaration that restates nothing about the version leaves it alone.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::hotswapped_function_code::lambda;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, resource_event_reason, router_with_engine,
    xml_blocks, xml_text,
};

/// The handler and the source every function below is declared with.
const HANDLER: &str = "index.handler";
const SOURCE: &str = "def handler(event, context):\n    return {'ok': True}\n";

/// The runtime a stack's function is created with, and the one a row may move it to. Both are
/// managed runtimes AWS Lambda serves.
const RUNTIME: &str = "python3.11";
const REVISED_RUNTIME: &str = "python3.12";

/// The logical id the templates below declare the version under.
const VERSION_LOGICAL_ID: &str = "Version";

/// What must become of the version the stack published, once the row's update has settled.
#[derive(PartialEq, Eq)]
enum Expected {
    /// The declaration restates a create-only member of the publish: a NEW version is
    /// published, the resource is re-pointed at it and the superseded one is retained.
    Republished,
    /// The declaration restates a property that is a call of its own: the SAME version is
    /// configured differently by making that call again.
    Reconfigured,
    /// The declaration restates such a property with a configuration AWS Lambda refuses: the
    /// resource fails carrying that service's own refusal and the version is left as it was.
    Refused,
    /// The declaration restates nothing about the version: it stays exactly where it is.
    Unchanged,
}

/// One row: what the update restates, and what AWS Lambda must then hold.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The version's `Description` before and after the update — a member of the publish
    /// itself, so restating it asks for a version cut afresh.
    description: (&'static str, &'static str),
    /// The version's `RuntimePolicy.UpdateRuntimeOn` before and after it, from the model's
    /// `UpdateRuntimeOn` enum (`Auto | FunctionUpdate | Manual`,
    /// `smithy_query(query="shape", shape="UpdateRuntimeOn")`). `Manual` is the one of the
    /// three that pins a runtime version, so stating it alone is the configuration AWS Lambda
    /// refuses.
    runtime_policy: (&'static str, &'static str),
    /// The `ProvisionedConcurrencyConfig` the version declares before and after, as the number
    /// of execution environments it reserves.
    provisioned: (u64, u64),
    /// Whether the same deployment also moves the FUNCTION to [`REVISED_RUNTIME`].
    revises_the_function: bool,
    /// The FUNCTION's own description before and after, which is no property of the version:
    /// the control row restates it, so the deployment has a change to carry out while the
    /// version's own declaration stands still.
    function_description: (&'static str, &'static str),
    /// What the update must do to the version the create published.
    expected: Expected,
}

/// The class the rule covers: the create-only member restated on its own and beside a change to
/// the function itself, each property that is a call of its own restated on its own — one with
/// a configuration AWS Lambda takes and one with a configuration it refuses — and the
/// declaration that restates nothing about the version.
const ROWS: &[Row] = &[
    Row {
        case: "a re-described version",
        stack: "cfnver-described",
        description: ("the first cut", "the second cut"),
        runtime_policy: ("Auto", "Auto"),
        provisioned: (1, 1),
        revises_the_function: false,
        function_description: ("the deployed function", "the deployed function"),
        expected: Expected::Republished,
    },
    Row {
        case: "a re-described version beside a new function runtime",
        stack: "cfnver-described-and-runtime",
        description: ("the first cut", "the second cut"),
        runtime_policy: ("FunctionUpdate", "FunctionUpdate"),
        provisioned: (1, 1),
        revises_the_function: true,
        function_description: ("the deployed function", "the deployed function"),
        expected: Expected::Republished,
    },
    Row {
        case: "a version moved to another runtime management mode",
        stack: "cfnver-runtime-policy",
        description: ("the only cut", "the only cut"),
        runtime_policy: ("FunctionUpdate", "Auto"),
        provisioned: (1, 1),
        revises_the_function: false,
        function_description: ("the deployed function", "the deployed function"),
        expected: Expected::Reconfigured,
    },
    Row {
        case: "a version given more provisioned concurrency",
        stack: "cfnver-provisioned",
        description: ("the only cut", "the only cut"),
        runtime_policy: ("FunctionUpdate", "FunctionUpdate"),
        provisioned: (1, 2),
        revises_the_function: false,
        function_description: ("the deployed function", "the deployed function"),
        expected: Expected::Reconfigured,
    },
    Row {
        case: "a version pinned to a runtime version it names none of",
        stack: "cfnver-runtime-policy-refused",
        description: ("the only cut", "the only cut"),
        runtime_policy: ("Auto", "Manual"),
        provisioned: (1, 1),
        revises_the_function: false,
        function_description: ("the deployed function", "the deployed function"),
        expected: Expected::Refused,
    },
    Row {
        case: "a declaration that restates nothing",
        stack: "cfnver-unchanged",
        description: ("the only cut", "the only cut"),
        runtime_policy: ("Auto", "Auto"),
        provisioned: (1, 1),
        revises_the_function: false,
        function_description: ("the deployed function", "the function, re-described"),
        expected: Expected::Unchanged,
    },
];

/// The template a row deploys: the execution role, the function and the one version of it,
/// declared with `UpdateReplacePolicy: Retain` so a replacement leaves the version it
/// supersedes published.
fn template(
    stack: &str,
    runtime: &str,
    function_description: &str,
    description: &str,
    update_runtime_on: &str,
    provisioned: u64,
) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Role": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": format!("{stack}-exec"),
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole"
                        }]
                    }
                }
            },
            "Fn": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": format!("{stack}-fn"),
                    "Description": function_description,
                    "Runtime": runtime,
                    "Handler": HANDLER,
                    "Role": { "Fn::GetAtt": ["Role", "Arn"] },
                    "Code": { "ZipFile": SOURCE }
                }
            },
            VERSION_LOGICAL_ID: {
                "Type": "AWS::Lambda::Version",
                "UpdateReplacePolicy": "Retain",
                "Properties": {
                    "FunctionName": { "Ref": "Fn" },
                    "Description": description,
                    "RuntimePolicy": { "UpdateRuntimeOn": update_runtime_on },
                    "ProvisionedConcurrencyConfig": {
                        "ProvisionedConcurrentExecutions": provisioned
                    }
                }
            }
        }
    })
    .to_string()
}

/// The physical id the stack reports for `logical_id` right now: for a version, the ARN of the
/// version AWS Lambda published, which is what a `Ref` to the resource resolves to.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status_code, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected DescribeStackResources to answer, got {status_code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .find(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .and_then(|entry| xml_text(entry, "PhysicalResourceId"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to report {logical_id:?}, got {body}")
        })
}

/// The version number a qualified function ARN carries, which is what the resource's physical
/// id is addressed by.
fn version_number(arn: &str) -> u64 {
    arn.rsplit(':')
        .next()
        .and_then(|label| label.parse().ok())
        .unwrap_or_default()
}

/// Whether AWS Lambda still holds the version `qualified` names, read through
/// `GetFunctionConfiguration` on the qualified ARN.
async fn holds(router: &MultiServiceRouter, qualified: &str) -> bool {
    let answered = lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{qualified}/configuration"),
        &[],
        &[],
    )
    .await;
    answered.status == 200
}

/// The `UpdateRuntimeOn` AWS Lambda reports for one version of `function`, through
/// `GetRuntimeManagementConfig` qualified by that version.
async fn runtime_management_mode(
    router: &MultiServiceRouter,
    function: &str,
    version: u64,
) -> String {
    let answered = lambda(
        router,
        "GET",
        &format!("/2021-07-20/functions/{function}/runtime-management-config?Qualifier={version}"),
        &[],
        &[],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "GetRuntimeManagementConfig({function}:{version}) must answer 200, got {} {}",
        answered.status,
        answered.body
    );
    answered
        .body
        .get("UpdateRuntimeOn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The provisioned concurrency AWS Lambda reports for one version of `function`.
async fn provisioned_concurrency(router: &MultiServiceRouter, function: &str, version: u64) -> u64 {
    let answered = lambda(
        router,
        "GET",
        &format!("/2019-09-30/functions/{function}/provisioned-concurrency?Qualifier={version}"),
        &[],
        &[],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "GetProvisionedConcurrencyConfig({function}:{version}) must answer 200, got {} {}",
        answered.status,
        answered.body
    );
    answered
        .body
        .get("RequestedProvisionedConcurrentExecutions")
        .and_then(Value::as_u64)
        .unwrap_or_default()
}

/// RULE: a restated create-only member of the publish publishes a NEW version and re-points the
/// resource at it, with the version it supersedes left where `UpdateReplacePolicy: Retain`
/// keeps it; a restated property that is a call of its own configures the SAME version by making
/// that call again, and a configuration AWS Lambda refuses fails the resource with that
/// service's own refusal and changes nothing; a declaration restating nothing asks for no new
/// version at all.
#[tokio::test]
async fn a_changed_version_declaration_is_published_or_configured_as_declared() {
    for row in ROWS {
        let case = row.case;
        let (router, _engine) = router_with_engine();
        let function = format!("{}-fn", row.stack);

        let (status_code, body) = create_stack(
            &router,
            row.stack,
            &template(
                row.stack,
                RUNTIME,
                row.function_description.0,
                row.description.0,
                row.runtime_policy.0,
                row.provisioned.0,
            ),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {status_code} {body}"
        );
        let settled = crate::stack_lifecycle::settled_stack(&router, case, row.stack).await;
        let created = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            created, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created:?} ({})",
            resource_event_reason(&router, row.stack, VERSION_LOGICAL_ID, "CREATE_FAILED").await
        );
        let published = physical_id(&router, case, row.stack, VERSION_LOGICAL_ID).await;
        let cut = version_number(&published);

        // The two properties that are calls of their own reached the version the publish cut,
        // whatever the declaration asked for — a mode the service does not default to
        // included.
        let mode = runtime_management_mode(&router, &function, cut).await;
        assert_eq!(
            mode, row.runtime_policy.0,
            "case {case:?}: expected the published version to carry the declared runtime \
             management mode {:?}, got {mode:?}",
            row.runtime_policy.0
        );
        let reserved = provisioned_concurrency(&router, &function, cut).await;
        assert_eq!(
            reserved, row.provisioned.0,
            "case {case:?}: expected the published version to reserve the declared {} execution \
             environments, got {reserved}",
            row.provisioned.0
        );

        // ---- The update: the row's own revision of the declaration.
        let revised = template(
            row.stack,
            if row.revises_the_function {
                REVISED_RUNTIME
            } else {
                RUNTIME
            },
            row.function_description.1,
            row.description.1,
            row.runtime_policy.1,
            row.provisioned.1,
        );
        let mut members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &revised),
        ];
        members.extend(acknowledging_iam(&[]));
        let (status_code, body) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected UpdateStack to be accepted, got {status_code} {body}"
        );
        let settled = crate::stack_lifecycle::settled_stack(&router, case, row.stack).await;
        let status = xml_text(&settled, "StackStatus").unwrap_or_default();
        let reported =
            resource_event_reason(&router, row.stack, VERSION_LOGICAL_ID, "UPDATE_FAILED").await;

        // ---- A configuration AWS Lambda refuses: the resource fails carrying that service's
        // own sentence, quoted in CloudFormation's envelope, and the version keeps the
        // configuration it was published with.
        if row.expected == Expected::Refused {
            assert_eq!(
                status, "UPDATE_ROLLBACK_COMPLETE",
                "case {case:?}: expected the refused configuration to fail the update, got \
                 {status:?} ({reported:?}) ({settled})"
            );
            // AWS Lambda's own sentence for the manual mode without the runtime version it
            // pins, as that service states it.
            let refusal = format!(
                "Resource handler returned message: \"{}",
                ::service_com_amazonaws_lambda_awsgirapiservice::state::RUNTIME_VERSION_ARN_REQUIRED_MESSAGE
            );
            assert!(
                reported.starts_with(&refusal),
                "case {case:?}: expected the resource's reason to quote AWS Lambda's own \
                 refusal ({refusal:?}), got {reported:?}"
            );
            let now_published = physical_id(&router, case, row.stack, VERSION_LOGICAL_ID).await;
            assert_eq!(
                now_published, published,
                "case {case:?}: expected the refused change to leave the published version where \
                 it is, got {now_published:?}"
            );
            let mode = runtime_management_mode(&router, &function, cut).await;
            assert_eq!(
                mode, row.runtime_policy.0,
                "case {case:?}: expected the version to keep the runtime management mode it was \
                 published with ({:?}), got {mode:?}",
                row.runtime_policy.0
            );
            continue;
        }

        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: expected the changed declaration to deploy, got {status:?} \
             ({reported:?}) ({settled})"
        );

        let now_published = physical_id(&router, case, row.stack, VERSION_LOGICAL_ID).await;
        let current = version_number(&now_published);
        match row.expected {
            // A create-only member: the version the resource is known by MOVED to the one the
            // update published, and the version it supersedes is retained, so AWS Lambda holds
            // both — which is what makes a client invoking the old qualifier go on being
            // served.
            Expected::Republished => {
                assert_eq!(
                    current,
                    cut + 1,
                    "case {case:?}: expected the replacement to be the version AWS Lambda \
                     numbered next after {cut}, got {current} ({now_published:?})"
                );
                assert!(
                    holds(&router, &published).await,
                    "case {case:?}: expected the retained version {published:?} to still be \
                     published"
                );
                assert!(
                    holds(&router, &now_published).await,
                    "case {case:?}: expected the new version {now_published:?} to be published"
                );
            }
            // A call of its own: the SAME version is configured differently, so nothing new was
            // published and the identity the stack reports has not moved.
            Expected::Reconfigured | Expected::Unchanged => {
                assert_eq!(
                    now_published, published,
                    "case {case:?}: expected the version the stack published to keep its \
                     identity, got {now_published:?}"
                );
            }
            Expected::Refused => unreachable!("the refused rows are answered above"),
        }

        // Either way, the configuration the declaration now states is what AWS Lambda reports
        // for the version the resource is known by.
        let mode = runtime_management_mode(&router, &function, current).await;
        assert_eq!(
            mode, row.runtime_policy.1,
            "case {case:?}: expected the version the stack reports to carry the declared runtime \
             management mode {:?}, got {mode:?}",
            row.runtime_policy.1
        );
        let reserved = provisioned_concurrency(&router, &function, current).await;
        assert_eq!(
            reserved, row.provisioned.1,
            "case {case:?}: expected the version the stack reports to reserve the declared {} \
             execution environments, got {reserved}",
            row.provisioned.1
        );
    }
}
