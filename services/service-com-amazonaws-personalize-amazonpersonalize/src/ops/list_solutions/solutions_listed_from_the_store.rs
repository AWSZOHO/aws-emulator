// SPDX-License-Identifier: CC0-1.0

//! What a solution listing reports, and what it leaves behind.
//!
//! RULE: a paginated listing of this service REPORTS the records the store holds for the
//! collection it lists, in the store's own key order, narrowed to the parent resource its
//! optional parent ARN names, cut to one page of `maxResults` entries with a `nextToken`
//! only when entries remain beyond it — and it writes nothing, so two callers reading at
//! the same instant see the same answer.
//!
//! The suite seeds the store DIRECTLY and drives the requests through the production
//! router, so what each case asserts is the handler's answer to a wire request over
//! records nothing in the request invented.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::SolutionConfig;
use crate::state::pipeline::SolutionRecord;
use crate::state::{encode_next_token, service_state};

/// The region the request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The ARN of the dataset group a seeded solution belongs to.
fn dataset_group_arn(name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:000000000000:dataset-group/{name}")
}

/// The ARN of a seeded solution.
fn solution_arn(name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:000000000000:solution/{name}")
}

/// A solution record the store holds, as a create would have written it.
///
/// `recipe_arn` is a row's own value, since it is one of the members a summary reports,
/// and `active_at` decides the status it reports, so both differ between seeded rows.
fn seeded_solution(
    name: &str,
    group: &str,
    recipe_arn: &str,
    active_in: Duration,
) -> SolutionRecord {
    let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    SolutionRecord {
        name: name.to_string(),
        solution_arn: solution_arn(name),
        dataset_group_arn: dataset_group_arn(group),
        region: REGION.to_string(),
        perform_hpo: false,
        perform_auto_ml: false,
        perform_auto_training: None,
        perform_incremental_update: None,
        recipe_arn: recipe_arn.to_string(),
        auto_ml_result: false,
        event_type: None,
        solution_config: SolutionConfig::default(),
        creation_date_time: created_at,
        last_updated_date_time: created_at,
        active_at: SystemTime::now() + active_in,
        versions_created: 0,
        latest_update: None,
        tags: Vec::new(),
    }
}

/// Call one operation of this service through the production router, returning the HTTP
/// status and the parsed response.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                 /personalize/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The ARNs a listing response carries, in the order it carries them.
fn listed_arns(body: &Value) -> Vec<String> {
    body["solutions"]
        .as_array()
        .map(|solutions| {
            solutions
                .iter()
                .map(|solution| {
                    solution["solutionArn"]
                        .as_str()
                        .unwrap_or("")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A router over a shared engine, with the solutions below seeded into the store.
///
/// The seeded set spans both dataset groups, several recipes and both an already-due and a
/// still-outstanding transition, and its ARNs are deliberately not in insertion order, so
/// a case that asserts an order asserts the store's key order rather than the order
/// anything wrote.
fn seeded_router() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite drives unsigned requests, so signature verification is off; the
    // `Authorization` header is still what routes the request and names the region.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));

    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        for record in [
            seeded_solution(
                "solution-c",
                "retail",
                "arn:aws:personalize:::recipe/aws-similar-items",
                Duration::ZERO,
            ),
            seeded_solution(
                "solution-a",
                "retail",
                "arn:aws:personalize:::recipe/aws-user-personalization",
                Duration::ZERO,
            ),
            seeded_solution(
                "solution-b",
                "media",
                "arn:aws:personalize:::recipe/aws-personalized-ranking",
                // Still outstanding, so this row's status is the one the clock has not
                // yet made due.
                Duration::from_secs(600),
            ),
            seeded_solution(
                "solution-d",
                "games",
                "arn:aws:personalize:::recipe/aws-trending-now",
                Duration::ZERO,
            ),
        ] {
            state.solutions.insert(record.solution_arn.clone(), record);
        }
    }

    (engine, router)
}

/// Every seeded ARN, in the store's key order.
fn every_arn() -> Vec<String> {
    let mut arns: Vec<String> = ["solution-a", "solution-b", "solution-c", "solution-d"]
        .into_iter()
        .map(solution_arn)
        .collect();
    arns.sort();
    arns
}

/// A listing answers the stored solutions the request asks about: every solution of the
/// account when it names no dataset group, and exactly the solutions of the group it names
/// when it does.
#[tokio::test]
async fn a_listing_reports_the_stored_solutions_the_request_asks_about() {
    let (engine, router) = seeded_router();

    // The rows differ in which parent they narrow to and how many solutions that parent
    // holds — none, one, several — so the answer follows the store rather than a shape the
    // handler fixed.
    let rows: Vec<(&str, Option<String>, Vec<String>)> = vec![
        ("no dataset group named lists every solution", None, every_arn()),
        (
            "a dataset group holding several solutions",
            Some(dataset_group_arn("retail")),
            vec![solution_arn("solution-a"), solution_arn("solution-c")],
        ),
        (
            "a dataset group holding one solution",
            Some(dataset_group_arn("media")),
            vec![solution_arn("solution-b")],
        ),
        (
            "a dataset group this account holds no solution for",
            Some(dataset_group_arn("absent")),
            vec![],
        ),
    ];

    let before = snapshot(&engine);
    for (case, group, expected) in rows {
        let mut request = json!({});
        if let Some(group) = group {
            request["datasetGroupArn"] = json!(group);
        }
        let (status, body) = call(&router, "ListSolutions", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSolutions to answer 200, got {status} {body:?}"
        );
        let actual = listed_arns(&body);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the stored solutions {expected:?}, got {actual:?}"
        );
        assert!(
            body.get("nextToken").is_none() || body["nextToken"].is_null(),
            "case {case:?}: a listing that fits in one page carries no token, got {body:?}"
        );
    }

    // A listing is a REPORT: the store is what it was before any of the reads ran.
    assert_eq!(
        snapshot(&engine),
        before,
        "a solution listing must leave the store exactly as it found it"
    );
}

/// Each summary reports the same properties of the solution that `DescribeSolution` reports
/// for it — a summary is a projection of the stored solution, not a second account of it.
#[tokio::test]
async fn each_summary_agrees_with_the_describe_of_the_same_solution() {
    let (_engine, router) = seeded_router();

    let (status, body) = call(&router, "ListSolutions", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListSolutions to answer 200, got {status} {body:?}"
    );

    // The members `SolutionSummary` shares with `Solution`
    // (`smithy_query(query="shape", shape="SolutionSummary")`).
    const SUMMARY_MEMBERS: &[&str] = &[
        "name",
        "solutionArn",
        "status",
        "creationDateTime",
        "lastUpdatedDateTime",
        "recipeArn",
    ];

    let listed = body["solutions"]
        .as_array()
        .expect("the listing carries its solutions")
        .clone();
    assert_eq!(
        listed.len(),
        every_arn().len(),
        "expected every seeded solution to be listed, got {listed:?}"
    );

    for summary in &listed {
        let arn = summary["solutionArn"]
            .as_str()
            .expect("every summary names its solution");
        let (describe_status, described) =
            call(&router, "DescribeSolution", json!({ "solutionArn": arn })).await;
        assert_eq!(
            describe_status, 200,
            "case {arn:?}: expected DescribeSolution to answer 200, got {describe_status} \
             {described:?}"
        );
        let solution = &described["solution"];
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary.get(member).unwrap_or(&Value::Null),
                solution.get(member).unwrap_or(&Value::Null),
                "case {arn:?}: expected the summary's {member} to be the described \
                 solution's {:?}, got {:?}",
                solution.get(member),
                summary.get(member)
            );
        }
        // A summary carries only the members the model declares for it.
        let members = summary
            .as_object()
            .expect("a summary is a structure")
            .keys()
            .cloned()
            .collect::<Vec<String>>();
        for member in &members {
            assert!(
                SUMMARY_MEMBERS.contains(&member.as_str()),
                "case {arn:?}: a summary carries no {member}, got {members:?}"
            );
        }
    }
}

