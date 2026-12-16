// SPDX-License-Identifier: CC0-1.0

//! How the policy simulator refuses the ARN a request names a PRINCIPAL by, end to end over
//! the awsQuery wire.
//!
//! Two rules are under test, each a TABLE whose rows differ along what the rule generalises
//! over rather than along one recorded request:
//!
//! 1. a value past the length `PolicySourceArn`'s member declares is refused by the
//!    model-level constraint walk, HTTP 400 `ValidationError`, and that clause QUOTES the
//!    value the request carried — in full, however long it is — where every other member of
//!    this service states the member and the requirement alone. So the message carries the
//!    caller's own bytes and never a count of them: a client that logs the refusal, or
//!    re-parses it to repair its input, reads back exactly what it sent;
//! 2. the identifier INSIDE such an ARN is read before any principal is looked up, and what
//!    is read is an identity that could exist — a friendly name inside the length IAM
//!    publishes for that KIND of identity (a user's 64, a group's 128, a role's 64) under a
//!    path inside `pathType`'s 512. A value stating a longer one names no identity that could
//!    ever exist, so it is refused as an invalid input (HTTP 400 `InvalidInput`, `Invalid ARN
//!    provided in the request: <the value>`) rather than reported as a principal the account
//!    happens not to hold (HTTP 404 `NoSuchEntity`).
//!
//! The two rules meet at `arnType`'s own ceiling: a value past it is rule 1's, and a value at
//! it is read by rule 2 — so the rows sit on each published bound and one past it, and a name
//! at its published maximum is shown to be a principal this account can hold, create and
//! simulate.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares; the simulation
//! request spelling is `tests/all/policy_simulation.rs`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::policy_simulation::{principal, simulate};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The wire code the query protocol names a value the MODEL does not admit with.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The awsQuery code of the modelled `InvalidInputException` the simulator refuses a value it
/// cannot read a principal from with (`smithy_query(query="operation",
/// operation="SimulatePrincipalPolicy")` -> awsQueryError code `InvalidInput`).
const INVALID_INPUT_CODE: &str = "InvalidInput";

/// The published maximum of the member itself: `PolicySourceArn` targets `arnType`, len
/// 20..2048 (`smithy_query(query="operation",
/// operation="GetContextKeysForPrincipalPolicy,SimulatePrincipalPolicy")`).
const MAX_ARN_CHARACTERS: usize = 2048;

/// The published maximum of an IAM USER's friendly name: `userNameType`, len 1..64
/// (`smithy_query(query="shape", shape="userNameType")`).
const MAX_USER_NAME_CHARACTERS: usize = 64;

/// The published maximum of an IAM GROUP's friendly name: `groupNameType`, len 1..128.
const MAX_GROUP_NAME_CHARACTERS: usize = 128;

/// The published maximum of an IAM ROLE's friendly name: `roleNameType`, len 1..64.
const MAX_ROLE_NAME_CHARACTERS: usize = 64;

/// The published maximum of an identity's PATH, counted with the `/` that opens and closes
/// it: `pathType`, len 1..512.
const MAX_PATH_CHARACTERS: usize = 512;

/// The action every simulation row asks about; one is enough, since what these rows are about
/// is the principal the request names.
const ACTION: &str = "iam:ListRoles";

/// AWS's sentence for a value supplied where ONE IAM identity belongs that cannot be read as
/// one, written out here rather than read from the implementation: what this suite pins is the
/// sentence a caller sees.
fn arn_not_provided(value: &str) -> String {
    format!("Invalid ARN provided in the request: {value}")
}

/// The clause the model-level walk states for a value past the member's published maximum,
/// with the value the request carried quoted in full.
fn over_the_members_bound(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'policySourceArn' failed to satisfy \
         constraint: Member must have length less than or equal to {MAX_ARN_CHARACTERS}"
    )
}

/// An identity ARN of this account: `kind` is the ARN's resource type, `path` the path it is
/// filed under (`/` for the account root) and the friendly name is `characters` long.
fn identity_arn(kind: &str, path: &str, characters: usize) -> String {
    format!(
        "arn:aws:iam::{}:{kind}{path}{}",
        account_id(),
        "n".repeat(characters)
    )
}

