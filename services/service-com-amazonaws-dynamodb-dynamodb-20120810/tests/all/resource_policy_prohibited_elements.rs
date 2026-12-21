// SPDX-License-Identifier: CC0-1.0

//! The policy-language element a resource-based policy of this service may NOT carry.
//!
//! RULE: a resource-based policy "requires a `Principal`" (the IAM policy grammar reference),
//! and the complement form of that element — `NotPrincipal`, which names every principal it
//! does NOT list — is not part of the language this service reads such a document in: a write
//! that carries one is refused `400 ValidationException` with the fixed sentence "One or more
//! parameter values were invalid: Invalid policy document: Has prohibited field " and the
//! prohibited element taken from the submitted document, and NOTHING of the request is
//! stored — so a `CreateTable` refused that way leaves no table behind and a
//! `PutResourcePolicy` refused that way leaves the resource carrying the policy it had.
//!
//! The rows span what the rule generalises over: which `Effect` the statement states, where
//! in the document the element sits (the only statement, the second of two, a statement
//! written as a single object rather than a list), the FORM its value takes (one ARN, a list
//! of them, the wildcard), whether the statement carries a `Condition` beside it, and WHICH
//! write carries the document — `CreateTable$ResourcePolicy` and `PutResourcePolicy`, the two
//! calls that attach one. The controls are the same documents with the element the language
//! does carry, which both writes serve.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok, REGION};

/// The sentence a document carrying a prohibited element is refused with, over the element
/// the submitted document stated.
fn prohibited_field(element: &str) -> String {
    format!(
        "One or more parameter values were invalid: Invalid policy document: Has prohibited \
         field {element}"
    )
}

/// The element the policy language of this resource does not carry.
const PROHIBITED: &str = "NotPrincipal";

/// The element it does, which every control row states instead.
const ADMITTED: &str = "Principal";

/// The action every document here is about — one this service's policies can decide.
const ACTION: &str = "dynamodb:GetItem";

/// A principal of another account, which is admitted as a value whatever this account holds.
const OTHER_PRINCIPAL: &str = "arn:aws:iam::210987654321:role/elsewhere";

/// One row: how the document states the principal element, built over the element name so the
/// prohibited row and its control differ in nothing but that name.
struct Row {
    case: &'static str,
    document: fn(&str) -> Value,
}

/// The rows: each builds a document with `element` in place of the principal element.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Deny naming one principal",
            document: |element| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        element: {"AWS": OTHER_PRINCIPAL},
                        "Action": ACTION,
                        "Resource": "*",
                    }],
                })
            },
        },
        Row {
            case: "a Deny naming a list of principals",
            document: |element| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        element: {"AWS": [OTHER_PRINCIPAL, "arn:aws:iam::210987654321:root"]},
                        "Action": ACTION,
                        "Resource": "*",
                    }],
                })
            },
        },
        Row {
            case: "a Deny of everyone, qualified by a Condition",
            document: |element| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        element: {"AWS": "*"},
                        "Action": ACTION,
                        "Resource": "*",
                        "Condition": {"StringEquals": {"aws:PrincipalAccount": "210987654321"}},
                    }],
                })
            },
        },
        Row {
            case: "the SECOND statement of a document whose first is well formed",
            document: |element| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Deny",
                            "Principal": {"AWS": OTHER_PRINCIPAL},
                            "Action": "dynamodb:PutItem",
                            "Resource": "*",
                        },
                        {
                            "Effect": "Deny",
                            element: {"AWS": OTHER_PRINCIPAL},
                            "Action": ACTION,
                            "Resource": "*",
                        },
                    ],
                })
            },
        },
        Row {
            case: "a statement written as one object rather than a list",
            document: |element| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": {
                        "Effect": "Deny",
                        element: {"AWS": OTHER_PRINCIPAL},
                        "Action": ACTION,
                        "Resource": "*",
                    },
                })
            },
        },
        Row {
            case: "a document stating no Version at all",
            document: |element| {
                json!({
                    "Statement": [{
                        "Effect": "Deny",
                        element: {"AWS": OTHER_PRINCIPAL},
                        "Action": ACTION,
                        "Resource": "*",
                    }],
                })
            },
        },
    ]
}

