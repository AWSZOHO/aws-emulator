// SPDX-License-Identifier: CC0-1.0

//! WHICH action a denied deployment call names, over every Amazon SNS call an `AWS::SNS::Topic`
//! and the policy on it make — end to end over the wire.
//!
//! RULE under test: **a deployment call the stack's service role is not granted is not made, and
//! the failed resource's `ResourceStatusReason` carries the answer the owning service would have
//! given: AWS's no-identity-policy sentence, naming the action in BOTH its halves as that
//! service spells an action in its own refusals, followed by the diagnostic that service's SDK
//! appends — the service as its SDK client names it, the HTTP status it answers an unauthorized
//! call with, the id of the call and the attempts the SDK made — all inside the envelope
//! CloudFormation quotes a provider's answer in, classified `AccessDenied`.**
//!
//! The rows differ along WHICH call of the type's handlers the role is withheld: the topic's own
//! `CreateTopic`, the `Subscribe` an inline `Subscription` makes once that topic exists, and the
//! `SetTopicAttributes` an `AWS::SNS::TopicPolicy` writes its document with. The rule is about
//! every call a deployment makes to that service rather than about the one a create invokes, so
//! each is reported under its OWN action — and Amazon SNS words every one of them under the
//! capitalised namespace its own refusals use. The control row grants all three and deploys, so
//! no row passes against a gate that refuses every call.
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for the CONDITION it is
//! about under a generous deadline.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, envelope_parts, failed_resource_reason,
    is_a_request_id, member, router, settled_stack_status, REGION,
};
use crate::service_role_permissions::service_role;
use crate::stack_lifecycle::{sns, ACCOUNT_ID};

/// The role session CloudFormation makes a stack's calls under, which an authorization refusal
/// names the caller by: `RoleARN` is the role "that CloudFormation assumes", and a refusal names
/// the SESSION of an assumed role rather than the role itself.
const SESSION: &str = "AWSCloudFormation";

/// The `HandlerErrorCode` class a call that was not permitted is filed under.
const ACCESS_DENIED_CLASS: &str = "AccessDenied";

/// The HTTP status a service answers a call the caller is not authorized to make with.
const UNAUTHORIZED_STATUS: u16 = 403;

/// The name Amazon SNS's own SDK client reports that service under: that model's `sdkId`
/// (`SNS`) written with only its initial capitalised.
const SNS_SDK_NAME: &str = "Sns";

/// The `Sid` the control row's declared topic policy carries, which is how its
/// `SetTopicAttributes` is read back off the topic.
const POLICY_SID: &str = "PinnedByThisSuite";

/// What one row declares, which decides which calls its deployment makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Declares {
    /// The topic alone: one `CreateTopic`.
    TheTopic,
    /// The topic with an inline subscription: a `CreateTopic`, then a `Subscribe` on it.
    TheTopicAndASubscription,
    /// The topic and a policy resource over it: a `CreateTopic`, then a `SetTopicAttributes`
    /// writing the `Policy` attribute of the topic the policy names.
    TheTopicAndAPolicy,
    /// All three, which is the control row's declaration.
    EveryCall,
}

impl Declares {
    /// The `Resources` section, over the topic `topic` the row names.
    fn resources(self, topic: &str) -> Value {
        let subscribed = matches!(self, Self::TheTopicAndASubscription | Self::EveryCall);
        let mut properties = json!({"TopicName": topic});
        if subscribed {
            // An email endpoint, which Amazon SNS takes without anything else existing first.
            properties["Subscription"] =
                json!([{"Protocol": "email", "Endpoint": "deploys@example.com"}]);
        }
        let mut resources = json!({
            "Topic": {"Type": "AWS::SNS::Topic", "Properties": properties},
        });
        if matches!(self, Self::TheTopicAndAPolicy | Self::EveryCall) {
            resources["Policy"] = json!({
                "Type": "AWS::SNS::TopicPolicy",
                "Properties": {
                    "Topics": [{"Ref": "Topic"}],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": POLICY_SID,
                            "Effect": "Allow",
                            "Principal": {"AWS": "*"},
                            "Action": "sns:Publish",
                            "Resource": "*",
                        }],
                    },
                },
            });
        }
        resources
    }
}

