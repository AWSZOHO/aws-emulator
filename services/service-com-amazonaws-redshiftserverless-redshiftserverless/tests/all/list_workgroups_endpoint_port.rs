// SPDX-License-Identifier: CC0-1.0

//! What a PAGED `ListWorkgroups` reports for each workgroup it lists.
//!
//! The rule under test: **a listing of workgroups reports, on every page, exactly the stored
//! `Workgroup` that `GetWorkgroup` reports for the same workgroup** — so `endpoint.port` on a
//! listing entry is the workgroup's own `port`, "the custom port to use when connecting to a
//! workgroup. Valid port ranges are 5431-5455 and 8191-8215. The default is 5439."
//! (`smithy_query(query="shape", shape="Workgroup")`, member `port`; `Endpoint$port` is "the
//! port that Amazon Redshift Serverless listens on"), and never the port of a socket this
//! process happened to bind for that workgroup's SQL wire, which the core assigns and which
//! differs per workgroup and per boot.
//!
//! What this suite adds to the ones beside it, rather than repeating them: it drives the
//! PAGINATED listing path — `maxResults` with the `nextToken` walk, the path a client that
//! formats one connection string per workgroup actually uses — and asserts page size changes
//! nothing about the content of an entry. The create defaults and the `GetWorkgroup` round
//! trip are `tests/all/workgroup_configured_port.rs`; the session dialled on the published
//! pair is `tests/all/workgroup_sql_endpoint.rs`; the refusal of a port outside the documented
//! ranges is `tests/all/namespace_workgroup_lifecycle.rs`.
//!
//! The rows span what the rule generalises over: whether the create names a port at all, and
//! which of the two documented ranges it falls in — each published bound of both ranges and an
//! interior value the recorded call did not use. The page sizes span one entry per page, a
//! size that divides the listing, a size that leaves a short last page, a size larger than the
//! listing and no `maxResults` at all.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_redshiftserverless_redshiftserverless::state;
use smithy_server_runtime::MultiServiceRouter;

use super::namespace_workgroup_lifecycle::at;

/// How long a case waits for the status transition the clock owes a freshly created
/// workgroup. Generous next to that span, so a loaded runner cannot fail a case, and the wait
/// is on the CONDITION rather than on a clock.
const WAIT_DEADLINE: Duration = Duration::from_secs(120);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One emulator with an empty store, holding the shared engine beside the router so a case can
/// read the listener the create opened out of the store and compare it with what the listing
/// published.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_redshiftserverless_redshiftserverless::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Call `operation` with `body`; answer its HTTP status and parsed JSON body.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("RedshiftServerless.{operation}"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/redshift-serverless/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef",
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// [`Self::call`] for an operation that must succeed.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case}: {operation} expected 200, got {status} with {parsed}"
        );
        parsed
    }

    /// The port of the listener this emulator opened for the workgroup `name`, read out of the
    /// store the handlers write — the socket the core assigned, a property of this process
    /// rather than of the workgroup.
    fn listener_port(&self, case: &str, name: &str) -> i64 {
        let store = state::service_state(&*self.engine)
            .unwrap_or_else(|| panic!("case {case}: the emulator holds this service's store"));
        let store = store.lock();
        let record = store
            .workgroups
            .get(name)
            .unwrap_or_else(|| panic!("case {case}: the workgroup {name} the create made"));
        let plane = record
            .endpoint_plane
            .as_ref()
            .unwrap_or_else(|| panic!("case {case}: the create opens the workgroup's endpoint"));
        i64::from(plane.endpoint().port)
    }

    /// Walk the whole listing with `page_size` entries per page, following `nextToken` until
    /// the service answers none, and answer every entry in the order the pages reported them.
    ///
    /// Asserts the walk terminates: a listing of `expected` workgroups cannot take more pages
    /// than it has entries, whatever the page size.
    async fn list_workgroups(
        &self,
        case: &str,
        page_size: Option<i64>,
        expected: usize,
    ) -> Vec<Value> {
        let mut entries: Vec<Value> = Vec::new();
        let mut next_token: Option<String> = None;
        for _ in 0..=expected {
            let mut request = json!({});
            if let Some(object) = request.as_object_mut() {
                if let Some(page_size) = page_size {
                    object.insert("maxResults".to_string(), json!(page_size));
                }
                if let Some(token) = next_token.as_deref() {
                    object.insert("nextToken".to_string(), json!(token));
                }
            }
            let page = self.ok(case, "ListWorkgroups", request).await;
            let listed = page["workgroups"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case}: ListWorkgroups must report a workgroups list, got {page}")
                })
                .clone();
            if let Some(page_size) = page_size {
                let on_page = i64::try_from(listed.len()).expect("a page length fits");
                assert!(
                    on_page <= page_size,
                    "case {case}: a page of at most {page_size} entries carried {on_page}"
                );
            }
            entries.extend(listed);
            match page["nextToken"].as_str() {
                Some(token) => next_token = Some(token.to_string()),
                None => return entries,
            }
        }
        panic!("case {case}: the listing never ran out of pages after {expected} entries")
    }
}