/// A `CreateTable` body naming `name`, carrying `document` as its `ResourcePolicy`.
fn create_with_policy(name: &str, document: &Value) -> Value {
    json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "ResourcePolicy": document.to_string(),
    })
}

/// A table name made from the case, so each row drives a table of its own.
fn table_name(prefix: &str, case: &str) -> String {
    let mut name = String::from(prefix);
    name.extend(case.chars().map(|character| {
        if character.is_ascii_alphanumeric() {
            character
        } else {
            '-'
        }
    }));
    name.truncate(255);
    name
}

/// The ARN of `table` in this account and Region, as the policy operations address it.
fn table_arn(table: &str) -> String {
    format!(
        "arn:aws:dynamodb:{REGION}:{}:table/{table}",
        engine::emulator_account_id()
    )
}

/// Create one table with no policy, so a `PutResourcePolicy` row has a resource to attach to.
async fn plain_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
}

#[tokio::test]
async fn a_create_carrying_a_prohibited_policy_element_is_refused_and_stores_no_table() {
    let router = emulator();
    for Row { case, document } in rows() {
        let name = table_name("policy-field-", case);
        let (status, refused) =
            call(&router, "CreateTable", create_with_policy(&name, &document(PROHIBITED))).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException".to_string(),
                prohibited_field(PROHIBITED)
            ),
            "case {case:?}: expected the prohibited-field refusal, got {status} with {refused}"
        );

        // The refusal stored nothing, so the table the create would have made is not there.
        let (status, described) = call(&router, "DescribeTable", json!({"TableName": name})).await;
        assert_eq!(
            (status, error_code(&described), message(&described)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found")
            ),
            "case {case:?}: expected no table to have been created, got {status} with \
             {described}"
        );
    }
}

#[tokio::test]
async fn an_attach_carrying_a_prohibited_policy_element_is_refused_and_attaches_nothing() {
    let router = emulator();
    for (row, Row { case, document }) in rows().into_iter().enumerate() {
        let name = format!("policy-field-attach-{row}");
        plain_table(&router, &name).await;
        let arn = table_arn(&name);
        let (status, refused) = call(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": arn, "Policy": document(PROHIBITED).to_string()}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException".to_string(),
                prohibited_field(PROHIBITED)
            ),
            "case {case:?}: expected the prohibited-field refusal, got {status} with {refused}"
        );

        // And the table still carries no policy: the refused attach stored nothing.
        let (status, read) = call(&router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        assert_eq!(
            (status, error_code(&read)),
            (400, "PolicyNotFoundException".to_string()),
            "case {case:?}: expected the resource to carry no policy, got {status} with {read}"
        );
    }
}

#[tokio::test]
async fn the_same_documents_written_with_the_admitted_element_are_served() {
    // The CONTROL: every row again with the element the language does carry, so the refusals
    // above are about that element and not about the documents around it.
    let router = emulator();
    for (row, Row { case, document }) in rows().into_iter().enumerate() {
        let name = format!("policy-field-ok-{row}");
        let created = ok(
            &router,
            "CreateTable",
            create_with_policy(&name, &document(ADMITTED)),
        )
        .await;
        assert_eq!(
            created["TableDescription"]["TableName"],
            json!(name),
            "case {case:?}: the create carrying an admitted document is served, got {created}"
        );

        let attached = format!("policy-field-ok-attach-{row}");
        plain_table(&router, &attached).await;
        let answered = ok(
            &router,
            "PutResourcePolicy",
            json!({
                "ResourceArn": table_arn(&attached),
                "Policy": document(ADMITTED).to_string(),
            }),
        )
        .await;
        assert!(
            answered["RevisionId"].is_string(),
            "case {case:?}: the attach of an admitted document reports its revision, got \
             {answered}"
        );
    }
}
