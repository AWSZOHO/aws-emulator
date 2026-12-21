// SPDX-License-Identifier: CC0-1.0

//! What a settled `SEQUENTIAL` array has delivered, read the way a CLIENT reads it — the array's
//! log group SEARCHED with `FilterLogEvents`, the whole group and then one child's stream at a
//! time, paginated to the end — and what the whole CHAIN of its children cost.
//!
//! The RULE under test: **a `dependsOn` entry whose type is `SEQUENTIAL` orders the children of
//! the array it is submitted with — child `i` runs only once the child at `i - 1` is terminal,
//! whatever capacity is free — and each child's container output is delivered to a stream of its
//! own, so a SEARCH of the array's log group answers exactly those streams and exactly the lines
//! each child printed, once each, in the one event order the group is searched in, with child
//! `i`'s first event never earlier than child `i - 1`'s last; and because the seconds a
//! container's program names are the REQUEST's own words, the chain of those children costs this
//! emulator's own bounded reading of them per link — strictly less than the seconds the programs
//! named together, and never less than the work each link really did.**
//!
//! `SubmitJob$dependsOn`: "You can specify a `SEQUENTIAL` type dependency without specifying a
//! job ID for array jobs so that each child array job completes sequentially, starting at index
//! 0" — so the children are a CHAIN and the client waits for the last of their verdicts. POSIX
//! states what a program's own `sleep` means for the program ("suspend execution for at least the
//! integral number of seconds specified by the `time` operand"), which is the work a child
//! declares; `JobDetail$startedAt`/`$stoppedAt` are the transitions into `RUNNING` and into the
//! terminal status, so what those instants bracket, once per link, is what the chain cost; and
//! `ContainerDetail$logStreamName` is "the name of the Amazon CloudWatch Logs log stream that's
//! associated with the container".
//!
//! Why this read path: `FilterLogEvents` "lists log events from the specified log group" and is
//! the call a client makes for the GROUP rather than for one stream — "the response from this
//! operation always interleaves events from multiple log streams within a log group" — so it is
//! how a client that has just watched an array settle checks what the whole array produced. It is
//! the one read path of a settled array the suites beside this one do not cover (they read each
//! stream with `GetLogEvents`), and its pagination is the kind a client must walk to the end: "if
//! the results include a `nextToken`, there might be more log events available … if the results
//! don't include a `nextToken`, then pagination is finished", and "a returned page might only be
//! partially full, or even empty … partially full or empty pages don't necessarily mean that
//! pagination is finished". A group whose search never finished paginating, or whose pages
//! re-served an event they had already served, is caught here rather than left to a client
//! looping on it.
//!
//! The rows differ along what the rule generalises over: the array's SIZE (the smallest
//! `ArrayProperties$size` admits, and one larger) and how many seconds each child's program names
//! (the dwell band a batch workload is written in, and twice it) — so what is asserted is a
//! property of an ordered array and not of the one array form or the one dwell a recording
//! happened to use.
//!
//! The estate the rows run on is
//! [`crate::sequential_array_children_run_in_index_order::fixture`]'s, so this suite reads the
//! SAME estate those suites assert over rather than standing a second one up. That suite owns
//! what serialises the children and the ordering of their run windows,
//! [`crate::settled_array_output_converges`] owns the finality of the result under repeated
//! reads, and [`crate::zz_timing_probe`] owns what ONE child's reported window is made of; what
//! this one adds is the group SEARCH and the cost of the WHOLE chain.
//!
//! Nothing here asserts on elapsed time and nothing sleeps outside a poll loop: every wait looks
//! again for the CONDITION under a generous deadline, and what the cost assertions read is the
//! window the JOBS report, which is state rather than this test's own clock.
//!
//! Sources: `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")`,
//! `smithy_query(query="shape",shape="ArrayProperties")`,
//! `smithy_query(query="shape",shape="ContainerDetail")`, and
//! `smithy_query(query="shape",shape="FilteredLogEvent",
//! model_path="services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json")`
//! for the members each matched event carries.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

