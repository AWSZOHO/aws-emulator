// SPDX-License-Identifier: CC0-1.0

//! The stack policy DOCUMENT a request submits, read for what it says before it is stored —
//! over the awsQuery wire.
//!
//! RULE: every operation that takes a stack policy reads the document's CONTENT when the
//! request submits it, and a body that is not a policy document — one that is not a JSON
//! object, or whose statements do not each state an `Effect` the policy language defines, the
//! actions they govern and the principal they apply to — is a 400 `ValidationError` naming
//! which of the policies the request carried, with nothing of the document in it; the call
//! writes nothing, so no stack is minted, no stored policy is replaced and no stack operation
//! is recorded for it.
//!
//! The rows differ along what the rule generalises over: WHICH clause of the grammar the
//! document breaks (not JSON at all, JSON that is no object, no statement, a statement that is
//! no object, an undefined `Effect`, no action, no principal, an undefined policy version),
//! and WHICH submission point the document reaches — the policy a create leaves on the new
//! stack, the one an update leaves on the stack, the one that governs that single update, and
//! the one `SetStackPolicy` sets. The documents the grammar ADMITS are the second test's
//! rows, so the rule is not read as refusing everything.

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{call, create_stack, member, refusal, router_with_engine, xml_text};
use crate::stack_lifecycle::describe_stack;

/// The template the stacks of this suite carry: one parameter, whose value an update changes.
fn template(value: &str) -> String {
    format!(
        r#"{{"Resources":{{"Free":{{"Type":"AWS::SSM::Parameter",
             "Properties":{{"Type":"String","Value":"{value}"}}}}}}}}"#
    )
}

/// The document the live stack of this suite carries, which no refusal may replace: a policy
/// allowing every update action on every resource.
const CARRIED: &str =
    r#"{"Statement":[{"Effect":"Allow","Action":"Update:*","Principal":"*","Resource":"*"}]}"#;

/// The stack the `SetStackPolicy` and `UpdateStack` rows act on.
const LIVE_STACK: &str = "policy-document-live";

/// The name the refused `CreateStack` rows name, which must still be nobody's stack after
/// them.
const NEVER_CREATED: &str = "policy-document-never-created";

/// One body the grammar refuses, and the clause of it the body breaks.
struct Invalid {
    case: &'static str,
    body: &'static str,
}

/// The bodies that are no stack policy document, one per clause of the policy grammar: the
/// document's own form, and then each element a statement has to state.
///
/// Source: the IAM JSON policy language's grammar as `services/common`'s one reading of it
/// states the clauses — the reading every policy document of this emulator is held to — and
/// the stack policy documentation's own statement form (`Effect`, `Action`, `Principal`,
/// `Resource`).
fn invalid_bodies() -> Vec<Invalid> {
    vec![
        Invalid {
            case: "text that is not JSON at all",
            body: "not a policy",
        },
        Invalid {
            case: "JSON that is not an object",
            body: r#"["Statement"]"#,
        },
        Invalid {
            case: "an object declaring no statement",
            body: r#"{"Note":"nothing is protected"}"#,
        },
        Invalid {
            case: "an empty statement list",
            body: r#"{"Statement":[]}"#,
        },
        Invalid {
            case: "a statement that is not an object",
            body: r#"{"Statement":["Update:*"]}"#,
        },
        Invalid {
            case: "a statement whose Effect is neither Allow nor Deny",
            body: r#"{"Statement":[{"Effect":"Maybe","Action":"Update:*","Principal":"*",
                "Resource":"*"}]}"#,
        },
        Invalid {
            case: "a statement declaring no Effect",
            body: r#"{"Statement":[{"Action":"Update:*","Principal":"*","Resource":"*"}]}"#,
        },
        Invalid {
            case: "a statement naming no Action or NotAction",
            body: r#"{"Statement":[{"Effect":"Deny","Principal":"*","Resource":"*"}]}"#,
        },
        Invalid {
            case: "a statement naming no Principal or NotPrincipal",
            body: r#"{"Statement":[{"Effect":"Deny","Action":"Update:*","Resource":"*"}]}"#,
        },
        Invalid {
            case: "a document declaring a policy version the language does not define",
            body: r#"{"Version":"2525-01-01","Statement":[{"Effect":"Deny",
                "Action":"Update:*","Principal":"*","Resource":"*"}]}"#,
        },
    ]
}

