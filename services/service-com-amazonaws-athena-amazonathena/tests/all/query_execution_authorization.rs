// SPDX-License-Identifier: CC0-1.0

//! WHO may read, measure or stop a QUERY EXECUTION, driven end to end over the same router
//! the emulator boots (awsJson1_1, `x-amz-target: AmazonAthena.<Operation>`), so what is
//! asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: the operations that address a query execution by its id "require you
//! to have access to the workgroup in which the query ran", and a query execution names no
//! workgroup in the request — so the workgroup is read off the STORED execution and the
//! decision is taken on THAT workgroup's ARN
//! (`arn:aws:athena:<region>:<account>:workgroup/<WorkGroupName>`), out of the identity-based
//! policies in force on the principal the request's access key id speaks for. A single read,
//! a statistics read and a stop of an execution the caller's policies do not cover are
//! answered `AccessDeniedException` (HTTP 400) naming the action asked for, and perform
//! nothing. A BATCH read answers per id instead of refusing the whole request: the executions
//! the caller may read come back in `QueryExecutions`, and every withheld id comes back in
//! `UnprocessedQueryExecutionIds` with `ErrorCode` `UNAUTHORIZED` and the sentence Athena
//! words for that withholding.
//!
//! The user, its access key and its policy live in the IAM store of the SAME shared engine —
//! the store IAM's own handlers write — so the documents under test are the ones
//! `iam:PutUserPolicy` stores. The recording helpers are the workgroup gate's
//! (`crate::work_group_authorization`), so one principal is recorded one way for both.
//!
//! The tables span what the rule generalises over: the OPERATION (every one that addresses an
//! execution by id), the WORKGROUP the addressed execution ran in (the granted one and a
//! non-granted one), the COMPOSITION of a batch (mixed in either order, wholly withheld,
//! wholly permitted, and one naming an id this account minted nothing under), and the
//! DOCUMENT in force (none, an allow scoped to one workgroup's ARN, one scoped to every
//! workgroup, and the account's own published credential, which this gate does not bound).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, call_as, engine_and_router, error_code, ACCOUNT_ACCESS_KEY_ID};
use crate::work_group_authorization::{
    allow, assert_refused, given_user_key, given_user_policy, work_group_arn, USER_KEY_ID,
};

/// This service's IAM action prefix, which is its `arnNamespace` and its signing name
/// (`smithy_query(query="service_info")`).
const ACTION_PREFIX: &str = "athena";

/// The workgroup whose executions the policies under test cover, and one they do not.
const GRANTED: &str = "query-reader-granted";
const WITHHELD: &str = "query-reader-withheld";

/// Where the queries of this suite write their results.
const OUTPUT_LOCATION: &str = "s3://athena-results/query-execution-authorization/";

/// The class a batch entry carries for an execution the caller may not read, and the sentence
/// it carries — both written out HERE rather than read off the service's own constants: what
/// this suite pins is what a client branches on and compares.
const UNAUTHORIZED: &str = "UNAUTHORIZED";

/// The sentence of such an entry, around the id the request asked about.
fn not_authorized_for(id: &str) -> String {
    format!("Access to QueryExecution {id} is not authorized")
}

/// One query execution per workgroup: a router over one shared engine, the two workgroups
/// created and a query run to completion in each, with the IAM user recorded carrying
/// `document`.
///
/// Returns the router and the `(granted, withheld)` execution ids.
type Given = (
    MultiServiceRouter,
    Arc<engine::InMemoryEngine>,
    String,
    String,
);