use crate::fargate_job_execution_role_and_task_tags::{batch, SUCCEEDED};
use crate::sequential_array_children_run_in_index_order::{
    container, fixture, logs, until_terminal, INDEX_VARIABLE, POLL_INTERVAL, SEQUENTIAL,
    SETTLES_WITHIN,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "searchedarray";

/// How many pages one walk of a search may take before the walk is called non-terminating.
///
/// Generous against the handful of events these rows deliver — one page carries up to 10,000
/// events — so only a search that never finishes paginating reaches it.
const MAX_PAGES: usize = 16;

/// One matched event, as the members of `FilteredLogEvent` name it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Matched {
    /// `logStreamName` — "the name of the log stream to which this event belongs".
    stream: String,
    /// `timestamp` — "the time the event occurred".
    timestamp: i64,
    /// `message` — "the data contained in the log event", without the newline a printed line
    /// carries.
    message: String,
    /// `eventId` — "the ID of the event".
    event_id: String,
}

/// One row: an array ordered by a `SEQUENTIAL` entry, the seconds each child's program names
/// between the lines it writes, and how many children the submit spawns.
struct Row {
    case: &'static str,
    /// `ArrayProperties$size` — how many links the chain has.
    size: i32,
    /// The seconds the wait in every child's program names.
    names_seconds: u64,
}

const ROWS: &[Row] = &[
    Row {
        // The smallest array `ArrayProperties$size` admits, whose children state the dwell a
        // batch workload is written with.
        case: "two children each naming fifteen seconds",
        size: 2,
        names_seconds: 15,
    },
    Row {
        // A longer chain: one more link of the same cost.
        case: "three children each naming fifteen seconds",
        size: 3,
        names_seconds: 15,
    },
    Row {
        // Twice the dwell, so what moves is the reading of the seconds named rather than the
        // number of links.
        case: "two children each naming half a minute",
        size: 2,
        names_seconds: 30,
    },
];

/// The program a child of `row` runs: a line, the wait its row names, and a line after it.
fn program(row: &Row) -> String {
    format!(
        "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep {}; echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
        row.names_seconds
    )
}

/// The lines child `index` prints, in order — what its container really wrote, with the reserved
/// index variable expanded to its own index.
fn expected_lines(index: i32) -> Vec<String> {
    vec![format!("BEGIN={index}"), format!("END={index}")]
}

/// The log group this row's children deliver to: one per row, so "the search answers exactly
/// these streams" is a statement about this row's own children.
fn log_group(row_index: usize) -> String {
    format!("/emulator/batch/{PREFIX}-{row_index}")
}

/// Search `group` with `FilterLogEvents`, walking the pagination to its end, and answer every
/// matched event in the order the pages served them.
///
/// `streams` narrows the search to those log streams (`logStreamNames`, "filters the results to
/// only logs from the log streams in this list"); an empty list searches the whole group.
async fn searched(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    streams: &[String],
) -> Vec<Matched> {
    let mut found: Vec<Matched> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut request = json!({"logGroupName": group});
        if !streams.is_empty() {
            request["logStreamNames"] = json!(streams);
        }
        if let Some(token) = token.as_ref() {
            request["nextToken"] = json!(token);
        }
        let body = logs(router, "FilterLogEvents", request).await;
        for event in body["events"].as_array().cloned().unwrap_or_default() {
            found.push(Matched {
                stream: event["logStreamName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a matched event names its stream, got {event}")
                    })
                    .to_string(),
                timestamp: event["timestamp"].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}: a matched event carries its timestamp, got {event}")
                }),
                message: event["message"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a matched event carries its message, got {event}")
                    })
                    .trim()
                    .to_string(),
                event_id: event["eventId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a matched event carries its id, got {event}")
                    })
                    .to_string(),
            });
        }
        token = body["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return found;
        }
        pages += 1;
        assert!(
            pages < MAX_PAGES,
            "case {case:?}: a search of {group} must finish paginating, and it was still handing \
             back a nextToken after {pages} page(s) holding {} event(s)",
            found.len()
        );
    }
}

