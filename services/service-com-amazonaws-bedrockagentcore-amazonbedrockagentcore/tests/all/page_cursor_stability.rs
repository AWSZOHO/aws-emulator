// SPDX-License-Identifier: CC0-1.0

//! What a `nextToken` of this service RESUMES AT, while the list it pages is still being
//! written to.
//!
//! The rule under test, one level above the recorded case (one `ListRecommendations` walk at
//! `maxResults=2` that never reached a page carrying no token):
//!
//! > A listing resumes a walk at a position in its own total ORDER — the row the page before
//! > it ended on — not at an ordinal count into a snapshot. A listing's rows are a live
//! > list: another request can add one or take one away between two pages of one walk, and
//! > counting from the start of the order moves every later row along as soon as one is added
//! > in front of it. So every row held for the whole walk is reported on exactly one page, no
//! > row is reported twice, and the walk terminates on a page carrying no token, however many
//! > rows are written while it is in progress.
//!
//! Both listings driven here page through the ONE cursor this service's listings share
//! (`crate::state::paginate_with`), from either end of its surface: the recommendation plane's
//! `ListRecommendations`, whose rows are query parameters, and the memory plane's
//! `ListMemoryRecords`, whose rows are a POST body and whose rows can also be DELETED
//! mid-walk.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{create_memory, label};
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The memory container the record rows are written into.
const MEMORY: &str = "cursor-memory-0123456789";

/// The namespace those records are written under.
const NAMESPACE: &str = "/cursor/records/";

/// How many pages a walk may fetch before it is a runaway rather than a walk: the rule under
/// test is that a walk terminates, so a chain this long is a failure, not a reason to loop.
const MAX_PAGES: usize = 64;

/// The emulator, with request authentication off so a test signs nothing, and the memory
/// container created through the shared inventory the CONTROL plane's `CreateMemory` writes.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory(&engine, MEMORY);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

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
                    "name": format!("invoke_agent {name}"),
                    "spanId": "0000000000000001",
                    "traceId": "00000000000000000000000000000001",
                    "startTimeUnixNano": "1700000000000000000",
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

/// `BatchCreateMemoryRecords`: one record per call, answering with the id it minted.
async fn create_record(router: &MultiServiceRouter, tag: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchCreate", label(MEMORY)),
        Some(json!({"records": [{
            "requestIdentifier": format!("cursor-{tag}"),
            "namespaces": [NAMESPACE],
            "content": {"text": format!("record {tag}")},
            "timestamp": 1_700_000_000,
        }]})),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating the record {tag:?}: expected HTTP 201, got {status} with {created:?}"
    );
    created["successfulRecords"][0]["memoryRecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("BatchCreateMemoryRecords reported no id: {created:?}"))
        .to_string()
}

/// `BatchDeleteMemoryRecords`: remove one record from the container.
async fn delete_record(router: &MultiServiceRouter, record_id: &str) {
    let (status, answered) = send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchDelete", label(MEMORY)),
        Some(json!({"records": [{"memoryRecordId": record_id}]})),
    )
    .await;
    assert_eq!(
        status, 200,
        "deleting {record_id:?}: expected HTTP 200, got {status} with {answered:?}"
    );
}

/// One page of a listing: the ids it reported and the token that resumes after it.
struct Page {
    ids: Vec<String>,
    next_token: Option<String>,
}

/// A listing this suite walks: how one page of it is fetched, and how a row is added to the
/// list it pages.
enum Listing {
    /// `ListRecommendations`, paged by query parameters.
    Recommendations,
    /// `ListMemoryRecords`, paged by a POST body.
    MemoryRecords,
}

