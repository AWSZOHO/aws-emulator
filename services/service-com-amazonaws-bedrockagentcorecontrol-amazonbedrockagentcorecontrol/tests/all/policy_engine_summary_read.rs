// SPDX-License-Identifier: CC0-1.0

//! `GetPolicyEngineSummary` end to end over HTTP: the metadata-only read of one policy engine.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! `MultiServiceRouter::dispatch`, so the wire protocol (`restJson1`), the boundary constraint
//! validation and the handlers are all exercised against the one shared engine. The harness,
//! the creates and the polling helper are the `policy_engine_deletion` suite's, reused rather
//! than copied.
//!
//! THE RULE UNDER TEST, read off the model's own documentation (`smithy_query(query="doc",
//! shape="GetPolicyEngineSummary")` and `smithy_query(query="operation",
//! operation="GetPolicyEngineSummary,GetPolicyEngine,CreatePolicyEngine")`): the summary
//! "returns resource identifiers, status, timestamps, and the encryption key ARN, but does not
//! include the description or status reasons", so every member it reports is the one the fuller
//! read of the SAME engine reports — the stored record is one record — and the members the
//! sentence excludes are not in its envelope at all. An id no engine of this account holds is
//! the modelled `ResourceNotFoundException` (HTTP 404) in the sentence this plane words a
//! missing engine with, and the read writes nothing: the engine reads back unchanged after it.
//!
//! The rows differ along what the rule generalises over: whether the engine carries a
//! description and an encryption key, and whether it is still `CREATING` or already `ACTIVE`
//! when the summary is read.

use serde_json::{json, Value};

use crate::policy_engine_deletion::{
    create_policy_engine, error_code, get_policy_engine, get_policy_engine_summary,
    poll_policy_engine_until, router, text, Answer,
};

/// A KMS key ARN inside `KmsKeyArn`'s pattern, so one row supplies an encryption key and the
/// summary has one to report. Source: `smithy_query(query="operation",
/// operation="CreatePolicyEngine")` — `^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:
/// key/[a-zA-Z0-9-]{36}$`.
const KEY_ARN: &str =
    "arn:aws:kms:us-east-1:000000000000:key/abcdabcd-1234-5678-9012-abcdabcdabcd";

/// The members the summary reports that no clock moves, every one of which the fuller read
/// reports too.
const STABLE_MEMBERS: &[&str] = &["policyEngineId", "name", "createdAt", "policyEngineArn"];

/// The members the summary reports that the clock DOES move, compared only once the engine has
/// reached a status nothing further is owed on, so two reads taken microseconds apart cannot
/// straddle a transition.
const CLOCK_MEMBERS: &[&str] = &["status", "updatedAt"];

/// The members the model's own sentence excludes from the summary.
const EXCLUDED_MEMBERS: &[&str] = &["description", "statusReasons"];

/// One row: what it is a case of, and the body its create sends.
struct Engine {
    case: &'static str,
    body: Value,
}

/// RULE: every member the summary reports is the one the fuller read of the same engine
/// reports, and the excluded members are absent from its envelope.
#[tokio::test]
async fn a_summary_reports_the_same_metadata_the_fuller_read_reports() {
    let rows = [
        Engine {
            case: "an engine with neither a description nor an encryption key",
            body: json!({"name": "Summary_bare"}),
        },
        Engine {
            case: "an engine carrying a description",
            body: json!({"name": "Summary_described", "description": "what it governs"}),
        },
        Engine {
            case: "an engine carrying a customer encryption key",
            body: json!({"name": "Summary_encrypted", "encryptionKeyArn": KEY_ARN}),
        },
    ];

    let router = router();
    for row in rows {
        let case = row.case;
        let created = create_policy_engine(&router, &row.body).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the setup create must be accepted, got {} ({})",
            created.status, created.body
        );
        let id = text(&created.body, "policyEngineId");

        // While the engine is still on its way in, and again once the clock has made it
        // active: the summary reports the status the fuller read reports at the same instant.
        assert_summary_agrees_with_the_read(
            &router,
            &id,
            &format!("{case}, while the create is still under way"),
            STABLE_MEMBERS,
        )
        .await;
        let active = poll_policy_engine_until(
            &router,
            &id,
            case,
            "the engine never became ACTIVE",
            |answer| text(&answer.body, "status") == "ACTIVE",
        )
        .await;
        assert_eq!(
            active.status, 200,
            "case {case:?}: the active engine must be readable, got {} ({})",
            active.status, active.body
        );
        assert_summary_agrees_with_the_read(
            &router,
            &id,
            &format!("{case}, once ACTIVE"),
            &[STABLE_MEMBERS, CLOCK_MEMBERS].concat(),
        )
        .await;

        let summary = get_policy_engine_summary(&router, &id).await;
        if row.body.get("encryptionKeyArn").is_some() {
            assert_eq!(
                text(&summary.body, "encryptionKeyArn"),
                KEY_ARN,
                "case {case:?}: the summary reports the engine's encryption key, got {}",
                summary.body
            );
        }
        for excluded in EXCLUDED_MEMBERS {
            assert!(
                summary.body.get(excluded).is_none(),
                "case {case:?}: the summary carries no {excluded:?}, got {}",
                summary.body
            );
        }
    }
}

