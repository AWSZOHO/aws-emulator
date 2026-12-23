// SPDX-License-Identifier: CC0-1.0

//! How a resource handler's DENIED TAGGING call is reported, end to end over the wire.
//!
//! RULE under test: **a deployment whose permissions withhold the tagging call a resource
//! handler makes to put a declaration's `Tags` in force fails that resource with the owning
//! service's own authorization refusal NESTED inside CloudFormation's tagging-permission
//! guidance — the sentence naming the permissions to add and the page the remediation is
//! written on, wrapped around the handler's answer quoted the way CloudFormation quotes one —
//! and files the failure under the `UnauthorizedTaggingOperation` class instead of the general
//! `AccessDenied` one, so a client can tell the denial that adding tag permissions clears from
//! every other authorization failure. A denial of a call that is NOT a tagging call keeps the
//! general class and carries no guidance.**
//!
//! Why it matters: tooling branches on the class. A pipeline that reports "add the missing tag
//! permissions" when it reads the tagging class, and retries or escalates on the general one,
//! takes the wrong path for the one denial AWS singles out as fixable by granting a tag
//! permission.
//!
//! The rows differ along what the rule generalises over: WHICH tagging call the deployment
//! makes (the one that applies tags, the one that removes them), which service owns the
//! resource and which wire it speaks (Amazon SQS on awsJson, Amazon SNS on awsQuery), how that
//! service spells the call (the resource-specific `TagQueue`/`UntagQueue`, the generic
//! `TagResource`) — and two controls: a denial of a NON-tagging call of the same handler, which
//! must keep the general class, and an update nothing denies, which must go through, so no row
//! passes against a gate that wraps every refusal.
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for the CONDITION (the
//! stack reporting a settled status, the resource recording its event) under the shared
//! harness's generous deadline.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, call, create_stack, envelope_parts,
    failed_resource_reason, is_a_request_id, member, settled_stack_status, REGION,
};
use crate::service_role_permissions::service_role;
use crate::stack_lifecycle::ACCOUNT_ID;

/// The guidance CloudFormation states around the handler's own answer when the call that was
/// denied is a tagging one, and the class it files such a failure under.
///
/// Recorded behaviour: the `ResourceStatusReason` of the `AWS::SQS::Queue` whose in-place tag
/// update was denied `sqs:TagQueue` (in the behavioral corpus `simparity-behavioral-aws-v1`,
/// check `cloudformation__iam__sqs.sqs-queue-handler-permission-update-denied-then-delete-\
/// denied-recovers`) carries this sentence, this link and this class. Neither is in the Smithy
/// model: `StackEvent$ResourceStatusReason` is a free string, and the class is the resource
/// provider plugin's own.
const TAGGING_GUIDANCE: &str = "Encountered a permissions error performing a tagging \
     operation, please add required tag permissions. See \
     https://repost.aws/knowledge-center/cloudformation-tagging-permission-error for how to \
     resolve.";
const UNAUTHORIZED_TAGGING_CLASS: &str = "UnauthorizedTaggingOperation";

/// The class every OTHER denied call is filed under, which is what the rule's controls hold.
const ACCESS_DENIED_CLASS: &str = "AccessDenied";

/// The opener CloudFormation quotes a resource provider's answer behind, which the guidance
/// above is followed by a second time: the inner answer stays quoted inside the outer one.
const QUOTED_ANSWER_OPENS: &str = "Resource handler returned message: \"";

/// The status a service answers a call the caller is not authorized to make with, which the
/// diagnostic of its SDK states.
const UNAUTHORIZED_STATUS: u16 = 403;

/// The tag one row's update adds and another row's update removes.
const TAG_KEY: &str = "stage";
const TAG_VALUE: &str = "after";

/// The visibility timeout the queue rows declare, and the one the non-tagging control declares
/// instead — a change that reaches Amazon SQS through `SetQueueAttributes` rather than through
/// either tagging call.
const DECLARED_TIMEOUT: u64 = 30;
const CHANGED_TIMEOUT: u64 = 45;

/// A router carrying CloudFormation, the two services whose resources these stacks declare and
/// the IAM that holds the role whose documents decide the deployment's calls — all on ONE
/// engine, the shape `core/router/src/lib.rs` mounts every service in.
///
/// Its own router rather than the shared harness's, for the reason
/// `declared_topic_policy_decides_the_alarm_action` records: mounting Amazon SQS for every
/// suite of this target would change what the accounts those suites build hold.
fn deployed_under_a_role_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(engine),
    );
    router
}

/// Which service owns the resource a row declares, which decides the type it declares, the
/// name its SDK reports that service under and the ARN an authorization refusal names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Queue,
    Topic,
}