/// A page is `maxResults` entries long, and the `nextToken` it carries resumes the listing
/// after the last entry it emitted — so walking the pages visits every stored solution
/// exactly once and the walk terminates.
#[tokio::test]
async fn pages_of_every_size_walk_the_whole_collection_once() {
    let (_engine, router) = seeded_router();
    let expected = every_arn();

    // One row per page size across the class: smaller than the collection, a size it
    // divides evenly, one short of it, exactly it, and larger. The modelled range is
    // 1..100 (`ListSolutions$maxResults`), and the collection holds four solutions.
    for page_size in [1_i64, 2, 3, 4, 5, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // At most one request per solution plus the terminating one: a token that never
        // ran out would be a defect, not a slow walk.
        for _ in 0..=expected.len() {
            let mut request = json!({ "maxResults": page_size });
            if let Some(token) = token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let (status, body) = call(&router, "ListSolutions", request).await;
            assert_eq!(
                status, 200,
                "case page size {page_size}: expected 200, got {status} {body:?}"
            );
            let page = listed_arns(&body);
            assert!(
                page.len() <= page_size as usize,
                "case page size {page_size}: a page holds at most that many solutions, got \
                 {page:?}"
            );
            walked.extend(page);
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case page size {page_size}: the walk must terminate, got a token after \
             {walked:?}"
        );
        assert_eq!(
            walked, expected,
            "case page size {page_size}: expected the walk to visit {expected:?} once, got \
             {walked:?}"
        );
    }
}

/// A `nextToken` this listing did not issue is REFUSED with the modelled
/// `InvalidNextTokenException`, rather than read as "from the start".
#[tokio::test]
async fn a_token_this_listing_did_not_issue_is_refused() {
    let (_engine, router) = seeded_router();

    // The rows differ in HOW the token is unreadable: not the codec's encoding at all, an
    // encoding of the wrong collection's cursor, and an empty cursor.
    let rows: Vec<(&str, String)> = vec![
        ("a token that is not this codec's", "not-a-token".to_string()),
        (
            "a token another listing of this service issued",
            encode_next_token("solution-versions", &solution_arn("solution-a")),
        ),
        ("an empty token", String::new()),
    ];

    for (case, token) in rows {
        let (status, body) = call(&router, "ListSolutions", json!({ "nextToken": token })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token to be refused with 400, got {status} {body:?}"
        );
        let code = body["__type"].as_str().unwrap_or_default();
        assert!(
            code.ends_with("InvalidNextTokenException"),
            "case {case:?}: expected InvalidNextTokenException, got {body:?}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            crate::state::INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the service's invalid-token wording, got {body:?}"
        );
    }
}

/// What the whole store holds, as text, so a read can be shown to have changed nothing.
fn snapshot(engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = service_state(&**engine).expect("the shared engine holds this state");
    let snapshot = format!("{:?}", *state.lock());
    snapshot
}