/// Look again until a search of `group` answers at least `wanted` events, and answer them: a
/// container's output is delivered where CloudWatch Logs holds it, which the job's own end does
/// not wait for, so the delivery is polled for like every other condition here.
async fn until_searchable(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<Matched> {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let found = searched(router, case, group, &[]).await;
        if found.len() >= wanted {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a search of {group} to answer {wanted} event(s), got \
             {found:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `JobDetail`s `DescribeJobs` reports for `ids`, keyed by job id — ONE call, so every value
/// comes from one instant of the store.
async fn described(router: &MultiServiceRouter, ids: &[String]) -> BTreeMap<String, Value> {
    let body = batch(router, "/v1/describejobs", json!({"jobs": ids})).await;
    body["jobs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|detail| {
            let id = detail["jobId"].as_str().unwrap_or_default().to_string();
            (id, detail)
        })
        .collect()
}

/// `events` ordered by the key a reader compares two readings of one group by: the instant each
/// event occurred, then its own id.
fn by_event_order(events: &[Matched]) -> Vec<Matched> {
    let mut ordered = events.to_vec();
    ordered.sort_by(|left, right| {
        (left.timestamp, &left.event_id).cmp(&(right.timestamp, &right.event_id))
    });
    ordered
}

/// RULE: a settled `SEQUENTIAL` array's log group, SEARCHED the way a client searches it, answers
/// exactly one stream per child holding exactly that child's own lines, each event once and in
/// index order — and the chain of those children costs this emulator's spans rather than the
/// seconds its programs named.
#[tokio::test]
async fn a_sequential_arrays_output_is_searchable_per_child_and_in_index_order() {
    let (router, queue, role) = fixture().await;

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe the rows run
    // together rather than one row after another.
    let mut submitted: Vec<String> = Vec::with_capacity(ROWS.len());
    for (row_index, row) in ROWS.iter().enumerate() {
        let group = log_group(row_index);
        logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;
        let definition = format!("{PREFIX}-jd-{row_index}");
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": container(&program(row), &role, &group),
            }),
        )
        .await;
        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{PREFIX}-job-{row_index}"),
                "jobQueue": &queue,
                "jobDefinition": &definition,
                "arrayProperties": {"size": row.size},
                // The documented sequential-array form: a type with no job id, so the
                // dependency holds between the children of this very submission.
                "dependsOn": [{"type": SEQUENTIAL}],
            }),
        )
        .await;
        submitted.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {}: expected the array's jobId in {answered}", row.case)
                })
                .to_string(),
        );
    }

    for ((row_index, row), parent_id) in ROWS.iter().enumerate().zip(submitted.iter()) {
        let case = row.case;
        let group = log_group(row_index);
        let child_ids: Vec<String> = (0..row.size)
            .map(|index| format!("{parent_id}:{index}"))
            .collect();

        let parent = until_terminal(&router, case, parent_id).await;
        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, \
             got {parent}"
        );

        // The stream each child REPORTS is the stream the search has to answer for it, and the
        // window it reports is the one link of the chain it cost.
        let children = described(&router, &child_ids).await;
        let mut streams: Vec<String> = Vec::with_capacity(child_ids.len());
        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(child_ids.len());
        for (index, child_id) in child_ids.iter().enumerate() {
            let child_case = format!("{case}: child {index}");
            let detail = children.get(child_id).unwrap_or_else(|| {
                panic!("case {child_case}: expected a JobDetail for {child_id}")
            });
            assert_eq!(
                detail["status"].as_str(),
                Some(SUCCEEDED),
                "case {child_case}: expected the child to settle {SUCCEEDED}, got {detail}"
            );
            streams.push(
                detail["container"]["logStreamName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {child_case}: expected the stream it wrote to, got {detail}")
                    })
                    .to_string(),
            );
            let started = detail["startedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {child_case}: a child whose container ran reports startedAt, got {detail}")
            });
            let stopped = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {child_case}: a child whose container ran reports stoppedAt, got {detail}")
            });
            windows.push((started, stopped));
        }

        // THE CHAIN's cost, read off those windows: one reading of the declared wait per link,
        // and never the seconds the programs named.
        let links = i64::from(row.size);
        let named_millis =
            i64::try_from(row.names_seconds.saturating_mul(1_000)).unwrap_or(i64::MAX);
        // What the service that RUNS the container spends on one wait of those seconds — the one
        // figure this suite takes from an implementation.
        let spends_millis =
            i64::try_from(wait_ceiling(Duration::from_secs(row.names_seconds)).as_millis())
                .unwrap_or(i64::MAX);
        let first = windows.first().map(|(started, _)| *started).unwrap_or_default();
        let last = windows.last().map(|(_, stopped)| *stopped).unwrap_or_default();
        let chain = last.saturating_sub(first);
        assert!(
            chain < named_millis.saturating_mul(links),
            "case {case:?}: a chain of {links} link(s) each naming {named_millis} ms must cost \
             less than {} ms of this emulator's clock, got {chain} ms over the windows {windows:?}",
            named_millis.saturating_mul(links)
        );
        assert!(
            chain >= spends_millis.saturating_mul(links),
            "case {case:?}: every link runs the work its program declares, {spends_millis} ms \
             apiece, so the chain must be at least {} ms, got {chain} ms over the windows \
             {windows:?}",
            spends_millis.saturating_mul(links)
        );

        // THE GROUP SEARCH: every line every child printed, once each.
        let wanted: usize = (0..row.size).map(|index| expected_lines(index).len()).sum();
        let whole = until_searchable(&router, case, &group, wanted).await;
        assert_eq!(
            whole.len(),
            wanted,
            "case {case:?}: expected the group to hold exactly the {wanted} line(s) its {links} \
             children printed, got {whole:?}"
        );
        // "The returned log events are sorted by event timestamp": ONE event order across the
        // group's streams, which is what the interleaving answers.
        assert!(
            whole
                .windows(2)
                .all(|pair| pair[0].timestamp <= pair[1].timestamp),
            "case {case:?}: a group search answers its events in timestamp order, got {whole:?}"
        );
        // One event has one id, so no event of the group is served twice by the walk.
        let mut ids: Vec<String> = whole.iter().map(|event| event.event_id.clone()).collect();
        ids.sort_unstable();
        let served = ids.len();
        ids.dedup();
        assert_eq!(
            ids.len(),
            served,
            "case {case:?}: a search must serve each event once, got {whole:?}"
        );

        // PER CHILD: the search narrowed to one child's stream answers exactly that child's own
        // lines, with the index variable expanded to ITS index, and nothing of any other child.
        let mut per_child: Vec<Vec<Matched>> = Vec::with_capacity(streams.len());
        for (position, stream) in streams.iter().enumerate() {
            let child_case = format!("{case}: child {position}");
            let own = searched(&router, &child_case, &group, std::slice::from_ref(stream)).await;
            let messages: Vec<String> = own.iter().map(|event| event.message.clone()).collect();
            let index = i32::try_from(position).unwrap_or_default();
            assert_eq!(
                messages,
                expected_lines(index),
                "case {child_case}: expected exactly the lines its own container printed with \
                 {INDEX_VARIABLE} expanded to {index}, got {own:?}"
            );
            assert!(
                own.iter().all(|event| event.stream == *stream),
                "case {child_case}: a search narrowed to {stream:?} answers that stream's own \
                 events, got {own:?}"
            );
            per_child.push(own);
        }

        // The per-child searches ADD UP to the whole group's: the group holds those streams and
        // nothing else.
        let gathered: Vec<Matched> = per_child.iter().flatten().cloned().collect();
        assert_eq!(
            by_event_order(&gathered),
            by_event_order(&whole),
            "case {case:?}: the children's own streams hold exactly what the group holds"
        );

        // THE ORDERING the dependency asked for, read through the very path a client reads it
        // through: child i's first event is not earlier than child i-1's last.
        for index in 1..per_child.len() {
            let previous_end = per_child[index - 1]
                .last()
                .map(|event| event.timestamp)
                .unwrap_or_else(|| panic!("case {case:?}: child {} wrote nothing", index - 1));
            let current_begin = per_child[index]
                .first()
                .map(|event| event.timestamp)
                .unwrap_or_else(|| panic!("case {case:?}: child {index} wrote nothing"));
            assert!(
                current_begin >= previous_end,
                "case {case:?}: a {SEQUENTIAL} array runs child {index} only after the index \
                 before it ended, so its first line at {current_begin} cannot predate child {}'s \
                 last line at {previous_end}",
                index - 1
            );
        }
    }
}
