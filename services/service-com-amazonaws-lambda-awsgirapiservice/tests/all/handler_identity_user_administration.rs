// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY-ADMINISTRATION surface a managed `python3.x` handler drives with the SDK its
//! runtime bundles, driven end to end over the wire: Lambda, IAM and the token service on ONE
//! engine, a function whose module-scope code builds `boto3.client("iam")`, and the verdict
//! IAM gave each of its calls.
//!
//! RULE: the SDK this runtime supplies binds the identity-administration surface over BOTH
//! kinds of principal an account's permissions hang off — a ROLE a workload assumes and a USER
//! the account holds — so a handler that provisions an identity reaches the identity service
//! and the answer it reads is that service's OWN: the entity it created, the document it
//! embedded, the policy it attached and the tags it wrote, each read back where a client reads
//! them, and the identity service's own refusal where the permissions in force withhold the
//! call.
//!
//! The first suite's rows differ along the OPERATION — the create, the read of what was
//! created, the embedded-document write read back through its own reader and the names of
//! those documents, the tag write read back through the tag listing, the managed-policy
//! attachment read back through the attachment listing, the listing of the account's users and
//! the removal of all three — so the surface proved is not one call's.
//!
//! The second suite's rows differ along the CEILING in force on the role the function runs as,
//! which is what decides a call its own documents grant: no ceiling at all, and a ceiling that
//! admits every action of every service EXCEPT the identity service's. Both rows make the same
//! call with the same grant, so the only thing that moves between them is the boundary — and
//! the refused row leaves the account holding no such user.
//!
//! The suites RUN handlers, so they take this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{allow, element, given_role, iam, logs_only};
use crate::event_source_mappings::{await_function_active, call, router_on};
// The one .zip writer this crate's suites package a handler with, exported by the suite that
// first needed it rather than copied here.
use crate::node_invoke_run::package;

/// Where `CreateFunction` is bound, and the prefix every function request below is built on.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The module and attribute every package below carries its handler as.
const HANDLER: &str = "index.handler";

/// The runtime every function below runs under.
const RUNTIME: &str = "python3.12";

/// The code and status IAM refuses an unauthorized request with (its `AccessDenied`,
/// HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";
/// See [`ACCESS_DENIED`].
const ACCESS_DENIED_STATUS: u64 = 403;

/// The identity-service actions the handler below is granted, which is the surface the first
/// suite drives: everything it takes to provision an identity for a workload and to take it
/// away again.
const ADMINISTRATION_ACTIONS: &[&str] = &[
    "CreateUser",
    "GetUser",
    "ListUsers",
    "PutUserPolicy",
    "GetUserPolicy",
    "ListUserPolicies",
    "DeleteUserPolicy",
    "AttachUserPolicy",
    "ListAttachedUserPolicies",
    "DetachUserPolicy",
    "TagUser",
    "ListUserTags",
    "DeleteUser",
];

/// The managed policy AWS publishes that the attachment row attaches, named by ARN so the
/// document in force is the one IAM resolves for it.
const PUBLISHED_POLICY: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";

/// The ceiling the second suite's refused row puts on its role: the AWS-managed policy that
/// admits every action of every service except the identity service's, which is why a role
/// whose own documents grant `iam:CreateUser` still cannot create a user under it.
const POWER_USER_BOUNDARY: &str = "arn:aws:iam::aws:policy/PowerUserAccess";

/// The name of the one document the first suite's handler embeds in the user it created.
const EMBEDDED_POLICY: &str = "workload-reads";

