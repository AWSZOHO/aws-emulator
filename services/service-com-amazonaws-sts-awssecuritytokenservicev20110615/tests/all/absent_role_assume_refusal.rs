// SPDX-License-Identifier: CC0-1.0

//! What `sts:AssumeRole` SAYS when the `RoleArn` it was handed resolves to no role at all.
//!
//! RULE: an `AssumeRole` this service will not perform is answered with HTTP 403 and the error
//! code `AccessDenied`, and its whole message is the ONE sentence naming the principal that
//! signed, the action it asked to perform and the ARN the request addressed — nothing follows it:
//! no clause saying what withheld the call and no pointer at a record of the decision. A role ARN
//! the account holds nothing for is refused with exactly that sentence as well, never with a
//! not-found class, so a caller cannot learn from the refusal whether the role exists.
//!
//! The rows differ along what the rule generalises over: HOW the named ARN fails to resolve — a
//! name nothing was ever created under, a deep path nothing lives at, a name the account holds a
//! USER for rather than a role, a role created and then deleted, a role held under another path
//! than the ARN spells, a role name spelled in another case, and a role of another account — and
//! WHICH credential the refused request was signed with, an IAM user's own long-term key or a
//! session of a role.
//!
//! The last assertion is the non-disclosure invariant itself: the refusal of an absent role and
//! the refusal of a role the account DOES hold but whose trust withholds the grant are the same
//! bytes once the role ARN is swapped.
//!
//! IAM is mounted beside this service on one shared engine, as the router mounts them: every role,
//! its trust policy and the delete are written through IAM's own operations, so each decision
//! reads what those calls stored.

use super::sts_sessions::{
    authorization_id, call, denial_sentence_alone, element, emulator_account, emulator_with_iam,
    iam_fixture, member, trust_policy, trust_policy_for, LONG_TERM_KEY,
};

/// The access key id the setup calls are made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORABSENT01";

/// The role the chained row assumes FROM, and the session name it assumes it under.
const CALLER_ROLE: &str = "AbsentProbeCaller";
const CALLER_SESSION: &str = "absent-probe";

/// The user whose name one row then addresses as a ROLE, so the account holds an entity of that
/// name and no role of it.
const NAMESAKE: &str = "AbsentProbeNamesake";

/// The role one row creates and then deletes, so its ARN named a role IAM once held.
const DELETED_ROLE: &str = "AbsentProbeDeleted";

/// The role one row creates under a path, so an ARN spelling the same name without that path
/// resolves to nothing.
const PATHED_ROLE: &str = "AbsentProbePathed";
const PATHED_PATH: &str = "/team/";

/// The role the non-disclosure comparison is refused on: one the account HOLDS, whose trust admits
/// another principal.
const WITHHELD_ROLE: &str = "AbsentProbeWithheld";

/// An account that is not the emulator's, for the row naming a role of another account.
const FOREIGN_ACCOUNT: &str = "210987654321";

/// One IAM awsQuery call as the account, which must succeed.
async fn fixture(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    iam_fixture(router, ACCOUNT_KEY, case, action, params).await
}

/// A trust policy admitting `principal` to assume the role it is attached to.
fn trust_admitting(principal: &str) -> String {
    trust_policy_for(principal, &["sts:AssumeRole"])
}

/// One `AssumeRole` of `role_arn`, signed with `access_key_id`.
async fn assume(
    router: &smithy_server_runtime::MultiServiceRouter,
    access_key_id: &str,
    role_arn: &str,
) -> (u16, String) {
    call(
        router,
        access_key_id,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", "probe".to_string()),
        ],
    )
    .await
}

/// The refusal sentence this service states for `principal` asking to assume `role_arn`.
fn refusal(principal: &str, role_arn: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: sts:AssumeRole on resource: {role_arn}"
    )
}

