// SPDX-License-Identifier: CC0-1.0

//! Whether the principal that SIGNED a Cloud Control request may make it at all, and whether it
//! may hand this service the IAM role the request names.
//!
//! The rule every case here holds the service to: **a call of this API is served only where the
//! identity-based policies in force on the calling principal allow the action Cloud Control
//! publishes for that operation — `cloudformation:<OperationName>`, under CloudFormation's own
//! action namespace, on every Cloud Control resource of the account in the Region the request was
//! signed for — and a request that hands the service a `RoleArn` is served only where those
//! policies also allow `iam:PassRole` on that role's own ARN; otherwise the call is refused with
//! HTTP 403 `AccessDeniedException` naming the principal, the action and the resource, nothing is
//! provisioned, read or removed, and the identical call is served once the grant is written.**
//!
//! Two things follow, and both are asserted below. A grant written under any OTHER action
//! namespace authorizes nothing of this API — the service's own endpoint prefix included, and so
//! are the downstream actions the resource type's handler makes, which are what the ROLE needs
//! (`role_arn_permissions`) rather than what the CALLER needs. And the two decisions are
//! independent: a caller allowed every action of this API still may not make it act as a role it
//! was not permitted to pass.
//!
//! The rows differ along what the rule generalises over: the namespace a grant is written under,
//! the width it is written at (one action, the whole namespace, every action), the resource it is
//! scoped to, which of IAM's rules withholds it (nothing states it, an explicit `Deny`), WHICH
//! operation of this API is called — every one of the eight the model declares — and, for the
//! hand-over, which role an `iam:PassRole` grant names.

use serde_json::{json, Value};

use super::emulator::{code, element, message, progress, text, Emulator, SIGNING_REGION};
use super::role_arn_permissions::{iam_ok, one_statement, role_with};

/// The type whose resources live in the CloudWatch Logs service's own store, which every case
/// below acts on — so the owning service's own read says whether a refused call provisioned
/// anything.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The wire error code of an authorization refusal, as the AWS "Common Errors" table names it.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The status that refusal travels with.
const ACCESS_DENIED_STATUS: u16 = 403;

/// The IAM action handing a service a role performs.
const PASS_ROLE: &str = "iam:PassRole";

/// The language version every policy document below declares.
const POLICY_VERSION: &str = "2012-10-17";

/// The ARN of the resource every call of this API is judged on: every Cloud Control resource of
/// the account in the Region the request was signed for.
fn judged_resource() -> String {
    format!(
        "arn:aws:cloudformation:{SIGNING_REGION}:{}:resource/*",
        engine::emulator_account_id()
    )
}

/// The sentence AWS refuses an unauthorized call with: the principal, the action, the resource and
/// which of IAM's rules withheld the grant — written out here rather than read from the service,
/// so the case asserts the wording rather than agreeing with it.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!("User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}")
}

/// The clause a refusal of a call nothing granted closes with.
fn nothing_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// The clause a refusal an explicit `Deny` decided closes with.
const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// One IAM user holding `policy` as its one inline policy, with a long-term access key of its
/// own: the pair `(access key id, user ARN)`, which is the credential a case signs with and the
/// principal its refusals name.
///
/// A user carrying NO policy is one that may make no call of any service, which is the state a
/// freshly created user is in until something is attached to it.
async fn caller_with(emulator: &Emulator, name: &str, policy: Option<&Value>) -> (String, String) {
    let created = iam_ok(emulator, "CreateUser", &[("UserName", name)]).await;
    let user_arn = element(&created, "Arn");
    assert!(
        !user_arn.is_empty(),
        "user {name:?}: IAM must report the ARN it assigned, got {created}"
    );
    if let Some(policy) = policy {
        iam_ok(
            emulator,
            "PutUserPolicy",
            &[
                ("UserName", name),
                ("PolicyName", "cloud-control"),
                ("PolicyDocument", &policy.to_string()),
            ],
        )
        .await;
    }
    let minted = iam_ok(emulator, "CreateAccessKey", &[("UserName", name)]).await;
    let access_key_id = element(&minted, "AccessKeyId");
    assert!(
        !access_key_id.is_empty(),
        "user {name:?}: IAM must report the access key id it minted, got {minted}"
    );
    (access_key_id, user_arn)
}