/// Lambda, IAM and the token service over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them: the handler's own SDK call is dispatched back into this same router, so the
/// user it creates is the record IAM holds and the session it is signed as is the one the
/// token service minted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The handler every function below runs: it imports the SDK at MODULE scope, builds its
/// identity-service client there, and makes the ONE administration call the event names —
/// reporting what IAM answered, the refusal it answered instead, or the call this runtime's
/// SDK did not make.
fn handler_source() -> String {
    r#"
import boto3
from botocore.exceptions import ClientError

IAM = boto3.client("iam")


def _refused(error):
    return {
        "refused": {
            "code": error.response["Error"]["Code"],
            "message": error.response["Error"]["Message"],
            "status": error.response["ResponseMetadata"]["HTTPStatusCode"],
        }
    }


def _made(event):
    action = event["action"]
    user = event["user"]
    if action == "CreateUser":
        return {"created": IAM.create_user(UserName=user)["User"]["Arn"]}
    if action == "GetUser":
        return {"user": IAM.get_user(UserName=user)["User"]["Arn"]}
    if action == "PutUserPolicy":
        IAM.put_user_policy(
            UserName=user,
            PolicyName=event["policy"],
            PolicyDocument=event["document"],
        )
        read = IAM.get_user_policy(UserName=user, PolicyName=event["policy"])
        listed = IAM.list_user_policies(UserName=user)
        return {
            "document": read["PolicyDocument"],
            "embedded": sorted(listed["PolicyNames"]),
        }
    if action == "TagUser":
        IAM.tag_user(UserName=user, Tags=[{"Key": event["key"], "Value": event["value"]}])
        listed = IAM.list_user_tags(UserName=user)
        return {"tags": sorted([t["Key"], t["Value"]] for t in listed["Tags"])}
    if action == "AttachUserPolicy":
        IAM.attach_user_policy(UserName=user, PolicyArn=event["policy_arn"])
        listed = IAM.list_attached_user_policies(UserName=user)
        return {"attached": sorted(p["PolicyArn"] for p in listed["AttachedPolicies"])}
    if action == "ListUsers":
        return {"users": sorted(u["UserName"] for u in IAM.list_users()["Users"])}
    if action == "DeleteUser":
        IAM.delete_user_policy(UserName=user, PolicyName=event["policy"])
        IAM.detach_user_policy(UserName=user, PolicyArn=event["policy_arn"])
        IAM.delete_user(UserName=user)
        return {"remaining": sorted(u["UserName"] for u in IAM.list_users()["Users"])}
    return {"unbound": action}


def handler(event, context):
    answered = {}
    try:
        answered.update(_made(event))
    except ClientError as error:
        answered.update(_refused(error))
    except Exception as error:
        answered["not_made"] = str(error)
    return answered
"#
    .to_string()
}

/// Create the function `name`, running the handler above as `role_arn`.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str, role_arn: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 30,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&[("index.py", &handler_source())])),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        created.status,
        created.text()
    );
}

/// Invoke `name` with `event`, answering what the handler reported — asserting on the way that
/// the run reported no function error, which is what a runtime whose SDK could not be imported
/// reports instead of a result.
async fn invoked(router: &MultiServiceRouter, case: &str, name: &str, event: &Value) -> Value {
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        event,
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    let payload = answered.json();
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {case:?}: expected the handler's own result, got a function error with {payload}"
    );
    payload
}

/// The ARN a user of `name` carries at the default path, which is the resource a statement
/// about that user names.
fn user_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:user/{name}", engine::emulator_account_id())
}

/// The assumed-role session a call made by an invocation of `function` running as `role`
/// speaks for: the session is named for the FUNCTION, and it is the principal IAM's refusal
/// names.
fn session(role: &str, function: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role}/{function}",
        engine::emulator_account_id()
    )
}

/// The statements the first suite's role carries: every administration action, plus the log
/// writes every execution role carries.
fn administration_statements() -> Value {
    json!([allow("iam", ADMINISTRATION_ACTIONS, "*"), logs_only()])
}

/// The document the first suite's handler embeds in the user it created.
fn embedded_document() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [allow("s3", &["GetObject"], "arn:aws:s3:::workload/*")],
    })
    .to_string()
}

/// The role the first suite's function runs as, and the function's own name.
const ADMINISTRATOR: &str = "handler-user-administrator";

/// The user that suite's handler provisions.
const PROVISIONED: &str = "handler-provisioned-workload";

/// One row of the first suite: the call the handler makes, and what the answer must carry.
struct Administered {
    case: &'static str,
    /// The event naming the call.
    event: fn() -> Value,
    /// What the answer must carry.
    expected: fn() -> Value,
}