/// Assert one refused assume: the status, the code, the sentence alone, and that nothing was
/// minted. Answers the message it read, so a caller can compare two refusals.
fn assert_refused(case: &str, status: u16, body: &str, principal: &str, role_arn: &str) -> String {
    assert_eq!(
        status, 403,
        "case {case:?}: the assume must be refused with 403, got {status}: {body}"
    );
    assert_eq!(
        element(body, "Code").as_deref(),
        Some("AccessDenied"),
        "case {case:?}: expected the AccessDenied code and no not-found class, got {body}"
    );
    let message = member(case, body, "Message");
    assert_eq!(
        message,
        denial_sentence_alone(&refusal(principal, role_arn), &message),
        "case {case:?}: expected the refusal to name the principal, the action and the ARN the \
         request addressed and to close there, got {message:?}"
    );
    assert!(
        authorization_id(&message).is_none(),
        "case {case:?}: expected no authorization-details pointer in the refusal, got {message:?}"
    );
    assert!(
        element(body, "AccessKeyId").is_none(),
        "case {case:?}: a refused assume must mint nothing, got {body}"
    );
    message
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_assume_of_an_unresolvable_role_arn_states_the_refusal_sentence_alone() {
    let (router, _engine) = emulator_with_iam();
    let case = "the ARNs an assume of this account resolves nothing for";
    let account = emulator_account();

    // A user whose NAME one row then addresses as a role.
    fixture(
        &router,
        case,
        "CreateUser",
        &[("UserName", NAMESAKE.to_string())],
    )
    .await;

    // A role created and then deleted, so IAM once held the ARN the row names.
    let created = fixture(
        &router,
        case,
        "CreateRole",
        &[
            ("RoleName", DELETED_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(&["sts:AssumeRole"])),
        ],
    )
    .await;
    let deleted_arn = member(case, &created, "Arn");
    fixture(
        &router,
        case,
        "DeleteRole",
        &[("RoleName", DELETED_ROLE.to_string())],
    )
    .await;

    // A role held under a PATH, so the same name spelled without it resolves to nothing.
    fixture(
        &router,
        case,
        "CreateRole",
        &[
            ("RoleName", PATHED_ROLE.to_string()),
            ("Path", PATHED_PATH.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(&["sts:AssumeRole"])),
        ],
    )
    .await;

    // A role the account DOES hold, whose trust admits another principal: the refusal of this one
    // is what the absent role's refusal is compared against below.
    let created = fixture(
        &router,
        case,
        "CreateRole",
        &[
            ("RoleName", WITHHELD_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust_admitting(&format!("arn:aws:iam::{account}:user/{NAMESAKE}")),
            ),
        ],
    )
    .await;
    let withheld_arn = member(case, &created, "Arn");

    // The CALLER of the chained row: a role this account's own principals may assume.
    let created = fixture(
        &router,
        case,
        "CreateRole",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(&["sts:AssumeRole"])),
        ],
    )
    .await;
    let caller_role_arn = member(case, &created, "Arn");
    let (status, body) = call(
        &router,
        LONG_TERM_KEY,
        "AssumeRole",
        &[
            ("RoleArn", caller_role_arn.clone()),
            ("RoleSessionName", CALLER_SESSION.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: assuming the caller role must succeed, got {status}: {body}"
    );
    let session_key = member(case, &body, "AccessKeyId");
    let session_arn = member(case, &body, "Arn");

    // The identity the account's own long-term key speaks for, which its rows' refusals name.
    let (status, identity) = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let user_arn = member(case, &identity, "Arn");

    // The ARN every row below is refused on while naming no role the account holds.
    let never_created = format!("arn:aws:iam::{account}:role/AbsentProbeNeverCreated");

    // (case, the signing credential, the principal the refusal names, the ARN the assume names)
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a role name the account was never asked to create",
            LONG_TERM_KEY,
            user_arn.as_str(),
            never_created.clone(),
        ),
        (
            "an ARN naming a deep path nothing lives at",
            LONG_TERM_KEY,
            user_arn.as_str(),
            format!("arn:aws:iam::{account}:role/never/created/Deep"),
        ),
        (
            "a name the account holds a user for, not a role",
            LONG_TERM_KEY,
            user_arn.as_str(),
            format!("arn:aws:iam::{account}:role/{NAMESAKE}"),
        ),
        (
            "a role the account created and then deleted",
            LONG_TERM_KEY,
            user_arn.as_str(),
            deleted_arn,
        ),
        (
            "a role held under another path than the ARN spells",
            LONG_TERM_KEY,
            user_arn.as_str(),
            format!("arn:aws:iam::{account}:role/{PATHED_ROLE}"),
        ),
        (
            "a role name spelled in another case than the one the account holds",
            LONG_TERM_KEY,
            user_arn.as_str(),
            format!("arn:aws:iam::{account}:role/{}", WITHHELD_ROLE.to_uppercase()),
        ),
        (
            "a role of another account, which this emulator holds no records for",
            LONG_TERM_KEY,
            user_arn.as_str(),
            format!("arn:aws:iam::{FOREIGN_ACCOUNT}:role/AbsentProbeForeign"),
        ),
        (
            "a session of a role assuming a role name nothing was created under",
            session_key.as_str(),
            session_arn.as_str(),
            never_created.clone(),
        ),
    ];

    for (case, signing_key, principal, target_arn) in rows {
        let (status, body) = assume(&router, signing_key, &target_arn).await;
        assert_refused(case, status, &body, principal, &target_arn);
    }

    // Non-disclosure: the refusal of the role the account HOLDS but withholds, and the refusal of
    // a role it holds nothing for, are the same sentence once the ARN is swapped — so the text
    // tells a caller nothing about whether the role exists.
    let case = "a held role whose trust withholds the grant, beside an ARN nothing resolves for";
    let (status, body) = assume(&router, LONG_TERM_KEY, &withheld_arn).await;
    let withheld_message = assert_refused(case, status, &body, &user_arn, &withheld_arn);
    let (status, body) = assume(&router, LONG_TERM_KEY, &never_created).await;
    let absent_message = assert_refused(case, status, &body, &user_arn, &never_created);
    assert_eq!(
        withheld_message.replace(withheld_arn.as_str(), never_created.as_str()),
        absent_message,
        "case {case:?}: expected the two refusals to differ only in the role ARN, got \
         {withheld_message:?} and {absent_message:?}"
    );
}
