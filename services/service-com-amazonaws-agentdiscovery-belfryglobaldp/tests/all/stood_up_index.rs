// SPDX-License-Identifier: CC0-1.0

//! The index `SearchPublicRecords` reports is one the service stands up itself.
//!
//! The model binds no operation that publishes a public record: the records a search
//! ranks, filters and pages are the authoritative and crawler entries the service's own
//! ingest paths publish when it is built over the engine. These tests drive the same
//! `MultiServiceRouter::dispatch` the emulator serves on its socket against a service
//! built over a FRESH engine — nothing is seeded by the test — so what they read is what
//! a client reads from a newly booted emulator.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::ops::types::{
    DescriptorEntry, Identifier, PublicRecord, RECORD_TYPE_VALUES,
};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::state::{
    identifier_value, ComAmazonawsAgentdiscoveryBelfryglobaldpState,
};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::public_record_search::search;

/// `SearchPublicRecordsResponse$nextToken` is modelled `@length{min:1,max:2048}`.
const TOKEN_LENGTH: (usize, usize) = (1, 2048);

/// The documented page size a search cuts when the caller names none: "Max records per
/// page. Default 20, max 100."
const DEFAULT_PAGE: usize = 20;

/// A router serving this service over an engine nothing has written: the index it
/// answers from is the one the service stands up for itself.
fn router_over_a_fresh_engine() -> MultiServiceRouter {
    router_over(Arc::new(engine::InMemoryEngine::new()))
}

/// A router serving this service over `engine`.
fn router_over(engine: Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One record as a search reports it: the text its identifier carries and its type.
type Reported = (String, String);

/// The records one response reports, in the order it reports them.
fn reported(case: &str, body: &Value) -> Vec<Reported> {
    body["records"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: records must be a list, got {body}"))
        .iter()
        .map(|record| {
            let identifier = &record["identifier"];
            let value = identifier["domain"]
                .as_str()
                .or_else(|| identifier["uri"].as_str())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an identifier names domain or uri, got {identifier}")
                });
            let record_type = record["recordType"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a record carries its recordType, got {record}")
            });
            (value.to_string(), record_type.to_string())
        })
        .collect()
}

/// Walk every page of one search, asserting what a page of a paged read must satisfy:
/// no page carries more than the page size, a page handed back with a token is a FULL
/// page, every token is a string of the modelled length, and the last page carries none.
async fn walk(
    case: &str,
    router: &MultiServiceRouter,
    page_size: usize,
    criteria: &Value,
) -> Vec<Reported> {
    let mut walked: Vec<Reported> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let mut body = criteria.clone();
        body["maxResults"] = json!(page_size);
        if let Some(resume) = token.as_deref() {
            body["nextToken"] = json!(resume);
        }
        let (status, response) = search(router, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
        let page = reported(case, &response);
        pages += 1;
        assert!(
            page.len() <= page_size,
            "case {case:?}: page {pages} carries {} records, more than the page size {page_size}",
            page.len()
        );
        walked.extend(page.clone());
        token = response["nextToken"].as_str().map(str::to_string);
        match &token {
            Some(issued) => {
                assert_eq!(
                    page.len(),
                    page_size,
                    "case {case:?}: page {pages} is short but carries a nextToken"
                );
                let length = issued.chars().count();
                assert!(
                    (TOKEN_LENGTH.0..=TOKEN_LENGTH.1).contains(&length),
                    "case {case:?}: the token of page {pages} is {length} characters, outside {TOKEN_LENGTH:?}"
                );
            }
            None => break,
        }
        assert!(
            pages <= walked.len(),
            "case {case:?}: the walk did not end after {pages} pages"
        );
    }
    walked
}

/// A newly built service answers an unfiltered search from a standing index: the search
/// reports records, every page of the walk is cut from one order, and the walk covers
/// the same records exactly once whatever page size the caller asked for.
#[tokio::test]
async fn an_unfiltered_search_reports_the_standing_index() {
    let router = router_over_a_fresh_engine();
    let whole = walk("maxResults=100", &router, 100, &json!({})).await;
    assert!(
        whole.len() > DEFAULT_PAGE,
        "expected more records than one default page of {DEFAULT_PAGE}, got {}",
        whole.len()
    );
    let distinct: BTreeSet<&str> = whole
        .iter()
        .map(|(identifier, _)| identifier.as_str())
        .collect();
    assert_eq!(
        distinct.len(),
        whole.len(),
        "expected every reported record to be a distinct one, got {whole:?}"
    );

    // The page sizes differ along what the rule generalises over: one record per page,
    // sizes that divide the index and sizes that do not, the documented default, the
    // documented maximum, and a size past the whole index.
    for page_size in [1_usize, 3, 10, DEFAULT_PAGE, 100, whole.len() + 1] {
        let page_size = page_size.min(100);
        let case = format!("maxResults={page_size}");
        let walked = walk(&case, &router, page_size, &json!({})).await;
        assert_eq!(
            walked, whole,
            "case {case:?}: every page size must walk the same index in the same order"
        );
    }

    // A search that names no page size at all is served at the documented default, and
    // the index is larger than that, so the page is full and a token is due.
    let (status, response) = search(&router, &json!({})).await;
    assert_eq!(status, 200, "no maxResults: expected 200, got {response}");
    assert_eq!(
        reported("no maxResults", &response).len(),
        DEFAULT_PAGE,
        "no maxResults: expected the documented default page of {DEFAULT_PAGE}, got {response}"
    );
    assert!(
        response["nextToken"].is_string(),
        "no maxResults: records remain past a full page, so a token is due, got {response}"
    );
}

