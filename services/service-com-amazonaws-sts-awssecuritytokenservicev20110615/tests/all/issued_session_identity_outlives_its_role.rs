// SPDX-License-Identifier: CC0-1.0

//! What an ALREADY ISSUED session credential reports once the account stops holding the role it
//! was assumed from, on an emulator that VERIFIES request signatures.
//!
//! RULE: a session credential reports the identity RECORDED ON IT at the mint for as long as it
//! has not expired, so `sts:GetCallerIdentity` — which "returns details about the IAM user or
//! role whose credentials are used to call the operation" and for which "no permissions are
//! required to perform this operation" (this service's model) — answers an assumed-role session
//! with the assumed-role ARN `arn:<partition>:sts::<account>:assumed-role/<role name>/<session
//! name>` (the role named WITHOUT the path IAM holds it under) and the `UserId`
//! `<RoleId>:<session name>`, whatever the account does to that role afterwards. Deleting a role
//! revokes FUTURE assumption of it — the next `sts:AssumeRole` on its ARN is refused — and the
//! policies a call is judged on; it does not revoke the identity a credential already issued
//! speaks for, and no live lookup of the role stands between that credential and its answer. A
//! role deleted and created again under the same name is another principal behind the same ARN,
//! and the session minted for the first one still reports the FIRST role's id: what it carries
//! is its own record, not a reading of whatever the account holds at that ARN now.
//!
//! The rows differ along what the rule generalises over: the SHAPE of the session (a role at the
//! default path, a role under a nested path assumed for a raised `MaxSessionDuration`, and a
//! CHAINED session — the session of a role assumed from another session), and what became of the
//! role after the mint (nothing, deleted, deleted and created again under the same name). Each
//! row reads the identity back before that happens as well, so the identity served after it is
//! the one that already resolved.
//!
//! Both services on one shared engine and every call SIGNED through the shared in-process
//! signer: IAM holds the roles and their documents, STS mints each session, and the emulator's
//! credential store is what the signature is verified against — so a credential whose material
//! had been given up would show here as a signature failure rather than as the served identity.

use std::sync::Arc;

use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use smithy_server_runtime::MultiServiceRouter;

use super::role_deletion_withdraws_its_credentials::{iam_call, sts_call, Signer};
use super::sts_sessions::{element, emulator_account, member};

/// The code the one call that must never answer a correctly signed request carries, and the
/// class IAM answers a credential that resolves to no principal of the account with.
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";
const UNKNOWN_CREDENTIAL_CODE: &str = "InvalidClientTokenId";

/// A document allowing every IAM and STS action, so nothing a row observes is decided by a
/// missing grant.
const ALLOW_EVERYTHING: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Action":["iam:*","sts:*"],"Resource":"*"}]}"#
);

/// The inline policy name every role below carries.
const POLICY_NAME: &str = "granted";

/// What became of the role after its session was minted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aftermath {
    /// Nothing: the control that says the served identity is not an artefact of the delete.
    Kept,
    /// `iam:DeleteRole`.
    Deleted,
    /// `iam:DeleteRole`, then a role of the same name created again — another principal behind
    /// the same ARN, under a `RoleId` of its own.
    DeletedAndCreatedAgain,
}

/// One row: how the session is minted, and what the account then does to its role.
struct Row {
    case: &'static str,
    role_name: &'static str,
    path: &'static str,
    /// `MaxSessionDuration` the role is created with, and the `DurationSeconds` the mint asks
    /// for, or `None` for the service's own defaults.
    max_session_duration: Option<i32>,
    /// Set for a CHAINED session: the session is minted from a session of this other role,
    /// which is itself assumed by the account.
    chained_from: Option<(&'static str, &'static str)>,
    session_name: &'static str,
    aftermath: Aftermath,
}

