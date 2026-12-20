// SPDX-License-Identifier: CC0-1.0

//! Whether a role SESSION's refusal for want of an identity-based grant closes with the
//! pointer at the authorization detail of its decision when the grant the decision read was
//! withheld by a clause over WHEN the signing credential was issued.
//!
//! The rule under test: a grant the decision read explains the refusal — and leaves it the
//! sentence alone — only where it could have applied to a request that credential makes; a
//! `Condition` over a fact settled when the credential was MINTED, the instant the session it
//! belongs to was issued, stands between the grant and every request the credential signs, so
//! for that credential no grant about the action is in force at all and its refusal closes
//! with the pointer, like every other refusal of that family. A clause over the principal's
//! tags, over the target or over the clock is the other side of the line: another request of
//! the same credential satisfies it, so the grant was read and did not apply to THIS one, and
//! those refusals stay the sentence alone.
//!
//! No trait of the model governs the text of an `AccessDenied` — iam#GetRole models only
//! `NoSuchEntityException` and `ServiceFailureException`
//! (`smithy_query(query="operation",operation="GetRole")`) — so this is recorded behaviour
//! throughout: the sentence itself is the table in
//! `tests/all/access_denied_message_wording.rs`,
//! `tests/all/session_refusal_authorization_detail_pointer.rs` is the table for the line drawn
//! at the CREDENTIAL and `tests/all/scope_specificity_refusal_detail_pointer.rs` the one for
//! the line drawn at a scope's specificity; this suite is the table for the line drawn at WHAT
//! stands between a grant and the credential.
//!
//! The rows differ along what the rule generalises over: which fact the clause that withheld
//! the grant compares (the credential's issue instant, the clock, the principal's tags), which
//! operator it compares it under, which resource the grant is written about (every one, the
//! role addressed by name), which operation is refused and the resource form its request
//! addresses (one named entity, a collection), and how the mint scoped the credential (not at
//! all, with a scope spelling the action, with one written about everything).
//!
//! The awsQuery harness and the session fixture are the ones the suites beside this file own,
//! so a request is built, signed and read exactly one way.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
    self, TemporaryCredentialRecord,
};

use crate::access_denied_message_wording::{Scoped, session_scoped_caller};
use crate::role_lifecycle::borrowed;
use crate::user_lifecycle::{
    account_id, assert_access_denied_message, assert_access_denied_sentence, call_signed_by,
    element, error_code, router_with_engine,
};

/// How long the mint of a fixture credential promised it for, from the instant its record is
/// written. Generous on purpose: nothing here waits for a credential to lapse, the rows only
/// need it to still speak for its session while they call.
const CREDENTIAL_LIFETIME_SECONDS: i64 = 3_600;

/// Record, beside the role session the shared fixture writes, the MINT of the credential
/// `access_key_id` — the record that carries the instant the session was issued, which is what
/// the condition key naming when temporary credentials were issued answers for a request the
/// credential signs.
///
/// `sts:AssumeRole` writes both records for a session it vends, and the shared fixture
/// ([`session_scoped_caller`]) writes the session alone, because the suites beside this one
/// decide nothing on the issue instant. So this adds the one record those rows do not need,
/// exactly as the mint writes it: the class of credential it is, the session it speaks for and
/// the instant it was issued at.
fn answers_its_issue_instant(
    held: &engine::InMemoryEngine,
    access_key_id: &str,
    session_arn: &str,
) {
    let issued = state::now();
    let store = state::service_state(held).expect("the IAM store");
    store.lock().record_temporary_credential(
        access_key_id,
        TemporaryCredentialRecord {
            class: ::service_common::temporary_credential_classes::TemporaryCredentialClass::AssumedRole,
            principal_arn: session_arn.to_string(),
            mfa_authenticated: false,
            issued,
            expires: ::aws_smithy_types::DateTime::from_secs(
                issued.secs() + CREDENTIAL_LIFETIME_SECONDS,
            ),
        },
        issued,
    );
}

/// The reason clause of a call the identity's own documents did not allow — the refusal every
/// refused row here reaches.
fn no_identity_allow(iam_action: &str) -> String {
    format!("because no identity-based policy allows the {iam_action} action")
}

/// An instant every session this suite mints was issued AFTER, and every call it makes is
/// made after: a `DateLessThan` clause over it does not hold for either.
const PAST_INSTANT: &str = "2000-01-01T00:00:00Z";

/// An instant every session this suite mints was issued BEFORE, and every call it makes is
/// made before: a `DateGreaterThan` clause over it does not hold for either.
const FUTURE_INSTANT: &str = "2099-01-01T00:00:00Z";

