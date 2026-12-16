// SPDX-License-Identifier: CC0-1.0

//! What IAM's BARE WILDCARD names in a queue policy's action element, and what a statement
//! stating it is in force for.
//!
//! The rule under test: **`*` on its own is IAM's name for EVERY action, so a queue policy
//! whose `Action` (or `NotAction`) states it is a document this service accepts, and the
//! statement it belongs to is in force for every operation of this service** — exactly as the
//! same value is for the set of actions a queue may be opened for
//! (`AddPermissionRequest$Actions`, which takes `*` beside the service's own action names).
//! It is not a spelling to be matched against a published action name, the way a partial
//! wildcard (`sqs:Send*`) is, but a name for the whole set, so nothing about which actions
//! this service publishes bears on whether a document may state it.
//!
//! That matters for the shape every data-perimeter and account-delegation document is written
//! in — `{"Effect": "Deny", "NotPrincipal": …, "Action": "*", "Resource": "*"}` — which states
//! the bare wildcard because it is about every action of every service the document could
//! reach, not about this service's list. A write of it that is refused leaves the queue
//! carrying whatever policy it had, so the document a client believes it attached decides
//! nothing and every later call is answered by the previous one.
//!
//! The rows span what the rule generalises over: which element states the wildcard (`Action`,
//! `NotAction`), the effect the statement states, how it names the principal (the session, the
//! role behind it, and the `NotPrincipal` form that excepts the caller's own levels), and
//! WHICH operation the call then makes — a send, an attribute read, a tag write and a receive,
//! so a grant or a deny the wildcard carries is observed over four different actions rather
//! than one.
//!
//! The principals are made through IAM's and STS's own operations and every call presents a
//! credential's access key id the way a client does; the harness is
//! [`super::queue_policy_authorization`]'s, shared rather than re-derived.

use serde_json::{json, Value};

use super::queue_policy_authorization::{denial, policy, Emulator, SESSION_NAME};
use super::support::{account, expected_arn};

/// The ARN STS reports for a session of the role called `role_name`.
fn session_arn(role_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{SESSION_NAME}",
        account()
    )
}

/// The ARN that names the account itself — the spelling a document delegating to the account
/// names it by, and one of the levels a `NotPrincipal` excepting the caller lists.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", account())
}

/// One operation a row's document is observed over: the name the call is made under, the
/// request body built from the queue's url, and the action a refusal of it names.
struct Probe {
    operation: &'static str,
    body: fn(&str) -> Value,
    named_action: &'static str,
}

/// The four operations every row is observed over — a send, an attribute read, a tag write and
/// a receive — so a statement stating the bare wildcard is seen to cover actions of different
/// kinds rather than the one the document was written for.
const PROBES: &[Probe] = &[
    Probe {
        operation: "SendMessage",
        body: |url| json!({"QueueUrl": url, "MessageBody": "under the bare wildcard"}),
        named_action: "sqs:sendmessage",
    },
    Probe {
        operation: "GetQueueAttributes",
        body: |url| json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
        named_action: "sqs:getqueueattributes",
    },
    Probe {
        operation: "TagQueue",
        body: |url| json!({"QueueUrl": url, "Tags": {"team": "payments"}}),
        named_action: "sqs:tagqueue",
    },
    Probe {
        operation: "ReceiveMessage",
        body: |url| json!({"QueueUrl": url}),
        named_action: "sqs:receivemessage",
    },
];

/// What every probed call under a row's document must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The policies in force allow it.
    Allowed,
    /// An explicit `Deny` of the queue's own policy covers it.
    ExplicitlyDenied,
    /// Nothing in force grants the action.
    NotAllowed,
}

/// One row: the case, whether the caller's role carries an identity grant of its own, the
/// statements the queue policy carries — built from the session's ARN, the role's ARN and the
/// queue's ARN — and what every probed call must then answer.
struct Row {
    case: &'static str,
    identity_grant: bool,
    statements: fn(&str, &str, &str) -> Value,
    outcome: Outcome,
}