/// Create one role of this account, trusted by `principal` and allowed every call, through IAM's
/// own operations: its ARN and the `RoleId` IAM issued for it.
async fn given_role(
    router: &MultiServiceRouter,
    account: &Signer,
    case: &str,
    row: (&str, &str, Option<i32>),
    principal: &str,
) -> (String, String) {
    let (role_name, path, max_session_duration) = row;
    let trust = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{principal}"}},"Action":"sts:AssumeRole"}}]}}"#
    );
    let mut params = vec![
        ("RoleName", role_name.to_string()),
        ("Path", path.to_string()),
        ("AssumeRolePolicyDocument", trust),
    ];
    if let Some(seconds) = max_session_duration {
        params.push(("MaxSessionDuration", seconds.to_string()));
    }
    let (status, body) = iam_call(router, account, "CreateRole", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role_name:?}) must succeed, got {status}: {body}"
    );
    let (arn, role_id) = (member(case, &body, "Arn"), member(case, &body, "RoleId"));
    let (status, body) = iam_call(
        router,
        account,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", ALLOW_EVERYTHING.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy must succeed, got {status}: {body}"
    );
    (arn, role_id)
}

/// Assume `role_arn` as `caller` under `session_name`, and answer a signer holding the session's
/// own credentials.
async fn assumed(
    router: &MultiServiceRouter,
    caller: &Signer,
    case: &str,
    role_arn: &str,
    session_name: &str,
    duration_seconds: Option<i32>,
) -> Signer {
    let mut params = vec![
        ("RoleArn", role_arn.to_string()),
        ("RoleSessionName", session_name.to_string()),
    ];
    if let Some(seconds) = duration_seconds {
        params.push(("DurationSeconds", seconds.to_string()));
    }
    let (status, body) = sts_call(router, caller, "AssumeRole", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn:?}) must succeed, got {status}: {body}"
    );
    Signer {
        access_key_id: member(case, &body, "AccessKeyId"),
        secret_access_key: member(case, &body, "SecretAccessKey"),
        session_token: Some(member(case, &body, "SessionToken")),
    }
}

/// `GetCallerIdentity` signed with `signer`, asserted SERVED, and the identity it reports.
async fn served_identity(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    stage: &str,
) -> (String, String, String) {
    let (status, body) = sts_call(router, signer, "GetCallerIdentity", &[]).await;
    let code = element(&body, "Code").unwrap_or_default();
    assert_ne!(
        code, SIGNATURE_MISMATCH_CODE,
        "case {case:?} ({stage}): a credential this emulator minted must never be answered as a \
         signature failure, got {body}"
    );
    assert_ne!(
        code, UNKNOWN_CREDENTIAL_CODE,
        "case {case:?} ({stage}): a credential this emulator minted must never be answered as an \
         unknown one, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?} ({stage}): GetCallerIdentity must be served, got {status}: {body}"
    );
    (
        member(case, &body, "Arn"),
        member(case, &body, "UserId"),
        member(case, &body, "Account"),
    )
}

/// Delete the role `role_name` with the document it holds, and confirm the account holds no role
/// at that name any more.
async fn delete_role(router: &MultiServiceRouter, account: &Signer, case: &str, role_name: &str) {
    for (action, params) in [
        (
            "DeleteRolePolicy",
            vec![
                ("RoleName", role_name.to_string()),
                ("PolicyName", POLICY_NAME.to_string()),
            ],
        ),
        ("DeleteRole", vec![("RoleName", role_name.to_string())]),
    ] {
        let (status, body) = iam_call(router, account, action, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action}({role_name:?}) must succeed, got {status}: {body}"
        );
    }
    let (status, body) = iam_call(
        router,
        account,
        "GetRole",
        &[("RoleName", role_name.to_string())],
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: the deleted role must not be held any more, got {status}: {body}"
    );
}

