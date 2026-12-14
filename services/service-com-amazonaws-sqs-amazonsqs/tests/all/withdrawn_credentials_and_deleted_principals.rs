// SPDX-License-Identifier: CC0-1.0

//! What Amazon SQS answers a credential that resolves to NO principal of this account, and
//! what a stored queue `Policy` naming an identity the account no longer holds READS BACK AS.
//!
//! Two rules, both about an identity that has GONE rather than about any one operation:
//!
//! 1. **A request presenting a credential the account will not accept is refused ahead of
//!    every operation, as an unresolved credential.** Such a credential authenticates
//!    nothing: no principal is resolved from it, so no document is collected for it and no
//!    action is authorized — which is why the answer is the class and the sentence AWS's front
//!    door gives a credential that resolves to nothing ("The security token included in the
//!    request is invalid.", HTTP 403) and never an authorization denial, the answer a KNOWN
//!    principal gets for an action its policies do not permit. Three credentials are in that
//!    position: an access key the account holds whose `Status` it has moved off `Active`
//!    ("Inactive means that the key cannot be used", `UpdateAccessKey$Status`), a session
//!    standing on an IAM user the account has deleted, and a session of a role it has
//!    deleted.
//! 2. **A stored `Principal` naming an IAM entity of this account reads back as that entity's
//!    unique id once the account no longer holds it.** "When you save a policy that contains a
//!    principal, AWS transforms the principal's ARN into the principal's underlying unique ID",
//!    and "if you delete the principal entity, the principal ID in the policy is no longer
//!    valid" (IAM User Guide, *Principals*), so a saved statement names the ENTITY that stood
//!    at the ARN rather than the ARN's text: the ARN while that entity is held, and the
//!    entity's own `UserId`/`RoleId` once it is gone — including when an entity has been
//!    created at the same ARN again, which is a different principal carrying a new unique id.
//!
//! The rows span what the rules generalise over: the KIND of credential presented (a
//! long-term key, a `GetSessionToken` session, an `AssumeRole` session, the account's own
//! published credential), what became of the identity behind it (nothing, deactivated,
//! deleted), the operation the request names (an attribute read and a data-plane send, so
//! neither rule is one operation's), and — for the second rule — the kind of entity the
//! statement names (a user, a role), where the value stands (alone, in a list, under
//! `NotPrincipal`), the values the rule does not touch (a live ARN, the account's root, the
//! wildcard) and whether an entity has been created at that ARN again.
//!
//! Nothing is seeded into another service's store by hand: the users, roles, keys and
//! sessions are made and removed through IAM's and STS's own operations, mounted beside this
//! service on one engine, and the Amazon SQS calls carry the credential's access key id the
//! way a client does. The harness is [`super::queue_policy_authorization`]'s, shared rather
//! than re-derived.

use serde_json::{json, Value};

use super::queue_policy_authorization::{Emulator, OWNER_KEY};
use super::support::{account, error_code, expected_arn, message_of, xml_element};

/// The class this endpoint names a credential that resolves to no principal by on its JSON
/// request form: the class an `awsJson` front door gives a credential that is not valid where
/// it was presented. Spelled out here rather than imported, because the NAME is the
/// requirement.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries, as AWS words it: fixed text naming nothing of the
/// request, so a caller presenting a credential this account will not accept learns nothing
/// about the account from it.
const INVALID_TOKEN_SENTENCE: &str = "The security token included in the request is invalid.";

/// The status it carries.
const FORBIDDEN: u16 = 403;

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// A document allowing every Amazon SQS and AWS STS action, so nothing a row observes is
/// decided by a missing grant.
fn allow_everything() -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{"Effect": "Allow", "Action": ["sqs:*", "sts:*"], "Resource": "*"}],
    })
}

/// A trust policy letting the account assume the role.
fn trust_policy() -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// What became of the identity behind the credential a row presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The identity is still held, so the credential resolves.
    Held,
    /// The account moved the access key's `Status` off `Active`.
    Deactivated,
    /// The account deleted the identity the credential speaks for.
    Deleted,
}

/// One row of the credential table: the kind of credential, what became of the identity
/// behind it, and whether the call it signs is served.
struct CredentialRow {
    case: &'static str,
    name: &'static str,
    /// How the credential is minted, and what withdrawing it does.
    kind: Kind,
    standing: Standing,
    served: bool,
}