/// One submission point: the operation, the member the document is given on, the members the
/// call needs beside it, and the sentence that operation words for a document it will not
/// take.
struct Submission {
    action: &'static str,
    policy_member: &'static str,
    head: Vec<(String, String)>,
    /// The message AWS words for THIS member, spelled out rather than built, so what the row
    /// asserts is the wording.
    message: &'static str,
}

fn submissions() -> Vec<Submission> {
    vec![
        Submission {
            action: "CreateStack",
            policy_member: "StackPolicyBody",
            head: vec![
                member("StackName", NEVER_CREATED),
                member("TemplateBody", &template("v1")),
            ],
            message: "Error validating stack policy to be applied after stack creation: \
                      Invalid stack policy",
        },
        Submission {
            action: "UpdateStack",
            policy_member: "StackPolicyBody",
            head: vec![
                member("StackName", LIVE_STACK),
                member("TemplateBody", &template("v2")),
            ],
            message: "Error validating stack policy to be applied after stack update: \
                      Invalid stack policy",
        },
        Submission {
            action: "UpdateStack",
            policy_member: "StackPolicyDuringUpdateBody",
            head: vec![
                member("StackName", LIVE_STACK),
                member("TemplateBody", &template("v3")),
            ],
            message: "Error validating stack policy during update: Invalid stack policy",
        },
        Submission {
            action: "SetStackPolicy",
            policy_member: "StackPolicyBody",
            head: vec![member("StackName", LIVE_STACK)],
            message: "Error validating stack policy: Invalid stack policy",
        },
    ]
}

/// `GetStackPolicy`'s document for one stack.
async fn stored_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    stack: &str,
) -> Option<String> {
    let (_, body) = call(router, "GetStackPolicy", &[member("StackName", stack)]).await;
    xml_text(&body, "StackPolicyBody")
}

