// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SENTENCE a lookup-table write naming BOTH of a table's content
//! sources is refused with.
//!
//! The rule, stated one level above the request that shows it: a lookup table is filled from
//! exactly ONE content source — it is created "by uploading CSV data or from CloudWatch Logs
//! query results" and updated by "replacing all of its content with new CSV data or CloudWatch
//! Logs query results" — so a write naming `tableBody` beside `queryId`, and a write naming
//! NEITHER, each break that one rule and are refused with the service's one fixed sentence for
//! it, with nothing of the request in it, under the `InvalidParameterException` these operations
//! model for a parameter specified incorrectly; and the refusal writes nothing.
//!
//! The rows span what the rule generalises over rather than the one request a report cites: both
//! operations that write a table's content, both ways the number of sources is wrong, bodies
//! differing in column count, in data-row count and in encoding width, and query ids differing in
//! the query they name — the sentence carries none of them, so every row reads the same.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::lookup_table_arn;

use crate::harness::{Logs, REGION};

/// The two operations that write a lookup table's content, and the read a refused write is
/// proved to have changed nothing through.
const CREATE: &str = "CreateLookupTable";
const UPDATE: &str = "UpdateLookupTable";
const GET: &str = "GetLookupTable";

/// The code these operations answer a parameter they will not take with
/// (`smithy_query(query="operation",operation="CreateLookupTable,UpdateLookupTable")` ->
/// `InvalidParameterException`, errorKind client, httpError 400).
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence a write naming the wrong NUMBER of content sources is refused with: FIXED
/// text for that class — the two member names are part of the rule it states and nothing of the
/// request appears in it — written out here rather than read from the crate, so the wording
/// itself is what the rows pin.
const ONE_SOURCE: &str = "Exactly one of tableBody or queryId must be provided, but not both";

/// The table the update rows address, whose content a refused update must leave alone.
const HELD: &str = "exclusion_held";

/// The CSV body that table is created with.
const HELD_BODY: &str = "user,tier\nalice,gold\n";

/// Stand up the held table and answer its ARN.
async fn held_table(logs: &Logs) -> String {
    let created = logs
        .ok(
            CREATE,
            &json!({"lookupTableName": HELD, "tableBody": HELD_BODY}),
        )
        .await;
    created["lookupTableArn"]
        .as_str()
        .unwrap_or_else(|| panic!("a create answers lookupTableArn, got {created}"))
        .to_string()
}

/// The CSV bodies and the query ids the rows pair, spanning the forms each member takes.
fn sources() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "one column and one data row",
            "user\nalice\n",
            "11112222-3333-4444-5555-666677778888",
        ),
        (
            "several columns and no data row",
            "user,tier,region",
            "aaaabbbb-cccc-4ddd-8eee-ffff00001111",
        ),
        (
            "many data rows under CRLF terminators",
            "user,tier\r\nalice,gold\r\nbob,silver\r\ncarol,bronze\r\n",
            "99998888-7777-4666-8555-444433332222",
        ),
        (
            "a multibyte body, whose byte count is not its character count",
            "user,note\nalice,\u{00e9}t\u{00e9}\n",
            "12345678-90ab-4cde-8f01-234567890abc",
        ),
    ]
}

/// RULE: a lookup-table write that does not name EXACTLY ONE content source is refused with the
/// service's fixed sentence for that rule, under the parameter error these operations model —
/// naming both and naming neither, through the create and through the update alike.
#[tokio::test]
async fn a_write_outside_one_content_source_is_refused_with_the_exclusion_sentence() {
    let logs = Logs::new();
    let held = held_table(&logs).await;

    for (position, (case, table_body, query_id)) in sources().into_iter().enumerate() {
        let created_name = format!("exclusion_refused_{position}");
        let requests: [(&str, &str, Value); 4] = [
            (
                "both sources",
                CREATE,
                json!({
                    "lookupTableName": &created_name,
                    "tableBody": table_body,
                    "queryId": query_id,
                }),
            ),
            (
                "both sources",
                UPDATE,
                json!({
                    "lookupTableArn": &held,
                    "tableBody": table_body,
                    "queryId": query_id,
                }),
            ),
            // Neither source: the same rule broken the other way, so the same sentence. The
            // create still names the table and the update still names one, so nothing but the
            // count of sources is missing.
            (
                "neither source",
                CREATE,
                json!({"lookupTableName": &created_name, "description": case}),
            ),
            (
                "neither source",
                UPDATE,
                json!({"lookupTableArn": &held, "description": case}),
            ),
        ];
        for (named, operation, body) in requests {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, ONE_SOURCE),
                "case {case:?} with {named} ({operation}): expected ({INVALID_PARAMETER}, \
                 {ONE_SOURCE:?}), got ({code}, {message:?})"
            );
        }

        // The refused create stored no table under the name it named: nothing is readable at
        // the ARN that name would carry.
        let (code, _message) = logs
            .refusal(
                GET,
                &json!({"lookupTableArn": lookup_table_arn(REGION, &created_name)}),
            )
            .await;
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: a refused create stores no table, got {code}"
        );

        // And the refused update replaced nothing: the held table still carries its own body.
        let read = logs.ok(GET, &json!({"lookupTableArn": &held})).await;
        assert_eq!(
            read["tableBody"].as_str(),
            Some(HELD_BODY),
            "case {case:?}: a refused update replaces no content, got {read}"
        );
    }
}

/// What the rule does NOT refuse: a write naming exactly one source. A body alone creates the
/// table (the held table itself) and a body alone replaces its content, so the refusals above
/// turn on the NUMBER of sources named and not on either member.
#[tokio::test]
async fn one_content_source_on_its_own_is_taken() {
    let logs = Logs::new();
    let held = held_table(&logs).await;

    let replacement = "user,tier\nbob,silver\ncarol,bronze\n";
    logs.ok(
        UPDATE,
        &json!({"lookupTableArn": &held, "tableBody": replacement}),
    )
    .await;
    let read = logs.ok(GET, &json!({"lookupTableArn": &held})).await;
    assert_eq!(
        read["tableBody"].as_str(),
        Some(replacement),
        "case \"a body alone\": the update replaced the content, got {read}"
    );
}