/// One row of the table: what the create asks for, and the port the workgroup must then
/// publish on every read of it.
///
/// The ports are the ones `Workgroup$port` documents — "Valid port ranges are 5431-5455 and
/// 8191-8215. The default is 5439." — so the rows carry each published bound of both ranges,
/// one value inside a range that the recorded call did not use, and the create that names no
/// port at all.
struct Row {
    case: &'static str,
    namespace: &'static str,
    workgroup: &'static str,
    /// The `port` member the create carries, or `None` for a create that names none.
    requested: Option<i64>,
    /// The port `Workgroup$port` and `Endpoint$port` must both report afterwards.
    published: i64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create that names no port takes the documented default",
            namespace: "listed-default-ns",
            workgroup: "listed-default-wg",
            requested: None,
            published: i64::from(state::DEFAULT_PORT),
        },
        Row {
            case: "the first port of the low range",
            namespace: "listed-low-first-ns",
            workgroup: "listed-low-first-wg",
            requested: Some(5431),
            published: 5431,
        },
        Row {
            case: "a port inside the low range",
            namespace: "listed-low-inside-ns",
            workgroup: "listed-low-inside-wg",
            requested: Some(5447),
            published: 5447,
        },
        Row {
            case: "the last port of the low range",
            namespace: "listed-low-last-ns",
            workgroup: "listed-low-last-wg",
            requested: Some(5455),
            published: 5455,
        },
        Row {
            case: "the first port of the high range",
            namespace: "listed-high-first-ns",
            workgroup: "listed-high-first-wg",
            requested: Some(8191),
            published: 8191,
        },
        Row {
            case: "the last port of the high range",
            namespace: "listed-high-last-ns",
            workgroup: "listed-high-last-wg",
            requested: Some(8215),
            published: 8215,
        },
    ]
}

/// Create every row's namespace and workgroup, then wait for each workgroup to report
/// `AVAILABLE` — the state the check's client lists from. The creates all run first, so the
/// transitions the clock owes them are outstanding together rather than one after another.
async fn create_every_row(emulator: &Emulator, rows: &[Row]) {
    for row in rows {
        emulator
            .ok(
                row.case,
                "CreateNamespace",
                json!({ "namespaceName": row.namespace }),
            )
            .await;
        let mut request = json!({
            "workgroupName": row.workgroup,
            "namespaceName": row.namespace,
            // The behavioral client creates its workgroup with a capacity and no public
            // address, so the rows carry both: neither bears on the published port, and a
            // listing entry has to be right beside them.
            "baseCapacity": 32,
            "publiclyAccessible": false,
        });
        if let (Some(object), Some(port)) = (request.as_object_mut(), row.requested) {
            object.insert("port".to_string(), json!(port));
        }
        emulator.ok(row.case, "CreateWorkgroup", request).await;
    }
    for row in rows {
        wait_until_available(emulator, row.case, row.workgroup).await;
    }
}

/// Wait until `workgroup` reports `AVAILABLE` and answer it as `GetWorkgroup` reports it then.
///
/// A create leaves a workgroup in a transient status that settles on its own a moment later,
/// with nobody calling; the wait is on that status rather than on a clock.
async fn wait_until_available(emulator: &Emulator, case: &str, workgroup: &str) -> Value {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let read = emulator
            .ok(case, "GetWorkgroup", json!({ "workgroupName": workgroup }))
            .await["workgroup"]
            .clone();
        if read["status"] == json!("AVAILABLE") {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the workgroup {workgroup} never reported AVAILABLE, last status {:?}",
            read["status"]
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The entry of the listing `entries` whose `workgroupName` is `workgroup`.
fn entry_for<'a>(case: &str, entries: &'a [Value], workgroup: &str) -> &'a Value {
    entries
        .iter()
        .find(|entry| entry["workgroupName"] == json!(workgroup))
        .unwrap_or_else(|| panic!("case {case}: the listing must report the workgroup {workgroup}"))
}