/// A path of `characters`, counted with the `/` that opens and closes it.
fn path_of(characters: usize) -> String {
    format!("/{}/", "p".repeat(characters - 2))
}

/// A `PolicySourceArn` of exactly `characters`, naming a user of this account.
fn arn_of(characters: usize) -> String {
    let prefix = format!("arn:aws:iam::{}:user/", account_id());
    let arn = format!(
        "{prefix}{}",
        "q".repeat(characters - prefix.chars().count())
    );
    assert_eq!(
        arn.chars().count(),
        characters,
        "the row must be exactly {characters} characters long"
    );
    arn
}

/// The two operations a `PolicySourceArn` addresses, each answered with the HTTP status and
/// the XML body for `policy_source_arn`.
async fn addressed_by(
    router: &MultiServiceRouter,
    policy_source_arn: &str,
) -> Vec<(&'static str, (u16, String))> {
    let simulated = simulate(router, policy_source_arn, &[ACTION], &[], &[]).await;
    let keys = call(
        router,
        "GetContextKeysForPrincipalPolicy",
        &[("PolicySourceArn", policy_source_arn)],
    )
    .await;
    vec![
        ("SimulatePrincipalPolicy", simulated),
        ("GetContextKeysForPrincipalPolicy", keys),
    ]
}

/// RULE 1: a `PolicySourceArn` past the member's published maximum is refused 400
/// `ValidationError` with the walk's clause, and that clause quotes the whole value the
/// request carried — on both operations addressed by the member, however far past the bound
/// the value goes.
#[tokio::test]
async fn a_value_past_the_members_bound_is_refused_quoting_the_whole_value() {
    let router = router();

    // Rows: one character past the published maximum, far past it, and a value that is no ARN
    // at all — the clause is about the member's LENGTH, so what the value says does not
    // change it.
    let far_past = MAX_ARN_CHARACTERS * 2;
    let rows = [
        ("one character past the maximum", arn_of(MAX_ARN_CHARACTERS + 1)),
        ("far past the maximum", arn_of(far_past)),
        (
            "a value that is no ARN at all, past the maximum",
            "n".repeat(MAX_ARN_CHARACTERS + 1),
        ),
    ];
    for (row, value) in rows {
        let expected = over_the_members_bound(&value);
        for (operation, (status, body)) in addressed_by(&router, &value).await {
            let case = format!("{row} ({operation})");
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                VALUE_REFUSAL_CODE,
                "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}",
                error_code(&body)
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected the clause to quote the whole value, got {message:?}"
            );
            // The two ways a shortened value shows: the count of bytes a renderer appends in
            // place of the tail, and the tail itself missing.
            assert!(
                !message.contains("bytes]"),
                "case {case:?}: the clause must quote the value rather than count it, got \
                 {message:?}"
            );
            assert!(
                message.contains(&value),
                "case {case:?}: expected the whole {} characters of the value in the clause, \
                 got {message:?}",
                value.chars().count()
            );
        }
    }
}

