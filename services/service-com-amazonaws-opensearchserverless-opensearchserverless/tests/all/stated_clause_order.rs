// SPDX-License-Identifier: CC0-1.0

//! The ORDER this endpoint states one member's constraint clauses in, end to end over the
//! wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` with `POST /`,
//! `X-Amz-Target: OpenSearchServerless.<Operation>` and an `awsJson1_0` body (the wire
//! contract in this crate's `OPERATIONS.md`) — so the boundary validator, the protocol codec
//! and this service's refusal wording all take part, exactly as they do for an SDK client.
//! The harness is the one `collection_lifecycle` owns; nothing is rebuilt here.
//!
//! The rule under test: when one member breaks SEVERAL of its requirements, WHICH clause the
//! aggregated `ValidationException` message states first is a fact about the POSITION — the
//! operation and the member path a clause names — and not about the constraint classes, the
//! shape or the value. `CancelIngestionJob`'s `collectionId` and `UpdateCollectionGroup`'s
//! `id` are recorded stating the bound clause the validating walk collected first, while
//! `GetIngestionJob`'s and `ListIngestionJobs`' `collectionId` — the same `CollectionId`
//! shape, at the same member name, with the same two requirements and a value of the same
//! length — are recorded stating the EXPRESSION clause first, which every position but those
//! two is stated in. Everything else about the refusal (the status, the error code, the
//! count, each clause's own words, the order of the MEMBERS) is unchanged.
//!
//! The table spans what the rule generalises over: both orders; four constrained shapes
//! (`CollectionId`, `CollectionGroupId`, `CollectionName`, `IngestionJobId`, `PolicyVersion`);
//! a floor and a ceiling as the bound beside the expression, so the bound CLASS is shown not
//! to decide it; the same member path on an operation stated each way; two members of ONE
//! request stated in different orders, so the operation is shown not to decide it on its own;
//! a direct member and a list element; and a member that broke only one requirement.

use serde_json::{json, Value};

use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};

/// A `data` access-policy document the handlers accept.
const EMPTY_RULES: &str = r#"{"Rules":[]}"#;

/// An `IngestionJobId` the model accepts (`@length(min: 20, max: 64)`, `^[a-z0-9]+$`), so a
/// row that refuses a collection id is refused on that id alone.
const GOOD_JOB_ID: &str = "abcdefghij0123456789";

/// A `CollectionId` the model accepts (`@length(min: 3, max: 40)`, `^[a-z0-9]{3,40}$`), so a
/// row that refuses another member is refused on that member alone. `CollectionGroupId`
/// declares the same bounds and the same expression.
const GOOD_COLLECTION_ID: &str = "abc123";

/// One clause of the aggregated message, as the framework words it: the quoted value, the
/// member path, and the requirement that was broken.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for the regular expression a value had to match. `regex` is what
/// this endpoint REPORTS — the modelled `@pattern` without its anchors (`crate::reported_pattern`
/// pins that rewording).
fn expression(regex: &str) -> String {
    format!("Member must satisfy regular expression pattern: {regex}")
}

/// The requirement clause for a `@length` floor.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement clause for a `@length` ceiling.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The envelope the clauses are joined in, which is the framework's own.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// One row: a request breaking one or more constraints, and the clauses the refusal must
/// state, in the order it must state them.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    clauses: Vec<String>,
}