/// A full page hands back a token that resumes exactly where that page ended, so a
/// client paging the directory reads each record once and in order.
#[tokio::test]
async fn a_full_page_resumes_where_the_previous_page_ended() {
    let router = router_over_a_fresh_engine();
    let whole = walk("maxResults=100", &router, 100, &json!({})).await;

    for page_size in [2_usize, 5, 10] {
        let case = format!("maxResults={page_size}");
        let (status, first) = search(&router, &json!({ "maxResults": page_size })).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {first}");
        let page = reported(&case, &first);
        assert_eq!(
            page,
            whole[..page_size].to_vec(),
            "case {case:?}: the first page must be the start of the index"
        );
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} records remain past a page of {page_size}, so a token is due: {first}",
                    whole.len() - page_size
                )
            })
            .to_string();
        let (status, second) = search(
            &router,
            &json!({ "maxResults": page_size, "nextToken": token }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {second}");
        assert_eq!(
            reported(&case, &second),
            whole[page_size..2 * page_size].to_vec(),
            "case {case:?}: the second page must resume exactly after the first"
        );
    }
}

/// The index spans the record types the model enumerates, and a `recordType` condition
/// partitions it: for every value, the records `$eq` admits and the records `$ne` admits
/// are disjoint and together are the whole index.
#[tokio::test]
async fn a_record_type_condition_partitions_the_standing_index() {
    let router = router_over_a_fresh_engine();
    let whole = walk("unfiltered", &router, 100, &json!({})).await;
    let types: BTreeSet<&str> = whole.iter().map(|(_, kind)| kind.as_str()).collect();
    assert!(
        types.len() >= 2,
        "the index holds records of {} type(s), expected at least 2: {types:?}",
        types.len()
    );
    assert!(
        types.iter().all(|kind| RECORD_TYPE_VALUES.contains(kind)),
        "every reported record type must be one of the model's {RECORD_TYPE_VALUES:?}, got {types:?}"
    );

    // Every value the model enumerates is a row, whether or not the index publishes a
    // record of it: the partition has to hold for a type nothing carries too.
    for kind in RECORD_TYPE_VALUES {
        let case = format!("recordType {kind}");
        let admitted = walk(
            &case,
            &router,
            100,
            &json!({ "filters": { "recordType": { "$eq": kind } } }),
        )
        .await;
        let excluded = walk(
            &case,
            &router,
            100,
            &json!({ "filters": { "recordType": { "$ne": kind } } }),
        )
        .await;
        let expected: Vec<Reported> = whole
            .iter()
            .filter(|(_, held)| held == kind)
            .cloned()
            .collect();
        assert_eq!(
            admitted, expected,
            "case {case:?}: $eq must admit exactly the records of that type"
        );
        let remainder: Vec<Reported> = whole
            .iter()
            .filter(|(_, held)| held != kind)
            .cloned()
            .collect();
        assert_eq!(
            excluded, remainder,
            "case {case:?}: $ne must admit exactly the rest of the index"
        );
        let mut partition = admitted.clone();
        partition.extend(excluded.clone());
        assert_eq!(
            partition.len(),
            whole.len(),
            "case {case:?}: the two conditions must partition the index, got {} and {}",
            admitted.len(),
            excluded.len()
        );
    }
}

/// Standing the index up is an ingest, not a read: it publishes into a store nothing has
/// published into, and leaves a store an ingest path has already written exactly as that
/// path wrote it — so building the service over one engine twice neither duplicates a
/// record nor replaces one.
#[tokio::test]
async fn the_standing_index_leaves_an_already_published_store_alone() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let published = PublicRecord {
        identifier: Identifier::Domain("ingested.example.com".to_string()),
        display_name: "Ingested Agent".to_string(),
        description: Some(
            "A record an ingest path published before the service was built.".to_string(),
        ),
        record_type: "AGENT".to_string(),
        domain: Some("ingested.example.com".to_string()),
        descriptors: Some(HashMap::from([(
            "a2aAgentCard".to_string(),
            DescriptorEntry {
                data: Some("{\"name\":\"Ingested Agent\"}".to_string()),
                version: Some("0.3.0".to_string()),
                source: None,
                additional_data: None,
            },
        )])),
        trust_manifests: None,
        record_version: Some("1.0.0".to_string()),
        created_at: None,
        updated_at: None,
    };
    let held = identifier_value(&published.identifier).to_string();
    engine
        .state::<ComAmazonawsAgentdiscoveryBelfryglobaldpState>()
        .lock()
        .insert_record(published);

    let router = router_over(Arc::clone(&engine));
    let walked = walk("one ingested record", &router, 100, &json!({})).await;
    assert_eq!(
        walked,
        vec![(held.clone(), "AGENT".to_string())],
        "a store an ingest path wrote must be reported as it was written"
    );

    // A second service over the same engine: the index is still the one that was
    // published into it.
    let again = router_over(Arc::clone(&engine));
    let walked = walk("built twice", &again, 100, &json!({})).await;
    assert_eq!(
        walked,
        vec![(held, "AGENT".to_string())],
        "building the service again must not republish over the index"
    );
}

/// A service built over a fresh engine twice reports one index, not two copies of it:
/// the records are the same and each identifier appears once.
#[tokio::test]
async fn the_standing_index_is_published_once_per_store() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let first = router_over(Arc::clone(&engine));
    let once = walk("built once", &first, 100, &json!({})).await;
    let second = router_over(Arc::clone(&engine));
    let twice = walk("built twice", &second, 100, &json!({})).await;
    assert_eq!(
        twice, once,
        "expected the same index from the same store, got {} then {} records",
        once.len(),
        twice.len()
    );
    let distinct: BTreeSet<&str> = twice
        .iter()
        .map(|(identifier, _)| identifier.as_str())
        .collect();
    assert_eq!(
        distinct.len(),
        twice.len(),
        "expected each identifier once, got {twice:?}"
    );
}
