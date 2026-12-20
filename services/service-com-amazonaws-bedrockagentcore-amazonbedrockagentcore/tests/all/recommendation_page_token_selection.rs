// SPDX-License-Identifier: CC0-1.0

//! `ListRecommendations`: what a `nextToken` of this listing is bound to.
//!
//! RULE under test, one level above the recorded case: a page token of this service carries
//! the position AND the listing it was computed over — for this listing, the `statusFilter`
//! that selected which of the account's recommendation jobs the page was cut from (source:
//! `smithy_query(query="operation", operation="ListRecommendations")`, whose `statusFilter`
//! is bound to the `status` query parameter). So:
//!
//! * a walk that keeps asking for the same selection resumes and TERMINATES on a page with no
//!   token, with every job of that selection reported on exactly one page and no page carrying
//!   more than `maxResults` summaries;
//! * a token presented under ANOTHER selection resumes nothing — the row it names sits at one
//!   position in the filtered list and at another in the whole one — and is refused 400
//!   `ValidationException` rather than served from a page computed for something else.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the route, the status codes and the `restJson1` body are exercised and not just
//! the handler function.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::label;
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can age a stored job's clock without waiting for a lifecycle span.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `StartRecommendation`: `POST /recommendations`, answering 202 with the id it minted.
async fn start_recommendation(router: &MultiServiceRouter, name: &str) -> String {
    let (status, started) = send(
        router,
        "POST",
        "/recommendations",
        Some(json!({
            "name": name,
            "type": "SYSTEM_PROMPT_RECOMMENDATION",
            "recommendationConfig": {"systemPromptRecommendationConfig": {
                "systemPrompt": {"text": "You are a careful checkout assistant."},
                "agentTraces": {"sessionSpans": [{
                    "name": "invoke_agent Support",
                    "spanId": "00000000000000ab",
                    "traceId": "000000000000000000000000000000ab",
                    "logRecords": [{"eventName": "gen_ai.user.message"}],
                }]},
                "evaluationConfig": {"evaluators": [
                    {"evaluatorArn": "arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness"}
                ]},
            }},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "starting {name:?}: expected HTTP 202 from StartRecommendation, got {status} with \
         {started:?}"
    );
    started["recommendationId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartRecommendation reported no id: {started:?}"))
        .to_string()
}

/// `ListRecommendations`: `GET /recommendations`, with the query members a case asks for.
async fn list_recommendations(
    router: &MultiServiceRouter,
    max_results: usize,
    next_token: Option<&str>,
    status_filter: Option<&str>,
) -> (u16, Value) {
    let mut query: Vec<String> = vec![format!("maxResults={max_results}")];
    if let Some(token) = next_token {
        // Escaped the way an AWS SDK escapes a query value, so a base64 token's `+`, `/`
        // and `=` reach the server as part of the value rather than as URI syntax.
        query.push(format!("nextToken={}", label(token)));
    }
    if let Some(status) = status_filter {
        query.push(format!("status={status}"));
    }
    send(
        router,
        "GET",
        &format!("/recommendations?{}", query.join("&")),
        None,
    )
    .await
}

/// The `recommendationId`s a page reports.
fn page_ids(body: &Value) -> Vec<String> {
    body["recommendationSummaries"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row["recommendationId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `nextToken` a page carries, or `None` on the last page.
fn next_token(body: &Value) -> Option<String> {
    body.get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Move a stored job's lifecycle clock `by` further into the past — the instant it was
/// started — so a case reaches the far side of a lifecycle span without waiting for it.
/// This is the test reaching into the store the handlers share, not an emulator behaviour.
fn age_recommendation(engine: &engine::InMemoryEngine, id: &str, by: Duration) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .recommendations
        .get_mut(id)
        .expect("the recommendation that was just started");
    job.created_at -= by;
}

/// Walk the whole listing under ONE selection, following the token chain, and return the ids
/// each page reported. A chain that does not terminate is a failure of the rule under test,
/// not a reason to loop.
async fn walk(
    case: &str,
    router: &MultiServiceRouter,
    max_results: usize,
    status_filter: Option<&str>,
) -> Vec<Vec<String>> {
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, body) =
            list_recommendations(router, max_results, token.as_deref(), status_filter).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 on page {}, got {status} with {body:?}",
            pages.len() + 1
        );
        let ids = page_ids(&body);
        assert!(
            ids.len() <= max_results,
            "case {case:?}: expected at most {max_results} summaries on page {}, got {} \
             ({ids:?})",
            pages.len() + 1,
            ids.len()
        );
        token = next_token(&body);
        pages.push(ids);
        if token.is_none() {
            return pages;
        }
        assert!(
            pages.len() < 64,
            "case {case:?}: expected the nextToken chain to terminate, still had one after {} \
             pages ({pages:?})",
            pages.len()
        );
    }
}

/// A walk that keeps asking for the same selection terminates and reports every job of that
/// selection exactly once — whatever page size it asks for and whether it narrows by status
/// or not.
///
/// Rows differ along the selection walked and the page size it is walked at: `maxResults` is
/// `@range(1..100)` and `statusFilter` targets `RecommendationStatus` (PENDING | IN_PROGRESS |
/// COMPLETED | FAILED | DELETING, source: `smithy_query(query="shape",
/// shape="RecommendationStatus")`), so the state below holds jobs at three points of the
/// lifecycle and each row walks one selection over it.
#[tokio::test]
async fn a_walk_under_one_selection_terminates_and_reports_it_exactly_once() {
    let (router, engine) = emulator();

    // Three jobs still PENDING, two carried to IN_PROGRESS and two to COMPLETED, so every
    // selection a row walks has a different number of jobs behind it.
    let mut pending: Vec<String> = Vec::new();
    for index in 0..3 {
        pending.push(start_recommendation(&router, &format!("scoped_pending_{index}")).await);
    }
    let mut running: Vec<String> = Vec::new();
    for index in 0..2 {
        let id = start_recommendation(&router, &format!("scoped_running_{index}")).await;
        age_recommendation(&engine, &id, Duration::from_secs(4));
        running.push(id);
    }
    let mut finished: Vec<String> = Vec::new();
    for index in 0..2 {
        let id = start_recommendation(&router, &format!("scoped_finished_{index}")).await;
        age_recommendation(&engine, &id, Duration::from_secs(600));
        finished.push(id);
    }
    let everything: Vec<String> = pending
        .iter()
        .chain(running.iter())
        .chain(finished.iter())
        .cloned()
        .collect();

    // (case, the status walked under, the page size, the jobs that selection holds)
    let cases: Vec<(&str, Option<&str>, usize, Vec<String>)> = vec![
        ("no filter, one job per page", None, 1, everything.clone()),
        (
            "no filter, the page size the recorded walk uses",
            None,
            2,
            everything.clone(),
        ),
        ("no filter, the whole list in one page", None, 100, everything),
        ("PENDING, two per page", Some("PENDING"), 2, pending),
        ("IN_PROGRESS, one per page", Some("IN_PROGRESS"), 1, running),
        ("COMPLETED, two per page", Some("COMPLETED"), 2, finished),
        ("FAILED, a selection holding nothing", Some("FAILED"), 2, Vec::new()),
        (
            "DELETING, a selection holding nothing",
            Some("DELETING"),
            1,
            Vec::new(),
        ),
    ];

    for (case, status_filter, max_results, expected) in cases {
        let pages = walk(case, &router, max_results, status_filter).await;
        let reported: Vec<String> = pages.iter().flatten().cloned().collect();
        let distinct: BTreeSet<String> = reported.iter().cloned().collect();
        assert_eq!(
            distinct.len(),
            reported.len(),
            "case {case:?}: expected no recommendationId on two pages, got {reported:?}"
        );
        assert_eq!(
            distinct,
            expected.iter().cloned().collect::<BTreeSet<String>>(),
            "case {case:?}: expected the walk to report that selection's jobs, got {reported:?}"
        );
        // The walk ended because a page carried no token, and it took as many pages as that
        // page size cuts the selection into (one page even when it holds nothing).
        let expected_pages = expected.len().div_ceil(max_results).max(1);
        assert_eq!(
            pages.len(),
            expected_pages,
            "case {case:?}: expected {expected_pages} pages for {} jobs at {max_results} per \
             page, got {pages:?}",
            expected.len()
        );
    }
}

/// A token this listing issued for ONE selection is refused when presented under another, and
/// still resumes under the selection it was issued for.
///
/// Rows differ along which way the selection changes between two pages of one walk: a filtered
/// walk replayed unfiltered, an unfiltered walk replayed filtered, and a walk replayed under a
/// different status of the same enum.
#[tokio::test]
async fn a_token_of_one_selection_does_not_resume_another() {
    let (router, engine) = emulator();

    // Three jobs still PENDING and three carried to COMPLETED, so both the filtered and the
    // unfiltered listing span more than one page at two per page.
    let mut pending: Vec<String> = Vec::new();
    for index in 0..3 {
        pending.push(start_recommendation(&router, &format!("replayed_pending_{index}")).await);
    }
    for index in 0..3 {
        let id = start_recommendation(&router, &format!("replayed_finished_{index}")).await;
        age_recommendation(&engine, &id, Duration::from_secs(600));
    }

    // (case, the selection the token was issued for, the selection it is replayed under)
    let cases: [(&str, Option<&str>, Option<&str>); 4] = [
        ("a filtered walk replayed unfiltered", Some("PENDING"), None),
        ("an unfiltered walk replayed filtered", None, Some("PENDING")),
        (
            "a walk replayed under another status",
            Some("PENDING"),
            Some("COMPLETED"),
        ),
        (
            "a walk replayed under a status nothing holds",
            Some("COMPLETED"),
            Some("FAILED"),
        ),
    ];

    for (case, issued_for, replayed_under) in cases {
        let (status, first) = list_recommendations(&router, 2, None, issued_for).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 on the first page, got {status} with {first:?}"
        );
        let token = next_token(&first).unwrap_or_else(|| {
            panic!("case {case:?}: expected the first page of that selection to resume: {first:?}")
        });

        let (status, refused) =
            list_recommendations(&router, 2, Some(&token), replayed_under).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a token of another selection, got {status} \
             with {refused:?}"
        );
        assert_eq!(
            refused["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {refused:?}"
        );

        // The same token still resumes the selection it WAS issued for: the page it answers
        // reports jobs the first page did not, and following the chain from there reaches a
        // page carrying none.
        let (status, resumed) = list_recommendations(&router, 2, Some(&token), issued_for).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the issuing selection to resume, got {status} with \
             {resumed:?}"
        );
        let first_ids = page_ids(&first);
        let mut resumed_ids = page_ids(&resumed);
        assert!(
            resumed_ids.iter().all(|id| !first_ids.contains(id)),
            "case {case:?}: expected the resumed page to report jobs the first page did not, \
             got {resumed_ids:?} after {first_ids:?}"
        );
        let mut carried = next_token(&resumed);
        let mut pages = 2usize;
        while let Some(token) = carried {
            let (status, further) = list_recommendations(&router, 2, Some(&token), issued_for).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 on page {}, got {status} with {further:?}",
                pages + 1
            );
            resumed_ids.extend(page_ids(&further));
            carried = next_token(&further);
            pages += 1;
            assert!(
                pages < 64,
                "case {case:?}: expected the chain to terminate, still had a token after \
                 {pages} pages"
            );
        }
        let mut walked: Vec<String> = first_ids.clone();
        walked.extend(resumed_ids);
        let distinct: BTreeSet<String> = walked.iter().cloned().collect();
        assert_eq!(
            distinct.len(),
            walked.len(),
            "case {case:?}: expected no recommendationId on two pages of the resumed walk, got \
             {walked:?}"
        );
    }

    // And the jobs the filtered walk reports are exactly the ones of that status, so the
    // refusals above are not the filter quietly being dropped.
    let walked: Vec<String> = walk("PENDING after the replays", &router, 2, Some("PENDING"))
        .await
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(
        walked.iter().cloned().collect::<BTreeSet<String>>(),
        pending.iter().cloned().collect::<BTreeSet<String>>(),
        "expected the PENDING selection to still report its own jobs, got {walked:?}"
    );
}