impl Owner {
    /// The logical id the row's template declares its one resource under.
    fn logical_id(self) -> &'static str {
        match self {
            Self::Queue => "Queue",
            Self::Topic => "Topic",
        }
    }

    /// The name the owning service's own SDK client reports it under, which its diagnostic of
    /// a refused call states.
    fn sdk_name(self) -> &'static str {
        match self {
            Self::Queue => "Sqs",
            Self::Topic => "Sns",
        }
    }

    /// The ARN the resource named `name` carries in this account and Region, which is what an
    /// authorization refusal about it reports.
    fn arn(self, name: &str) -> String {
        match self {
            Self::Queue => format!("arn:aws:sqs:{REGION}:{ACCOUNT_ID}:{name}"),
            Self::Topic => format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:{name}"),
        }
    }

    /// The template body declaring that one resource with `timeout` and, when `tagged` says
    /// so, the tag the rows add and remove.
    fn template(self, name: &str, timeout: u64, tagged: bool) -> String {
        let mut properties = match self {
            Self::Queue => json!({"QueueName": name, "VisibilityTimeout": timeout}),
            Self::Topic => json!({"TopicName": name}),
        };
        if tagged {
            properties["Tags"] = json!([{"Key": TAG_KEY, "Value": TAG_VALUE}]);
        }
        let resource_type = match self {
            Self::Queue => "AWS::SQS::Queue",
            Self::Topic => "AWS::SNS::Topic",
        };
        json!({
            "Resources": {
                self.logical_id(): {"Type": resource_type, "Properties": properties},
            },
        })
        .to_string()
    }
}

/// One row: the resource the stack declares, the action the role is denied, what the update
/// asks for, and how the failure must be reported — `None` for a control whose update nothing
/// denies.
struct Row {
    case: &'static str,
    /// The stack, the role and the resource are all named after this.
    name: &'static str,
    owner: Owner,
    /// The action the role's one `Deny` statement withholds.
    withheld: &'static str,
    /// Whether the CREATE declares the tag: a row whose update REMOVES one starts from a
    /// resource that carries it.
    tagged_at_create: bool,
    /// Whether the UPDATE declares the tag.
    tagged_at_update: bool,
    /// The visibility timeout the update declares, which only the non-tagging control changes.
    timeout_at_update: u64,
    /// The class the failure must be filed under, or `None` where the update goes through.
    class: Option<&'static str>,
}

const ROWS: &[Row] = &[
    // The call that APPLIES tags, on the service that spells it after the resource.
    Row {
        case: "the queue's own tagging call, denied",
        name: "tagdenied-queue-tag",
        owner: Owner::Queue,
        withheld: "sqs:TagQueue",
        tagged_at_create: false,
        tagged_at_update: true,
        timeout_at_update: DECLARED_TIMEOUT,
        class: Some(UNAUTHORIZED_TAGGING_CLASS),
    },
    // The call that REMOVES tags: the same class, since it is the same tagging permission a
    // client adds to clear it.
    Row {
        case: "the queue's own untagging call, denied",
        name: "tagdenied-queue-untag",
        owner: Owner::Queue,
        withheld: "sqs:UntagQueue",
        tagged_at_create: true,
        tagged_at_update: false,
        timeout_at_update: DECLARED_TIMEOUT,
        class: Some(UNAUTHORIZED_TAGGING_CLASS),
    },
    // Another service, another wire, and the GENERIC spelling of the call: nothing about the
    // rule is the queue's.
    Row {
        case: "a topic's generic tagging call, denied",
        name: "tagdenied-topic-tag",
        owner: Owner::Topic,
        withheld: "sns:TagResource",
        tagged_at_create: false,
        tagged_at_update: true,
        timeout_at_update: DECLARED_TIMEOUT,
        class: Some(UNAUTHORIZED_TAGGING_CLASS),
    },
    // A CONTROL: the denied call is the handler's ATTRIBUTE call rather than a tagging one, so
    // the failure keeps the general class and carries no guidance.
    Row {
        case: "a non-tagging call of the same handler, denied",
        name: "tagdenied-queue-attributes",
        owner: Owner::Queue,
        withheld: "sqs:SetQueueAttributes",
        tagged_at_create: false,
        tagged_at_update: false,
        timeout_at_update: CHANGED_TIMEOUT,
        class: Some(ACCESS_DENIED_CLASS),
    },
    // A CONTROL: the same tagging update under a role that is denied an action of another
    // service entirely, which this deployment never calls — so it goes through.
    Row {
        case: "a tagging update nothing denies",
        name: "tagdenied-queue-granted",
        owner: Owner::Queue,
        withheld: "ssm:PutParameter",
        tagged_at_create: false,
        tagged_at_update: true,
        timeout_at_update: DECLARED_TIMEOUT,
        class: None,
    },
];