/// The kinds of credential a request to this endpoint can present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The account's own published credential, which no call of a caller's can withdraw.
    AccountOwn,
    /// An IAM user's long-term access key.
    LongTerm,
    /// A `GetSessionToken` session, which stands on the IAM user that minted it.
    SessionToken,
    /// An `AssumeRole` session, which stands on the role it was assumed from.
    AssumedRole,
}

/// Mint the credential a row presents and bring the identity behind it to the row's standing,
/// answering the access key id to sign with.
async fn credential(emulator: &Emulator, row: &CredentialRow) -> String {
    match row.kind {
        Kind::AccountOwn => OWNER_KEY.to_string(),
        Kind::LongTerm => {
            let (_, key) = emulator
                .user(row.case, row.name, Some(&allow_everything()), &[])
                .await;
            withdraw_user(emulator, row, &key).await;
            key
        }
        Kind::SessionToken => {
            let (_, key) = emulator
                .user(row.case, row.name, Some(&allow_everything()), &[])
                .await;
            let session = session_token(emulator, row.case, &key).await;
            withdraw_user(emulator, row, &key).await;
            session
        }
        Kind::AssumedRole => {
            let session = assumed_role_session(emulator, row.case, row.name).await;
            if row.standing == Standing::Deleted {
                emulator
                    .iam(
                        row.case,
                        "DeleteRolePolicy",
                        &[
                            ("RoleName", row.name.to_string()),
                            ("PolicyName", "granted".to_string()),
                        ],
                    )
                    .await;
                emulator
                    .iam(
                        row.case,
                        "DeleteRole",
                        &[("RoleName", row.name.to_string())],
                    )
                    .await;
            }
            session
        }
    }
}

/// Bring the IAM user `row.name` to the row's standing: its key deactivated, or the user (and
/// the key it holds) deleted.
async fn withdraw_user(emulator: &Emulator, row: &CredentialRow, access_key_id: &str) {
    match row.standing {
        Standing::Held => {}
        Standing::Deactivated => {
            emulator
                .iam(
                    row.case,
                    "UpdateAccessKey",
                    &[
                        ("UserName", row.name.to_string()),
                        ("AccessKeyId", access_key_id.to_string()),
                        ("Status", "Inactive".to_string()),
                    ],
                )
                .await;
        }
        Standing::Deleted => {
            emulator
                .iam(
                    row.case,
                    "DeleteUserPolicy",
                    &[
                        ("UserName", row.name.to_string()),
                        ("PolicyName", "inline".to_string()),
                    ],
                )
                .await;
            emulator
                .iam(
                    row.case,
                    "DeleteAccessKey",
                    &[
                        ("UserName", row.name.to_string()),
                        ("AccessKeyId", access_key_id.to_string()),
                    ],
                )
                .await;
            emulator
                .iam(
                    row.case,
                    "DeleteUser",
                    &[("UserName", row.name.to_string())],
                )
                .await;
        }
    }
}

