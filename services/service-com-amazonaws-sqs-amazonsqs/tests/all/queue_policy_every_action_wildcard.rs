// SPDX-License-Identifier: CC0-1.0

//! What a queue policy's WILDCARD over every action of this service names, and what a statement
//! stating it is in force for — beside the wildcard a queue policy may NOT state.
//!
//! The rule under test: **a queue policy's action element names actions of THIS service, so the
//! value that covers all of them is the whole-service wildcard `sqs:*`** — a statement stating it
//! is a document this service stores and is in force for every operation of this service, while
//! IAM's bare `*`, which states no service at all, is no action name of this one: a write
//! stating it is refused `InvalidParameterValue` naming that value back, and the document the
//! queue already held stays in force, byte for byte.
//!
//! That matters for the shape every data-perimeter and account-delegation document is written
//! in — `{"Effect": "Deny", "NotPrincipal": …, "Action": "sqs:*", "Resource": "*"}` — because a
//! write that is refused leaves the queue carrying whatever policy it had, so the document a
//! client believes it attached decides nothing and every later call is answered by the previous
//! one. Each row therefore attempts its OWN document twice: once under the bare wildcard, which
//! must be refused and must leave the document the queue already holds in place, and once under
//! the wildcard this service takes, which must be stored and must decide the calls.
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

use super::queue_policy_authorization::{denial, policy, Emulator, OWNER_KEY, SESSION_NAME};
use super::support::{account, error_code, expected_arn, message_of};

/// The wildcard a queue policy's action element may state: it names this service's actions as a
/// SET, rather than by matching their spellings.
const SERVICE_WILDCARD: &str = "sqs:*";

/// IAM's bare wildcard, which states no service and so names no action of this one.
const BARE_WILDCARD: &str = "*";