#[tokio::test]
async fn a_body_that_is_no_stack_policy_document_is_refused_wherever_it_is_submitted() {
    let (router, engine) = router_with_engine();

    let (code, body) = create_stack(
        &router,
        LIVE_STACK,
        &template("v1"),
        &[member("StackPolicyBody", CARRIED)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case \"the stack the refusals act on\": expected it to be created, got {code} {body}"
    );
    settle_the_store(&router, &engine).await;
    let (code, settled) = describe_stack(&router, LIVE_STACK).await;
    assert_eq!(
        code, 200,
        "case \"the stack the refusals act on\": expected it to be described, got {code} \
         {settled}"
    );
    let status_before = xml_text(&settled, "StackStatus");
    let operation_before = xml_text(&settled, "OperationType");

    for submission in submissions() {
        for invalid in invalid_bodies() {
            let case = format!(
                "{}({}): {}",
                submission.action, submission.policy_member, invalid.case
            );
            let mut members = submission.head.clone();
            members.push(member(submission.policy_member, invalid.body));
            let (code, body) = call(&router, submission.action, &members).await;
            assert_eq!(
                code, 400,
                "case {case:?}: expected the document to be refused, got {code} {body}"
            );
            let (error_code, message) = refusal(&body);
            assert_eq!(
                error_code, "ValidationError",
                "case {case:?}: expected a ValidationError, got {error_code:?} {body}"
            );
            assert_eq!(
                message, submission.message,
                "case {case:?}: expected {:?}, got {message:?}",
                submission.message
            );
            // Nothing the refused call named was written: the stack keeps the policy it
            // carried, and no stack was minted for the name the refused create named.
            let stored = stored_policy(&router, LIVE_STACK).await;
            assert_eq!(
                stored.as_deref(),
                Some(CARRIED),
                "case {case:?}: the stack must keep the policy it carried, got {stored:?}"
            );
            let (code, body) = describe_stack(&router, NEVER_CREATED).await;
            assert_eq!(
                code, 400,
                "case {case:?}: the refused create must have minted no stack, got {code} \
                 {body}"
            );
        }
    }

    // A refused call is no operation on the stack either: the stack reports the status and
    // the last operation it had before them, so a client polling it sees no update in
    // flight.
    let (code, after) = describe_stack(&router, LIVE_STACK).await;
    assert_eq!(
        code, 200,
        "case \"after the refusals\": expected the stack to be described, got {code} {after}"
    );
    assert_eq!(
        xml_text(&after, "StackStatus"),
        status_before,
        "case \"after the refusals\": expected the status it settled on {status_before:?}, got \
         {after}"
    );
    assert_eq!(
        xml_text(&after, "OperationType"),
        operation_before,
        "case \"after the refusals\": expected the last operation to still be \
         {operation_before:?}, got {after}"
    );
}

/// One document the grammar admits, and what makes it a form of its own.
struct Valid {
    case: &'static str,
    body: &'static str,
}

/// The documents a stack policy may be written as, spanning the forms the grammar admits:
/// the statement as a list or as the object itself, one statement or several, the complement
/// spellings of the two pattern elements, a statement conditioned on the one documented
/// condition key, and the current policy version declared explicitly.
///
/// Source: the stack policy documentation's statement elements (`Effect`, `Action`/`NotAction`,
/// `Principal`, `Resource`/`NotResource`, `Condition` on `ResourceType`) and the policy
/// language's own `Version`.
fn valid_bodies() -> Vec<Valid> {
    vec![
        Valid {
            case: "one statement in a list",
            body: CARRIED,
        },
        Valid {
            case: "the statement written as the object itself",
            body: r#"{"Statement":{"Effect":"Deny","Action":"Update:Delete","Principal":"*",
                "Resource":"*"}}"#,
        },
        Valid {
            case: "several statements, the second protecting one logical id",
            body: r#"{"Statement":[{"Effect":"Allow","Action":"Update:*","Principal":"*",
                "Resource":"*"},{"Effect":"Deny","Action":"Update:Replace","Principal":"*",
                "Resource":"LogicalResourceId/Free"}]}"#,
        },
        Valid {
            case: "the complement spellings of the action and the resource",
            body: r#"{"Statement":[{"Effect":"Deny","NotAction":"Update:Modify",
                "Principal":"*","NotResource":"LogicalResourceId/Free"}]}"#,
        },
        Valid {
            case: "a statement conditioned on the resource type",
            body: r#"{"Statement":[{"Effect":"Allow","Action":["Update:Modify",
                "Update:Replace"],"Principal":"*","Resource":"*",
                "Condition":{"StringEquals":{"ResourceType":["AWS::SSM::Parameter"]}}}]}"#,
        },
        Valid {
            case: "the current policy version declared explicitly",
            body: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
                "Action":"Update:*","Principal":"*","Resource":"*"}]}"#,
        },
    ]
}

#[tokio::test]
async fn a_document_the_policy_grammar_admits_is_stored_and_read_back_verbatim() {
    let (router, engine) = router_with_engine();
    let stack = "policy-document-admitted";

    let (code, body) = create_stack(&router, stack, &template("v1"), &[]).await;
    assert_eq!(
        code, 200,
        "case \"the stack the documents are set on\": expected it to be created, got {code} \
         {body}"
    );
    settle_the_store(&router, &engine).await;

    for (at, valid) in valid_bodies().into_iter().enumerate() {
        let case = valid.case;
        // The create path takes the same documents, each on a stack of its own, so what the
        // row shows is the DOCUMENT and not the operation that carried it.
        let created = format!("policy-document-created-{at}");
        let (code, body) = create_stack(
            &router,
            &created,
            &template("v1"),
            &[member("StackPolicyBody", valid.body)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to take the document, got {code} {body}"
        );
        let stored = stored_policy(&router, &created).await;
        assert_eq!(
            stored.as_deref(),
            Some(valid.body),
            "case {case:?}: expected the created stack to carry the document, got {stored:?}"
        );

        let (code, body) = call(
            &router,
            "SetStackPolicy",
            &[
                member("StackName", stack),
                member("StackPolicyBody", valid.body),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected SetStackPolicy to take the document, got {code} {body}"
        );
        let stored = stored_policy(&router, stack).await;
        assert_eq!(
            stored.as_deref(),
            Some(valid.body),
            "case {case:?}: expected the document that was set to be the one reported back, \
             got {stored:?}"
        );
    }
    settle_the_store(&router, &engine).await;
}