/// The rows of the table (see the module docs).
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The grant every operation is reached by: one statement naming the session and
            // stating the bare wildcard, with no identity grant anywhere, so the queue's own
            // policy is the only thing that can allow any of the four calls.
            case: "a grant to the session stating the bare wildcard",
            identity_grant: false,
            statements: |session, _role, arn| {
                json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": session},
                    "Action": "*",
                    "Resource": arn,
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // The same grant naming the ROLE the session is of, which is the other spelling a
            // document names that principal by.
            case: "a grant to the role stating the bare wildcard",
            identity_grant: false,
            statements: |_session, role, arn| {
                json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": role},
                    "Action": "*",
                    "Resource": arn,
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // A deny over every action and every resource, which the caller's own identity
            // grant does not lift: an explicit deny in the resource-based policy wins.
            case: "a deny of every principal stating the bare wildcard",
            identity_grant: true,
            statements: |_session, _role, _arn| {
                json!([{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "*",
                    "Resource": "*",
                }])
            },
            outcome: Outcome::ExplicitlyDenied,
        },
        Row {
            // The data-perimeter shape: deny everyone EXCEPT the account and the role, which
            // are two of the levels the caller is named at, so the deny does not cover it and
            // its own identity grant stands.
            case: "a deny excepting the account and the role, stating the bare wildcard",
            identity_grant: true,
            statements: |_session, role, _arn| {
                json!([{
                    "Effect": "Deny",
                    "NotPrincipal": {"AWS": [account_root(), role]},
                    "Action": "*",
                    "Resource": "*",
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // The same shape excepting the SESSION alone, the third level the caller is named
            // at: still not covered by the deny.
            case: "a deny excepting the session alone, stating the bare wildcard",
            identity_grant: true,
            statements: |session, _role, _arn| {
                json!([{
                    "Effect": "Deny",
                    "NotPrincipal": {"AWS": [session]},
                    "Action": "*",
                    "Resource": "*",
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // The same shape excepting a principal the caller is NOT: every level of the
            // caller is outside the exception, so the deny covers every one of its calls.
            case: "a deny excepting another principal, stating the bare wildcard",
            identity_grant: true,
            statements: |_session, _role, _arn| {
                json!([{
                    "Effect": "Deny",
                    "NotPrincipal": {"AWS": [format!("arn:aws:iam::{}:root", "210987654321")]},
                    "Action": "*",
                    "Resource": "*",
                }])
            },
            outcome: Outcome::ExplicitlyDenied,
        },
        Row {
            // `NotAction` stating the bare wildcard is the complement of every action, which
            // is no action at all: the document is accepted and the grant it states covers
            // nothing, so the calls fall to the implicit deny.
            case: "a grant whose NotAction states the bare wildcard",
            identity_grant: false,
            statements: |session, _role, arn| {
                json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": session},
                    "NotAction": "*",
                    "Resource": arn,
                }])
            },
            outcome: Outcome::NotAllowed,
        },
    ]
}

/// RULE: a queue policy may state IAM's bare `*` as its action element, and the statement that
/// states it is in force for every operation of this service (see the module docs).
#[tokio::test]
async fn the_bare_wildcard_names_every_action_of_a_queue_policy() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let name = format!("bare-wildcard-{index}");
        let url = emulator.queue(case, &name).await;
        let arn = expected_arn(&name);
        let role_name = format!("bare-wildcard-caller-{index}");
        let (role_arn, key) = emulator.assumed_role(case, &role_name, &[]).await;
        if row.identity_grant {
            emulator
                .iam(
                    case,
                    "PutRolePolicy",
                    &[
                        ("RoleName", role_name.clone()),
                        ("PolicyName", "inline".to_string()),
                        (
                            "PolicyDocument",
                            policy(json!([{
                                "Effect": "Allow",
                                "Action": "sqs:*",
                                "Resource": "*",
                            }]))
                            .to_string(),
                        ),
                    ],
                )
                .await;
        }
        let document = policy((row.statements)(&session_arn(&role_name), &role_arn, &arn));
        // The write itself: a document stating the bare wildcard is one this service stores,
        // so what the calls below are decided by is THIS document and not the policy the
        // queue carried before it.
        emulator.set_policy(case, &url, &document).await;

        for probe in PROBES {
            let reply = emulator
                .sqs(&key, probe.operation, &(probe.body)(&url))
                .await;
            match row.outcome {
                Outcome::Allowed => assert_eq!(
                    reply.0,
                    200,
                    "case {case:?}: {} must be allowed under {document}, got {} with {}",
                    probe.operation,
                    reply.0,
                    reply.1
                ),
                Outcome::ExplicitlyDenied => {
                    let message = denial(case, reply);
                    let expected = format!(
                        "User: {} is not authorized to perform: {} on resource: {arn} with an \
                         explicit deny in a resource-based policy",
                        session_arn(&role_name),
                        probe.named_action
                    );
                    assert_eq!(
                        message, expected,
                        "case {case:?}: {} under {document} must be refused for the deny the \
                         queue's policy states, got {message:?}",
                        probe.operation
                    );
                }
                Outcome::NotAllowed => {
                    let message = denial(case, reply);
                    let expected = format!(
                        "User: {} is not authorized to perform: {} on resource: {arn} because no \
                         identity-based policy allows the {} action",
                        session_arn(&role_name),
                        probe.named_action,
                        probe.named_action
                    );
                    assert_eq!(
                        message, expected,
                        "case {case:?}: {} under {document} must be refused for the grant it does \
                         not make, got {message:?}",
                        probe.operation
                    );
                }
            }
        }
    }
}