/// One row: the stack it deploys, what it declares, and which call of that deployment the
/// role is not granted.
struct Row {
    case: &'static str,
    stack: &'static str,
    declares: Declares,
    /// The action no document of the role allows, written as a client writes one in a policy —
    /// the namespace in the lower case the IAM reference lists it in — or `None` for the
    /// control row, which is granted every action there is.
    withheld: Option<&'static str>,
    /// How Amazon SNS spells that action in its OWN refusals, which is what the reported
    /// sentence has to name in both of its halves.
    reported_action: &'static str,
    /// The logical id of the resource whose own call the withheld one is.
    logical_id: &'static str,
    /// Whether the refused call is about the TOPIC, whose ARN this suite computes from the
    /// Region, the account and the declared name ("Ref returns the topic ARN").
    about_the_topic: bool,
}

fn rows() -> Vec<Row> {
    vec![
        // The topic's own create: the least-privilege shape the rule exists for, a role holding
        // every one of the type's handler permissions except the one its create invokes.
        Row {
            case: "the topic's own create",
            stack: "sns-denied-create",
            declares: Declares::TheTopic,
            withheld: Some("sns:CreateTopic"),
            reported_action: "SNS:CreateTopic",
            logical_id: "Topic",
            about_the_topic: true,
        },
        // A SECOND call of the same resource: the subscription declared inline on the topic is
        // a `Subscribe` the deployment makes once the topic exists, so a role denied only that
        // one fails the topic with THAT action named.
        Row {
            case: "the Subscribe an inline subscription makes",
            stack: "sns-denied-subscribe",
            declares: Declares::TheTopicAndASubscription,
            withheld: Some("sns:Subscribe"),
            reported_action: "SNS:Subscribe",
            logical_id: "Topic",
            about_the_topic: true,
        },
        // A call of ANOTHER resource of the same service: a policy resource's document is the
        // `Policy` attribute of the topics it names, written with `SetTopicAttributes`.
        Row {
            case: "the SetTopicAttributes a topic policy writes",
            stack: "sns-denied-set-attributes",
            declares: Declares::TheTopicAndAPolicy,
            withheld: Some("sns:SetTopicAttributes"),
            reported_action: "SNS:SetTopicAttributes",
            logical_id: "Policy",
            about_the_topic: false,
        },
        // The CONTROL: every one of those calls granted, so all three are made.
        Row {
            case: "a role granted every call the declaration makes",
            stack: "sns-granted-topic-calls",
            declares: Declares::EveryCall,
            withheld: None,
            reported_action: "",
            logical_id: "Topic",
            about_the_topic: true,
        },
    ]
}

/// The one inline policy the row's role carries: every action except the withheld one, so what
/// refuses the call is IAM's DEFAULT DENY over that action and nothing else the deployment does
/// is withheld. The control row is granted everything.
fn identity_policy(withheld: Option<&str>) -> Value {
    match withheld {
        Some(action) => json!([{"Effect": "Allow", "NotAction": action, "Resource": "*"}]),
        None => json!([{"Effect": "Allow", "Action": "*", "Resource": "*"}]),
    }
}

/// The `GetTopicAttributes` answer for `arn`: the HTTP status and the body, read through Amazon
/// SNS's own wire — which is what says whether a call was made at all.
async fn topic_attributes(router: &MultiServiceRouter, case: &str, arn: &str) -> (u16, String) {
    let (http_status, body) = sns(router, "GetTopicAttributes", &[("TopicArn", arn)]).await;
    assert!(
        matches!(http_status, 200 | 400 | 404),
        "case {case:?}: GetTopicAttributes answered {http_status} {body}"
    );
    (http_status, body)
}