/// What a row writes where the ARN of the role its own session is of goes — a value the row
/// cannot name itself, since the role is created per row.
const ROLE_ARN_PLACEHOLDER: &str = "ROLE_ARN";

/// A document whose one statement `Allow`s `action` on `resource` under `condition`.
fn conditioned_grant(action: &str, resource: &str, condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"{resource}","Condition":{condition}}}]}}"#
    )
}

/// The clause comparing the instant the signing credential's session was issued, under
/// `operator`, with `instant` — the documented way a document reaches only the sessions issued
/// on one side of a point in time.
fn issue_time_clause(operator: &str, instant: &str) -> String {
    format!(r#"{{"{operator}":{{"aws:TokenIssueTime":"{instant}"}}}}"#)
}

/// One row: the document on the role the session is of, how the mint scoped its credential,
/// the call it makes, and what the answer must be.
struct Row {
    case: &'static str,
    /// The inline document put on the role, with [`ROLE_ARN_PLACEHOLDER`] standing for the
    /// ARN of that role.
    role_policy: String,
    /// What the mint scoped the session's credential with.
    scope: Scoped,
    /// The awsQuery `Action` the session calls, and the IAM action it is decided on.
    action: &'static str,
    iam_action: &'static str,
    /// Whether the call addresses the role its own session is of — the one entity each row's
    /// fixture creates — which the refusal then names as the resource.
    addresses_its_own_role: bool,
    /// Whether the documents in force leave the call to the caller.
    served: bool,
    /// Whether the refusal closes with the pointer at the detail of its decision.
    points_at_its_detail: bool,
}

impl Row {
    /// The resource the refusal of this row names, for a session of `role_name`.
    fn names(&self, role_name: &str) -> String {
        if self.addresses_its_own_role {
            return format!("role {role_name}");
        }
        format!("arn:aws:iam::{}:role/", account_id())
    }

    /// The form parameters this row's call carries.
    fn parameters(&self, role_name: &str) -> Vec<(String, String)> {
        if self.addresses_its_own_role {
            return vec![("RoleName".to_string(), role_name.to_string())];
        }
        Vec::new()
    }

    /// This row's role document, with the placeholder resolved to the ARN of the role the
    /// fixture created.
    fn document(&self, role_name: &str) -> String {
        self.role_policy.replace(
            ROLE_ARN_PLACEHOLDER,
            &format!("arn:aws:iam::{}:role/{role_name}", account_id()),
        )
    }
}

/// The rows the rule runs over.
fn rows() -> Vec<Row> {
    vec![
        // The grant names the action and reaches only the sessions issued before an instant
        // already past: nothing about the action is in force for a credential issued after it,
        // whenever it calls, so the refusal points at its detail.
        Row {
            case: "a role grant reaching only the sessions issued before an instant now past",
            role_policy: conditioned_grant(
                "iam:GetRole",
                "*",
                &issue_time_clause("DateLessThan", PAST_INSTANT),
            ),
            scope: Scoped::Nothing,
            action: "GetRole",
            iam_action: "iam:GetRole",
            addresses_its_own_role: true,
            served: false,
            points_at_its_detail: true,
        },
        // The same clause on a grant written about the role the call addresses BY ARN rather
        // than about every resource: the resource form of the grant moves nothing.
        Row {
            case: "the same clause on a grant naming the role the call addresses",
            role_policy: conditioned_grant(
                "iam:GetRole",
                ROLE_ARN_PLACEHOLDER,
                &issue_time_clause("DateLessThan", PAST_INSTANT),
            ),
            scope: Scoped::Nothing,
            action: "GetRole",
            iam_action: "iam:GetRole",
            addresses_its_own_role: true,
            served: false,
            points_at_its_detail: true,
        },
        // The other comparison over the same key, on a call addressing a COLLECTION: a grant
        // reaching only the sessions issued after an instant still to come.
        Row {
            case: "a role grant reaching only the sessions issued after an instant to come",
            role_policy: conditioned_grant(
                "iam:ListRoles",
                "*",
                &issue_time_clause("DateGreaterThan", FUTURE_INSTANT),
            ),
            scope: Scoped::Nothing,
            action: "ListRoles",
            iam_action: "iam:ListRoles",
            addresses_its_own_role: false,
            served: false,
            points_at_its_detail: true,
        },
        // The same unreachable grant beside a scope SPELLING the action — the shape a
        // credential scoped down from such a session carries — which grants nothing of its
        // own.
        Row {
            case: "an unreachable role grant beside a scope spelling the action",
            role_policy: conditioned_grant(
                "iam:GetRole",
                "*",
                &issue_time_clause("DateLessThan", PAST_INSTANT),
            ),
            scope: Scoped::Inline(
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:GetRole","Resource":"*"}]}"#
                    .to_string(),
            ),
            action: "GetRole",
            iam_action: "iam:GetRole",
            addresses_its_own_role: true,
            served: false,
            points_at_its_detail: true,
        },
        // The same beside a scope written about everything the session may do, which is the
        // scope shape answered WITHOUT a pointer where the grant the decision read could have
        // applied: what the credential cannot reach decides this refusal either way.
        Row {
            case: "an unreachable role grant beside a scope written about everything",
            role_policy: conditioned_grant(
                "iam:ListRoles",
                "*",
                &issue_time_clause("DateLessThan", PAST_INSTANT),
            ),
            scope: Scoped::Inline(
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#
                    .to_string(),
            ),
            action: "ListRoles",
            iam_action: "iam:ListRoles",
            addresses_its_own_role: false,
            served: false,
            points_at_its_detail: true,
        },
        // THE OTHER SIDE OF THE LINE: a grant the CLOCK withheld. The same credential making
        // the same call once the clause holds is granted, so the grant was read and did not
        // apply to this request — the sentence alone.
        Row {
            case: "a role grant of the action not yet in effect",
            role_policy: conditioned_grant(
                "iam:GetRole",
                "*",
                &format!(r#"{{"DateGreaterThan":{{"aws:CurrentTime":"{FUTURE_INSTANT}"}}}}"#),
            ),
            scope: Scoped::Nothing,
            action: "GetRole",
            iam_action: "iam:GetRole",
            addresses_its_own_role: true,
            served: false,
            points_at_its_detail: false,
        },
        // The other side again, with a clause over a tag the principal does not carry: tagging
        // the role makes the same credential's same call granted, so the grant applies to
        // requests of this credential and the refusal is the sentence alone.
        Row {
            case: "a role grant conditioned on a principal tag the session does not carry",
            role_policy: conditioned_grant(
                "iam:ListRoles",
                "*",
                r#"{"StringEquals":{"aws:PrincipalTag/Team":"platform"}}"#,
            ),
            scope: Scoped::Nothing,
            action: "ListRoles",
            iam_action: "iam:ListRoles",
            addresses_its_own_role: false,
            served: false,
            points_at_its_detail: false,
        },
        // The control: the identical clause over the identical key, written about the instants
        // every session this suite mints WAS issued before, grants the call — so the rows above
        // are refused by the clause and not by the fixture.
        Row {
            case: "a role grant reaching the sessions issued before an instant to come",
            role_policy: conditioned_grant(
                "iam:GetRole",
                "*",
                &issue_time_clause("DateLessThan", FUTURE_INSTANT),
            ),
            scope: Scoped::Nothing,
            action: "GetRole",
            iam_action: "iam:GetRole",
            addresses_its_own_role: true,
            served: true,
            points_at_its_detail: false,
        },
    ]
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_grant_the_credentials_issue_instant_puts_out_of_reach_points_at_its_detail() {
    let (router, engine) = router_with_engine();

    for (index, row) in rows().into_iter().enumerate() {
        let role_name = format!("issuetime{index}");
        let (access_key_id, session_arn) = session_scoped_caller(
            &router,
            &engine,
            row.case,
            &role_name,
            &row.document(&role_name),
            &row.scope,
        )
        .await;
        answers_its_issue_instant(&engine, &access_key_id, &session_arn);
        let params = row.parameters(&role_name);

        let (status, body) =
            call_signed_by(&router, Some(&access_key_id), row.action, &borrowed(&params)).await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {:?}: expected the call the clause grants to be served, got {status}: \
                 {body}",
                row.case
            );
            continue;
        }
        assert_eq!(
            status, 403,
            "case {:?}: expected HTTP 403, got {status}: {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            "AccessDenied",
            "case {:?}: expected the error code AccessDenied, got {:?}",
            row.case,
            error_code(&body)
        );

        let message = element(&body, "Message");
        let named_as = row.names(&role_name);
        let reason = no_identity_allow(row.iam_action);
        if row.points_at_its_detail {
            assert_access_denied_message(
                row.case,
                &message,
                &session_arn,
                row.iam_action,
                &named_as,
                &reason,
            );
        } else {
            assert_access_denied_sentence(
                row.case,
                &message,
                &session_arn,
                row.iam_action,
                &named_as,
                &reason,
            );
        }
    }
}
