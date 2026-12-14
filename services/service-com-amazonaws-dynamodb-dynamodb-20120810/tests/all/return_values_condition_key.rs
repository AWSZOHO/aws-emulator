// SPDX-License-Identifier: CC0-1.0

//! The `dynamodb:ReturnValues` condition key: what a write asked to be given back of the
//! item's PRIOR state, as a policy clause decides it.
//!
//! RULE pinned here: **a request that carries a return-values parameter answers for
//! `dynamodb:ReturnValues` with the value it asked for — the `ReturnValues` of a write that
//! has one, and the `ReturnValuesOnConditionCheckFailure` of a transactional action, which is
//! the only return-values parameter such an action carries — and a request that names none
//! answers with that parameter's documented default, `NONE` ("If ReturnValues is not
//! specified, or if its value is NONE, then nothing is returned"). So an `Allow` conditioned
//! on `dynamodb:ReturnValues` equal to `NONE` admits exactly the calls that ask for nothing
//! of the prior item and refuses the ones that ask for it, and a refused call writes
//! nothing.**
//!
//! The rows span the operations that carry the parameter (`PutItem`, `UpdateItem`,
//! `DeleteItem`, and a transaction's `ConditionCheck`) and the values they may ask for
//! (absent, `NONE`, and each of the enum's reading values the operation admits).

use serde_json::json;

use crate::emulator::{error_code, message};
use crate::least_privilege_roles::{
    ddb_as, ddb_ok_as, emulator_with_iam, no_grant, policy, refusal, session_principal, table_arn,
    AMBIENT_KEY, POLICY_VERSION,
};

/// The table the rows write to.
const TABLE: &str = "ReturnValuesConditioned";

/// The role every row signs as, and the inline policy it carries: every item action the rows
/// perform, admitted only where the call asks for nothing of the item's prior state.
const ROLE: &str = "ddb-return-values-none";

/// The policy document that role carries.
fn conditioned_on_none() -> String {
    policy(json!([{
        "Effect": "Allow",
        "Action": [
            "dynamodb:PutItem",
            "dynamodb:UpdateItem",
            "dynamodb:DeleteItem",
            "dynamodb:ConditionCheckItem",
        ],
        "Resource": table_arn(TABLE),
        "Condition": {"StringEquals": {"dynamodb:ReturnValues": "NONE"}},
    }]))
}

/// Create the table and store the guard item a `ConditionCheck` targets, as the account's own
/// credential.
async fn seeded(router: &smithy_server_runtime::MultiServiceRouter) {
    ddb_ok_as(
        router,
        AMBIENT_KEY,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let described = ddb_ok_as(
            router,
            AMBIENT_KEY,
            "DescribeTable",
            json!({"TableName": TABLE}),
        )
        .await;
        if described["Table"]["TableStatus"] == json!("ACTIVE") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the table must settle, last {described}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    ddb_ok_as(
        router,
        AMBIENT_KEY,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "guard"}, "v": {"S": "held"}}}),
    )
    .await;
}

/// Whether the item `key` names is stored, read back as the account's own credential so the
/// read itself is not what the policy under test decides.
async fn stored(router: &smithy_server_runtime::MultiServiceRouter, key: &str) -> bool {
    let read = ddb_ok_as(
        router,
        AMBIENT_KEY,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": key}}, "ConsistentRead": true}),
    )
    .await;
    read.get("Item").is_some()
}