/// Whether the CloudWatch Logs service holds a log group named `name` — the independent read that
/// says whether a call provisioned anything.
async fn group_is_held(emulator: &Emulator, name: &str) -> bool {
    let described = emulator
        .logs_ok("DescribeLogGroups", json!({ "logGroupNamePrefix": name }))
        .await;
    !described["logGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .is_empty()
}

/// One row of the identity table: what the caller's own policy says, and whether the call is
/// served.
struct Row {
    /// What the row is about, named in every assertion of it.
    case: &'static str,
    /// The policy in force on the calling principal, or `None` for a principal carrying none.
    policy: Option<Value>,
    /// Whether the documents in force permit the call.
    permitted: bool,
    /// The clause the refusal closes with, for a row the documents do not permit.
    reason: Option<String>,
}

/// A `CreateResource` is served only where a readable identity-based document allows
/// `cloudformation:CreateResource`, and a grant written under any other action namespace — this
/// service's own endpoint prefix, or the handler's downstream actions — authorizes nothing.
#[tokio::test]
async fn a_call_is_served_only_where_a_document_allows_the_cloudformation_action() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    let resource = judged_resource();
    let action = "cloudformation:CreateResource";
    let rows = [
        Row {
            case: "a grant of this action on the resource the call is judged on",
            policy: Some(one_statement("Allow", json!(action), json!(&resource))),
            permitted: true,
            reason: None,
        },
        Row {
            case: "a grant of every action of the namespace on every resource",
            policy: Some(one_statement("Allow", json!("cloudformation:*"), json!("*"))),
            permitted: true,
            reason: None,
        },
        Row {
            case: "a grant of every action there is",
            policy: Some(one_statement("Allow", json!("*"), json!("*"))),
            permitted: true,
            reason: None,
        },
        Row {
            case: "a grant written under this API's own endpoint prefix",
            policy: Some(one_statement(
                "Allow",
                json!(["cloudcontrol:CreateResource", "cloudcontrolapi:CreateResource"]),
                json!("*"),
            )),
            permitted: false,
            reason: Some(nothing_allows(action)),
        },
        Row {
            case: "a grant of the downstream actions the type's handler makes",
            policy: Some(one_statement("Allow", json!("logs:*"), json!("*"))),
            permitted: false,
            reason: Some(nothing_allows(action)),
        },
        Row {
            case: "a grant of another action of the same namespace",
            policy: Some(one_statement(
                "Allow",
                json!("cloudformation:GetResource"),
                json!("*"),
            )),
            permitted: false,
            reason: Some(nothing_allows(action)),
        },
        Row {
            case: "a grant scoped to another account's resources",
            policy: Some(one_statement(
                "Allow",
                json!(action),
                json!("arn:aws:cloudformation:us-east-1:210987654321:resource/*"),
            )),
            permitted: false,
            reason: Some(nothing_allows(action)),
        },
        Row {
            case: "no document at all",
            policy: None,
            permitted: false,
            reason: Some(nothing_allows(action)),
        },
        Row {
            case: "a grant of everything with this action denied beside it",
            policy: Some(json!({
                "Version": POLICY_VERSION,
                "Statement": [
                    { "Effect": "Allow", "Action": "*", "Resource": "*" },
                    { "Effect": "Deny", "Action": action, "Resource": "*" },
                ],
            })),
            permitted: false,
            reason: Some(EXPLICIT_DENY.to_string()),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (access_key_id, principal) = caller_with(
            &emulator,
            &format!("cc-caller-{index}"),
            row.policy.as_ref(),
        )
        .await;
        let name = format!("cc-caller-group-{index}");
        let (status, body) = emulator
            .cc_as(
                &access_key_id,
                "CreateResource",
                json!({
                    "TypeName": LOG_GROUP,
                    "DesiredState": json!({ "LogGroupName": &name }).to_string(),
                }),
            )
            .await;

        if row.permitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a granted caller must be served, got {status} with {body:?}"
            );
            // And the create it started really provisions the group in the owning service, which
            // is what a served call means.
            let accepted = progress(&body);
            emulator.settled(&text(&accepted, "RequestToken")).await;
            assert!(
                group_is_held(&emulator, &name).await,
                "case {case:?}: the served create must provision the group"
            );
            continue;
        }

        assert_eq!(
            (status, code(&body).as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: expected the authorization refusal, got {status} with {body:?}"
        );
        let expected = not_authorized(
            &principal,
            action,
            &resource,
            row.reason.as_deref().unwrap_or_default(),
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
        assert!(
            !group_is_held(&emulator, &name).await,
            "case {case:?}: the refused create must provision nothing"
        );
    }
}

/// Every operation of this API needs the action named after IT: a caller granted one operation's
/// action is refused each of the others, and a caller granted the whole namespace is refused none.
#[tokio::test]
async fn each_operation_needs_the_action_named_after_it() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    // The eight operations the model declares (`smithy_query(query="digest")`), each with a
    // request naming nothing the account holds — what is asserted is the authorization decision,
    // which precedes every lookup.
    let calls: [(&str, Value); 8] = [
        (
            "CreateResource",
            json!({
                "TypeName": LOG_GROUP,
                "DesiredState": json!({ "LogGroupName": "cc-per-operation" }).to_string(),
            }),
        ),
        (
            "GetResource",
            json!({ "TypeName": LOG_GROUP, "Identifier": "cc-per-operation" }),
        ),
        ("ListResources", json!({ "TypeName": LOG_GROUP })),
        (
            "UpdateResource",
            json!({
                "TypeName": LOG_GROUP,
                "Identifier": "cc-per-operation",
                "PatchDocument": json!([
                    { "op": "replace", "path": "/RetentionInDays", "value": 3 }
                ])
                .to_string(),
            }),
        ),
        (
            "DeleteResource",
            json!({ "TypeName": LOG_GROUP, "Identifier": "cc-per-operation" }),
        ),
        (
            "GetResourceRequestStatus",
            json!({ "RequestToken": "00000000-0000-4000-8000-000000000000" }),
        ),
        ("ListResourceRequests", json!({})),
        (
            "CancelResourceRequest",
            json!({ "RequestToken": "00000000-0000-4000-8000-000000000000" }),
        ),
    ];

    // The one action this caller holds: a listing of resource operation requests, which is an
    // action of this API like any other and covers exactly one of the eight calls.
    let granted = "cloudformation:ListResourceRequests";
    let (narrow, principal) = caller_with(
        &emulator,
        "cc-one-action",
        Some(&one_statement("Allow", json!(granted), json!("*"))),
    )
    .await;
    let (wide, _) = caller_with(
        &emulator,
        "cc-whole-namespace",
        Some(&one_statement("Allow", json!("cloudformation:*"), json!("*"))),
    )
    .await;
    let resource = judged_resource();

    for (operation, request) in calls {
        let action = format!("cloudformation:{operation}");
        let (status, body) = emulator
            .cc_as(&narrow, operation, request.clone())
            .await;
        if action == granted {
            assert_eq!(
                status, 200,
                "case {operation:?}: the one action this caller holds must be served, got {status} \
                 with {body:?}"
            );
        } else {
            assert_eq!(
                (status, code(&body).as_str()),
                (ACCESS_DENIED_STATUS, ACCESS_DENIED),
                "case {operation:?}: an action this caller does not hold must be refused, got \
                 {status} with {body:?}"
            );
            let expected = not_authorized(
                &principal,
                &action,
                &resource,
                &nothing_allows(&action),
            );
            assert_eq!(
                message(&body),
                expected,
                "case {operation:?}: expected {expected:?}, got {body:?}"
            );
        }

        // The identical call under a grant of the whole namespace is answered by the operation
        // itself — whatever it makes of a request naming nothing, it is never the authorization
        // refusal.
        let (status, body) = emulator.cc_as(&wide, operation, request).await;
        assert_ne!(
            code(&body).as_str(),
            ACCESS_DENIED,
            "case {operation:?}: a caller granted the namespace must not be refused, got {status} \
             with {body:?}"
        );
    }
}

