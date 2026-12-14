// SPDX-License-Identifier: CC0-1.0

//! WHICH RESOURCE a Contributor Insights call is authorized against.
//!
//! Two rules are pinned here.
//!
//! 1. **A control-plane call that names a secondary INDEX acts on that index's own ARN**
//!    (`<tableArn>/index/<IndexName>`), not on the table's: an index is a resource of its own
//!    in this service's IAM namespace, so a grant written about the table alone answers the
//!    table-level call and is refused for the index-level one, while a grant naming both
//!    answers both. The rows span the two operations that name an index
//!    (`DescribeContributorInsights`, `UpdateContributorInsights`), the two grants (table
//!    only, table and index) and the two resources a call may address (the table, the index).
//! 2. **`ListContributorInsights` supports no resource-level permission**: the request IAM
//!    decides acts on the all-resources wildcard, so only a grant whose `Resource` covers `*`
//!    admits it — a grant scoped to the table's ARN or to the account's table namespace does
//!    not, however the request narrows what it reports — and the refusal names the account's
//!    whole table namespace rather than any one table.
//!
//! Every refusal is HTTP 400 `AccessDeniedException` carrying the standard IAM sentence built
//! from the request: the calling principal, the action and the resource.

use serde_json::json;

use crate::emulator::{error_code, message};
use crate::least_privilege_roles::{
    allow, assumed_session, ddb_as, ddb_ok_as, emulator_with_iam, index_arn, no_grant, policy,
    refusal, session_principal, table_arn, table_namespace, AMBIENT_KEY,
};

/// The table the rows address, and the global secondary index on it.
const TABLE: &str = "CiAuthorized";
const INDEX: &str = "by-region";

/// The two operations that name a secondary index of a table, with the IAM action each
/// performs (`smithy_query(query="list_operations")`).
const INDEX_NAMING: [(&str, &str); 2] = [
    (
        "DescribeContributorInsights",
        "dynamodb:DescribeContributorInsights",
    ),
    (
        "UpdateContributorInsights",
        "dynamodb:UpdateContributorInsights",
    ),
];

/// The body one of those operations takes for the table, or for the index beside it.
fn body(operation: &str, index: Option<&str>) -> serde_json::Value {
    let mut request = json!({"TableName": TABLE});
    if let Some(index) = index {
        request["IndexName"] = json!(index);
    }
    if operation == "UpdateContributorInsights" {
        request["ContributorInsightsAction"] = json!("ENABLE");
    }
    request
}

/// Create the table the rows address, with its global secondary index, and wait for it to
/// serve: a setting is configured on a table that is usable.
async fn active_table(router: &smithy_server_runtime::MultiServiceRouter) {
    ddb_ok_as(
        router,
        AMBIENT_KEY,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "region", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "region", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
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
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the table must settle, last {described}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn an_index_naming_call_is_authorized_on_the_indexs_own_arn() {
    let router = emulator_with_iam();
    active_table(&router).await;

    // The two grants the rule is about: one naming the table alone, one naming the table and
    // the index beside it. Both carry every action under test, so what differs between the
    // rows is the RESOURCE each grant covers.
    let actions = json!([
        "dynamodb:DescribeContributorInsights",
        "dynamodb:UpdateContributorInsights",
    ]);
    let table_only = assumed_session(
        &router,
        "a grant on the table alone",
        "ci-table-only",
        Some(&allow(actions.clone(), json!([table_arn(TABLE)]))),
    )
    .await;
    let table_and_index = assumed_session(
        &router,
        "a grant on the table and the index",
        "ci-table-and-index",
        Some(&allow(
            actions,
            json!([table_arn(TABLE), index_arn(TABLE, INDEX)]),
        )),
    )
    .await;

    for (operation, action) in INDEX_NAMING {
        // The TABLE-level call is answered under either grant: both name the table's ARN,
        // which is what a call naming no index acts on.
        for (case, key) in [
            ("the table-only grant", &table_only),
            ("the table-and-index grant", &table_and_index),
        ] {
            let answered = ddb_ok_as(&router, key, operation, body(operation, None)).await;
            assert_eq!(
                answered["TableName"],
                json!(TABLE),
                "case {case:?} / {operation} on the table: expected the setting of {TABLE}, got \
                 {answered}"
            );
        }

        // The INDEX-level call is answered only under the grant that names the index's own
        // ARN...
        let answered = ddb_ok_as(
            &router,
            &table_and_index,
            operation,
            body(operation, Some(INDEX)),
        )
        .await;
        assert_eq!(
            answered["IndexName"],
            json!(INDEX),
            "case the table-and-index grant / {operation} on the index: expected the index's own \
             setting, got {answered}"
        );

        // ...and refused under the one that names the table alone, with the sentence built
        // from the request: the principal, the action and the INDEX's ARN.
        let (status, refused) = ddb_as(
            &router,
            &table_only,
            operation,
            body(operation, Some(INDEX)),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "AccessDeniedException"),
            "case the table-only grant / {operation} on the index: expected the denial of \
             {action}, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            refusal(
                &session_principal("ci-table-only"),
                action,
                &index_arn(TABLE, INDEX),
                &no_grant(action),
            ),
            "case the table-only grant / {operation} on the index: the refusal names the index \
             the call addressed, got {:?}",
            message(&refused)
        );
    }
}

