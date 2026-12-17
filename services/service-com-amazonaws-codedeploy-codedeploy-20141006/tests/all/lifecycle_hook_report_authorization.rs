// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a caller report the result of a deployment's LIFECYCLE EVENT HOOK.
//!
//! A validation function reports that result through
//! `PutLifecycleEventHookExecutionStatus`, signed with the credentials of the role it runs
//! as, and AWS decides such a call at the IAM layer: the identity-based policies in force
//! on the calling principal either allow `codedeploy:PutLifecycleEventHookExecutionStatus`
//! on the deployment group the deployment belongs to, or the call is refused
//! `AccessDeniedException` with IAM's own sentence and changes nothing — the lifecycle
//! event keeps waiting for a result and the deployment does not advance.
//!
//! Nothing here plants a policy: the identity, its access key and the documents in force on
//! it are created through IAM's own front door, beside CodeDeploy on one engine, so the
//! decision is made from the very records `iam:CreateUser`, `iam:CreateAccessKey` and
//! `iam:PutUserPolicy` wrote.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    deployment_id_on_free_group, error_code, s3_revision, seeded_group, xml_field, Emulator,
    DEFAULT_REGION,
};

/// The IAM action this operation performs: this service's `arnNamespace`
/// (`smithy_query(query="service_info")`: `codedeploy`) and the operation's own name.
const REPORT_ACTION: &str = "codedeploy:PutLifecycleEventHookExecutionStatus";

/// How many fresh deployments a case gives the report it expects to be SERVED, in case the
/// emulator's own deployment-completion clock settles one before the report lands: such a
/// report is refused as already completed, which is a different rule and is pinned by its
/// own suite, so the case starts over on a new deployment instead of asserting anything
/// about wall-clock timing.
const SERVED_ATTEMPTS: usize = 5;

/// One IAM identity of the account, with the documents in force on it, created through
/// IAM's own front door: the access key id a request presents to speak for it.
async fn given_identity(emulator: &Emulator, case: &str, user: &str, document: Option<&str>) -> String {
    let (status, created) = emulator.iam_query("CreateUser", &[("UserName", user)]).await;
    assert_eq!(
        status, 200,
        "setup {case:?}: CreateUser {user} must succeed, got {status} with {created}"
    );
    if let Some(document) = document {
        put_policy(emulator, case, user, document).await;
    }
    let (status, key) = emulator
        .iam_query("CreateAccessKey", &[("UserName", user)])
        .await;
    assert_eq!(
        status, 200,
        "setup {case:?}: CreateAccessKey for {user} must succeed, got {status} with {key}"
    );
    xml_field(&key, "AccessKeyId")
        .unwrap_or_else(|| panic!("setup {case:?}: CreateAccessKey answered no AccessKeyId: {key}"))
}

/// Put `document` on `user` as its one inline policy, through IAM's own `PutUserPolicy`.
async fn put_policy(emulator: &Emulator, case: &str, user: &str, document: &str) {
    let (status, written) = emulator
        .iam_query(
            "PutUserPolicy",
            &[
                ("UserName", user),
                ("PolicyName", "hook-report"),
                ("PolicyDocument", document),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {case:?}: PutUserPolicy for {user} must succeed, got {status} with {written}"
    );
}

/// A policy document stating `effect` for `action` on `resource`.
fn statement(effect: &str, action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": effect, "Action": action, "Resource": resource}],
    })
    .to_string()
}

/// A policy document stating an `Allow` of `action` on `resource` and a `Deny` of the same.
fn allow_and_deny(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": action, "Resource": resource},
            {"Effect": "Deny", "Action": action, "Resource": resource},
        ],
    })
    .to_string()
}

/// The ARN of a deployment group of this account, the resource a report is judged against:
/// `arn:<partition>:codedeploy:<region>:<account>:deploymentgroup:<app>/<group>`, the form
/// the CodeDeploy User Guide gives for one.
fn group_arn(application: &str, group: &str) -> String {
    format!(
        "arn:aws:codedeploy:{DEFAULT_REGION}:{}:deploymentgroup:{application}/{group}",
        engine::emulator_account_id()
    )
}

/// The ARN of the IAM user `user` of this account.
fn user_arn(user: &str) -> String {
    format!("arn:aws:iam::{}:user/{user}", engine::emulator_account_id())
}

