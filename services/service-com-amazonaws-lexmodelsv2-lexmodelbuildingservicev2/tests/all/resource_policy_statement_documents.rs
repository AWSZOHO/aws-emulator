// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the DOCUMENT `CreateResourcePolicyStatement` writes, and for the
//! policy it writes it into.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the `{resourceArn}` path label and the modelled
//! constraints are exercised exactly as a client sees them. The harness, the bot setup and the
//! statement calls are the other suites', reused rather than copied.
//!
//! THE RULE UNDER TEST: a statement call writes the statement its request describes into the
//! resource policy of the bot or bot alias its `resourceArn` names — adding it to the policy
//! the resource already carries, however that policy came to be there, and creating the policy
//! when the resource carries none — and the statement it writes is the IAM JSON policy
//! statement of that request: the `statementId` as its `Sid`, the `effect` as its `Effect`, the
//! `principal` list as its `Principal` (IAM principals under `AWS`, service principals under
//! `Service`), the `action` list as its `Action`, the `resourceArn` as its `Resource`, and the
//! `condition` map, when the request carries one, as its `Condition`. Each such edit mints the
//! next revision of the policy and leaves every statement already in it where it was.
//!
//! The tables span what the rule generalises over: the kind of resource the policy is attached
//! to (a bot, the alias Amazon Lex keeps for testing it), the kind of principal a statement
//! names (an IAM principal by ARN, an Amazon Web Services service, both kinds at once), how
//! many principals and actions it carries (one, several), the effect it states (`Allow`,
//! `Deny`), and the condition it carries (none, one operator, several operators with several
//! keys).

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;

use crate::bot_lifecycle::{create_bot, create_body, emulator, error_code, text};
use crate::resource_policies::create_policy;
use crate::resource_policy_statements::{
    bot_alias_arn, bot_arn, create_statement, describe_policy, document, held, statement,
};

/// One IAM role of the account this emulator presents, as the modelled `PrincipalArn`
/// (`@pattern("^arn:aws:iam::[0-9]{12}:(root|(user|role)/.*)$")`) spells one.
fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{name}",
        ::emulator_server::emulator_account_id()
    )
}

/// `body` with the `condition` member a statement call may carry.
fn with_condition(body: Value, condition: Value) -> Value {
    let mut body = body;
    body["condition"] = condition;
    body
}

/// One row of the document table: the request a statement call sends, and the `Principal`,
/// `Action` and `Condition` elements the statement it writes has to carry.
struct Written {
    case: &'static str,
    body: Value,
    principal: Value,
    action: Value,
    condition: Option<Value>,
}