/// RULE: an assumed-role session reports the identity recorded on it — the assumed-role ARN
/// without the role's path, and `<RoleId>:<session name>` — for as long as it has not expired,
/// whatever the account does to the role it was assumed from.
#[tokio::test]
async fn an_issued_session_reports_its_identity_after_its_role_is_gone() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(iam::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(sts::EmulatedService::new(Arc::clone(&engine)));
    let account = Signer::published();
    let account_id = emulator_account();
    let root = format!("arn:aws:iam::{account_id}:root");

    let rows = [
        Row {
            case: "a session of a role at the default path, kept",
            role_name: "OutlivingKept",
            path: "/",
            max_session_duration: None,
            chained_from: None,
            session_name: "kept",
            aftermath: Aftermath::Kept,
        },
        Row {
            case: "a session of a role at the default path, deleted",
            role_name: "OutlivingPlain",
            path: "/",
            max_session_duration: None,
            chained_from: None,
            session_name: "plain",
            aftermath: Aftermath::Deleted,
        },
        Row {
            case: "a session of a role under a nested path, assumed for a raised maximum",
            role_name: "OutlivingPathed",
            path: "/teams/platform/",
            // `MaxSessionDuration` runs to 12 hours and `AssumeRole` may be asked for the
            // whole of it (`Role$MaxSessionDuration`, `AssumeRoleRequest$DurationSeconds`).
            max_session_duration: Some(7200),
            chained_from: None,
            session_name: "pathed",
            aftermath: Aftermath::Deleted,
        },
        Row {
            case: "a chained session: the session of a role assumed from another session",
            role_name: "OutlivingChained",
            path: "/",
            max_session_duration: None,
            chained_from: Some(("OutlivingChaining", "chaining")),
            session_name: "chained",
            aftermath: Aftermath::Deleted,
        },
        Row {
            case: "a session of a role deleted and created again under the same name",
            role_name: "OutlivingRecreated",
            path: "/",
            max_session_duration: None,
            chained_from: None,
            session_name: "recreated",
            aftermath: Aftermath::DeletedAndCreatedAgain,
        },
    ];

    for Row {
        case,
        role_name,
        path,
        max_session_duration,
        chained_from,
        session_name,
        aftermath,
    } in rows
    {
        // The session is minted by whoever is allowed to assume the role: the account for a
        // plain session, and a session of the FIRST role for a chained one — whose role
        // therefore trusts that first role's sessions.
        let (caller, trusted_principal) = match chained_from {
            None => (account.clone(), root.clone()),
            Some((first_role, first_session)) => {
                let (first_arn, _) =
                    given_role(&router, &account, case, (first_role, "/", None), &root).await;
                let first = assumed(&router, &account, case, &first_arn, first_session, None).await;
                (
                    first,
                    format!("arn:aws:iam::{account_id}:role/{first_role}"),
                )
            }
        };
        let (role_arn, role_id) = given_role(
            &router,
            &account,
            case,
            (role_name, path, max_session_duration),
            &trusted_principal,
        )
        .await;
        let session = assumed(
            &router,
            &caller,
            case,
            &role_arn,
            session_name,
            max_session_duration,
        )
        .await;

        // What the credential carries, which is what the identity must read as at EVERY stage:
        // the session's ARN names the role without the path it is held under, and its user id
        // is built from the id IAM issued for the role the mint read.
        let expected = (
            format!("arn:aws:sts::{account_id}:assumed-role/{role_name}/{session_name}"),
            format!("{role_id}:{session_name}"),
            account_id.clone(),
        );

        let identity = served_identity(&router, &session, case, "before the aftermath").await;
        assert_eq!(
            identity, expected,
            "case {case:?}: the session must report the identity it was minted for"
        );

        if aftermath != Aftermath::Kept {
            delete_role(&router, &account, case, role_name).await;
        }
        if aftermath == Aftermath::DeletedAndCreatedAgain {
            let (_, second_id) = given_role(
                &router,
                &account,
                case,
                (role_name, path, max_session_duration),
                &trusted_principal,
            )
            .await;
            assert_ne!(
                second_id, role_id,
                "case {case:?}: a role created again must carry a RoleId of its own, got \
                 {second_id:?}"
            );
        }

        // The identity the credential carries is its own record: the answer is the same one,
        // built from the FIRST role's id, after the account stopped holding that role.
        let identity = served_identity(&router, &session, case, "after the aftermath").await;
        assert_eq!(
            identity, expected,
            "case {case:?}: the issued session must still report the identity it was minted for"
        );
    }
}
