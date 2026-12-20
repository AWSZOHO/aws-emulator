// SPDX-License-Identifier: CC0-1.0

//! The HISTORY of a data lineage node.
//!
//! RULE: processing a posted OpenLineage run event builds one lineage node per thing the
//! event names — each dataset the run read and wrote, the job, and the run — and gives each
//! of those nodes one VERSION standing at the instant the event stated; a later event naming
//! the same thing adds another version to the same node rather than replacing it, and
//! `ListLineageNodeHistory` lists those versions for the node its `identifier` addresses,
//! which is either the identifier the service minted for it or the `sourceIdentifier` the
//! events name it by. A domain holding no node that identifier addresses has no history to
//! list and answers HTTP 404 `ResourceNotFoundException`.
//!
//! The node of a RUN is the exception, because of what it stands for: a run is ONE execution,
//! named by the `runId` its events repeat, so each further event about it reports a later
//! state of that same execution and the node keeps ONE record of it, standing at the instant
//! of the latest event about the run.
//!
//! The rows of each table below differ along what the rule generalises over: which thing of
//! the event the node stands for (an input dataset, an output dataset, the job, the run),
//! whether the thing carries a namespace, which side of the graph the node has neighbours
//! on, how many events have named it, and how the history is asked for (ordering, the
//! timestamp window, the page size).
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the graph the clock owes a posted event: far longer than the
/// spans the service gives the steps of processing one, so a loaded host still reaches it.
/// The wait is for the CONDITION; this only bounds how long it is looked for.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The node type names the service gives the nodes a run event contributes.
const DATASET_NODE_TYPE: &str = "amazon.datazone.DatasetLineageNodeType";
const JOB_NODE_TYPE: &str = "amazon.datazone.JobLineageNodeType";
const JOB_RUN_NODE_TYPE: &str = "amazon.datazone.JobRunLineageNodeType";

/// The one sentence this service refuses a pagination token it never issued with.
const MALFORMED_PAGINATION_TOKEN: &str = "The token is malformed";

/// The job every event in this suite belongs to.
const JOB_NAMESPACE: &str = "sales-etl";
const JOB_NAME: &str = "daily-rollup";

/// The path `PostLineageEvent` is bound to (smithy_query operation="PostLineageEvent").
fn events_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/lineage/events")
}

/// The path one node's history is addressed at (smithy_query
/// operation="ListLineageNodeHistory"), with `identifier` percent-encoded as a client puts a
/// `@httpLabel` on the wire — a node identifier carries the `/` that joins its parts.
fn history_path(domain: &str, identifier: &str, query: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}/history{query}",
        urlencode(identifier)
    )
}

/// One OpenLineage run event, as a producer sends it.
fn run_event(event_type: &str, run_id: &str, event_time: &str, datasets: (Vec<Value>, Vec<Value>)) -> Vec<u8> {
    job_run_event(JOB_NAME, event_type, run_id, event_time, datasets)
}

