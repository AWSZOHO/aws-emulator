// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR of a graph query's `match`: which clause has to come first, which second, and
//! how many clauses there may be.
//!
//! RULE: a match states WHERE to start and WHAT to follow, in that order — the FIRST clause is
//! the `entityPattern` whose `identifier` is "the root entity to start traversal from", the
//! SECOND the `relationPattern` describing "the query's relational traversal" (smithy_query
//! query="doc" shape="EntityPattern" member="identifier", shape="RelationPattern") — and the
//! model admits exactly two of them (`QueryGraph` input `match`, `@length` min 2 max 2,
//! smithy_query query="closure" operation="QueryGraph"). A pair in the wrong order states no
//! traversal, so it is refused HTTP 400 `ValidationException` naming the clause and the kind
//! it has to be, rather than answered with some part of the graph; a list longer than two is
//! refused in the AWS validation envelope over the length constraint.
//!
//! The rows differ along what the rule generalises over: which kind each clause is, how many
//! clauses the list carries (one, two, three, four), and — for the ordering rows — whether
//! the entity the match names is a node the domain actually holds, which must make no
//! difference to a refusal of the query's grammar.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the graph the clock owes a posted event: far longer than the spans
/// the service gives the steps of processing one, so a loaded host still reaches it.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The messages this service refuses a malformed match with.
const FIRST_CLAUSE_MESSAGE: &str = "First Match Clause must be an EntityPattern";
const SECOND_CLAUSE_MESSAGE: &str = "Second Match Clause must be a RelationPattern";

/// The AWS validation envelope over the `match` length constraint the model declares.
const TOO_MANY_CLAUSES_MESSAGE: &str = "1 validation error detected: Value at 'match' failed to \
                                        satisfy constraint: Member must have length less than \
                                        or equal to 2";

/// The fixture's job, its run and the datasets that run read and wrote.
const JOB_NAMESPACE: &str = "etl";
const JOB_NAME: &str = "query-grammar";
const RUN_ID: &str = "7a8b9c0d-1e2f-4a3b-8c4d-5e6f70819203";
const INPUT_DATASET: &str = "raw/grammar_in";
const OUTPUT_DATASET: &str = "curated/grammar_out";

fn events_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/lineage/events")
}

fn query_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/graph/query")
}

/// One COMPLETE OpenLineage run event, so the domain holds a graph to be queried.
fn run_event() -> Vec<u8> {
    let dataset = |identifier: &str| -> Value {
        let (namespace, name) = identifier
            .split_once('/')
            .expect("a fixture dataset names its namespace");
        json!({ "namespace": namespace, "name": name })
    };
    let event = json!({
        "eventTime": "2026-09-10T11:12:13Z",
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": "COMPLETE",
        "run": { "runId": RUN_ID },
        "job": { "namespace": JOB_NAMESPACE, "name": JOB_NAME },
        "inputs": [dataset(INPUT_DATASET)],
        "outputs": [dataset(OUTPUT_DATASET)],
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

/// An `entityPattern` clause naming `identifier` as the root.
fn entity(identifier: &str) -> Value {
    json!({ "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": identifier } })
}

/// A `relationPattern` clause following the lineage relation in `direction`.
fn relation(direction: &str) -> Value {
    json!({ "relationPattern": { "relationType": "LINEAGE", "relationDirection": direction } })
}

async fn query(dz: &Emulator, domain: &str, clauses: Vec<Value>) -> Answer {
    dz.call(
        "POST",
        &query_path(domain),
        Some(json!({ "match": clauses })),
    )
    .await
}

/// A settled domain whose graph the fixture's event has been processed into: the query below
/// is refused on its GRAMMAR, so the graph has to be there for a refusal to be about that and
/// not about an empty domain.
async fn domain_with_graph(dz: &Emulator) -> String {
    let domain = dz.available_domain("graph query match clauses").await;
    let posted = dz
        .call_payload("POST", &events_path(&domain), &run_event(), &[])
        .await;
    assert_eq!(
        posted.status, 200,
        "posting the fixture's run event: expected 200, got {} {:?}",
        posted.status, posted.body
    );
    let started = Instant::now();
    loop {
        let answered = query(
            dz,
            &domain,
            vec![entity(OUTPUT_DATASET), relation("IN")],
        )
        .await;
        let reached = answered
            .body
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        if answered.status == 200 && reached > 0 {
            return domain;
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "the fixture's graph never came into being: last answer {} {:?}",
            answered.status,
            answered.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_match_that_is_not_an_entity_then_a_relation_is_refused() {
    let dz = Emulator::new();
    let domain = domain_with_graph(&dz).await;

    // The CONTROL: the one order the grammar admits is answered, so the rows below are about
    // the order and not about the query being unanswerable.
    let served = query(
        &dz,
        &domain,
        vec![entity(OUTPUT_DATASET), relation("IN")],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "an entity then a relation must be answered, got {} {:?}",
        served.status, served.body
    );

    // (case, the clauses the match carries, the message the refusal must carry)
    let rows: Vec<(&str, Vec<Value>, &str)> = vec![
        (
            "a relation first, then the entity",
            vec![relation("OUT"), entity(OUTPUT_DATASET)],
            FIRST_CLAUSE_MESSAGE,
        ),
        (
            "a relation first, naming a node the domain does not hold",
            vec![relation("IN"), entity("raw/nothing.here")],
            FIRST_CLAUSE_MESSAGE,
        ),
        (
            "two relations and no entity at all",
            vec![relation("IN"), relation("OUT")],
            FIRST_CLAUSE_MESSAGE,
        ),
        (
            "two entities and no relation",
            vec![entity(OUTPUT_DATASET), entity(INPUT_DATASET)],
            SECOND_CLAUSE_MESSAGE,
        ),
        (
            "two entities, the second naming a node the domain does not hold",
            vec![entity(OUTPUT_DATASET), entity("raw/nothing.here")],
            SECOND_CLAUSE_MESSAGE,
        ),
        (
            "three clauses: the pair the grammar admits and one relation too many",
            vec![entity(OUTPUT_DATASET), relation("IN"), relation("OUT")],
            TOO_MANY_CLAUSES_MESSAGE,
        ),
        (
            "four clauses",
            vec![
                entity(OUTPUT_DATASET),
                relation("IN"),
                entity(INPUT_DATASET),
                relation("OUT"),
            ],
            TOO_MANY_CLAUSES_MESSAGE,
        ),
    ];

    for (case, clauses, message) in rows {
        let refused = query(&dz, &domain, clauses).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.s("message"),
            message,
            "case {case:?}: expected the message {message:?}, got {:?}",
            refused.body
        );
        assert!(
            refused.body.get("items").is_none(),
            "case {case:?}: a refused query must answer no part of the graph, got {:?}",
            refused.body
        );
    }
}
