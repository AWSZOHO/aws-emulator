// SPDX-License-Identifier: CC0-1.0

//! What an `AssumeRole` this service will not perform SAYS: the refusal sentence, closed by the
//! pointer at the DETAIL of the decision that refused it.
//!
//! RULE: an assume refused on the policies in force — the documents in force on the caller and
//! the trust policy of the role the request named — is a DECISION, and the refusal states it
//! twice: once in the sentence naming the principal, the action and the role, and once in the
//! pointer at the record of that decision, which names an authorization id minted for that one
//! refused request. The clause names that id twice, in the console address of the detail and
//! again after the API to read it from, and the SAME id in both: "supported services include an
//! authorization ID in the access denied error message. Pass that ID to this operation to
//! retrieve the details" (`GetRequestAuthorizationDetails`), so the id is how a caller gets from
//! a refusal to WHICH document withheld the call.
//!
//! The rows differ along what the rule generalises over: WHICH role the assume was refused on —
//! a service-linked role, whose trust admits only the service it is linked to; a role of the
//! account whose trust admits another principal; a role trusting the caller for another action
//! only; and a role ARN the account holds nothing for, which is refused alike because this
//! service does not disclose non-existence — and WHICH credential the refused request was signed
//! with, an IAM user's own long-term key or a session of a role.
//!
//! IAM is mounted beside this service on one shared engine, as the router mounts them: every
//! role, its trust policy and its document are written through IAM's own operations, so each
//! decision reads what those calls stored.

use super::sts_sessions::{
    authorization_id, call, denial_pointing_at_its_detail, element, emulator_account,
    emulator_with_iam, member, query, LONG_TERM_KEY,
};

/// IAM's awsQuery API version and signing name, for the setup calls.
const IAM_API_VERSION: &str = "2010-05-08";
const IAM_SIGNING_NAME: &str = "iam";

/// The access key id the setup calls are made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORDETAILS1";

/// The service the service-linked role of one row is linked to, and the suffix its name
/// carries: a custom suffix "is combined with the service-provided prefix to form the complete
/// role name" (`CreateServiceLinkedRoleRequest$CustomSuffix`).
const LINKED_SERVICE: &str = "autoscaling.amazonaws.com";
const LINKED_SUFFIX: &str = "emulatorprobe";

/// The role the chained rows assume FROM, and the session name they assume it under.
const CALLER_ROLE: &str = "AssumeDetailCaller";
const CALLER_SESSION: &str = "detail-probe";

/// One IAM awsQuery call as the account, which must succeed.
async fn iam_fixture(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let (status, body) = query(
        router,
        ACCOUNT_KEY,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        action,
        params,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture {action} must succeed, got {status}: {body}"
    );
    body
}

/// A trust policy admitting `principal` to perform `actions` on the role it is attached to.
fn trust(principal: &str, actions: &[&str]) -> String {
    let actions = actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{principal}"}},"Action":[{actions}]}}]}}"#
    )
}