/// Hold one quoted refusal to AWS's no-identity-policy sentence for `action`, and answer the
/// RESOURCE it names — the one part of it this suite reads out of the message rather than
/// predicting, since what a call is authorized against is the resource the deployment is acting
/// on.
///
/// Every other part is checked against the sentence as AWS words it: the principal is the role
/// session the call was made as, the action is named ahead of the resource and again in the
/// clause saying which of IAM's rules withheld the call, and the owning service's SDK
/// diagnostic follows it immediately.
fn refused_resource(case: &str, quoted: &str, principal: &str, action: &str) -> String {
    const ON_RESOURCE: &str = " on resource: ";
    let opens = format!("User: {principal} is not authorized to perform: {action}");
    let (head, rest) = quoted.split_once(ON_RESOURCE).unwrap_or_else(|| {
        panic!("case {case:?}: expected the refusal to name the resource, got {quoted:?}")
    });
    assert_eq!(
        head, opens,
        "case {case:?}: expected the refusal to open {opens:?}, got {quoted:?}"
    );
    let clause = format!(" because no identity-based policy allows the {action} action");
    let (resource, diagnostic) = rest.split_once(clause.as_str()).unwrap_or_else(|| {
        panic!("case {case:?}: expected the clause {clause:?}, got {quoted:?}")
    });
    assert!(
        !resource.is_empty() && !resource.contains(char::is_whitespace),
        "case {case:?}: expected the refusal to name one resource, got {resource:?}"
    );
    assert!(
        diagnostic.starts_with(" (Service: "),
        "case {case:?}: expected the SDK's diagnostic right after the clause, got {quoted:?}"
    );
    resource.to_string()
}

/// RULE: every denied deployment call is reported with ITS OWN action, spelled as the owning
/// service spells an action in its own refusals, inside that service's SDK diagnostic and
/// CloudFormation's provider envelope — and the call was not made.
#[tokio::test]
async fn a_denied_call_of_a_topic_names_the_action_amazon_sns_withheld() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let topic = format!("{}-topic", row.stack);
        let topic_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:{topic}");
        let role_name = format!("{}-deployer", row.stack);
        let role_arn = service_role(&router, &role_name, identity_policy(row.withheld)).await;
        let body = json!({"Resources": row.declares.resources(&topic)}).to_string();

        let (http_status, created) =
            create_stack(&router, row.stack, &body, &[member("RoleARN", &role_arn)]).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: CreateStack must be accepted — the decision is the RESOURCE's, not \
             the request's — got {http_status} {created}"
        );
        // What is waited for is the CONDITION, never a span of the clock: the shared waiter
        // polls until the stack reports a status that is not an operation in flight.
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;

        let Some(withheld) = row.withheld else {
            // The control: all three calls were granted, so the stack completes, Amazon SNS
            // holds the topic and that topic carries the policy the declaration wrote.
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: expected the granted deployment to complete"
            );
            let (held, attributes) = topic_attributes(&router, case, &topic_arn).await;
            assert_eq!(
                held, 200,
                "case {case:?}: expected Amazon SNS to hold {topic_arn:?}, got {attributes}"
            );
            assert!(
                attributes.contains(POLICY_SID),
                "case {case:?}: expected the declared policy on the topic, got {attributes}"
            );
            continue;
        };

        // A resource that failed its create rolls back like any other, and the topic the
        // deployment had already created — the rows whose denied call comes after it — is gone
        // with it, so a call that WAS made leaves nothing behind either.
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the deployment denied {withheld:?} to roll back"
        );
        let (held, attributes) = topic_attributes(&router, case, &topic_arn).await;
        assert_ne!(
            held, 200,
            "case {case:?}: expected no topic to be left behind, got {attributes}"
        );

        let recorded = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            row.logical_id,
            resource_status::CREATE_FAILED,
        )
        .await;

        // The envelope: the provider's own message quoted, the token of the resource request it
        // answered, and the class a call that was not permitted is filed under.
        let (quoted, token, class) = envelope_parts(case, &recorded);
        assert_eq!(
            class, ACCESS_DENIED_CLASS,
            "case {case:?}: expected the failure classified as a call that was not permitted, \
             got {class:?} out of {recorded:?}"
        );
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the token of the resource request, got {token:?}"
        );

        // Inside it, AWS's refusal as Amazon SNS words it, naming the action this row's call
        // asked for in both halves of the sentence.
        let principal = format!("arn:aws:sts::{ACCOUNT_ID}:assumed-role/{role_name}/{SESSION}");
        let refused = refused_resource(case, &quoted, &principal, row.reported_action);
        if row.about_the_topic {
            assert_eq!(
                refused, topic_arn,
                "case {case:?}: expected the call to be refused on the topic, got {refused:?}"
            );
        }
        // ...and after it the diagnostic that service's SDK appends: the service as its SDK
        // names it, the 403 it answers, the id of the call and the attempts made — each of the
        // FORM that SDK words rather than one recorded value.
        assert_sdk_diagnostic_with_attempts(case, &quoted, SNS_SDK_NAME, UNAUTHORIZED_STATUS);
    }
}