/// The rows, in the order one identity is provisioned and taken away again.
fn administered() -> Vec<Administered> {
    vec![
        Administered {
            case: "the create of the identity itself",
            event: || json!({ "action": "CreateUser", "user": PROVISIONED }),
            expected: || json!({ "created": user_arn(PROVISIONED) }),
        },
        Administered {
            case: "a read of what the create made",
            event: || json!({ "action": "GetUser", "user": PROVISIONED }),
            expected: || json!({ "user": user_arn(PROVISIONED) }),
        },
        Administered {
            case: "a document embedded in it, read back through its own reader",
            event: || {
                json!({
                    "action": "PutUserPolicy",
                    "user": PROVISIONED,
                    "policy": EMBEDDED_POLICY,
                    "document": embedded_document(),
                })
            },
            expected: || json!({ "embedded": [EMBEDDED_POLICY] }),
        },
        Administered {
            case: "a tag written on it, read back through the tag listing",
            event: || {
                json!({
                    "action": "TagUser",
                    "user": PROVISIONED,
                    "key": "owner",
                    "value": "platform",
                })
            },
            expected: || json!({ "tags": [["owner", "platform"]] }),
        },
        Administered {
            case: "a published policy attached to it, read back through the attachment listing",
            event: || {
                json!({
                    "action": "AttachUserPolicy",
                    "user": PROVISIONED,
                    "policy_arn": PUBLISHED_POLICY,
                })
            },
            expected: || json!({ "attached": [PUBLISHED_POLICY] }),
        },
        Administered {
            case: "a listing of the account's users",
            event: || json!({ "action": "ListUsers", "user": PROVISIONED }),
            expected: || json!({ "users": held_user_names() }),
        },
        Administered {
            case: "the identity taken away again, with everything it carried",
            event: || {
                json!({
                    "action": "DeleteUser",
                    "user": PROVISIONED,
                    "policy": EMBEDDED_POLICY,
                    "policy_arn": PUBLISHED_POLICY,
                })
            },
            expected: || json!({ "remaining": [ambient_user_name()] }),
        },
    ]
}

/// The user the account holds from the moment it exists: the IAM user the emulator's own
/// long-term access key belongs to, which every listing of the account's users reports beside
/// whatever a caller created.
fn ambient_user_name() -> String {
    service_common::caller_principal::AMBIENT_USER_NAME.to_string()
}

/// The user names the account holds once the handler's create has run, sorted the way the
/// handler sorts the names it read.
fn held_user_names() -> Vec<String> {
    let mut names = vec![ambient_user_name(), PROVISIONED.to_string()];
    names.sort();
    names
}

/// A handler administers an identity through the SDK its runtime bundles: every call of the
/// identity-administration surface reaches the identity service, and what the handler reads
/// back is the record that service holds.
#[tokio::test]
async fn a_handler_provisions_an_identity_through_the_bundled_sdk() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "the identity-administration surface a handler drives";
    let router = emulator();

    let own = given_role(
        &router,
        case,
        ADMINISTRATOR,
        Some(administration_statements()),
    )
    .await;
    given_function(&router, case, ADMINISTRATOR, &own).await;
    await_function_active(&router, case, ADMINISTRATOR).await;

    for row in administered() {
        let reported = invoked(&router, row.case, ADMINISTRATOR, &(row.event)()).await;
        let expected = (row.expected)();
        let expected = expected
            .as_object()
            .expect("every row's expectation is a document");
        for (member, value) in expected {
            assert_eq!(
                &reported[member.as_str()],
                value,
                "case {:?}: expected {member} to be {value}, got {reported}",
                row.case
            );
        }
        // The create is read back where a CLIENT reads it, through the identity service's own
        // API: a run that reported an ARN and created nothing fails here.
        if row.case == "the create of the identity itself" {
            let (status, read) = iam(&router, "GetUser", &[("UserName", PROVISIONED)]).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected IAM to hold the user the handler created, got {status}: \
                 {read}",
                row.case
            );
            assert_eq!(
                element(&read, "Arn"),
                user_arn(PROVISIONED),
                "case {:?}: expected IAM's own record of the created user, got {read}",
                row.case
            );
        }
        // ...and so is the document the handler embedded: what it read back has to be the
        // identity service's OWN answer for that policy, which is what a client reads there
        // (IAM reports a stored document in the encoding its own answer carries, so the
        // comparison is against that answer rather than against the text written out here).
        if row.case == "a document embedded in it, read back through its own reader" {
            let (status, read) = iam(
                &router,
                "GetUserPolicy",
                &[("UserName", PROVISIONED), ("PolicyName", EMBEDDED_POLICY)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected IAM to hold the document the handler embedded, got \
                 {status}: {read}",
                row.case
            );
            assert_eq!(
                reported["document"].as_str(),
                Some(element(&read, "PolicyDocument").as_str()),
                "case {:?}: expected the identity service's own answer for the document, got \
                 {reported}",
                row.case
            );
        }
    }

    // ...and the removal is read back the same way: the account holds no such user afterwards,
    // which is what the identity service answers for a name it holds nothing under.
    let (status, read) = iam(&router, "GetUser", &[("UserName", PROVISIONED)]).await;
    assert_ne!(
        status, 200,
        "case {case:?}: expected IAM to hold no user after the handler deleted it, got \
         {status}: {read}"
    );
    assert!(
        read.contains("NoSuchEntity"),
        "case {case:?}: expected the identity service's own not-found, got {status}: {read}"
    );
}