#[tokio::test]
async fn a_members_clauses_are_stated_in_the_order_recorded_for_that_position() {
    let router = emulator();

    // The stored policy the `policyVersion` row updates; its own name is well inside
    // `PolicyName`, so that call is refused on the version alone.
    let (status, _, created) = call(
        &router,
        "CreateAccessPolicy",
        json!({ "type": "data", "name": "stored-access", "policy": EMPTY_RULES }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case CreateAccessPolicy(stored-access): expected 200, got {status} with {created}"
    );

    // 41 lowercase alphanumerics: one past `CollectionId`'s ceiling, which its anchored
    // `^[a-z0-9]{3,40}$` therefore also refuses. Two of them, differing only in their
    // characters, so a row stated expression-first and one stated bound-first carry values
    // of the same length and the same character class.
    let over_long_id = format!("zq0{}", "a".repeat(38));
    let other_over_long_id = "c".repeat(41);
    // 19 lowercase letters: one short of `IngestionJobId`'s floor, which its own expression
    // admits — so that member states a single clause.
    let short_job_id = "a".repeat(19);

    let rows: Vec<Row> = vec![
        Row {
            case: "a collection id below the floor and outside the expression",
            operation: "GetIngestionJob",
            request: json!({ "collectionId": "zq", "ingestionJobId": GOOD_JOB_ID }),
            clauses: vec![
                clause("zq", "collectionId", &expression("[a-z0-9]{3,40}")),
                clause("zq", "collectionId", &at_least(3)),
            ],
        },
        Row {
            case: "a collection id past the ceiling and outside the expression",
            operation: "ListIngestionJobs",
            request: json!({ "collectionId": over_long_id }),
            clauses: vec![
                clause(&over_long_id, "collectionId", &expression("[a-z0-9]{3,40}")),
                clause(&over_long_id, "collectionId", &at_most(40)),
            ],
        },
        Row {
            // The same shape, the same member name and the same two requirements as the row
            // above, at the position recorded the other way round.
            case: "the collection id of the write recorded bound-first, past the ceiling",
            operation: "CancelIngestionJob",
            request: json!({
                "collectionId": other_over_long_id,
                "ingestionJobId": GOOD_JOB_ID,
            }),
            clauses: vec![
                clause(&other_over_long_id, "collectionId", &at_most(40)),
                clause(
                    &other_over_long_id,
                    "collectionId",
                    &expression("[a-z0-9]{3,40}"),
                ),
            ],
        },
        Row {
            // The bound CLASS does not decide the order: the same position below its FLOOR
            // is stated bound-first too.
            case: "the same position below the floor instead of past the ceiling",
            operation: "CancelIngestionJob",
            request: json!({ "collectionId": "Z0", "ingestionJobId": GOOD_JOB_ID }),
            clauses: vec![
                clause("Z0", "collectionId", &at_least(3)),
                clause("Z0", "collectionId", &expression("[a-z0-9]{3,40}")),
            ],
        },
        Row {
            // Nor does the OPERATION on its own: the other member of the very same request
            // is stated expression-first.
            case: "two members of one request, each in its own recorded order",
            operation: "CancelIngestionJob",
            request: json!({ "collectionId": "Z0", "ingestionJobId": "JOB" }),
            clauses: vec![
                clause("Z0", "collectionId", &at_least(3)),
                clause("Z0", "collectionId", &expression("[a-z0-9]{3,40}")),
                clause("JOB", "ingestionJobId", &expression("[a-z0-9]+")),
                clause("JOB", "ingestionJobId", &at_least(20)),
            ],
        },
        Row {
            case: "a collection group id past the ceiling, recorded bound-first",
            operation: "UpdateCollectionGroup",
            request: json!({ "id": "q".repeat(41) }),
            clauses: vec![
                clause(&"q".repeat(41), "id", &at_most(40)),
                clause(&"q".repeat(41), "id", &expression("[a-z0-9]{3,40}")),
            ],
        },
        Row {
            case: "an ingestion job id below its own floor and outside its expression",
            operation: "GetIngestionJob",
            request: json!({ "collectionId": GOOD_COLLECTION_ID, "ingestionJobId": "JOB" }),
            clauses: vec![
                clause("JOB", "ingestionJobId", &expression("[a-z0-9]+")),
                clause("JOB", "ingestionJobId", &at_least(20)),
            ],
        },
        Row {
            case: "two members of one request, both stated expression-first",
            operation: "GetIngestionJob",
            request: json!({ "collectionId": "zq", "ingestionJobId": "JOB" }),
            clauses: vec![
                clause("zq", "collectionId", &expression("[a-z0-9]{3,40}")),
                clause("zq", "collectionId", &at_least(3)),
                clause("JOB", "ingestionJobId", &expression("[a-z0-9]+")),
                clause("JOB", "ingestionJobId", &at_least(20)),
            ],
        },
        Row {
            // Served through this service's own operation-scoped refusal wrapper, which
            // states a collection name's expression as its validator's class.
            case: "a collection name, whose expression clause is the validator's own class",
            operation: "CreateCollection",
            request: json!({ "name": "A" }),
            clauses: vec![
                clause("A", "name", &expression("[a-z][a-z0-9_-]+")),
                clause("A", "name", &at_least(3)),
            ],
        },
        Row {
            case: "a collection id carried as a list element",
            operation: "BatchGetCollection",
            request: json!({ "ids": ["Z"] }),
            clauses: vec![
                clause("Z", "ids.1.member", &expression("[a-z0-9]{3,40}")),
                clause("Z", "ids.1.member", &at_least(3)),
            ],
        },
        Row {
            case: "a policy version below its floor and outside its expression",
            operation: "UpdateAccessPolicy",
            request: json!({ "type": "data", "name": "stored-access", "policyVersion": "=" }),
            clauses: vec![
                clause(
                    "=",
                    "policyVersion",
                    &expression("([0-9a-zA-Z+/]{4})*(([0-9a-zA-Z+/]{2}==)|([0-9a-zA-Z+/]{3}=))?"),
                ),
                clause("=", "policyVersion", &at_least(20)),
            ],
        },
        Row {
            case: "a member that broke its floor alone states that one clause",
            operation: "CancelIngestionJob",
            request: json!({
                "collectionId": GOOD_COLLECTION_ID,
                "ingestionJobId": short_job_id,
            }),
            clauses: vec![clause(&short_job_id, "ingestionJobId", &at_least(20))],
        },
    ];

    for Row {
        case,
        operation,
        request,
        clauses,
    } in rows
    {
        let (status, code, answer) = call(&router, operation, request).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ValidationException"),
            "case {case:?}: expected {CLIENT_ERROR} ValidationException, got {status} {code} with {answer}"
        );
        let stated = text(&answer, "message");
        assert_eq!(
            stated,
            envelope(&clauses),
            "case {case:?}: expected the clauses in the order {clauses:?}, got {stated:?}"
        );

        // Each clause's position is asserted as a position and not only as text, so a
        // reordering that happened to read alike still fails here.
        let mut from = 0;
        for expected in &clauses {
            let at = stated[from..].find(expected.as_str()).map(|at| at + from);
            let Some(at) = at else {
                panic!("case {case:?}: expected the clause {expected:?} after byte {from} of {stated:?}");
            };
            from = at + expected.len();
        }
    }
}