/// One row of the hand-over table: which role an `iam:PassRole` grant names, which role the
/// request hands over, and whether the call is served.
struct Pass {
    case: &'static str,
    /// The role ARN the caller's `iam:PassRole` statement is scoped to, or `None` for a caller
    /// holding no such statement at all.
    granted_role: Option<Roles>,
    /// The role the request names, or `None` for a request that hands none over.
    handed: Option<Roles>,
    permitted: bool,
}

/// Which of the two roles a row names: the one the request hands over, or another of the account.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Roles {
    /// The role the requests below hand to this service.
    Handed,
    /// Another role of the same account, which an `iam:PassRole` grant may name instead.
    Other,
    /// Every resource, which is how a caller is granted the pass of any role.
    Every,
}

/// A request that hands this service a role is served only where the caller holds `iam:PassRole`
/// on that very role, and the identical request is served once the grant covers it.
#[tokio::test]
async fn handing_the_service_a_role_needs_pass_role_on_that_role() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    // The role the requests hand over: one whose own policies allow the calls the type's create
    // handler makes, so the only thing a refusal can be about is the PASS.
    let handed = role_with(
        &emulator,
        "cc-handed-role",
        &one_statement("Allow", json!("logs:*"), json!("*")),
    )
    .await;
    let other = role_with(
        &emulator,
        "cc-other-role",
        &one_statement("Allow", json!("logs:*"), json!("*")),
    )
    .await;
    let arn_of = |which: Roles| match which {
        Roles::Handed => handed.clone(),
        Roles::Other => other.clone(),
        Roles::Every => "*".to_string(),
    };
    let rows = [
        Pass {
            case: "a caller holding no iam:PassRole at all",
            granted_role: None,
            handed: Some(Roles::Handed),
            permitted: false,
        },
        Pass {
            case: "a caller allowed the pass of another role only",
            granted_role: Some(Roles::Other),
            handed: Some(Roles::Handed),
            permitted: false,
        },
        Pass {
            case: "a caller allowed the pass of exactly the role it hands over",
            granted_role: Some(Roles::Handed),
            handed: Some(Roles::Handed),
            permitted: true,
        },
        Pass {
            case: "a caller allowed the pass of every role",
            granted_role: Some(Roles::Every),
            handed: Some(Roles::Handed),
            permitted: true,
        },
        Pass {
            case: "a caller holding no iam:PassRole, handing no role over",
            granted_role: None,
            handed: None,
            permitted: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // Every row's caller may make the call itself, so the decision under test is the pass and
        // nothing else.
        let mut statements = vec![json!({
            "Effect": "Allow",
            "Action": "cloudformation:*",
            "Resource": "*",
        })];
        if let Some(granted) = row.granted_role {
            statements.push(json!({
                "Effect": "Allow",
                "Action": PASS_ROLE,
                "Resource": arn_of(granted),
            }));
        }
        let policy = json!({ "Version": POLICY_VERSION, "Statement": statements });
        let (access_key_id, principal) = caller_with(
            &emulator,
            &format!("cc-passer-{index}"),
            Some(&policy),
        )
        .await;

        let name = format!("cc-passed-group-{index}");
        let mut request = json!({
            "TypeName": LOG_GROUP,
            "DesiredState": json!({ "LogGroupName": &name }).to_string(),
        });
        if let Some(which) = row.handed {
            request["RoleArn"] = json!(arn_of(which));
        }
        let (status, body) = emulator
            .cc_as(&access_key_id, "CreateResource", request)
            .await;

        if row.permitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the pass is permitted, so the call must be served, got {status} \
                 with {body:?}"
            );
            let accepted = progress(&body);
            emulator.settled(&text(&accepted, "RequestToken")).await;
            assert!(
                group_is_held(&emulator, &name).await,
                "case {case:?}: the served create must provision the group"
            );
            continue;
        }

        assert_eq!(
            (status, code(&body).as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: expected the authorization refusal, got {status} with {body:?}"
        );
        let expected = not_authorized(
            &principal,
            PASS_ROLE,
            &handed,
            &nothing_allows(PASS_ROLE),
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
        assert!(
            !group_is_held(&emulator, &name).await,
            "case {case:?}: the refused create must provision nothing"
        );
    }
}

/// The caller this decision does not bound is served: the account's own published credential,
/// which the IAM store holds no policies for — which is also what every in-process call another
/// emulated service makes presents.
#[tokio::test]
async fn the_accounts_own_credential_is_not_bounded_by_a_document() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    let name = "cc-ambient-group";
    let identifier = emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": name }))
        .await;
    assert_eq!(
        identifier, name,
        "case \"the account's own credential\": expected the group's own name as its identifier, \
         got {identifier:?}"
    );
    assert!(
        group_is_held(&emulator, name).await,
        "case \"the account's own credential\": the create must provision the group"
    );
}