/// RULE 2: an identity ARN whose friendly name or path is past the length IAM publishes for
/// the KIND of identity it names is refused 400 `InvalidInput`, naming the value — not
/// reported as a principal the account does not hold.
#[tokio::test]
async fn an_identifier_past_a_published_length_is_refused_as_an_invalid_input() {
    let router = router();

    // Rows: each identity kind one past its OWN published name length (the three lengths
    // differ, which is what makes the kind part of the reading), a name far past it, a name
    // under a path, a path one past its published length, and a value at the member's own
    // ceiling — whose name is far past every one of those lengths.
    let rows = [
        (
            "a user name one past its published maximum",
            identity_arn("user", "/", MAX_USER_NAME_CHARACTERS + 1),
        ),
        (
            "a user name far past its published maximum",
            identity_arn("user", "/", MAX_USER_NAME_CHARACTERS * 8),
        ),
        (
            "a user name one past its published maximum under a path",
            identity_arn("user", "/eng/west/", MAX_USER_NAME_CHARACTERS + 1),
        ),
        (
            "a group name one past its published maximum",
            identity_arn("group", "/", MAX_GROUP_NAME_CHARACTERS + 1),
        ),
        (
            "a role name one past its published maximum",
            identity_arn("role", "/", MAX_ROLE_NAME_CHARACTERS + 1),
        ),
        (
            "a path one past its published maximum",
            identity_arn("user", &path_of(MAX_PATH_CHARACTERS + 1), 1),
        ),
        (
            "a value at the member's own ceiling",
            arn_of(MAX_ARN_CHARACTERS),
        ),
    ];
    for (row, value) in rows {
        let expected = arn_not_provided(&value);
        for (operation, (status, body)) in addressed_by(&router, &value).await {
            let case = format!("{row} ({operation})");
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 rather than a missing principal, got \
                 {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_INPUT_CODE,
                "case {case:?}: expected {INVALID_INPUT_CODE:?}, got {:?}",
                error_code(&body)
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE 2, the other side: a name or a path AT its published maximum names an identity that
/// CAN exist, so such a value is read and the account not holding that principal is reported
/// by the operation itself.
#[tokio::test]
async fn an_identifier_at_a_published_length_reaches_the_principal_lookup() {
    let router = router();

    let rows = [
        (
            "a user name at its published maximum",
            identity_arn("user", "/", MAX_USER_NAME_CHARACTERS),
        ),
        (
            "a group name at its published maximum",
            identity_arn("group", "/", MAX_GROUP_NAME_CHARACTERS),
        ),
        (
            "a role name at its published maximum",
            identity_arn("role", "/", MAX_ROLE_NAME_CHARACTERS),
        ),
        (
            "a path at its published maximum",
            identity_arn("user", &path_of(MAX_PATH_CHARACTERS), 1),
        ),
    ];
    for (row, value) in rows {
        assert!(
            value.chars().count() <= MAX_ARN_CHARACTERS,
            "case {row:?}: a row must stay inside the member's own bound, got {} characters",
            value.chars().count()
        );
        for (operation, (status, body)) in addressed_by(&router, &value).await {
            let case = format!("{row} ({operation})");
            assert_eq!(
                status, 404,
                "case {case:?}: a published bound must reach the lookup, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "NoSuchEntity",
                "case {case:?}: expected the lookup's own refusal, got {:?}: {body}",
                error_code(&body)
            );
            let message = element(&body, "Message");
            assert!(
                message != arn_not_provided(&value),
                "case {case:?}: a value at a published bound is readable, got {message:?}"
            );
        }
    }
}

/// RULE 2, that the bound is REAL state: a principal named at exactly the published maximum
/// is held by the account, carries policies and is simulated through the same member, while
/// one character more in that name is refused and nothing about the account changes.
#[tokio::test]
async fn a_principal_named_at_the_published_maximum_is_simulated_through_the_member() {
    let router = router();

    // A user whose name is exactly as long as the published maximum, carrying one policy, so
    // what the simulation reports comes from state this test wrote.
    let longest_name = "n".repeat(MAX_USER_NAME_CHARACTERS);
    let user_arn = principal(
        &router,
        "a user named at the published maximum",
        &longest_name,
        &[(
            "ListRoles",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:ListRoles","Resource":"*"}]}"#,
        )],
    )
    .await;

    let (status, body) = simulate(&router, &user_arn, &[ACTION], &[], &[]).await;
    assert_eq!(
        status, 200,
        "the simulation of the held principal must succeed, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "EvalDecision"),
        "allowed",
        "the simulation must report what the stored policy decides, got {body}"
    );
    let (status, body) = call(
        &router,
        "GetContextKeysForPrincipalPolicy",
        &[("PolicySourceArn", user_arn.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "the context-key read of the held principal must succeed, got {status}: {body}"
    );

    // One character more in the same name names no identity, so both operations refuse it …
    let over_long = identity_arn("user", "/", MAX_USER_NAME_CHARACTERS + 1);
    for (operation, (status, body)) in addressed_by(&router, &over_long).await {
        assert_eq!(
            status, 400,
            "{operation}: the over-long name must be refused, got {status}: {body}"
        );
    }

    // … and the held principal is untouched: the same member still decides from its policy.
    let (status, body) = simulate(&router, &user_arn, &[ACTION], &[], &[]).await;
    assert_eq!(
        status, 200,
        "the held principal must still be simulated, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "EvalDecision"),
        "allowed",
        "a refused call must leave the decision unchanged, got {body}"
    );
}