/// The clause IAM's refusal names when nothing in force allows the action.
fn no_policy_allows() -> String {
    format!("because no identity-based policy allows the {REPORT_ACTION} action")
}

/// The clause IAM's refusal names when a statement about the request explicitly denied it.
const EXPLICIT_DENY_CLAUSE: &str = "with an explicit deny in an identity-based policy";

/// Assert that `message` is IAM's refusal of `action` on `resource` for `principal`, with
/// `reason` as the rule that refused and the pointer at the authorization detail of that
/// decision closing it.
///
/// The authorization id is minted per refused request, so it is read OUT of the message and
/// the whole sentence is then rebuilt around it: the fixed text, the principal, the action,
/// the resource and the console the detail can be read at are all compared, and only the id
/// itself is taken from the answer.
fn assert_iam_refusal(case: &str, message: &str, principal: &str, resource: &str, reason: &str) {
    let sentence = format!(
        "User: {principal} is not authorized to perform: {REPORT_ACTION} on resource: \
         {resource} {reason}"
    );
    let authorization_id = message
        .rsplit("authorization id: ")
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        !authorization_id.is_empty()
            && authorization_id
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: expected the refusal to hand out an authorization id, got {message:?}"
    );
    let expected = format!(
        "{sentence}. Go to https://{DEFAULT_REGION}.console.aws.amazon.com/iam/home?region=\
         {DEFAULT_REGION}#/authorization-details/{authorization_id} for complete details, or \
         call the GetRequestAuthorizationDetails API with the following authorization id: \
         {authorization_id}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected IAM's wording, got {message:?}"
    );
}

/// Create an application and a deployment group on the Lambda compute platform, answering
/// the group's name.
async fn given_group(emulator: &Emulator, application: &str) -> String {
    seeded_group(emulator, application, "Lambda").await
}

/// Create one deployment of `group`, waiting out a group that is still running one,
/// answering the minted deployment id.
async fn given_deployment(emulator: &Emulator, application: &str, group: &str) -> String {
    deployment_id_on_free_group(
        emulator,
        json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": s3_revision("my-bucket", "app.zip"),
        }),
    )
    .await
}

/// Report `status` for hook execution `execution_id` of `deployment_id`, as the caller
/// `access_key_id` speaks for — or as the account's own published credential when it is
/// `None`.
async fn report(
    emulator: &Emulator,
    access_key_id: Option<&str>,
    deployment_id: &str,
    execution_id: &str,
    status: &str,
) -> (u16, Value) {
    let body = json!({
        "deploymentId": deployment_id,
        "lifecycleEventHookExecutionId": execution_id,
        "status": status,
    });
    match access_key_id {
        Some(access_key_id) => {
            emulator
                .call_as(access_key_id, "PutLifecycleEventHookExecutionStatus", body)
                .await
        }
        None => {
            emulator
                .call("PutLifecycleEventHookExecutionStatus", body)
                .await
        }
    }
}