/// RULE: every entry of a paged workgroup listing is the stored workgroup `GetWorkgroup`
/// reports, so its `endpoint.port` is the port the workgroup is CONFIGURED on — the documented
/// default when the create named none — and never the port of the listener serving its wire.
#[tokio::test]
async fn a_paged_listing_reports_each_workgroups_configured_port() {
    let emulator = Emulator::new();
    let rows = rows();
    create_every_row(&emulator, &rows).await;

    // Paged one entry at a time: the walk a client doing the same would make, and the page
    // size that puts every entry on a page of its own.
    let entries = emulator
        .list_workgroups("one entry per page", Some(1), rows.len())
        .await;
    assert_eq!(
        entries.len(),
        rows.len(),
        "case one entry per page: expected {} entries, got {}",
        rows.len(),
        entries.len()
    );

    for row in &rows {
        let case = row.case;
        let entry = entry_for(case, &entries, row.workgroup);
        assert_eq!(
            at(entry, "endpoint.port"),
            &json!(row.published),
            "case {case}: expected the listed endpoint.port to be {}, got {:?}",
            row.published,
            at(entry, "endpoint.port")
        );
        assert_eq!(
            entry["port"],
            json!(row.published),
            "case {case}: expected the listed port to be {}, got {:?}",
            row.published,
            entry["port"]
        );

        // The number is one a client could legally have asked for: inside one of the two
        // ranges the model documents, where a socket the operating system assigns need not
        // lie — and it is NOT the socket this emulator bound for the workgroup's wire.
        let published = i32::try_from(row.published).expect("a documented port fits");
        assert!(
            state::port_in_documented_range(published),
            "case {case}: expected a port inside the documented ranges, got {published}"
        );
        let listener_port = emulator.listener_port(case, row.workgroup);
        assert_ne!(
            listener_port, row.published,
            "case {case}: the listed port must be the workgroup's own, not the listener's \
             ({listener_port})"
        );

        // And the entry is the whole stored workgroup, which is what makes a listing usable in
        // place of a get: identical in content to what `GetWorkgroup` answers.
        let read = emulator
            .ok(
                case,
                "GetWorkgroup",
                json!({ "workgroupName": row.workgroup }),
            )
            .await["workgroup"]
            .clone();
        assert_eq!(
            entry, &read,
            "case {case}: expected the listing entry to be the workgroup GetWorkgroup reports \
             ({read:?}), got {entry:?}"
        );
    }
}

/// RULE: paging is how much of the listing one call answers, not what an entry says — so every
/// page size reports the same workgroups with the same endpoints, and listing again changes
/// nothing a later caller sees.
#[tokio::test]
async fn the_page_size_changes_nothing_about_an_entry() {
    let emulator = Emulator::new();
    let rows = rows();
    create_every_row(&emulator, &rows).await;
    let count = rows.len();

    // The page sizes span one entry per page, a size that divides the listing, a size that
    // leaves a short last page, a size larger than the whole listing, the model's maximum
    // (`ListWorkgroupsRequest$maxResults`, range 1..100) and no `maxResults` at all.
    let sizes: Vec<Option<i64>> = vec![
        Some(1),
        Some(2),
        Some(4),
        Some(i64::try_from(count).expect("the row count fits") + 1),
        Some(100),
        None,
    ];
    let reference = emulator
        .list_workgroups("the whole listing", None, count)
        .await;

    for size in sizes {
        let case = match size {
            Some(size) => format!("a page size of {size}"),
            None => "no page size".to_string(),
        };
        // Twice over, because a listing is a READ: the second walk must answer exactly what
        // the first did.
        for attempt in 1..=2 {
            let entries = emulator.list_workgroups(&case, size, count).await;
            assert_eq!(
                entries.len(),
                count,
                "case {case}: walk #{attempt} expected {count} entries, got {}",
                entries.len()
            );
            assert_eq!(
                entries, reference,
                "case {case}: walk #{attempt} must report the same workgroups as the unpaged \
                 listing"
            );
        }
    }
}