/// A `GetSessionToken` session of the IAM user holding `access_key_id`, minted with that
/// user's own long-term credential as AWS requires, and answered as its access key id.
async fn session_token(emulator: &Emulator, case: &str, access_key_id: &str) -> String {
    let (status, body) = emulator
        .query_as(access_key_id, "sts", "2011-06-15", "GetSessionToken", &[])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetSessionToken to succeed, got {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: GetSessionToken answered {body}"))
}

/// A role allowed every Amazon SQS action, assumed by the account, answered as the session's
/// access key id.
async fn assumed_role_session(emulator: &Emulator, case: &str, role_name: &str) -> String {
    emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust_policy().to_string()),
            ],
        )
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", "granted".to_string()),
                ("PolicyDocument", allow_everything().to_string()),
            ],
        )
        .await;
    let (status, body) = emulator
        .query_as(
            OWNER_KEY,
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                (
                    "RoleArn",
                    format!("arn:aws:iam::{}:role/{role_name}", account()),
                ),
                ("RoleSessionName", "probe".to_string()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AssumeRole to succeed, got {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered {body}"))
}

/// RULE 1: a credential that resolves to no principal of this account is refused ahead of
/// every operation, as an unresolved credential rather than as an authorization denial.
#[tokio::test]
async fn a_credential_that_resolves_to_nobody_is_refused_before_any_operation() {
    let rows = [
        CredentialRow {
            case: "the account's own published credential",
            name: "unused",
            kind: Kind::AccountOwn,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a long-term key of a user the account still holds",
            name: "withdrawn-live-user",
            kind: Kind::LongTerm,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a long-term key the account has deactivated",
            name: "withdrawn-inactive-user",
            kind: Kind::LongTerm,
            standing: Standing::Deactivated,
            served: false,
        },
        CredentialRow {
            case: "a session token of a user the account still holds",
            name: "withdrawn-live-session",
            kind: Kind::SessionToken,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a session token of a user the account has deleted",
            name: "withdrawn-deleted-user",
            kind: Kind::SessionToken,
            standing: Standing::Deleted,
            served: false,
        },
        CredentialRow {
            case: "a session of a role the account still holds",
            name: "withdrawn-live-role",
            kind: Kind::AssumedRole,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a session of a role the account has deleted",
            name: "withdrawn-deleted-role",
            kind: Kind::AssumedRole,
            standing: Standing::Deleted,
            served: false,
        },
    ];

    for row in &rows {
        let emulator = Emulator::new();
        let url = emulator.queue(row.case, "withdrawn-credentials").await;
        let key = credential(&emulator, row).await;
        // Both halves of this endpoint's surface: a report of the queue and a data-plane
        // send, because the rule is about the credential and not about the operation.
        let calls: [(&str, Value); 2] = [
            (
                "GetQueueAttributes",
                json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
            ),
            (
                "SendMessage",
                json!({"QueueUrl": url, "MessageBody": "probe"}),
            ),
        ];
        for (operation, body) in calls {
            let (status, answered) = emulator.sqs(&key, operation, &body).await;
            if row.served {
                assert_eq!(
                    status, 200,
                    "case {:?} ({operation}): expected the call to be served, got {status} with \
                     {answered}",
                    row.case
                );
                continue;
            }
            let observed = (status, error_code(&answered), message_of(&answered));
            let expected = (
                FORBIDDEN,
                UNRECOGNIZED_CLIENT.to_string(),
                INVALID_TOKEN_SENTENCE.to_string(),
            );
            assert_eq!(
                observed, expected,
                "case {:?} ({operation}): expected the unresolved-credential refusal, got \
                 {observed:?} with {answered}",
                row.case
            );
        }
    }
}

/// One row of the stored-principal table: the statements the queue policy carries, and what
/// each principal value must read back as once the entities named below are deleted.
struct PrincipalRow {
    case: &'static str,
    /// The statements, built from the live ARNs of the user and the role this row makes.
    statements: fn(&str, &str) -> Value,
    /// The values the read must report, built from the user's and the role's unique ids and
    /// their ARNs.
    expected: fn(&Held) -> Vec<String>,
}

/// The unique ids the account holds the entities a row names under, which are what a stored
/// principal naming one of them reads back as while that entity is gone.
struct Held {
    user_id: String,
    role_id: String,
}

/// Every `AWS` principal value `document` names, in the order it names them.
fn principal_values(document: &str) -> Vec<String> {
    let parsed: Value = serde_json::from_str(document).unwrap_or(Value::Null);
    let mut named = Vec::new();
    let statements = parsed
        .get("Statement")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for statement in statements {
        for element in ["Principal", "NotPrincipal"] {
            let Some(aws) = statement.get(element).and_then(|value| value.get("AWS")) else {
                continue;
            };
            match aws {
                Value::String(value) => named.push(value.clone()),
                Value::Array(values) => named.extend(
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string),
                ),
                _ => {}
            }
        }
    }
    named
}

/// RULE 2: a stored `Principal` naming an IAM entity of this account reads back as that
/// entity's unique id while the account holds no entity at that ARN, and as the ARN again
/// once it holds one there.
#[tokio::test]
async fn a_stored_principal_reads_back_as_the_unique_id_of_the_entity_that_is_gone() {
    let rows = [
        PrincipalRow {
            case: "a user principal, alone",
            statements: |user, _role| json!([statement("Principal", json!(user))]),
            expected: |held| vec![held.user_id.clone()],
        },
        PrincipalRow {
            case: "a role principal, alone",
            statements: |_user, role| json!([statement("Principal", json!(role))]),
            expected: |held| vec![held.role_id.clone()],
        },
        PrincipalRow {
            case: "both, in one list",
            statements: |user, role| json!([statement("Principal", json!([user, role]))]),
            expected: |held| vec![held.user_id.clone(), held.role_id.clone()],
        },
        PrincipalRow {
            case: "a user principal under the complement element",
            statements: |user, _role| json!([statement("NotPrincipal", json!(user))]),
            expected: |held| vec![held.user_id.clone()],
        },
        PrincipalRow {
            case: "the values the rule does not touch: the account's root and the wildcard",
            statements: |_user, _role| {
                json!([statement(
                    "Principal",
                    json!([format!("arn:aws:iam::{}:root", account()), "*"])
                )])
            },
            expected: |_held| {
                vec![format!("arn:aws:iam::{}:root", account()), "*".to_string()]
            },
        },
        PrincipalRow {
            case: "one statement per entity, so the walk reaches both",
            statements: |user, role| {
                json!([
                    statement("Principal", json!(user)),
                    statement("Principal", json!(role)),
                ])
            },
            expected: |held| vec![held.user_id.clone(), held.role_id.clone()],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let queue = format!("stored-principals-{index}");
        let url = emulator.queue(row.case, &queue).await;
        let user_name = format!("stored-user-{index}");
        let role_name = format!("stored-role-{index}");
        let created = emulator
            .iam(
                row.case,
                "CreateUser",
                &[("UserName", user_name.clone())],
            )
            .await;
        let user_arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {:?}: CreateUser answered {created}", row.case));
        let user_id = xml_element(&created, "UserId")
            .unwrap_or_else(|| panic!("case {:?}: CreateUser answered {created}", row.case));
        let created = emulator
            .iam(
                row.case,
                "CreateRole",
                &[
                    ("RoleName", role_name.clone()),
                    ("AssumeRolePolicyDocument", trust_policy().to_string()),
                ],
            )
            .await;
        let role_arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {:?}: CreateRole answered {created}", row.case));
        let role_id = xml_element(&created, "RoleId")
            .unwrap_or_else(|| panic!("case {:?}: CreateRole answered {created}", row.case));
        let held = Held { user_id, role_id };

        let document = json!({
            "Version": POLICY_VERSION,
            "Statement": (row.statements)(&user_arn, &role_arn),
        });
        emulator.set_policy(row.case, &url, &document).await;

        // While both entities are held, the read reports the ARNs the caller submitted.
        let stored = emulator.attributes(row.case, &url).await;
        let reported = principal_values(
            stored
                .get("Policy")
                .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case)),
        );
        let submitted = principal_values(&document.to_string());
        assert_eq!(
            reported, submitted,
            "case {:?}: while the entities are held the read must report the ARNs submitted, \
             got {reported:?}",
            row.case
        );

        // Both entities away, which is what makes the stored values read back as their ids.
        emulator
            .iam(
                row.case,
                "DeleteUser",
                &[("UserName", user_name.clone())],
            )
            .await;
        emulator
            .iam(
                row.case,
                "DeleteRole",
                &[("RoleName", role_name.clone())],
            )
            .await;
        let stored = emulator.attributes(row.case, &url).await;
        let reported = principal_values(
            stored
                .get("Policy")
                .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case)),
        );
        let expected = (row.expected)(&held);
        assert_eq!(
            reported, expected,
            "case {:?}: expected the deleted entities' unique ids, got {reported:?}",
            row.case
        );

        // And an entity created at the same ARN again is a DIFFERENT principal, carrying a new
        // unique id, so the stored statement keeps naming the entity that is gone.
        emulator
            .iam(
                row.case,
                "CreateUser",
                &[("UserName", user_name.clone())],
            )
            .await;
        emulator
            .iam(
                row.case,
                "CreateRole",
                &[
                    ("RoleName", role_name.clone()),
                    ("AssumeRolePolicyDocument", trust_policy().to_string()),
                ],
            )
            .await;
        let stored = emulator.attributes(row.case, &url).await;
        let reported = principal_values(
            stored
                .get("Policy")
                .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case)),
        );
        assert_eq!(
            reported, expected,
            "case {:?}: an entity created again at the ARN is another principal, so the stored \
             statement must keep naming the deleted entity's unique id, got {reported:?}",
            row.case
        );
        // The queue the suite acted on is the one it made, which the ARN it reports states.
        let arn = stored.get("QueueArn").map(String::as_str);
        assert_eq!(
            arn,
            Some(expected_arn(&queue).as_str()),
            "case {:?}: expected the queue's own ARN, got {arn:?}",
            row.case
        );
    }
}

/// One statement naming `named` under `element`, granting a send on every resource — the
/// shape every row above varies the principal of.
fn statement(element: &str, named: Value) -> Value {
    json!({
        "Effect": "Allow",
        element: {"AWS": named},
        "Action": "sqs:SendMessage",
        "Resource": "*",
    })
}