#[tokio::test]
async fn the_listing_is_authorized_against_the_all_resources_wildcard() {
    let router = emulator_with_iam();
    active_table(&router).await;
    let action = "dynamodb:ListContributorInsights";

    // The rows differ along the RESOURCE the grant covers — the one table the listing can
    // narrow itself to, the account's table namespace, the all-resources wildcard, and a
    // wildcard allow with an explicit deny over it — and each is driven both narrowed to the
    // table and over the whole namespace, which the grant may not depend on.
    let rows: [(&str, &str, Option<String>, bool); 5] = [
        ("a role the account grants nothing", "ci-list-none", None, false),
        (
            "a grant scoped to the table's own ARN",
            "ci-list-table",
            Some(allow(json!(action), json!([table_arn(TABLE)]))),
            false,
        ),
        (
            "a grant scoped to the account's table namespace",
            "ci-list-namespace",
            Some(allow(json!(action), json!(table_namespace()))),
            false,
        ),
        (
            "a grant on every resource",
            "ci-list-wildcard",
            Some(allow(json!(action), json!("*"))),
            true,
        ),
        (
            "an explicit deny over a wildcard allow",
            "ci-list-denied",
            Some(policy(json!([
                {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
                {"Effect": "Deny", "Action": action, "Resource": "*"},
            ]))),
            false,
        ),
    ];

    for (case, role, document, served) in rows {
        let key = assumed_session(&router, case, role, document.as_deref()).await;
        for (narrowed, request) in [
            ("narrowed to the table", json!({"TableName": TABLE})),
            ("over the whole namespace", json!({})),
        ] {
            let (status, answered) =
                ddb_as(&router, &key, "ListContributorInsights", request.clone()).await;
            if served {
                assert_eq!(
                    status, 200,
                    "case {case:?} {narrowed}: a grant covering every resource admits the \
                     listing, got {status} with {answered}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "AccessDeniedException"),
                "case {case:?} {narrowed}: expected the denial of {action}, got {status} with \
                 {answered}"
            );
            // Whatever the request narrowed its report to, the refusal names the account's
            // table namespace: the call acts on no one table.
            let reason = if role == "ci-list-denied" {
                "with an explicit deny in an identity-based policy".to_string()
            } else {
                no_grant(action)
            };
            assert_eq!(
                message(&answered),
                refusal(
                    &session_principal(role),
                    action,
                    &table_namespace(),
                    &reason,
                ),
                "case {case:?} {narrowed}: the refusal names the table namespace, got {:?}",
                message(&answered)
            );
            assert!(
                !message(&answered).contains(&format!("table/{TABLE}")),
                "case {case:?} {narrowed}: the refusal must name no single table, got {:?}",
                message(&answered)
            );
        }
    }
}