/// One `AssumeRole` of `role_arn`, signed with `access_key_id`.
async fn assume(
    router: &smithy_server_runtime::MultiServiceRouter,
    access_key_id: &str,
    role_arn: &str,
    session_name: &str,
) -> (u16, String) {
    call(
        router,
        access_key_id,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", session_name.to_string()),
        ],
    )
    .await
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_refused_assume_points_at_the_detail_of_the_decision_that_refused_it() {
    let (router, _engine) = emulator_with_iam();
    let case = "the roles an assume of this account is refused on";
    let account = emulator_account();

    // The service-linked role, whose trust admits only the service it is linked to.
    let created = iam_fixture(
        &router,
        case,
        "CreateServiceLinkedRole",
        &[
            ("AWSServiceName", LINKED_SERVICE.to_string()),
            ("CustomSuffix", LINKED_SUFFIX.to_string()),
        ],
    )
    .await;
    let service_linked_arn = member(case, &created, "Arn");

    // A user of the account, so the row whose role trusts ANOTHER principal names one the
    // account holds.
    iam_fixture(
        &router,
        case,
        "CreateUser",
        &[("UserName", "somebody-else".to_string())],
    )
    .await;

    // (the role's name, its trust policy) — the held roles the rows are refused on.
    let held = [
        (
            "AssumeDetailStranger",
            trust(
                &format!("arn:aws:iam::{account}:user/somebody-else"),
                &["sts:AssumeRole"],
            ),
        ),
        (
            "AssumeDetailOtherAction",
            trust(&format!("arn:aws:iam::{account}:root"), &["sts:TagSession"]),
        ),
    ];
    let mut target_arns = Vec::new();
    for (role_name, document) in &held {
        let created = iam_fixture(
            &router,
            case,
            "CreateRole",
            &[
                ("RoleName", (*role_name).to_string()),
                ("AssumeRolePolicyDocument", document.clone()),
            ],
        )
        .await;
        target_arns.push(member(case, &created, "Arn"));
    }

    // The CALLER of the chained rows: a role this account's own principals may assume, holding
    // an identity-based grant of `sts:AssumeRole` on everything — so no row's refusal is its own
    // documents' doing.
    let created = iam_fixture(
        &router,
        case,
        "CreateRole",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust(&format!("arn:aws:iam::{account}:root"), &["sts:AssumeRole"]),
            ),
        ],
    )
    .await;
    let caller_role_arn = member(case, &created, "Arn");
    iam_fixture(
        &router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            ("PolicyName", "may-assume".to_string()),
            (
                "PolicyDocument",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeRole","Resource":"*"}]}"#
                    .to_string(),
            ),
        ],
    )
    .await;

    let (status, body) = assume(&router, LONG_TERM_KEY, &caller_role_arn, CALLER_SESSION).await;
    assert_eq!(
        status, 200,
        "case {case:?}: assuming the caller role must succeed, got {status}: {body}"
    );
    let session_key = member(case, &body, "AccessKeyId");
    let session_arn = member(case, &body, "Arn");

    // The caller every row's refused assume is signed as: the IAM user the account's own key
    // speaks for, and the session of the role above.
    let (status, identity) = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let user_arn = member(case, &identity, "Arn");

    // (case, the signing credential, the principal the refusal names, the ARN the assume names)
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a role session assuming a service-linked role, whose trust admits only its service",
            session_key.as_str(),
            session_arn.as_str(),
            service_linked_arn.clone(),
        ),
        (
            "a role session assuming a role whose trust admits another principal",
            session_key.as_str(),
            session_arn.as_str(),
            target_arns[0].clone(),
        ),
        (
            "a role session assuming a role that trusts it for another action only",
            session_key.as_str(),
            session_arn.as_str(),
            target_arns[1].clone(),
        ),
        (
            "a role session assuming an ARN the account holds nothing for",
            session_key.as_str(),
            session_arn.as_str(),
            format!("arn:aws:iam::{account}:role/AssumeDetailAbsent"),
        ),
        (
            "a long-term key assuming the service-linked role",
            LONG_TERM_KEY,
            user_arn.as_str(),
            service_linked_arn,
        ),
        (
            "a long-term key assuming a role whose trust admits another principal",
            LONG_TERM_KEY,
            user_arn.as_str(),
            target_arns[0].clone(),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, signing_key, principal, target_arn) in rows {
        let (status, body) = assume(&router, signing_key, &target_arn, "chained").await;
        assert_eq!(
            status, 403,
            "case {case:?}: the assume must be refused, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {case:?}: expected the AccessDenied code, got {body}"
        );
        let message = member(case, &body, "Message");
        assert_eq!(
            message,
            denial_pointing_at_its_detail(
                &format!(
                    "User: {principal} is not authorized to perform: sts:AssumeRole on resource: \
                     {target_arn}"
                ),
                &message,
            ),
            "case {case:?}: expected the refusal to name the principal, the action and the role, \
             and to close with the pointer at the detail of its decision, got {message:?}"
        );
        assert!(
            element(&body, "AccessKeyId").is_none(),
            "case {case:?}: a refused assume must mint nothing, got {body}"
        );
        let id = authorization_id(&message)
            .unwrap_or_else(|| panic!("case {case:?}: no authorization id in {message:?}"));
        minted.push(id);
    }

    // Each refused request is pointed at a record of its own: the id names THAT decision, so no
    // two refusals share one.
    let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "expected every refusal to mint its own authorization id, got {minted:?}"
    );
}
