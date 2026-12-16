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
//! The rule under test: when one member breaks SEVERAL of its requirements, the aggregated
//! `ValidationException` message states that member's EXPRESSION clause ahead of the bounds
//! on it, with the members themselves left in the order the validating walk found them —
//! everything else about the refusal (the status, the error code, the count, each clause's
//! own words) unchanged.
//!
//! The table spans what the rule generalises over: four constrained shapes (`CollectionId`,
//! `CollectionName`, `IngestionJobId`, `PolicyVersion`), a floor and a ceiling as the bound
//! the expression precedes, a direct member and a list element, a member reached through
//! this service's own operation-scoped refusal wrapper and one reached through the
//! framework's seam, two members of ONE request, and a member that broke only one
//! requirement — not the one request the issue quoted.

use serde_json::{json, Value};

use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};

/// A `data` access-policy document the handlers accept.
const EMPTY_RULES: &str = r#"{"Rules":[]}"#;

/// An `IngestionJobId` the model accepts (`@length(min: 20, max: 64)`, `^[a-z0-9]+$`), so a
/// row that refuses a collection id is refused on that id alone.
const GOOD_JOB_ID: &str = "abcdefghij0123456789";

/// A `CollectionId` the model accepts (`@length(min: 3, max: 40)`, `^[a-z0-9]{3,40}$`), so a
/// row that refuses another member is refused on that member alone.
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
async fn a_members_expression_clause_is_stated_before_its_bound_clauses() {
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
    // `^[a-z0-9]{3,40}$` therefore also refuses.
    let over_long_id = format!("zq0{}", "a".repeat(38));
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
            case: "the same two requirements on a write operation's collection id",
            operation: "CancelIngestionJob",
            request: json!({ "collectionId": "Z0", "ingestionJobId": GOOD_JOB_ID }),
            clauses: vec![
                clause("Z0", "collectionId", &expression("[a-z0-9]{3,40}")),
                clause("Z0", "collectionId", &at_least(3)),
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
            case: "two members of one request, each breaking both of its requirements",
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

        // The expression clause of each member precedes that member's bounds, stated as a
        // position rather than as text, so a reordering that happened to read alike still
        // fails here.
        for member in ["collectionId", "ingestionJobId", "name", "policyVersion"] {
            let at_member = |needle: &str| {
                stated
                    .match_indices(&format!("at '{member}' failed to satisfy constraint: {needle}"))
                    .map(|(index, _)| index)
                    .next()
            };
            let pattern_at = at_member("Member must satisfy regular expression pattern:");
            let length_at = at_member("Member must have length");
            if let (Some(pattern_at), Some(length_at)) = (pattern_at, length_at) {
                assert!(
                    pattern_at < length_at,
                    "case {case:?}: expected {member}'s expression clause before its length \
                     clause, got {stated:?}"
                );
            }
        }
    }
}