#[tokio::test]
async fn a_write_is_admitted_by_what_it_asked_to_be_given_back() {
    let router = emulator_with_iam();
    seeded(&router).await;
    let key = crate::least_privilege_roles::assumed_session(
        &router,
        "a grant conditioned on ReturnValues NONE",
        ROLE,
        Some(&conditioned_on_none()),
    )
    .await;
    assert_eq!(
        POLICY_VERSION, "2012-10-17",
        "the document under test states the policy language version"
    );

    // Each row: the operation, the value it asks for (`None` for a request that names the
    // member at all), the IAM action the clause admits, and whether the policy admits it.
    let rows: [(&str, &str, Option<&str>, &str, bool); 8] = [
        ("a put asking for nothing", "PutItem", None, "dynamodb:PutItem", true),
        ("a put asking for NONE", "PutItem", Some("NONE"), "dynamodb:PutItem", true),
        (
            "a put asking for the item it replaced",
            "PutItem",
            Some("ALL_OLD"),
            "dynamodb:PutItem",
            false,
        ),
        ("an update asking for nothing", "UpdateItem", None, "dynamodb:UpdateItem", true),
        (
            "an update asking for the attributes it overwrote",
            "UpdateItem",
            Some("UPDATED_OLD"),
            "dynamodb:UpdateItem",
            false,
        ),
        (
            "an update asking for the item it wrote",
            "UpdateItem",
            Some("ALL_NEW"),
            "dynamodb:UpdateItem",
            false,
        ),
        ("a delete asking for nothing", "DeleteItem", None, "dynamodb:DeleteItem", true),
        (
            "a delete asking for the item it removed",
            "DeleteItem",
            Some("ALL_OLD"),
            "dynamodb:DeleteItem",
            false,
        ),
    ];

    for (at, (case, operation, asked_for, action, admitted)) in rows.iter().enumerate() {
        let item_key = format!("row-{at}");
        let mut request = json!({"TableName": TABLE});
        match *operation {
            "PutItem" => request["Item"] = json!({"pk": {"S": item_key}, "v": {"S": "written"}}),
            _ => request["Key"] = json!({"pk": {"S": item_key}}),
        }
        if *operation == "UpdateItem" {
            request["UpdateExpression"] = json!("SET v = :v");
            request["ExpressionAttributeValues"] = json!({":v": {"S": "written"}});
        }
        if let Some(asked_for) = asked_for {
            request["ReturnValues"] = json!(asked_for);
        }

        let (status, answered) = ddb_as(&router, &key, operation, request.clone()).await;
        if *admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the clause admits a call asking for nothing of the prior item, \
                 got {status} with {answered}"
            );
            // ...and the write really happened, which is what makes the refusals below about
            // the clause rather than about a write nothing performed.
            if *operation != "DeleteItem" {
                assert!(
                    stored(&router, &item_key).await,
                    "case {case:?}: the admitted write must be stored"
                );
            }
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "AccessDeniedException"),
            "case {case:?}: expected the denial of {action}, got {status} with {answered}"
        );
        assert_eq!(
            message(&answered),
            refusal(
                &session_principal(ROLE),
                action,
                &table_arn(TABLE),
                &no_grant(action),
            ),
            "case {case:?}: the refusal is built from the request, got {:?}",
            message(&answered)
        );
        assert!(
            !stored(&router, &item_key).await,
            "case {case:?}: a refused write stores nothing"
        );
    }
}

#[tokio::test]
async fn a_transaction_is_admitted_by_what_its_condition_check_asked_for() {
    let router = emulator_with_iam();
    seeded(&router).await;
    let key = crate::least_privilege_roles::assumed_session(
        &router,
        "a grant conditioned on ReturnValues NONE",
        ROLE,
        Some(&conditioned_on_none()),
    )
    .await;

    // The transaction a row sends: a check of the guard item asking for `asked_for` of it,
    // and a put of `written` beside it.
    let transaction = |asked_for: &str, written: &str| {
        json!({"TransactItems": [
            {"ConditionCheck": {
                "TableName": TABLE,
                "Key": {"pk": {"S": "guard"}},
                "ConditionExpression": "attribute_exists(pk)",
                "ReturnValuesOnConditionCheckFailure": asked_for,
            }},
            {"Put": {"TableName": TABLE, "Item": {"pk": {"S": written}, "v": {"S": "committed"}}}},
        ]})
    };

    // The check that asks for nothing of the item it tests is admitted, and the transaction
    // commits: its put reads back.
    let committed = ddb_as(
        &router,
        &key,
        "TransactWriteItems",
        transaction("NONE", "txn-none"),
    )
    .await;
    assert_eq!(
        committed.0, 200,
        "a check asking for nothing of the item it tests is admitted, got {committed:?}"
    );
    assert!(
        stored(&router, "txn-none").await,
        "the admitted transaction commits its put"
    );

    // The same transaction asking for the item's prior state falls outside the clause: it is
    // refused, naming the action the check performs, and its put is NOT applied.
    let (status, refused) = ddb_as(
        &router,
        &key,
        "TransactWriteItems",
        transaction("ALL_OLD", "txn-all-old"),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "AccessDeniedException"),
        "a check asking for the item's prior state is refused, got {status} with {refused}"
    );
    assert_eq!(
        message(&refused),
        refusal(
            &session_principal(ROLE),
            "dynamodb:ConditionCheckItem",
            &table_arn(TABLE),
            &no_grant("dynamodb:ConditionCheckItem"),
        ),
        "the refusal names the action the check performs, got {:?}",
        message(&refused)
    );
    assert!(
        !stored(&router, "txn-all-old").await,
        "the refused transaction applies none of its writes"
    );
}