/// The role's inline policy: everything allowed, with one explicit `Deny` of the action the row
/// withholds — "an explicit deny in any policy overrides any allows", so the one call that
/// action names cannot be made and every other call of the deployment can.
fn allowing_everything_but(withheld: &str) -> Value {
    json!([
        {"Effect": "Allow", "Action": "*", "Resource": "*"},
        {"Effect": "Deny", "Action": withheld, "Resource": "*"},
    ])
}

/// The answer the handler was HANDED, read out of the reported message: the part after the
/// guidance, unwrapped from the quoting CloudFormation nested it in.
///
/// Asserts the nesting itself — the guidance opens the message, the opener follows it and the
/// inner answer is quoted — so a report that merely MENTIONS the guidance does not pass.
fn nested_answer(case: &str, reported: &str) -> String {
    let after_guidance = reported.strip_prefix(TAGGING_GUIDANCE).unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to open with the tagging guidance, got {reported:?}")
    });
    let quoted = after_guidance
        .strip_prefix(' ')
        .and_then(|rest| rest.strip_prefix(QUOTED_ANSWER_OPENS))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the handler's answer quoted after the guidance, got \
                 {reported:?}"
            )
        });
    quoted
        .strip_suffix('"')
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the nested answer to stay quoted, got {reported:?}")
        })
        .to_string()
}

/// RULE: the denial of the tagging call a handler makes to apply a declaration's tags is
/// reported inside CloudFormation's tagging-permission guidance and filed under the tagging
/// class, while the denial of any other call of the same handlers keeps the general class and
/// is reported as the owning service worded it.
#[tokio::test]
async fn a_denied_tagging_call_is_reported_as_a_tagging_permission_error() {
    for row in ROWS {
        let case = row.case;
        let router = deployed_under_a_role_router();
        // The stack, the role and the resource are named after the row, so one row's records
        // can never decide another's.
        let role_arn = service_role(&router, row.name, allowing_everything_but(row.withheld)).await;

        let (http_status, created) = create_stack(
            &router,
            row.name,
            &row
                .owner
                .template(row.name, DECLARED_TIMEOUT, row.tagged_at_create),
            &[member("RoleARN", &role_arn)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: CreateStack must be accepted, got {http_status} {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.name).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete — only the UPDATE's call is denied \
             — got {settled:?}"
        );

        let (http_status, updated) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.name),
                member(
                    "TemplateBody",
                    &row.owner.template(
                        row.name,
                        row.timeout_at_update,
                        row.tagged_at_update,
                    ),
                ),
            ],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: UpdateStack must be accepted — the decision is the RESOURCE's, not \
             the request's — got {http_status} {updated}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.name).await;

        let Some(class) = row.class else {
            assert_eq!(
                settled,
                status::UPDATE_COMPLETE,
                "case {case:?}: expected the update nothing denies to complete, got {settled:?}"
            );
            continue;
        };
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the denied update to roll back, got {settled:?}"
        );

        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.name,
            row.owner.logical_id(),
            resource_status::UPDATE_FAILED,
        )
        .await;
        let (reported, token, reported_class) = envelope_parts(case, &reason);
        assert_eq!(
            reported_class, class,
            "case {case:?}: expected the failure filed under {class:?}, got {reported_class:?} \
             out of {reason:?}"
        );
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the resource request's own token, got {token:?}"
        );

        // The handler's own answer, wherever the row puts it: nested inside the guidance for a
        // denied tagging call, and standing alone for every other denial.
        let answer = if class == UNAUTHORIZED_TAGGING_CLASS {
            nested_answer(case, &reported)
        } else {
            assert!(
                !reported.contains(TAGGING_GUIDANCE),
                "case {case:?}: expected no tagging guidance around a denial of a call that is \
                 not a tagging one, got {reported:?}"
            );
            reported.clone()
        };
        // ...and that answer is the owning service's own authorization refusal, inside the
        // diagnostic its SDK appends, naming the action and the resource the call was about.
        let action = ::service_common::iam_authorization::reported_action(row.withheld);
        let resource = row.owner.arn(row.name);
        assert!(
            answer.contains(&format!("is not authorized to perform: {action}"))
                && answer.contains(&format!("on resource: {resource}")),
            "case {case:?}: expected the refusal of {action:?} on {resource:?}, got {answer:?}"
        );
        assert_sdk_diagnostic_with_attempts(
            case,
            &answer,
            row.owner.sdk_name(),
            UNAUTHORIZED_STATUS,
        );
    }
}
