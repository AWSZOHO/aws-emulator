// SPDX-License-Identifier: CC0-1.0

//! The sentence this service's NEWEST generation of paginated reads refuses a `nextToken` it
//! cannot resume the enumeration from with.
//!
//! RULE: a paginated read whose modelled error set is the AWS-standard one —
//! `AccessDeniedException`, `InternalServerException`, `ThrottlingException` and
//! `ValidationException`
//! (`smithy_query(query="operation",operation="ListScheduledQueries,GetScheduledQueryHistory,ListSourcesForS3TableIntegration")`)
//! — mints and reads its page token through the pagination machinery of that generation, and so
//! refuses a token it cannot read back into a position in the enumeration the request describes
//! as a DECODING failure of that machinery: HTTP 400, `ValidationException`, and the sentence
//! whose fixed prefix is `Pagination token exception in operation '` and whose fixed suffix is
//! `': decoding error; possible tampering detected`, quoting between them the enumeration the
//! token was presented to. The older reads of this service word the same condition their own way,
//! whatever error shape they model.
//!
//! The table spans what the rule generalises over: each of the three reads of that generation,
//! each with the members it needs to get as far as its token, against every form a token takes
//! that such a read cannot place — not this service's envelope at all, a single character, a long
//! run of text, an envelope carrying another operation's cursor kind, a token another read of the
//! same generation really minted, and a token this read itself minted for a DIFFERENT filtering of
//! its own enumeration. The tokens each read does issue are walked to the end in the same suite,
//! so a read that refused every token could not pass, and two reads of the older generation —
//! one of each of the error sets they model — pin that their own sentences are unchanged.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    INVALID_DELIVERY_NEXT_TOKEN_MESSAGE, INVALID_NEXT_TOKEN_MESSAGE,
};

use crate::harness::{now_ms, Logs, REGION};

/// The reads of the newest generation, which the rule is about.
const LIST_QUERIES: &str = "ListScheduledQueries";
const HISTORY: &str = "GetScheduledQueryHistory";
const LIST_SOURCES: &str = "ListSourcesForS3TableIntegration";

/// The operations the corpus every case reads is written through.
const CREATE_QUERY: &str = "CreateScheduledQuery";
const ASSOCIATE: &str = "AssociateSourceToS3TableIntegration";

/// The code the newest generation answers for a parameter it will not accept.
const VALIDATION: &str = "ValidationException";

/// The code the older reads answer for one.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The FIXED text of the pagination-token decoding exception, written out here rather than read
/// from the service, so that a change to either half of the sentence fails this suite.
const DECODING_PREFIX: &str = "Pagination token exception in operation '";
const DECODING_SUFFIX: &str = "': decoding error; possible tampering detected";

/// The sentence `operation` refuses an unresumable token with: the fixed text, with the
/// enumeration the token was presented to quoted between its halves.
fn decoding_exception(operation: &str) -> String {
    format!("{DECODING_PREFIX}{operation}{DECODING_SUFFIX}")
}

/// The log group every scheduled query below reads.
const GROUP: &str = "/aws/emulator/page-token-decoding";

/// The role every scheduled query below executes under.
const ROLE: &str = "arn:aws:iam::000000000000:role/scheduled-query-execution";

/// The names the scheduled queries are created under, in the ascending order the listing
/// reports them in. Three of them, so a page of one leaves two pages behind it.
const QUERY_NAMES: [&str; 3] = ["token-a", "token-b", "token-c"];

/// The data sources associated with the integration below, so its listing also pages.
const SOURCE_NAMES: [&str; 3] = ["cloudtrail", "vpcflow", "waf"];

/// The S3 Table Integration every `ListSourcesForS3TableIntegration` case reads.
const INTEGRATION: &str = "page-token-lake";

/// Create [`QUERY_NAMES`], every one of them DISABLED so that no run falls due while the suite
/// reads the listing, and associate [`SOURCE_NAMES`] with [`INTEGRATION`]. Answers the ARN that
/// is the handle on that integration.
async fn seed(logs: &Logs) -> String {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    for name in QUERY_NAMES {
        logs.ok(
            CREATE_QUERY,
            &json!({
                "name": name,
                "queryLanguage": "CWLI",
                "queryString": "stats count(*) by bin(5m)",
                "scheduleExpression": "cron(30 4 ? * MON *)",
                "startTimeOffset": 600,
                "state": "DISABLED",
                "executionRoleArn": ROLE,
                "logGroupIdentifiers": [GROUP],
            }),
        )
        .await;
    }

    let integration_arn = crate::harness::seed_s3_table_integration(logs, REGION, INTEGRATION);
    for name in SOURCE_NAMES {
        logs.ok(
            ASSOCIATE,
            &json!({
                "integrationArn": integration_arn,
                "dataSource": {"name": name, "type": name},
            }),
        )
        .await;
    }
    integration_arn
}