/// Read the summary and the fuller read of `id` and assert every member of `members` matches.
async fn assert_summary_agrees_with_the_read(
    router: &smithy_server_runtime::MultiServiceRouter,
    id: &str,
    case: &str,
    members: &[&str],
) {
    let summary = get_policy_engine_summary(router, id).await;
    let read = get_policy_engine(router, id).await;
    assert_eq!(
        (summary.status, read.status),
        (200, 200),
        "case {case:?}: both reads answer 200, got {} ({}) and {} ({})",
        summary.status,
        summary.body,
        read.status,
        read.body
    );
    for member in members {
        assert_eq!(
            summary.body.get(member),
            read.body.get(member),
            "case {case:?}: the summary's {member:?} is the read's, got {} against {}",
            summary.body,
            read.body
        );
    }
}

/// RULE's other half: an identifier the member admits that names no engine of this account is
/// the modelled 404, and the read leaves the engine this account DOES hold exactly as it was.
#[tokio::test]
async fn a_summary_of_an_engine_this_account_does_not_hold_is_the_modelled_not_found() {
    let router = router();
    let created = create_policy_engine(&router, &json!({"name": "Bystander_of_summaries"})).await;
    assert_eq!(
        created.status, 202,
        "setup: the bystander engine must be created, got {} ({})",
        created.status, created.body
    );
    let held = text(&created.body, "policyEngineId");
    let before = get_policy_engine(&router, &held).await;

    // (case, the identifier the path carries) — every one inside `ResourceId`'s published
    // grammar and length window, so each reaches the handler rather than the member's clause.
    let absent: [(&str, &str); 3] = [
        ("an identifier of the minimum length", "E-0123456789"),
        ("an identifier carrying an underscore", "Engine_none-abcdefghij"),
        ("an identifier of a plausible engine", "Nosuchengine-0123456789"),
    ];

    for (case, id) in absent {
        let answer: Answer = get_policy_engine_summary(&router, id).await;
        assert_eq!(
            (answer.status, error_code(&answer.body)),
            (404, "ResourceNotFoundException".to_string()),
            "case {case:?}: expected the modelled 404, got {} ({})",
            answer.status,
            answer.body
        );
        assert!(
            text(&answer.body, "message").contains(id),
            "case {case:?}: the refusal names the identifier the request carried, got {}",
            answer.body
        );
    }

    let after = get_policy_engine(&router, &held).await;
    // The members that do not move with the clock: a refused read neither retires the engine
    // nor renames it. `status` and `updatedAt` are the clock's to change, so they are asserted
    // as what they must NOT be rather than as what they were.
    for member in ["policyEngineId", "name", "createdAt", "policyEngineArn"] {
        assert_eq!(
            after.body.get(member),
            before.body.get(member),
            "case \"the engine this account holds\": a refused summary read leaves {member:?} as \
             it was, got {} against {}",
            after.body,
            before.body
        );
    }
    assert_eq!(
        after.status, 200,
        "case \"the engine this account holds\": it is still readable, got {} ({})",
        after.status, after.body
    );
    assert_ne!(
        text(&after.body, "status"),
        "DELETING",
        "case \"the engine this account holds\": a refused summary read starts no engine on its \
         way out, got {}",
        after.body
    );
}