impl Listing {
    /// Fetch one page of at most `page_size` rows, resuming after `token`.
    async fn page(
        &self,
        case: &str,
        router: &MultiServiceRouter,
        page_size: usize,
        token: Option<&str>,
    ) -> Page {
        let (status, body, member) = match self {
            Self::Recommendations => {
                let mut query = vec![format!("maxResults={page_size}")];
                if let Some(token) = token {
                    // Escaped the way an AWS SDK escapes a query value.
                    query.push(format!("nextToken={}", label(token)));
                }
                let (status, body) = send(
                    router,
                    "GET",
                    &format!("/recommendations?{}", query.join("&")),
                    None,
                )
                .await;
                (status, body, "recommendationSummaries")
            }
            Self::MemoryRecords => {
                let mut request = json!({"namespace": NAMESPACE, "maxResults": page_size});
                if let Some(token) = token {
                    request["nextToken"] = json!(token);
                }
                let (status, body) = send(
                    router,
                    "POST",
                    &format!("/memories/{}/memoryRecords", label(MEMORY)),
                    Some(request),
                )
                .await;
                (status, body, "memoryRecordSummaries")
            }
        };
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the listing, got {status} with {body:?}"
        );
        let rows = body[member].as_array().cloned().unwrap_or_default();
        assert!(
            rows.len() <= page_size,
            "case {case:?}: expected at most {page_size} rows on a page, got {}",
            rows.len()
        );
        Page {
            ids: rows
                .iter()
                .map(|row| self.id_of(case, row))
                .collect::<Vec<String>>(),
            next_token: body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string),
        }
    }

    /// The id member a row of this listing is identified by.
    fn id_of(&self, case: &str, row: &Value) -> String {
        let member = match self {
            Self::Recommendations => "recommendationId",
            Self::MemoryRecords => "memoryRecordId",
        };
        row[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a row reports no {member}: {row:?}"))
            .to_string()
    }

    /// Add one row to the list this listing pages, and answer its id.
    async fn add_row(&self, router: &MultiServiceRouter, tag: &str) -> String {
        match self {
            Self::Recommendations => start_recommendation(router, &format!("added_{tag}")).await,
            Self::MemoryRecords => create_record(router, tag).await,
        }
    }
}

/// Walk `listing` to its end at `page_size`, adding `added_per_page` rows after each page the
/// row asks for, and report every page the walk collected.
async fn walk_while_writing(
    case: &str,
    router: &MultiServiceRouter,
    listing: &Listing,
    page_size: usize,
    added_after: &[usize],
    added_per_page: usize,
) -> Vec<Vec<String>> {
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let page = listing.page(case, router, page_size, token.as_deref()).await;
        token = page.next_token;
        pages.push(page.ids);
        if added_after.contains(&pages.len()) {
            for at in 0..added_per_page {
                listing
                    .add_row(router, &format!("p{}_{at}", pages.len()))
                    .await;
            }
        }
        if token.is_none() {
            return pages;
        }
        assert!(
            pages.len() < MAX_PAGES,
            "case {case:?}: expected the nextToken chain to terminate, still had one after {} \
             pages",
            pages.len()
        );
    }
}

/// How often each id appears across the pages of a walk.
fn appearances(pages: &[Vec<String>]) -> BTreeMap<String, usize> {
    let mut counted: BTreeMap<String, usize> = BTreeMap::new();
    for id in pages.iter().flatten() {
        *counted.entry(id.clone()).or_default() += 1;
    }
    counted
}

/// Assert the rule over one walk: every row held for the whole walk on exactly one page, no
/// row twice, and a last page carrying no token (the walk returned, so the chain terminated).
fn assert_each_held_row_once(case: &str, pages: &[Vec<String>], held: &BTreeSet<String>) {
    let counted = appearances(pages);
    for id in held {
        assert_eq!(
            counted.get(id).copied().unwrap_or_default(),
            1,
            "case {case:?}: expected the row {id:?}, held for the whole walk, on exactly one \
             page, got {counted:?}"
        );
    }
    for (id, times) in &counted {
        assert_eq!(
            *times, 1,
            "case {case:?}: expected no row on two pages, got {id:?} {times} times ({counted:?})"
        );
    }
    assert!(
        pages.len() >= 2,
        "case {case:?}: expected the fixture to be paged over more than one page, got {} \
         ({:?})",
        pages.len(),
        pages.iter().map(Vec::len).collect::<Vec<usize>>()
    );
}