/// The `nextToken` one answered page carries, or `None` when the page ends the walk.
fn token_of(page: &Value) -> Option<String> {
    page.get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `nextToken` of a page that must carry one.
fn issued_token(case: &str, page: &Value) -> String {
    token_of(page).unwrap_or_else(|| {
        panic!("case {case:?}: a page with more to come carries a nextToken, got {page}")
    })
}

/// A window that covers every instant a history record can fall at, in the epoch milliseconds
/// `GetScheduledQueryHistory` states its window in.
fn whole_window() -> (i64, i64) {
    (0, now_ms() + 24 * 60 * 60 * 1_000)
}

/// One read of the newest generation: the operation, and the members it needs to get as far as
/// its `nextToken`.
struct Read {
    operation: &'static str,
    body: Value,
}

/// Every read of the newest generation, with a request that reaches its page token.
fn reads(integration_arn: &str) -> Vec<Read> {
    let (start_time, end_time) = whole_window();
    vec![
        Read {
            operation: LIST_QUERIES,
            body: json!({"maxResults": 1}),
        },
        Read {
            operation: HISTORY,
            body: json!({
                "identifier": QUERY_NAMES[0],
                "startTime": start_time,
                "endTime": end_time,
                "maxResults": 1,
            }),
        },
        Read {
            operation: LIST_SOURCES,
            body: json!({"integrationArn": integration_arn, "maxResults": 1}),
        },
    ]
}

/// Every read of the newest generation refuses a `nextToken` it cannot resume from with the
/// pagination machinery's decoding exception, naming itself between the sentence's fixed halves.
#[tokio::test]
async fn an_unresumable_token_is_refused_with_the_decoding_exception() {
    let logs = Logs::new();
    let integration_arn = seed(&logs).await;

    // Two tokens this service really minted, each a position in an enumeration OTHER than the
    // one every case below asks to resume: one of the scheduled-query listing filtered to the
    // disabled queries, one of the association listing of the integration.
    let filtered = logs
        .ok(
            LIST_QUERIES,
            &json!({"state": "DISABLED", "maxResults": 1}),
        )
        .await;
    let filtered_token = issued_token("a listing filtered to the disabled queries", &filtered);
    let sources_page = logs
        .ok(
            LIST_SOURCES,
            &json!({"integrationArn": integration_arn, "maxResults": 1}),
        )
        .await;
    let sources_token = issued_token("a first page of one association", &sources_page);

    // The forms a token takes that these reads cannot place. A token one of them really minted
    // for the very enumeration a case asks to resume is a token that DOES resume it, so the row
    // that carries one names the read it resumes and is not presented to it.
    let unusable: Vec<(String, String, Option<&str>)> = vec![
        (
            "a value that is not this service's token at all".to_string(),
            "$$not-an-issued-token$$".to_string(),
            None,
        ),
        ("a single character".to_string(), "x".to_string(), None),
        ("a long run of text".to_string(), "z".repeat(300), None),
        (
            "an envelope carrying another cursor kind".to_string(),
            // The hex envelope of `{"kind":"Other"}`, so the token decodes and still names no
            // enumeration of the read it is presented to.
            "7b226b696e64223a224f74686572227d".to_string(),
            None,
        ),
        (
            "a token the scheduled-query listing minted for another filtering".to_string(),
            filtered_token,
            // Minted under a `state` filter and presented without one below, so it names another
            // enumeration of that listing too.
            None,
        ),
        (
            "a token the association listing minted".to_string(),
            sources_token,
            Some(LIST_SOURCES),
        ),
    ];

    for Read { operation, body } in reads(&integration_arn) {
        let expected = decoding_exception(operation);
        for (form, token, resumes) in &unusable {
            if *resumes == Some(operation) {
                continue;
            }
            let case = format!("{operation}: {form}");
            let mut request = body.clone();
            request["nextToken"] = json!(token);
            let (code, message) = logs.refusal(operation, &request).await;
            assert_eq!(
                code, VALIDATION,
                "case {case:?}: expected {VALIDATION}, got {code} saying {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            assert!(
                message.starts_with(DECODING_PREFIX) && message.ends_with(DECODING_SUFFIX),
                "case {case:?}: the fixed text surrounds the operation, got {message:?}"
            );
        }
    }
}

/// The tokens these reads DO issue resume the enumeration they were minted for: a page of one
/// walks the whole enumeration, reporting every item once and repeating none, so the refusals
/// above are of tokens this service never issued rather than of pagination itself.
#[tokio::test]
async fn an_issued_token_resumes_the_enumeration_it_was_minted_for() {
    let logs = Logs::new();
    let integration_arn = seed(&logs).await;

    // (case, operation, the request a page of one is read with, the member the page reports its
    // items under, how many items the whole enumeration holds)
    let walks: Vec<(&str, &str, Value, &str, usize)> = vec![
        (
            "every scheduled query the account holds",
            LIST_QUERIES,
            json!({"maxResults": 1}),
            "scheduledQueries",
            QUERY_NAMES.len(),
        ),
        (
            "the scheduled queries one filter selects",
            LIST_QUERIES,
            json!({"state": "DISABLED", "maxResults": 1}),
            "scheduledQueries",
            QUERY_NAMES.len(),
        ),
        (
            "every association of one integration",
            LIST_SOURCES,
            json!({"integrationArn": integration_arn, "maxResults": 1}),
            "sources",
            SOURCE_NAMES.len(),
        ),
    ];

    for (case, operation, body, items, held) in walks {
        let mut collected: Vec<Value> = Vec::new();
        let mut next_token: Option<String> = None;
        // One page per item plus the page that ends the walk, which bounds it whatever the
        // service answers.
        for _ in 0..=held {
            let mut request = body.clone();
            if let Some(token) = &next_token {
                request["nextToken"] = json!(token);
            }
            let page = logs.ok(operation, &request).await;
            let listed = page
                .get(items)
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: a page carries {items}, got {page}"))
                .clone();
            assert!(
                listed.len() <= 1,
                "case {case:?}: a page of one holds at most one item, got {page}"
            );
            collected.extend(listed);
            next_token = token_of(&page);
            if next_token.is_none() {
                break;
            }
        }
        assert!(
            next_token.is_none(),
            "case {case:?}: the walk terminates, got {} items and the token {next_token:?}",
            collected.len()
        );
        assert_eq!(
            collected.len(),
            held,
            "case {case:?}: expected {held} items over the walk, got {collected:?}"
        );
        let mut rendered: Vec<String> = collected.iter().map(Value::to_string).collect();
        rendered.sort();
        rendered.dedup();
        assert_eq!(
            rendered.len(),
            collected.len(),
            "case {case:?}: the walk repeats no item, got {collected:?}"
        );
    }
}

/// The reads of the OLDER generations keep the sentences their own surfaces word this condition
/// with — including one that models the same `ValidationException`, so the sentence follows the
/// read's generation rather than the error shape it travels under.
#[tokio::test]
async fn the_older_reads_keep_their_own_sentence() {
    let logs = Logs::new();

    // (case, operation, the code it refuses under, the sentence it refuses with)
    let older: [(&str, &str, &str, &str); 2] = [
        (
            "a log-group listing of the service's own parameter-error set",
            "DescribeLogGroups",
            INVALID_PARAMETER,
            INVALID_NEXT_TOKEN_MESSAGE,
        ),
        (
            "a delivery enumeration, which models ValidationException as well",
            "DescribeDeliveries",
            VALIDATION,
            INVALID_DELIVERY_NEXT_TOKEN_MESSAGE,
        ),
    ];

    for (case, operation, code_expected, expected) in older {
        let (code, message) = logs
            .refusal(operation, &json!({"nextToken": "$$not-an-issued-token$$"}))
            .await;
        assert_eq!(
            code, code_expected,
            "case {case:?}: expected {code_expected}, got {code} saying {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.starts_with(DECODING_PREFIX),
            "case {case:?}: the newest generation's sentence is not this read's, got {message:?}"
        );
    }
}