async fn given(document: Option<&Value>) -> Given {
    let (engine, router) = engine_and_router();
    let mut ids: Vec<String> = Vec::new();
    for work_group in [GRANTED, WITHHELD] {
        let (status, created) = call_as(
            &router,
            ACCOUNT_ACCESS_KEY_ID,
            "CreateWorkGroup",
            &json!({
                "Name": work_group,
                "Configuration": { "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION } },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: the workgroup {work_group} must be created, got {status} with {created:?}"
        );
        let id = crate::harness::start(
            &router,
            &json!({
                "QueryString": "SELECT 1 AS one",
                "WorkGroup": work_group,
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
            }),
        )
        .await;
        // Waited out through the account's own credential, which this gate does not bound:
        // the CONDITION is polled for, never a span slept through.
        crate::harness::settled(&router, &id).await;
        ids.push(id);
    }
    given_user_key(&engine);
    given_user_policy(&engine, document);
    let withheld = ids.pop().expect("the withheld execution");
    let granted = ids.pop().expect("the granted execution");
    (router, engine, granted, withheld)
}

/// A policy allowing every action of this service on the GRANTED workgroup alone.
fn only_the_granted_work_group() -> Value {
    allow(
        json!(format!("{ACTION_PREFIX}:*")),
        json!(work_group_arn(GRANTED)),
    )
}

/// The ids a batch answer reports as read, and the entries it withheld.
async fn batch_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    ids: &[&str],
) -> (u16, Value) {
    call_as(
        router,
        access_key_id,
        "BatchGetQueryExecution",
        &json!({ "QueryExecutionIds": ids }),
    )
    .await
}

/// The `QueryExecutionId`s of a batch answer's `QueryExecutions`.
fn read_ids(body: &Value) -> Vec<String> {
    body["QueryExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|execution| execution["QueryExecutionId"].as_str().map(str::to_string))
        .collect()
}

/// The `(id, code, message)` of each unprocessed entry.
fn unprocessed(body: &Value) -> Vec<(String, String, String)> {
    body["UnprocessedQueryExecutionIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["QueryExecutionId"].as_str().unwrap_or_default().to_string(),
                entry["ErrorCode"].as_str().unwrap_or_default().to_string(),
                entry["ErrorMessage"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One row of the batch table: the ids the batch names, the ids it must report read and the
/// ids it must withhold.
struct BatchRow<'a> {
    /// Names this row in every failure.
    case: &'static str,
    /// The ids the batch asks about, in the order it lists them.
    asked: Vec<&'a str>,
    /// The ids it must report in `QueryExecutions`.
    readable: Vec<&'a str>,
    /// The ids it must report in `UnprocessedQueryExecutionIds`, in that order.
    hidden: Vec<&'a str>,
}

/// RULE: a batch read answers PER ID — the executions the caller may read in
/// `QueryExecutions`, every withheld id in `UnprocessedQueryExecutionIds` under
/// `UNAUTHORIZED` — whatever the order the batch lists them in and whether or not it names
/// any the caller may read.
#[tokio::test]
async fn a_batch_read_reports_the_executions_the_caller_may_read_and_withholds_the_rest() {
    let document = only_the_granted_work_group();
    let (router, _engine, granted, withheld) = given(Some(&document)).await;
    let (granted, withheld) = (granted.as_str(), withheld.as_str());

    let rows: Vec<BatchRow<'_>> = vec![
        BatchRow {
            case: "the withheld execution before the permitted one",
            asked: vec![withheld, granted],
            readable: vec![granted],
            hidden: vec![withheld],
        },
        BatchRow {
            case: "the permitted execution before the withheld one",
            asked: vec![granted, withheld],
            readable: vec![granted],
            hidden: vec![withheld],
        },
        BatchRow {
            case: "the withheld execution alone",
            asked: vec![withheld],
            readable: vec![],
            hidden: vec![withheld],
        },
        BatchRow {
            case: "the permitted execution alone",
            asked: vec![granted],
            readable: vec![granted],
            hidden: vec![],
        },
    ];

    for row in rows {
        let BatchRow {
            case,
            asked,
            readable,
            hidden,
        } = row;
        let (status, body) = batch_as(&router, USER_KEY_ID, &asked).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body:?}"
        );
        assert_eq!(
            read_ids(&body),
            owned(&readable),
            "case {case:?}: expected the readable executions {readable:?}, got {body:?}"
        );
        let expected: Vec<(String, String, String)> = hidden
            .iter()
            .map(|id| {
                (
                    (*id).to_string(),
                    UNAUTHORIZED.to_string(),
                    not_authorized_for(id),
                )
            })
            .collect();
        assert_eq!(
            unprocessed(&body),
            expected,
            "case {case:?}: expected the withheld entries {expected:?}, got {body:?}"
        );
        // Nothing of a withheld execution travels in the answer beyond the entry: the
        // workgroup it ran in is named nowhere in it.
        assert!(
            !body.to_string().contains(WITHHELD),
            "case {case:?}: a withheld entry names no workgroup, got {body:?}"
        );
    }
}

/// The ids a row expects read, as the comparison takes them.
fn owned(readable: &[&str]) -> Vec<String> {
    readable.iter().map(|id| (*id).to_string()).collect()
}

/// RULE: the per-entry decision does not change the refusal a batch that resolves NOT ONE of
/// its ids answers with — an id this account minted no execution under is a miss of its own
/// class, and a batch of nothing but misses is refused whole.
#[tokio::test]
async fn an_unresolvable_batch_is_still_refused_whole() {
    let document = only_the_granted_work_group();
    let (router, _engine, granted, withheld) = given(Some(&document)).await;
    let unminted = "11111111-2222-3333-4444-555555555555";

    // A batch of nothing but an id nothing was minted under: refused whole, as it is for a
    // caller whose policies cover everything.
    for (case, key) in [
        ("the restricted caller", USER_KEY_ID),
        ("the account's own credential", ACCOUNT_ACCESS_KEY_ID),
    ] {
        let (status, body) = batch_as(&router, key, &[unminted]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidRequestException",
            "case {case:?}: expected an InvalidRequestException, got {body:?}"
        );
    }

    // A batch naming a WITHHELD execution beside that id resolved one of them, so it is
    // answered rather than refused: both ids come back unprocessed, each under its own class.
    let (status, body) = batch_as(&router, USER_KEY_ID, &[withheld.as_str(), unminted]).await;
    assert_eq!(
        status, 200,
        "case \"a withheld execution beside an unminted id\": expected HTTP 200, got {status} \
         with {body:?}"
    );
    assert!(
        read_ids(&body).is_empty(),
        "case \"a withheld execution beside an unminted id\": expected no execution read, got \
         {body:?}"
    );
    let classes: Vec<(String, String)> = unprocessed(&body)
        .into_iter()
        .map(|(id, code, _)| (id, code))
        .collect();
    assert_eq!(
        classes,
        vec![
            (withheld.clone(), UNAUTHORIZED.to_string()),
            (unminted.to_string(), "QUERY_EXECUTION_NOT_FOUND".to_string()),
        ],
        "case \"a withheld execution beside an unminted id\": expected each id under its own \
         class, got {body:?}"
    );

    // And a batch naming the permitted execution beside that id reports the one and withholds
    // the other.
    let (status, body) = batch_as(&router, USER_KEY_ID, &[granted.as_str(), unminted]).await;
    assert_eq!(
        (status, read_ids(&body)),
        (200, vec![granted.clone()]),
        "case \"the permitted execution beside an unminted id\": expected it read, got \
         {status} with {body:?}"
    );
}

/// Every operation that addresses ONE query execution by its id: its name — which is also its
/// action's API name — and the body addressing a given execution.
/// One operation that addresses ONE query execution by its id: its name — which is also its
/// action's API name — and the body addressing a given execution.
struct Addressed {
    name: &'static str,
    body: fn(&str) -> Value,
}

/// Every operation of this service that addresses one query execution by its id. The rule
/// covers all of them, so the table is that whole set: each one documents access to the
/// workgroup the query ran in as its requirement
/// (`smithy_query(query="doc",shape="<Operation>")`).
fn single_execution_operations() -> Vec<Addressed> {
    let addressed: fn(&str) -> Value = |id| json!({ "QueryExecutionId": id });
    vec![
        Addressed {
            name: "GetQueryExecution",
            body: addressed,
        },
        Addressed {
            name: "GetQueryRuntimeStatistics",
            body: addressed,
        },
        Addressed {
            name: "StopQueryExecution",
            body: addressed,
        },
    ]
}

/// RULE: a single read, a statistics read and a stop are each authorized against the
/// workgroup the addressed execution RAN IN — so an allow scoped to one workgroup covers that
/// workgroup's executions and no others, and the identical request naming the other
/// execution is refused `AccessDeniedException` naming the action it asked for.
#[tokio::test]
async fn an_operation_on_one_execution_is_authorized_against_its_work_group() {
    let document = only_the_granted_work_group();
    let (router, _engine, granted, withheld) = given(Some(&document)).await;

    for operation in single_execution_operations() {
        let Addressed { name, body } = operation;
        let action = format!("{ACTION_PREFIX}:{name}");
        let (status, served) = call_as(&router, USER_KEY_ID, name, &body(&granted)).await;
        assert_eq!(
            status, 200,
            "case {name:?} on the permitted execution: expected it served, got {status} \
             with {served:?}"
        );

        let (status, refused) = call_as(&router, USER_KEY_ID, name, &body(&withheld)).await;
        assert_refused(
            &format!("{name} on the withheld execution"),
            status,
            &refused,
            &action,
        );
    }

    // The refused stop performed nothing: the withheld execution is still the state its run
    // left it in, read back with the account's own credential.
    let found = crate::harness::execution(&router, &withheld).await;
    assert_eq!(
        found["Status"]["State"].as_str(),
        Some("SUCCEEDED"),
        "case \"after the refused stop\": expected the execution untouched, got {found:?}"
    );
}

/// RULE: the decision rests on the documents in force — with none, every execution is
/// withheld; with an allow over every workgroup of the account, every one is served; and the
/// account's own published credential, which this gate does not bound, is served whatever any
/// user's policies say.
#[tokio::test]
async fn the_documents_in_force_decide_which_executions_are_read() {
    // (case, the document in force, the key that signs, the ids the batch must report read)
    let every_work_group = allow(
        json!(format!("{ACTION_PREFIX}:*")),
        json!(work_group_arn("*")),
    );
    let read_action = allow(
        json!(format!("{ACTION_PREFIX}:GetQueryExecution")),
        json!(work_group_arn(GRANTED)),
    );
    let rows: Vec<(&str, Option<Value>, &str, usize)> = vec![
        ("no policy at all", None, USER_KEY_ID, 0),
        (
            "an allow of every action on every workgroup",
            Some(every_work_group),
            USER_KEY_ID,
            2,
        ),
        (
            "an allow of the single read alone, on one workgroup",
            Some(read_action),
            USER_KEY_ID,
            1,
        ),
        (
            "the account's own credential, with the user carrying nothing",
            None,
            ACCOUNT_ACCESS_KEY_ID,
            2,
        ),
    ];

    for (case, document, key, expected) in rows {
        let (router, _engine, granted, withheld) = given(document.as_ref()).await;
        let (status, body) = batch_as(&router, key, &[granted.as_str(), withheld.as_str()]).await;
        let read = read_ids(&body);
        if expected == 0 {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {body:?}"
            );
            assert!(
                read.is_empty(),
                "case {case:?}: expected every execution withheld, got {body:?}"
            );
            assert_eq!(
                unprocessed(&body).len(),
                2,
                "case {case:?}: expected both ids withheld, got {body:?}"
            );
        } else {
            assert_eq!(
                (status, read.len()),
                (200, expected),
                "case {case:?}: expected {expected} execution(s) read, got {status} with {body:?}"
            );
        }
    }
}

/// RULE: the batch's per-entry decision is the single read's — a caller granted
/// `athena:GetQueryExecution` on one workgroup reads exactly that workgroup's executions
/// whichever of the two reads it calls.
#[tokio::test]
async fn a_batch_entry_is_decided_as_the_single_read_of_it_is() {
    let document = allow(
        json!(format!("{ACTION_PREFIX}:GetQueryExecution")),
        json!(work_group_arn(GRANTED)),
    );
    let (router, _engine, granted, withheld) = given(Some(&document)).await;

    for (case, id, readable) in [
        ("the permitted execution", granted.as_str(), true),
        ("the withheld execution", withheld.as_str(), false),
    ] {
        let (batch_status, batch) = batch_as(&router, USER_KEY_ID, &[id]).await;
        let (single_status, single) = call_as(
            &router,
            USER_KEY_ID,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        assert_eq!(
            read_ids(&batch).is_empty(),
            !readable,
            "case {case:?}: expected the batch to {}report it, got {batch_status} with {batch:?}",
            if readable { "" } else { "not " }
        );
        assert_eq!(
            error_code(&single) == "AccessDeniedException",
            !readable,
            "case {case:?}: expected the single read to {}be refused, got {single_status} with \
             {single:?}",
            if readable { "not " } else { "" }
        );
    }
}

/// The account's own credential reads every execution and the service answers both views of
/// one id alike, so a suite's own setup is never bounded by this gate.
#[tokio::test]
async fn the_accounts_own_credential_reads_every_execution() {
    let (router, _engine, granted, withheld) = given(None).await;
    let (status, body) = batch_as(
        &router,
        ACCOUNT_ACCESS_KEY_ID,
        &[granted.as_str(), withheld.as_str()],
    )
    .await;
    assert_eq!(
        (status, read_ids(&body)),
        (200, vec![granted.clone(), withheld.clone()]),
        "case \"the account's own credential\": expected both executions read, got {status} \
         with {body:?}"
    );
    assert!(
        unprocessed(&body).is_empty(),
        "case \"the account's own credential\": expected no withheld entry, got {body:?}"
    );
    for id in [&granted, &withheld] {
        let (status, read) = call(
            &router,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"the account's own credential\": the execution {id} must read back, got \
             {status} with {read:?}"
        );
    }
}