/// One row of the second suite: the ceiling in force on the role the function runs as, and
/// whether the create it is granted is served under that ceiling.
struct Capped {
    case: &'static str,
    /// The role and the function of this row, which is also the session the call is signed as.
    name: &'static str,
    /// The user this row's handler asks for.
    user: &'static str,
    /// The managed policy in force as the role's permissions boundary, and `None` for a role
    /// carrying no ceiling at all.
    boundary: Option<&'static str>,
    /// The clause IAM's refusal closes on, or `None` where the create must be served.
    refusal: Option<&'static str>,
}

/// The rows: the two positions a ceiling can put one granted create in.
fn capped() -> Vec<Capped> {
    vec![
        Capped {
            case: "a role carrying no ceiling at all",
            name: "handler-user-unbounded",
            user: "handler-user-unbounded-made",
            boundary: None,
            refusal: None,
        },
        Capped {
            case: "a ceiling admitting every action but the identity service's",
            name: "handler-user-bounded",
            user: "handler-user-bounded-made",
            boundary: Some(POWER_USER_BOUNDARY),
            refusal: Some("because no permissions boundary allows the iam:CreateUser action"),
        },
    ]
}

/// A create the role's own documents grant is still decided by the CEILING in force on that
/// role: a boundary that admits no identity-service action refuses it, in the identity
/// service's own sentence, and the account holds no such user afterwards.
#[tokio::test]
async fn the_ceiling_in_force_on_the_execution_role_decides_a_granted_create() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let router = emulator();
    let rows = capped();

    for row in &rows {
        let own = given_role(
            &router,
            row.case,
            row.name,
            Some(administration_statements()),
        )
        .await;
        if let Some(boundary) = row.boundary {
            let (status, answered) = iam(
                &router,
                "PutRolePermissionsBoundary",
                &[("RoleName", row.name), ("PermissionsBoundary", boundary)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected the boundary {boundary} to be set, got {status}: {answered}",
                row.case
            );
        }
        given_function(&router, row.case, row.name, &own).await;
    }
    // Every function first, so the provisioning spans the clock owes run down together rather
    // than one after another.
    for row in &rows {
        await_function_active(&router, row.case, row.name).await;
    }

    for row in &rows {
        let reported = invoked(
            &router,
            row.case,
            row.name,
            &json!({ "action": "CreateUser", "user": row.user }),
        )
        .await;
        match row.refusal {
            None => assert_eq!(
                reported["created"].as_str(),
                Some(user_arn(row.user).as_str()),
                "case {:?}: expected the granted create to answer the user's own ARN, got \
                 {reported}",
                row.case
            ),
            Some(reason) => {
                let refused = &reported["refused"];
                assert_eq!(
                    (refused["code"].as_str(), refused["status"].as_u64()),
                    (Some(ACCESS_DENIED), Some(ACCESS_DENIED_STATUS)),
                    "case {:?}: expected the identity service's own AccessDenied, got {reported}",
                    row.case
                );
                let message = refused["message"].as_str().unwrap_or_default();
                let opening = format!(
                    "User: {} is not authorized to perform: iam:CreateUser on resource: {}",
                    session(row.name, row.name),
                    user_arn(row.user)
                );
                assert!(
                    message.starts_with(&opening) && message.contains(reason),
                    "case {:?}: expected a refusal opening {opening:?} and naming {reason:?}, \
                     got {message:?}",
                    row.case
                );
            }
        }
        // Whatever the verdict, it is backed by the identity service's own records: the served
        // create left a user there and the refused one left none.
        let (status, read) = iam(&router, "GetUser", &[("UserName", row.user)]).await;
        let held = status == 200;
        assert_eq!(
            held,
            row.refusal.is_none(),
            "case {:?}: expected IAM to hold the user={}, got {status}: {read}",
            row.case,
            row.refusal.is_none()
        );
    }
}