/// RULE: a report of a hook result is performed only if the identity-based policies in
/// force on the CALLING PRINCIPAL allow `codedeploy:PutLifecycleEventHookExecutionStatus`
/// on the deployment group the addressed deployment belongs to; every other call is refused
/// `AccessDeniedException` (HTTP 400) with IAM's own sentence, naming the principal, the
/// action, that group's ARN and the rule that refused.
#[tokio::test]
async fn a_hook_report_needs_the_action_on_the_deployments_group() {
    let application = "hook-authorized";
    let group = format!("{application}-dg");
    let resource = group_arn(application, &group);
    let elsewhere = group_arn(application, "another-group");

    // Rows differ along WHAT the documents in force state about the call: nothing at all,
    // a grant of this very action on this very group, a grant of it on another group of
    // the same application, a grant of another action of this service, a grant reached
    // through wildcards, a grant of every action on everything, and an explicit deny
    // beside a grant. The last column is the rule the refusal names, or `None` for a call
    // the documents allow.
    let rows: Vec<(&str, Option<String>, Option<String>)> = vec![
        ("no policy at all", None, Some(no_policy_allows())),
        (
            "the action on the group",
            Some(statement("Allow", REPORT_ACTION, &resource)),
            None,
        ),
        (
            "the action on another group",
            Some(statement("Allow", REPORT_ACTION, &elsewhere)),
            Some(no_policy_allows()),
        ),
        (
            "another action of this service",
            Some(statement("Allow", "codedeploy:GetDeployment", &resource)),
            Some(no_policy_allows()),
        ),
        (
            "every action of this service on every resource",
            Some(statement("Allow", "codedeploy:*", "*")),
            None,
        ),
        (
            "the action through a wildcard on the group",
            Some(statement("Allow", "codedeploy:PutLifecycleEvent*", &resource)),
            None,
        ),
        (
            "an explicit deny beside the grant",
            Some(allow_and_deny(REPORT_ACTION, &resource)),
            Some(EXPLICIT_DENY_CLAUSE.to_string()),
        ),
    ];

    for (case, document, refused_by) in &rows {
        let emulator = Emulator::with_iam();
        let user = "hook-reporter";
        let access_key_id =
            given_identity(&emulator, case, user, document.as_deref()).await;
        let created = given_group(&emulator, application).await;
        assert_eq!(
            created, group,
            "setup {case:?}: expected the group the resource ARN names, got {created}"
        );

        let mut served = None;
        for attempt in 0..SERVED_ATTEMPTS {
            let deployment_id = given_deployment(&emulator, application, &group).await;
            let (status, body) = report(
                &emulator,
                Some(&access_key_id),
                &deployment_id,
                "hook-0",
                "Succeeded",
            )
            .await;
            if let Some(reason) = refused_by {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "AccessDeniedException"),
                    "case {case:?}: expected the report to be refused, got {status} {body:?}"
                );
                assert_iam_refusal(
                    case,
                    body["Message"].as_str().unwrap_or_default(),
                    &user_arn(user),
                    &resource,
                    reason,
                );
                // A refused report wrote nothing: the hook execution it named still has no
                // result, so granting the action lets the IDENTICAL report through.
                put_policy(
                    &emulator,
                    case,
                    user,
                    &statement("Allow", REPORT_ACTION, &resource),
                )
                .await;
                let (status, body) = report(
                    &emulator,
                    Some(&access_key_id),
                    &deployment_id,
                    "hook-0",
                    "Succeeded",
                )
                .await;
                if status == 400 && error_code(&body) == "LifecycleEventAlreadyCompletedException"
                {
                    // The completion clock beat the second report; the row's refusal was
                    // already asserted, so there is nothing left for it to show.
                    served = Some(());
                    break;
                }
                assert_eq!(
                    (status, body["lifecycleEventHookExecutionId"].as_str()),
                    (200, Some("hook-0")),
                    "case {case:?}: expected the granted report to be served, got {status} \
                     {body:?}"
                );
                served = Some(());
                break;
            }
            if status == 400 && error_code(&body) == "LifecycleEventAlreadyCompletedException" {
                assert!(
                    attempt + 1 < SERVED_ATTEMPTS,
                    "case {case:?}: expected one of {SERVED_ATTEMPTS} deployments to accept the \
                     report before the completion clock settled it"
                );
                continue;
            }
            assert_eq!(
                (status, body["lifecycleEventHookExecutionId"].as_str()),
                (200, Some("hook-0")),
                "case {case:?}: expected the report to be served, got {status} {body:?}"
            );
            served = Some(());
            break;
        }
        assert!(
            served.is_some(),
            "case {case:?}: expected the case to reach a verdict"
        );
    }
}

/// RULE: a caller the account holds no identity-based policies for is not bounded by this
/// decision — the account's own published credential, which every in-process call another
/// emulated service makes presents, is served.
#[tokio::test]
async fn the_accounts_own_credential_reports_without_a_policy() {
    let emulator = Emulator::with_iam();
    let application = "hook-ambient";
    let group = given_group(&emulator, application).await;
    for attempt in 0..SERVED_ATTEMPTS {
        let deployment_id = given_deployment(&emulator, application, &group).await;
        let (status, body) = report(&emulator, None, &deployment_id, "hook-0", "Succeeded").await;
        if status == 400 && error_code(&body) == "LifecycleEventAlreadyCompletedException" {
            assert!(
                attempt + 1 < SERVED_ATTEMPTS,
                "case the account's own credential: expected one of {SERVED_ATTEMPTS} \
                 deployments to accept the report"
            );
            continue;
        }
        assert_eq!(
            (status, body["lifecycleEventHookExecutionId"].as_str()),
            (200, Some("hook-0")),
            "case the account's own credential: expected the report to be served, got {status} \
             {body:?}"
        );
        return;
    }
}