/// The rows, spanning the kinds of principal, the counts of principal and action, the two
/// effects and the conditions a statement can carry.
fn rows() -> Vec<Written> {
    let caller = role_arn("lex-caller");
    let auditor = role_arn("lex-auditor");
    // A condition operator and the global condition keys the operation's own documentation
    // names for a service principal (`aws:SourceAccount`, `aws:SourceArn`).
    let account = ::emulator_server::emulator_account_id();
    vec![
        Written {
            case: "one IAM principal, one action, no condition",
            body: statement(
                "oneIamPrincipal",
                "Allow",
                json!([{ "arn": caller }]),
                json!(["lex:DescribeBot"]),
            ),
            principal: json!({ "AWS": caller }),
            action: json!("lex:DescribeBot"),
            condition: None,
        },
        Written {
            case: "one service principal, several actions, one condition operator",
            body: with_condition(
                statement(
                    "oneServicePrincipal",
                    "Allow",
                    json!([{ "service": "lambda.amazonaws.com" }]),
                    json!(["lex:ListIntents", "lex:ListSlots"]),
                ),
                json!({ "StringEquals": { "aws:SourceAccount": account } }),
            ),
            principal: json!({ "Service": "lambda.amazonaws.com" }),
            action: json!(["lex:ListIntents", "lex:ListSlots"]),
            condition: Some(json!({ "StringEquals": { "aws:SourceAccount": account } })),
        },
        Written {
            case: "both kinds of principal at once, several conditions",
            body: with_condition(
                statement(
                    "bothKinds",
                    "Allow",
                    json!([
                        { "arn": caller },
                        { "arn": auditor },
                        { "service": "lex.amazonaws.com" },
                    ]),
                    json!(["lex:DescribeBot", "lex:DescribeBotAlias"]),
                ),
                json!({
                    "StringEquals": { "aws:SourceAccount": account },
                    "ArnLike": { "aws:SourceArn": bot_arn("ANYBOT0000") },
                }),
            ),
            principal: json!({
                "AWS": [caller, auditor],
                "Service": "lex.amazonaws.com",
            }),
            action: json!(["lex:DescribeBot", "lex:DescribeBotAlias"]),
            condition: Some(json!({
                "StringEquals": { "aws:SourceAccount": account },
                "ArnLike": { "aws:SourceArn": bot_arn("ANYBOT0000") },
            })),
        },
        Written {
            case: "a deny of every action of the service",
            body: statement(
                "denyEverything",
                "Deny",
                json!([{ "service": "lambda.amazonaws.com" }]),
                json!(["lex:*"]),
            ),
            principal: json!({ "Service": "lambda.amazonaws.com" }),
            action: json!("lex:*"),
            condition: None,
        },
    ]
}

/// RULE: the statement a create writes into the policy is the IAM JSON policy statement of its
/// request — `Sid`, `Effect`, `Principal`, `Action`, `Resource` and, when the request carried
/// one, `Condition` — and each create mints the next revision of the policy while leaving every
/// statement already in it where it was.
#[tokio::test]
async fn a_created_statement_carries_every_element_its_request_described() {
    let router = emulator();
    let bot_id = create_bot(&router, &create_body("StatementDocumentBot", 300, json!({}))).await;

    // Both kinds of resource a Lex V2 resource policy can be attached to, each carrying its own
    // policy and its own revisions.
    for (resource_case, resource_arn) in [
        ("a bot", bot_arn(&bot_id)),
        (
            "the alias Amazon Lex keeps for testing it",
            bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID),
        ),
    ] {
        let rows = rows();
        for (index, row) in rows.iter().enumerate() {
            let case = format!("{resource_case} / {}", row.case);
            let revision = (index + 1).to_string();
            let (status, answered) = create_statement(&router, &resource_arn, &row.body, None).await;
            assert_eq!(
                (
                    status,
                    text(&answered, "resourceArn"),
                    text(&answered, "revisionId"),
                ),
                (200, resource_arn.clone(), revision.clone()),
                "case {case:?}: the create must answer the resource and the revision it minted, \
                 got {status} {answered:?}"
            );

            let (status, read) = describe_policy(&router, &resource_arn).await;
            assert_eq!(
                (status, text(&read, "revisionId")),
                (200, revision.clone()),
                "case {case:?}: the read must report the policy the create wrote, got {status} \
                 {read:?}"
            );
            let written = document(&read);
            let statement_id = text(&row.body, "statementId");
            let stored = held(&written, &statement_id);
            assert_eq!(
                (
                    stored["Sid"].clone(),
                    stored["Effect"].clone(),
                    stored["Resource"].clone(),
                    stored["Principal"].clone(),
                    stored["Action"].clone(),
                ),
                (
                    json!(statement_id),
                    row.body["effect"].clone(),
                    json!(resource_arn),
                    row.principal.clone(),
                    row.action.clone(),
                ),
                "case {case:?}: the statement must carry what the request described, got \
                 {stored:?}"
            );
            assert_eq!(
                stored.get("Condition").cloned(),
                row.condition.clone(),
                "case {case:?}: the Condition element must be the condition the request carried, \
                 got {stored:?}"
            );

            // Every statement written before this one is still in the policy, unchanged.
            for earlier in rows.iter().take(index) {
                let earlier_id = text(&earlier.body, "statementId");
                assert_ne!(
                    held(&written, &earlier_id),
                    Value::Null,
                    "case {case:?}: {earlier_id:?} must still be in the policy, got {written:?}"
                );
            }
        }
    }
}

