// SPDX-License-Identifier: CC0-1.0

//! The PRECONDITION every cross-service suite that creates a function states: the execution
//! role it names, provisioned through IAM's own `CreateRole` on the shared engine.
//!
//! What this file still holds is [`given_execution_role`] and nothing else. Eight suites of
//! this directory create a function that then ACTS under its execution role and call it, so
//! the provisioning lives in one place rather than in a copy each.
//!
//! The RULE it used to assert here — an operation that STORES the execution role a function
//! runs as resolves that role against this account's IAM records and refuses the write with
//! `InvalidParameterValueException` (HTTP 400), persisting nothing, exactly when IAM answered
//! that a role it HOLDS does not let `lambda.amazonaws.com` perform `sts:AssumeRole` on it,
//! while an ARN IAM answers nothing of the kind about (another account's role, a name this
//! account's IAM holds no role under) is served — is pinned by the OWNING crate's own suites,
//! which mount IAM beside Lambda on one engine exactly as `core/router/src/lib.rs` mounts
//! them and drive each table on BOTH write paths:
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/execution_role_provisioned_out_of_band.rs`
//! (where the role sits in IAM's namespace, which characters its name holds, which partition
//! and whose account the ARN names, a held role that admits this service and one that
//! withholds it), `.../execution_role_name_resolution.rs`, `.../execution_role_arn_path.rs`,
//! `.../execution_role_refusal_envelope.rs`, `.../execution_role_becomes_assumable.rs`,
//! `.../create_function_precondition_order.rs` and `.../invoke_execution_role_withdrawal.rs`.
//! So nothing this file asserted is unasserted now.
//!
//! Its tests are retired rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and its compiled code has to stay inside the
//! link budget: a second driving of a rule the owning crate pins over a wider table is the
//! first thing to go. The helper stays because other suites call it.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The percent-encoder an `application/x-www-form-urlencoded` component needs is the one
// `all/cloudfront_key_value_store_handshake.rs` already owns, shared rather than copied.
use crate::cloudfront_key_value_store_handshake::segment as form_encode;

/// The service principal a function's execution role has to admit.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// One awsQuery call to IAM, answered with the HTTP status and the XML body.
async fn iam(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// Provision, through IAM's own `CreateRole`, the EXECUTION role `role_arn` names, with a
/// trust policy that lets this service assume it.
///
/// `pub(crate)` because this is the precondition of every function create that then ACTS
/// under the role, and every cross-service suite that creates one beside a mounted IAM needs
/// it stated the same way: a role this account's IAM HOLDS is the authority on what may be
/// done under it, so a role the client never created here grants nothing. One place states it
/// rather than each suite writing its own `CreateRole`.
///
/// The ARN is taken apart into the PATH and the NAME IAM holds a role under, so a role ARN
/// carrying a path (`:role/service-role/<name>`) is created under that path. Three cases need
/// nothing done and are not failures: a value naming no role of THIS account (which IAM
/// answers nothing about, so the write is served), a role this account's IAM already holds,
/// and a router with no IAM mounted at all.
pub(crate) async fn given_execution_role(
    router: &MultiServiceRouter,
    case: &str,
    role_arn: &str,
) {
    let Some((path, name)) = role_path_and_name(role_arn) else {
        return;
    };
    let (status, created) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name),
            ("Path", path),
            (
                "AssumeRolePolicyDocument",
                &trust(
                    "Allow",
                    json!("sts:AssumeRole"),
                    json!({ "Service": LAMBDA_PRINCIPAL }),
                ),
            ),
        ],
    )
    .await;
    assert!(
        status == 200
            || created.contains("EntityAlreadyExists")
            || created.contains("UnknownService"),
        "case {case:?}: expected CreateRole {name:?} under {path:?} to answer 200, got \
         {status}: {created}"
    );
    if status != 200 {
        return;
    }
    // The role is provisioned with the grants Lambda makes UNDER it — writing the
    // invocation's log, reading an event source, every call a handler signs with the role's
    // own session — because a role this account's IAM HOLDS is the authority on what may be
    // done under it: its policy set is read, and one that allows nothing withholds every such
    // call. A suite about what a role may NOT do writes its own role and statements instead.
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": "*", "Resource": "*" }],
    })
    .to_string();
    let (status, written) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "what-this-execution-role-may-do"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutRolePolicy on {name:?} to answer 200, got {status}: \
         {written}"
    );
}

/// The PATH and the NAME an IAM role ARN of THIS account carries — the two halves IAM holds a
/// role under — or `None` when the value names no role of this account, whose IAM is the only
/// one this emulator holds roles in (`engine::emulator_account_id`).
fn role_path_and_name(role_arn: &str) -> Option<(&str, &str)> {
    let account_and_resource = role_arn.strip_prefix("arn:aws:iam::")?;
    let (account, resource) = account_and_resource.split_once(':')?;
    if account != engine::emulator_account_id() {
        return None;
    }
    let path_and_name = resource.strip_prefix("role")?;
    let last_separator = path_and_name.rfind('/')?;
    let (path, name) = path_and_name.split_at(last_separator + 1);
    (path.starts_with('/') && !name.is_empty()).then_some((path, name))
}

/// A trust policy with one statement naming `principal` under `effect` for `action`.
fn trust(effect: &str, action: Value, principal: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": principal,
            "Action": action
        }]
    })
    .to_string()
}