/// The refusal a queue policy naming `named` where an action name belongs earns: the sentence
/// Amazon SQS words for a value supplied where one of its action names was expected, with the
/// offending value copied back as its only variable part.
fn action_name_refusal(named: &str) -> String {
    format!(
        "Value {named} for parameter ActionName is invalid. Reason: Please refer to the \
         appropriate WSDL for a list of valid actions."
    )
}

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
/// a receive — so a statement stating the whole-service wildcard is seen to cover actions of
/// different kinds rather than the one the document was written for.
const PROBES: &[Probe] = &[
    Probe {
        operation: "SendMessage",
        body: |url| json!({"QueueUrl": url, "MessageBody": "under the service wildcard"}),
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
/// statements the queue policy carries — built from the session's ARN, the role's ARN, the
/// queue's ARN and the wildcard the action element states — and what every probed call must
/// then answer under the wildcard this service takes.
struct Row {
    case: &'static str,
    identity_grant: bool,
    statements: fn(&str, &str, &str, &str) -> Value,
    outcome: Outcome,
}

/// The rows of the table (see the module docs).
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The grant every operation is reached by: one statement naming the session and
            // stating the wildcard, with no identity grant anywhere, so the queue's own
            // policy is the only thing that can allow any of the four calls.
            case: "a grant to the session stating the wildcard",
            identity_grant: false,
            statements: |session, _role, arn, action| {
                json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": session},
                    "Action": action,
                    "Resource": arn,
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // The same grant naming the ROLE the session is of, which is the other spelling a
            // document names that principal by.
            case: "a grant to the role stating the wildcard",
            identity_grant: false,
            statements: |_session, role, arn, action| {
                json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": role},
                    "Action": action,
                    "Resource": arn,
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // A deny over every action and every resource, which the caller's own identity
            // grant does not lift: an explicit deny in the resource-based policy wins.
            case: "a deny of every principal stating the wildcard",
            identity_grant: true,
            statements: |_session, _role, _arn, action| {
                json!([{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": action,
                    "Resource": "*",
                }])
            },
            outcome: Outcome::ExplicitlyDenied,
        },
        Row {
            // The data-perimeter shape: deny everyone EXCEPT the account and the role, which
            // are two of the levels the caller is named at, so the deny does not cover it and
            // its own identity grant stands.
            case: "a deny excepting the account and the role, stating the wildcard",
            identity_grant: true,
            statements: |_session, role, _arn, action| {
                json!([{
                    "Effect": "Deny",
                    "NotPrincipal": {"AWS": [account_root(), role]},
                    "Action": action,
                    "Resource": "*",
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // The same shape excepting the SESSION alone, the third level the caller is named
            // at: still not covered by the deny.
            case: "a deny excepting the session alone, stating the wildcard",
            identity_grant: true,
            statements: |session, _role, _arn, action| {
                json!([{
                    "Effect": "Deny",
                    "NotPrincipal": {"AWS": [session]},
                    "Action": action,
                    "Resource": "*",
                }])
            },
            outcome: Outcome::Allowed,
        },
        Row {
            // The same shape excepting a principal the caller is NOT: every level of the
            // caller is outside the exception, so the deny covers every one of its calls.
            case: "a deny excepting another principal, stating the wildcard",
            identity_grant: true,
            statements: |_session, _role, _arn, action| {
                json!([{
                    "Effect": "Deny",
                    "NotPrincipal": {"AWS": [format!("arn:aws:iam::{}:root", "210987654321")]},
                    "Action": action,
                    "Resource": "*",
                }])
            },
            outcome: Outcome::ExplicitlyDenied,
        },
        Row {
            // `NotAction` stating the wildcard is the complement of every action of this
            // service, which is no action at all: the document is accepted and the grant it
            // states covers nothing, so the calls fall to the implicit deny.
            case: "a grant whose NotAction states the wildcard",
            identity_grant: false,
            statements: |session, _role, arn, action| {
                json!([{
                    "Effect": "Allow",
                    "Principal": {"AWS": session},
                    "NotAction": action,
                    "Resource": arn,
                }])
            },
            outcome: Outcome::NotAllowed,
        },
    ]
}

/// RULE: a queue policy states the wildcard over every action of this service as `sqs:*`, and
/// the statement that states it is in force for every operation of this service; the same
/// document stating IAM's bare `*` is refused when it is written and leaves that policy in
/// force (see the module docs).
#[tokio::test]
async fn the_service_wildcard_names_every_action_of_a_queue_policy() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let name = format!("service-wildcard-{index}");
        let url = emulator.queue(case, &name).await;
        let arn = expected_arn(&name);
        let role_name = format!("service-wildcard-caller-{index}");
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
                                "Action": SERVICE_WILDCARD,
                                "Resource": "*",
                            }]))
                            .to_string(),
                        ),
                    ],
                )
                .await;
        }
        let session = session_arn(&role_name);
        // The document the queue holds while the refused write below is attempted: a plain
        // grant stating this service's wildcard, so a refusal has something to leave in place.
        let held = policy(json!([{
            "Effect": "Allow",
            "Principal": {"AWS": &session},
            "Action": SERVICE_WILDCARD,
            "Resource": &arn,
        }]));
        emulator.set_policy(case, &url, &held).await;

        // The row's own document under IAM's bare wildcard is no document this service stores:
        // the write is refused naming that value, and the document the queue held stays the one
        // in force, byte for byte.
        let refused = policy((row.statements)(&session, &role_arn, &arn, BARE_WILDCARD));
        let (status, body) = emulator
            .sqs(
                OWNER_KEY,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": {"Policy": refused.to_string()}}),
            )
            .await;
        let expected = action_name_refusal(BARE_WILDCARD);
        assert_eq!(
            (status, error_code(&body), message_of(&body)),
            (400, "InvalidParameterValue".to_string(), expected.clone()),
            "case {case:?}: {refused} must be refused reading {expected:?}, got {status} \
             with {body}"
        );
        let attributes = emulator.attributes(case, &url).await;
        assert_eq!(
            attributes.get("Policy").map(String::as_str),
            Some(held.to_string().as_str()),
            "case {case:?}: the refused write must leave the stored document alone, got {:?}",
            attributes.get("Policy")
        );

        // The same document under the wildcard this service DOES take is stored, so what the
        // calls below are decided by is THIS document and not the one the queue held before it.
        let document = policy((row.statements)(&session, &role_arn, &arn, SERVICE_WILDCARD));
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
                        "User: {session} is not authorized to perform: {} on resource: {arn} \
                         with an explicit deny in a resource-based policy",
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
                        "User: {session} is not authorized to perform: {} on resource: {arn} \
                         because no identity-based policy allows the {} action",
                        probe.named_action, probe.named_action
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