/// A walk of either listing reports every row held throughout it exactly once and terminates,
/// however many rows are written into the list while it is in progress.
///
/// The rows differ along what the rule generalises over: WHICH listing is paged (the
/// recommendation plane's, whose page size and token are query parameters, and the memory
/// plane's, whose are a POST body), the page size walked at (both the smallest the model
/// admits and the size the recorded walk uses — `maxResults` is `@range(1..100)`, source:
/// `smithy_query(query="operation", operation="ListRecommendations")`), how many rows are
/// written between two pages, and after which pages they are written.
#[tokio::test]
async fn a_walk_reports_each_row_held_throughout_it_exactly_once() {
    /// One row of the table: a listing walked at a page size, with rows written into it
    /// after the pages named.
    struct Case {
        case: &'static str,
        listing: Listing,
        /// How many rows the list holds before the walk starts.
        before: usize,
        page_size: usize,
        /// After which pages (1-based) rows are written into the list.
        added_after: Vec<usize>,
        /// How many rows are written each of those times.
        added_per_page: usize,
    }

    let cases: Vec<Case> = vec![
        Case {
            case: "recommendations: one job started after the first page",
            listing: Listing::Recommendations,
            before: 5,
            page_size: 2,
            added_after: vec![1],
            added_per_page: 1,
        },
        Case {
            case: "recommendations: three jobs started after the first page",
            listing: Listing::Recommendations,
            before: 5,
            page_size: 2,
            added_after: vec![1],
            added_per_page: 3,
        },
        Case {
            case: "recommendations: a job started after every page, one row per page",
            listing: Listing::Recommendations,
            before: 4,
            page_size: 1,
            added_after: (1..=MAX_PAGES).collect(),
            added_per_page: 1,
        },
        Case {
            case: "memory records: two records written after the first page",
            listing: Listing::MemoryRecords,
            before: 5,
            page_size: 2,
            added_after: vec![1],
            added_per_page: 2,
        },
        Case {
            case: "memory records: a record written after each of the first two pages",
            listing: Listing::MemoryRecords,
            before: 5,
            page_size: 2,
            added_after: vec![1, 2],
            added_per_page: 1,
        },
    ];

    for row in cases {
        let Case {
            case,
            listing,
            before,
            page_size,
            added_after,
            added_per_page,
        } = row;
        let router = emulator();
        let mut held: BTreeSet<String> = BTreeSet::new();
        for at in 0..before {
            held.insert(listing.add_row(&router, &format!("held_{at}")).await);
        }
        assert_eq!(
            held.len(),
            before,
            "case {case:?}: the fixture must hold {before} distinct rows, got {held:?}"
        );

        let pages = walk_while_writing(
            case,
            &router,
            &listing,
            page_size,
            &added_after,
            added_per_page,
        )
        .await;
        assert_each_held_row_once(case, &pages, &held);
    }
}

/// A row DELETED while a walk is in progress does not take another row's place: every row
/// held for the whole walk is still reported exactly once, and no row twice.
///
/// The rows differ along WHICH row leaves the list between two pages: one the walk has
/// already reported, one it has not reached yet, and the very row the token resumes after —
/// the one case where the cursor's own row is gone, which is what its fallback is for.
#[tokio::test]
async fn a_row_deleted_mid_walk_does_not_displace_the_rows_held_throughout() {
    // (case, which of the five records is deleted after the first page: by index into the
    //  order the walk reports them in)
    let cases: [(&str, usize); 3] = [
        ("a record the walk has already reported", 0),
        ("the record the token resumes after", 1),
        ("a record the walk has not reached yet", 4),
    ];

    for (case, deleted_at) in cases {
        let router = emulator();
        let listing = Listing::MemoryRecords;
        for at in 0..5 {
            create_record(&router, &format!("held_{at}")).await;
        }
        // The order the listing reports, read once so a row can name the position it deletes.
        let ordered = listing.page(case, &router, 100, None).await.ids;
        assert_eq!(
            ordered.len(),
            5,
            "case {case:?}: the fixture must hold five records, got {ordered:?}"
        );
        let removed = ordered[deleted_at].clone();
        let held: BTreeSet<String> = ordered
            .iter()
            .filter(|id| **id != removed)
            .cloned()
            .collect();

        let mut pages: Vec<Vec<String>> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = listing.page(case, &router, 2, token.as_deref()).await;
            token = page.next_token;
            pages.push(page.ids);
            if pages.len() == 1 {
                delete_record(&router, &removed).await;
            }
            if token.is_none() {
                break;
            }
            assert!(
                pages.len() < MAX_PAGES,
                "case {case:?}: expected the nextToken chain to terminate, still had one after \
                 {} pages",
                pages.len()
            );
        }

        let counted = appearances(&pages);
        for id in &held {
            assert_eq!(
                counted.get(id).copied().unwrap_or_default(),
                1,
                "case {case:?}: expected the record {id:?}, held for the whole walk, on exactly \
                 one page, got {counted:?}"
            );
        }
        for (id, times) in &counted {
            assert_eq!(
                *times, 1,
                "case {case:?}: expected no record on two pages, got {id:?} {times} times \
                 ({counted:?})"
            );
        }
    }
}