/// The same, for a run of the job `job` rather than of this suite's own job.
fn job_run_event(
    job: &str,
    event_type: &str,
    run_id: &str,
    event_time: &str,
    datasets: (Vec<Value>, Vec<Value>),
) -> Vec<u8> {
    let event = json!({
        "eventTime": event_time,
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": event_type,
        "run": { "runId": run_id },
        "job": { "namespace": JOB_NAMESPACE, "name": job },
        "inputs": datasets.0,
        "outputs": datasets.1,
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

/// A dataset an event lists, with the namespace it is unique in.
fn dataset(namespace: &str, name: &str) -> Value {
    json!({ "namespace": namespace, "name": name })
}

/// A dataset an event lists with no namespace at all.
fn unnamespaced(name: &str) -> Value {
    json!({ "name": name })
}

/// The `sourceIdentifier` the service names the node of an OpenLineage DATASET name by: the
/// namespace and the name joined with a slash, and the name alone when the event stated no
/// namespace.
fn node_identifier(namespace: Option<&str>, name: &str) -> String {
    match namespace {
        Some(namespace) => format!("{namespace}/{name}"),
        None => name.to_string(),
    }
}

/// The identifier of the node this suite's JOB contributes: a job's namespace and name are
/// joined with a DOT, where a dataset's are joined with a slash.
fn job_identifier() -> String {
    job_identifier_of(JOB_NAME)
}

/// The same, for any job of this suite's namespace.
fn job_identifier_of(job: &str) -> String {
    format!("{JOB_NAMESPACE}.{job}")
}

/// The identifier of the node one RUN of this suite's job contributes: the job's dotted
/// identifier, then the `runId`.
fn run_identifier(run_id: &str) -> String {
    run_identifier_of(JOB_NAME, run_id)
}

/// The same, for a run of any job of this suite's namespace.
fn run_identifier_of(job: &str, run_id: &str) -> String {
    format!("{}/{run_id}", job_identifier_of(job))
}

/// A timestamp as a client puts an `@httpQuery` one on the wire: the RFC-3339 date-time
/// restJson1 binds a plain timestamp to a query string as, percent-encoded.
fn query_instant(instant: &str) -> String {
    urlencode(instant)
}

/// Post `payload` to `domain`, and answer the id of the event it recorded.
async fn post_event(dz: &Emulator, domain: &str, payload: &[u8]) -> String {
    let posted = dz.call_payload("POST", &events_path(domain), payload, &[]).await;
    assert_eq!(
        posted.status, 200,
        "posting a run event must be served, got {} {:?}",
        posted.status, posted.body
    );
    posted.s("id")
}

/// Ask for one node's history.
async fn history(dz: &Emulator, domain: &str, identifier: &str, query: &str) -> Answer {
    dz.call("GET", &history_path(domain, identifier, query), None)
        .await
}

/// The `nodes` of an answered history, as a list of values.
fn nodes_of(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// A member of one node of a history, as a string.
fn member(node: &Value, member: &str) -> String {
    node.get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            node.get(member)
                .map(ToString::to_string)
                .unwrap_or_else(|| "<absent>".to_string())
        })
}

/// Look again until `identifier` names a node with at least `versions` versions, or a
/// generous deadline passes: the graph is built by the CLOCK, so the wait is for that
/// condition and never for a fixed time.
async fn await_history(dz: &Emulator, domain: &str, identifier: &str, versions: usize) -> Answer {
    let started = Instant::now();
    loop {
        let answer = history(dz, domain, identifier, "").await;
        if answer.status == 200 && nodes_of(&answer).len() >= versions {
            return answer;
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "node {identifier:?} never reached {versions} version(s): last answer {} {:?}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One node a processed run event must contribute: the case it stands for, the identifier
/// that addresses it, and what the service must report for it.
struct Contributed {
    case: &'static str,
    identifier: String,
    /// The `sourceIdentifier` the ROW of the answered history reports, which is the
    /// addressed node's own for everything the events report versions of — and the RUN's for
    /// a JOB node, whose history is the runs of that job.
    row_identifier: String,
    type_name: &'static str,
    name: String,
    /// Whether the node has an upstream neighbour at this event, and a downstream one.
    upstream: bool,
    downstream: bool,
}

#[tokio::test]
async fn a_processed_run_event_builds_a_node_for_everything_it_names() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node history").await;

    let run_id = "2f8b1c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";
    post_event(
        &dz,
        &domain,
        &run_event(
            "START",
            run_id,
            "2026-02-03T04:05:06Z",
            (
                vec![
                    dataset("glue", "sales.orders"),
                    unnamespaced("standalone-feed"),
                    dataset("glue", "sales.scratch"),
                ],
                vec![
                    dataset("glue", "sales.daily_totals"),
                    dataset("glue", "sales.scratch"),
                ],
            ),
        ),
    )
    .await;

    // One row per thing the event named, differing along which side of the graph the node
    // sits on and whether the thing carried a namespace.
    let contributed = [
        Contributed {
            case: "a dataset the run read",
            identifier: node_identifier(Some("glue"), "sales.orders"),
            row_identifier: node_identifier(Some("glue"), "sales.orders"),
            type_name: DATASET_NODE_TYPE,
            name: "sales.orders".to_string(),
            upstream: false,
            downstream: true,
        },
        Contributed {
            case: "a dataset the run read that carries no namespace",
            identifier: node_identifier(None, "standalone-feed"),
            row_identifier: node_identifier(None, "standalone-feed"),
            type_name: DATASET_NODE_TYPE,
            name: "standalone-feed".to_string(),
            upstream: false,
            downstream: true,
        },
        Contributed {
            case: "a dataset the run wrote",
            identifier: node_identifier(Some("glue"), "sales.daily_totals"),
            row_identifier: node_identifier(Some("glue"), "sales.daily_totals"),
            type_name: DATASET_NODE_TYPE,
            name: "sales.daily_totals".to_string(),
            upstream: true,
            downstream: false,
        },
        Contributed {
            case: "a dataset the run both read and wrote",
            identifier: node_identifier(Some("glue"), "sales.scratch"),
            row_identifier: node_identifier(Some("glue"), "sales.scratch"),
            type_name: DATASET_NODE_TYPE,
            name: "sales.scratch".to_string(),
            upstream: true,
            downstream: true,
        },
        Contributed {
            // What has happened to a JOB is its executions, so its history is the run the
            // event reported rather than the job re-reported once per event.
            case: "the job the run belongs to, whose history is that run",
            identifier: job_identifier(),
            row_identifier: run_identifier(run_id),
            type_name: JOB_RUN_NODE_TYPE,
            name: run_id.to_string(),
            upstream: true,
            downstream: true,
        },
        Contributed {
            case: "the run itself",
            identifier: run_identifier(run_id),
            row_identifier: run_identifier(run_id),
            type_name: JOB_RUN_NODE_TYPE,
            name: run_id.to_string(),
            upstream: true,
            downstream: true,
        },
    ];

    for Contributed {
        case,
        identifier,
        row_identifier,
        type_name,
        name,
        upstream,
        downstream,
    } in contributed
    {
        let answered = await_history(&dz, &domain, &identifier, 1).await;
        let nodes = nodes_of(&answered);
        assert_eq!(
            nodes.len(),
            1,
            "case {case:?}: one event names the node once, so its history is one row, \
             got {nodes:?}"
        );
        let node = &nodes[0];
        assert_eq!(
            (
                member(node, "typeName"),
                member(node, "sourceIdentifier"),
                member(node, "name"),
                member(node, "domainId"),
            ),
            (
                type_name.to_string(),
                row_identifier.clone(),
                name.clone(),
                domain.clone(),
            ),
            "case {case:?}: expected the node the event named, got {node:?}"
        );
        // The instant the event stated, as epoch seconds on the wire.
        assert_eq!(
            member(node, "eventTimestamp"),
            "1770091506",
            "case {case:?}: the version must stand at the instant the event stated, got \
             {node:?}"
        );
        assert!(
            node.get("id").and_then(Value::as_str).is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 36
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            }),
            "case {case:?}: the node must report a LineageNodeId, got {node:?}"
        );

        // The side of the graph the node has neighbours on, read through the direction
        // filter: a dataset the run read is upstream of it and has nothing upstream of
        // itself, and the run and its job sit between the two sides.
        for (direction, expected) in [("UPSTREAM", upstream), ("DOWNSTREAM", downstream)] {
            let filtered = history(
                &dz,
                &domain,
                &identifier,
                &format!("?direction={direction}"),
            )
            .await;
            assert_eq!(
                filtered.status, 200,
                "case {case:?}: asking for the {direction} side must be served, got {} {:?}",
                filtered.status, filtered.body
            );
            assert_eq!(
                !nodes_of(&filtered).is_empty(),
                expected,
                "case {case:?}: direction={direction} must keep the version only when the \
                 node has such a neighbour, got {:?}",
                filtered.body
            );
        }
    }
}

#[tokio::test]
async fn every_event_naming_a_node_adds_a_version_to_its_history() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node versions").await;

    // One run reported three times, each report a further `OpenLineageRunState` of it
    // (smithy_query shape="OpenLineageRunState") at its own instant. Every event names the
    // dataset the run read, so that DATASET node is the one gaining a version per event; the
    // RUN node is the one execution those events report, so it keeps one record of itself
    // (asserted below).
    let run_id = "3a9c2d5e-6f70-4b8c-9d0e-1f2a3b4c5d6e";
    let reports = [
        ("START", "2026-03-04T05:06:07Z", 1772600767_i64),
        ("RUNNING", "2026-03-04T05:07:07Z", 1772600827),
        ("ABORT", "2026-03-04T05:08:07Z", 1772600887),
    ];
    for (state, event_time, _) in reports {
        post_event(
            &dz,
            &domain,
            &run_event(
                state,
                run_id,
                event_time,
                (vec![dataset("glue", "sales.orders")], vec![]),
            ),
        )
        .await;
    }

    let identifier = node_identifier(Some("glue"), "sales.orders");
    let answered = await_history(&dz, &domain, &identifier, reports.len()).await;
    let nodes = nodes_of(&answered);
    assert_eq!(
        nodes.len(),
        reports.len(),
        "each event naming the dataset adds a version, so its history has {} of them, got \
         {nodes:?}",
        reports.len()
    );
    // Every version is a version of ONE node: the id is the node's, and the instant is what
    // tells two versions apart.
    let ids: Vec<String> = nodes.iter().map(|node| member(node, "id")).collect();
    assert!(
        ids.windows(2).all(|pair| pair[0] == pair[1]),
        "every version of one node must report that node's id, got {ids:?}"
    );
    let instants: Vec<String> = nodes
        .iter()
        .map(|node| member(node, "eventTimestamp"))
        .collect();
    assert_eq!(
        instants,
        reports
            .iter()
            .map(|(_, _, seconds)| seconds.to_string())
            .collect::<Vec<String>>(),
        "a history names every version's instant, oldest first, got {instants:?}"
    );

    // One row per identifier that addresses this node: the id the service minted for it and
    // the identifier the events name it by. Each answers the same history.
    let minted = ids.first().cloned().unwrap_or_default();
    for (case, addressed_by) in [
        ("the id the service minted", minted.as_str()),
        ("the identifier the events name it by", identifier.as_str()),
    ] {
        let answered = history(&dz, &domain, addressed_by, "").await;
        assert_eq!(
            nodes_of(&answered)
                .iter()
                .map(|node| (member(node, "id"), member(node, "eventTimestamp")))
                .collect::<Vec<(String, String)>>(),
            instants
                .iter()
                .map(|instant| (minted.clone(), instant.clone()))
                .collect::<Vec<(String, String)>>(),
            "case {case:?}: every identifier that addresses the node must answer its one \
             history, got {} {:?}",
            answered.status,
            answered.body
        );
    }

    // The RUN those events report is ONE execution, so its node holds one record of it,
    // standing at the instant of the latest event about it — and every identifier that
    // addresses the run answers that one record. A run is reported under a `runId` unique
    // across runs, so the run id alone addresses it too.
    let run_node = run_identifier(run_id);
    let (_, _, latest_instant) = reports[reports.len() - 1];
    for (case, addressed_by) in [
        ("the identifier the events name it by", run_node.as_str()),
        ("the run id on its own", run_id),
    ] {
        let answered = await_history(&dz, &domain, addressed_by, 1).await;
        assert_eq!(
            nodes_of(&answered)
                .iter()
                .map(|node| member(node, "eventTimestamp"))
                .collect::<Vec<String>>(),
            vec![latest_instant.to_string()],
            "case {case:?}: the run keeps one record, at the instant of the latest event \
             about it, got {} {:?}",
            answered.status,
            answered.body
        );
    }

    // `DESCENDING` answers the same history backwards.
    let reversed = history(&dz, &domain, &identifier, "?sortOrder=DESCENDING").await;
    let mut expected = instants.clone();
    expected.reverse();
    assert_eq!(
        nodes_of(&reversed)
            .iter()
            .map(|node| member(node, "eventTimestamp"))
            .collect::<Vec<String>>(),
        expected,
        "sortOrder=DESCENDING must answer the history newest first, got {:?}",
        reversed.body
    );

    // The timestamp window keeps the versions inside it, bounds included.
    let (_, middle_instant, middle) = reports[1];
    let windowed = history(
        &dz,
        &domain,
        &identifier,
        &format!(
            "?timestampGTE={}&timestampLTE={}",
            query_instant(middle_instant),
            query_instant(middle_instant)
        ),
    )
    .await;
    assert_eq!(
        nodes_of(&windowed)
            .iter()
            .map(|node| member(node, "eventTimestamp"))
            .collect::<Vec<String>>(),
        vec![middle.to_string()],
        "a window closed on one instant must keep the version at it, got {:?}",
        windowed.body
    );
    let from_middle = history(
        &dz,
        &domain,
        &identifier,
        &format!("?timestampGTE={}", query_instant(middle_instant)),
    )
    .await;
    assert_eq!(
        nodes_of(&from_middle).len(),
        2,
        "timestampGTE must keep every version at or after it, got {:?}",
        from_middle.body
    );

    // One version per page: each page resumes exactly after the version the last one ended
    // on, and the pages together are the whole history once.
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..=reports.len() {
        let query = match token.as_deref() {
            Some(token) => format!("?maxResults=1&nextToken={token}"),
            None => "?maxResults=1".to_string(),
        };
        let page = history(&dz, &domain, &identifier, &query).await;
        assert_eq!(
            page.status, 200,
            "paging the history must be served, got {} {:?}",
            page.status, page.body
        );
        let page_nodes = nodes_of(&page);
        assert!(
            page_nodes.len() <= 1,
            "maxResults=1 must answer at most one version, got {page_nodes:?}"
        );
        paged.extend(page_nodes.iter().map(|node| member(node, "eventTimestamp")));
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    assert_eq!(
        paged, instants,
        "the pages together must be the whole history once, in order, got {paged:?}"
    );
}

#[tokio::test]
async fn a_later_event_of_one_run_keeps_what_the_earlier_ones_stated() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node accumulation").await;

    // One run reported twice: the first event says what it READ, the second what it WROTE.
    // The datasets OpenLineage reports for a run accumulate across the events of that run,
    // so the run's record still has the dataset it read upstream of it once the second event
    // has put what it wrote downstream of it.
    let run_id = "6d2f5081-92a3-4e1f-803b-4c5d6e7f8091";
    post_event(
        &dz,
        &domain,
        &run_event(
            "START",
            run_id,
            "2026-06-07T08:09:10Z",
            (vec![dataset("glue", "sales.orders")], vec![]),
        ),
    )
    .await;
    post_event(
        &dz,
        &domain,
        &run_event(
            "COMPLETE",
            run_id,
            "2026-06-07T08:19:10Z",
            (vec![], vec![dataset("glue", "sales.daily_totals")]),
        ),
    )
    .await;

    let identifier = run_identifier(run_id);
    // The run is ONE execution, so its node holds one record of it however many events
    // reported that run.
    let whole = await_history(&dz, &domain, &identifier, 1).await;
    assert_eq!(
        nodes_of(&whole).len(),
        1,
        "the run reported twice is one node with one record of it, got {:?}",
        whole.body
    );

    // One row per side of the graph: the run has had something upstream of it since its
    // first event and something downstream since its second, and its record keeps both.
    for (case, direction) in [
        ("the datasets the run read", "UPSTREAM"),
        ("the datasets the run wrote", "DOWNSTREAM"),
    ] {
        let filtered = history(
            &dz,
            &domain,
            &identifier,
            &format!("?direction={direction}"),
        )
        .await;
        assert_eq!(
            nodes_of(&filtered).len(),
            1,
            "case {case:?}: direction={direction} must keep the record, which has such a \
             neighbour, got {:?}",
            filtered.body
        );
    }

    // And the dataset the first event named is still reported by its own node, which the
    // second event never mentioned.
    let read_dataset = await_history(
        &dz,
        &domain,
        &node_identifier(Some("glue"), "sales.orders"),
        1,
    )
    .await;
    assert_eq!(
        nodes_of(&read_dataset).len(),
        1,
        "the dataset only the first event named keeps that one version, got {:?}",
        read_dataset.body
    );
}

#[tokio::test]
async fn a_node_the_domain_does_not_hold_has_no_history() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node misses").await;

    // Every way an identifier can name no node of this domain: a node nothing has named,
    // one named in ANOTHER domain, and a thing the event named under a different namespace.
    let other = dz.available_domain("lineage node misses elsewhere").await;
    let run_id = "4b0d3e6f-7081-4c9d-8e1f-2a3b4c5d6e7f";
    post_event(
        &dz,
        &other,
        &run_event(
            "COMPLETE",
            run_id,
            "2026-04-05T06:07:08Z",
            (vec![dataset("glue", "sales.orders")], vec![]),
        ),
    )
    .await;
    // The graph of the other domain is built before the misses are asserted, so a miss here
    // is a miss of THIS domain rather than a graph that has not been built yet.
    await_history(&dz, &other, &node_identifier(Some("glue"), "sales.orders"), 1).await;

    for (case, identifier) in [
        ("an identifier no event has named", "glue/nothing.here".to_string()),
        (
            "a dataset named in another domain",
            node_identifier(Some("glue"), "sales.orders"),
        ),
        ("a run named in another domain", run_identifier(run_id)),
        ("an identifier naming the namespace alone", "glue".to_string()),
    ] {
        let answered = history(&dz, &domain, &identifier, "").await;
        assert_eq!(
            (answered.status, answered.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a node this domain does not hold has no history, got {} {:?}",
            answered.status,
            answered.body
        );
    }

    // A domain this account does not hold is denied before any node is looked up.
    let denied = history(&dz, "dzd_notadomainatall", "glue/sales.orders", "").await;
    assert_eq!(
        (denied.status, denied.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a history asked for outside a served domain must be denied, got {} {:?}",
        denied.status,
        denied.body
    );
}

#[tokio::test]
async fn a_history_request_this_service_cannot_answer_is_refused() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node refusals").await;

    let run_id = "5c1e4f70-8192-4d0e-9f2a-3b4c5d6e7f80";
    post_event(
        &dz,
        &domain,
        &run_event(
            "COMPLETE",
            run_id,
            "2026-05-06T07:08:09Z",
            (vec![dataset("glue", "sales.orders")], vec![]),
        ),
    )
    .await;
    let identifier = run_identifier(run_id);
    await_history(&dz, &domain, &identifier, 1).await;

    // One row per member a request can name a value outside the model's member set in, plus
    // a pagination token this service never issued, whose refusal is the one sentence every
    // paginated operation of this service answers.
    for (case, query, message) in [
        (
            "a direction no EdgeDirection member names",
            "?direction=SIDEWAYS",
            None,
        ),
        (
            "a sortOrder no SortOrder member names",
            "?sortOrder=RANDOM",
            None,
        ),
        (
            "a nextToken this service never issued",
            "?nextToken=notatoken",
            Some(MALFORMED_PAGINATION_TOKEN),
        ),
    ] {
        let refused = history(&dz, &domain, &identifier, query).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        if let Some(message) = message {
            assert_eq!(
                refused.s("message"),
                message,
                "case {case:?}: expected the service's own wording, got {:?}",
                refused.body
            );
        }
    }
}

/// One job the run-history rule is asserted over: the case it stands for, the job's name, and
/// the runs posted for it — each a `runId`, the instant its event states, and that instant in
/// epoch seconds, which is how the wire reports a timestamp here.
struct JobRuns {
    case: &'static str,
    job: &'static str,
    runs: Vec<(&'static str, &'static str, i64)>,
}

/// The jobs the rule is asserted over, differing along how many runs of the job the events
/// reported.
fn job_runs() -> Vec<JobRuns> {
    vec![
        JobRuns {
            case: "a job reported over one run",
            job: "once-only",
            runs: vec![("8f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6071", "2026-09-10T11:12:13Z", 1789038733)],
        },
        JobRuns {
            case: "a job reported over two runs",
            job: "twice-over",
            runs: vec![
                ("9021b3c4-5d6e-4f70-8b2c-3d4e5f607182", "2026-09-10T12:12:13Z", 1789042333),
                ("a132c4d5-6e7f-4081-9c3d-4e5f60718293", "2026-09-10T13:12:13Z", 1789045933),
            ],
        },
        JobRuns {
            case: "a job reported over three runs",
            job: "thrice-over",
            runs: vec![
                ("b243d5e6-7f80-4192-8d4e-5f6071829304", "2026-09-10T14:12:13Z", 1789049533),
                ("c354e6f7-8091-42a3-9e5f-60718293a415", "2026-09-10T15:12:13Z", 1789053133),
                ("d465f708-91a2-43b4-8f60-718293a4b526", "2026-09-10T16:12:13Z", 1789056733),
            ],
        },
    ]
}

/// Read one lineage node (smithy_query operation="GetLineageNode").
async fn read_node(dz: &Emulator, domain: &str, identifier: &str) -> Answer {
    dz.call(
        "GET",
        &format!(
            "/v2/domains/{domain}/lineage/nodes/{}",
            urlencode(identifier)
        ),
        None,
    )
    .await
}

#[tokio::test]
async fn a_job_nodes_history_is_one_row_per_run_of_that_job() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage job run history").await;

    // Every event of every case is posted first, so the graph of all of them is built in one
    // wait rather than one per case. Each job reads one dataset and writes another, so every
    // run has a neighbour on both sides.
    for JobRuns { job, runs, .. } in &job_runs() {
        for (run_id, event_time, _) in runs {
            post_event(
                &dz,
                &domain,
                &job_run_event(
                    job,
                    "COMPLETE",
                    run_id,
                    event_time,
                    (
                        vec![dataset("glue", "sales.orders")],
                        vec![dataset("glue", "sales.daily_totals")],
                    ),
                ),
            )
            .await;
        }
    }

    for JobRuns { case, job, runs } in job_runs() {
        let job_node = job_identifier_of(job);
        let answered = await_history(&dz, &domain, &job_node, runs.len()).await;
        let rows = nodes_of(&answered);
        assert_eq!(
            rows.len(),
            runs.len(),
            "case {case:?}: the history of a job is its runs, so it has {} row(s), got \
             {rows:?}",
            runs.len()
        );

        // Every row is a RUN node: its own type, its own identifier and the instant of the
        // event that reported that execution, oldest execution first.
        let kinds: Vec<String> = rows.iter().map(|row| member(row, "typeName")).collect();
        assert!(
            kinds.iter().all(|kind| kind == JOB_RUN_NODE_TYPE),
            "case {case:?}: every row of a job's history is one of its runs, got {kinds:?}"
        );
        assert_eq!(
            rows.iter()
                .map(|row| (
                    member(row, "sourceIdentifier"),
                    member(row, "eventTimestamp"),
                ))
                .collect::<Vec<(String, String)>>(),
            runs.iter()
                .map(|(run_id, _, seconds)| (
                    run_identifier_of(job, run_id),
                    seconds.to_string()
                ))
                .collect::<Vec<(String, String)>>(),
            "case {case:?}: expected one row per posted run, at the instant that run's event \
             stated, got {:?}",
            answered.body
        );

        // The rows carry DISTINCT ids — one per run, each the id that run's own node reports
        // — and none of them is the job node's own id, so a client can address an individual
        // execution from the history it read.
        let ids: Vec<String> = rows.iter().map(|row| member(row, "id")).collect();
        let mut distinct = ids.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case:?}: each run of the job is a node of its own, got the ids {ids:?}"
        );
        let addressed = read_node(&dz, &domain, &job_node).await;
        assert_eq!(
            (addressed.status, member(&addressed.body, "typeName")),
            (200, JOB_NODE_TYPE.to_string()),
            "case {case:?}: the node addressed is still the JOB, got {} {:?}",
            addressed.status,
            addressed.body
        );
        let job_node_id = member(&addressed.body, "id");
        assert!(
            !ids.contains(&job_node_id),
            "case {case:?}: a job's history must not re-report the job node {job_node_id:?}, \
             got {ids:?}"
        );
        for ((run_id, _, _), reported_id) in runs.iter().zip(ids.iter()) {
            let run_node = read_node(&dz, &domain, &run_identifier_of(job, run_id)).await;
            assert_eq!(
                (run_node.status, member(&run_node.body, "id")),
                (200, reported_id.clone()),
                "case {case:?}: the row must name the run's own node, got {} {:?}",
                run_node.status,
                run_node.body
            );
        }
    }

    // And the rows are paged like any other history: one run per page, the pages together the
    // job's runs once each, in order.
    let JobRuns { job, runs, .. } = job_runs()
        .into_iter()
        .next_back()
        .expect("the table names a job");
    let job_node = job_identifier_of(job);
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..=runs.len() {
        let query = match token.as_deref() {
            Some(token) => format!("?maxResults=1&nextToken={token}"),
            None => "?maxResults=1".to_string(),
        };
        let page = history(&dz, &domain, &job_node, &query).await;
        assert_eq!(
            page.status, 200,
            "paging a job's runs must be served, got {} {:?}",
            page.status, page.body
        );
        let page_rows = nodes_of(&page);
        assert!(
            page_rows.len() <= 1,
            "maxResults=1 must answer at most one run, got {page_rows:?}"
        );
        paged.extend(page_rows.iter().map(|row| member(row, "sourceIdentifier")));
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    assert_eq!(
        paged,
        runs.iter()
            .map(|(run_id, _, _)| run_identifier_of(job, run_id))
            .collect::<Vec<String>>(),
        "the pages together must be the job's runs once each, in order, got {paged:?}"
    );
}