/// The sentence a create is refused with when the policy already holds a statement under the
/// name it asked for: fixed text around that `statementId` and the `resourceArn` the REQUEST
/// carried, and no other value.
fn already_exists_sentence(statement_id: &str, resource_arn: &str) -> String {
    format!(
        "There is already a policy statement with the id {statement_id} for resourceArn \
         {resource_arn}. Use another statement id and try your request again."
    )
}

/// RULE: a create adds its statement to the policy the resource already carries, whatever put
/// that policy there — so a document a caller supplied whole keeps its statements, its
/// statement names are the ones a later create is refused for, and a create naming the revision
/// the policy is at is served and mints the next one.
#[tokio::test]
async fn a_statement_is_added_to_the_policy_the_resource_already_carries() {
    let router = emulator();
    let bot_id = create_bot(&router, &create_body("StatementAppendBot", 300, json!({}))).await;
    let caller = role_arn("lex-caller");

    for (resource_case, resource_arn) in [
        ("a bot", bot_arn(&bot_id)),
        (
            "the alias Amazon Lex keeps for testing it",
            bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID),
        ),
    ] {
        // A policy the caller supplied WHOLE, holding one statement of its own.
        let supplied = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "suppliedWhole",
                "Effect": "Allow",
                "Principal": { "AWS": caller },
                "Action": "lex:DescribeBot",
                "Resource": resource_arn,
            }],
        });
        let (status, body) = create_policy(&router, &resource_arn, &supplied).await;
        assert_eq!(
            (status, text(&body, "revisionId")),
            (200, "1".to_string()),
            "case {resource_case:?}: the supplied policy must be stored, got {status} {body:?}"
        );

        // A create naming the revision the policy IS at is served, and mints the next one.
        let appended = statement(
            "appended",
            "Deny",
            json!([{ "service": "lambda.amazonaws.com" }]),
            json!(["lex:DeleteBot"]),
        );
        let (status, body) = create_statement(&router, &resource_arn, &appended, Some("1")).await;
        assert_eq!(
            (status, text(&body, "revisionId")),
            (200, "2".to_string()),
            "case {resource_case:?}: a create at the current revision must be served, got \
             {status} {body:?}"
        );

        // The policy now holds BOTH: the statement the caller supplied and the one appended.
        let (status, read) = describe_policy(&router, &resource_arn).await;
        let written = document(&read);
        assert_eq!(
            (
                status,
                text(&read, "revisionId"),
                held(&written, "suppliedWhole")["Action"].clone(),
                held(&written, "appended")["Effect"].clone(),
            ),
            (200, "2".to_string(), json!("lex:DescribeBot"), json!("Deny")),
            "case {resource_case:?}: both statements must be in the policy, got {written:?}"
        );

        // A name the supplied document already used is the conflicting state the create reports,
        // and the policy is left at the revision it had reached.
        let (status, body) = create_statement(
            &router,
            &resource_arn,
            &statement(
                "suppliedWhole",
                "Allow",
                json!([{ "arn": caller }]),
                json!(["lex:DeleteBot"]),
            ),
            None,
        )
        .await;
        assert_eq!(
            (status, error_code(&body), text(&body, "message")),
            (
                409,
                "ConflictException",
                already_exists_sentence("suppliedWhole", &resource_arn)
            ),
            "case {resource_case:?}: a statement id the policy already holds must be refused, got \
             {status} {body:?}"
        );
        let (_, read) = describe_policy(&router, &resource_arn).await;
        assert_eq!(
            text(&read, "revisionId"),
            "2",
            "case {resource_case:?}: the refused create must have changed nothing, got {read:?}"
        );
    }
}
