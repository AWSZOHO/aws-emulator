// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what `UpdateRunCache` admits, and for what a stored run cache
//! reads back afterwards.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns.
//!
//! The rule under test: an update admits exactly the values the model publishes for the
//! member each one is sent in — a string at either published length bound, every value of
//! a published enum — and writes each member it names through to the one stored cache,
//! leaving every member it does not name as it stood; a value one step outside a published
//! bound, or outside a published enum, is refused with the modelled 400 and writes nothing
//! at all, not even the members of the same request that were admissible.
//!
//! Asserted over the class rather than over one request: one table per side of the rule,
//! whose rows vary which member carries the value, which bound it sits at or one past, and
//! which enum value is named; plus the per-member accumulation every later read reports,
//! and the idempotence of repeating one update.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_members, call, created_id, emulator, error_code, tag_map,
};

/// An S3 location satisfying the modelled `S3UriForBucketOrObject` pattern a run cache's
/// `cacheS3Uri` must match.
const CACHE_LOCATION: &str = "s3://omics-emulator-cache/cache/";

/// Every value the modelled `CacheBehavior` enum admits.
/// Source: `smithy_query(query="shape",shape="CacheBehavior")` -> CACHE_ON_FAILURE |
/// CACHE_ALWAYS.
const CACHE_BEHAVIORS: &[&str] = &["CACHE_ON_FAILURE", "CACHE_ALWAYS"];

/// The published bounds of the modelled `UserCustomName` length (1..128).
/// Source: the `name` member of `UpdateRunCacheRequest`.
const NAME_LENGTH: (usize, usize) = (1, 128);

/// The published bounds of the modelled `UserCustomDescription` length (1..256).
/// Source: the `description` member of `UpdateRunCacheRequest`.
const DESCRIPTION_LENGTH: (usize, usize) = (1, 256);

/// The members of a stored run cache no update can move: `UpdateRunCacheRequest` models
/// none of them, so each reads back after an update exactly as it did before.
/// Source: `UpdateRunCacheRequest` -> id | name | description | cacheBehavior, against
/// `GetRunCacheResponse`.
const RUN_CACHE_UNTOUCHED: &[&str] = &[
    "arn",
    "id",
    "cacheS3Uri",
    "cacheBucketOwnerId",
    "status",
    "creationTime",
    "tags",
];

/// `POST /runCache`.
async fn create_cache(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/runCache", Some(body)).await
}

/// `GET /runCache/{id}`.
async fn get_cache(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "GET", &format!("/runCache/{id}"), None).await
}

/// `POST /runCache/{id}` — the modelled `UpdateRunCache` binding.
async fn update_cache(router: &MultiServiceRouter, id: &str, body: &Value) -> (u16, Value) {
    call(router, "POST", &format!("/runCache/{id}"), Some(body)).await
}

/// Create one run cache with the settings `extra` names, under `case` as its idempotency
/// token, and answer its id.
async fn cache_for(router: &MultiServiceRouter, case: &str, extra: &Value) -> String {
    let mut body: Map<String, Value> = extra.as_object().cloned().unwrap_or_default();
    body.insert("requestId".to_string(), json!(case));
    body.insert("cacheS3Location".to_string(), json!(CACHE_LOCATION));
    body.insert("tags".to_string(), tag_map(2));
    let (status, created) = create_cache(router, &Value::Object(body)).await;
    created_id(case, status, &created)
}

/// Read a run cache back, asserting the 200 every stored cache answers.
async fn stored_cache(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = get_cache(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetRunCache, got {body:?}"
    );
    body
}

/// Assert the modelled 202-with-no-body a successful update answers.
fn assert_accepted(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from UpdateRunCache, got {body:?}"
    );
    assert_eq!(
        body,
        &Value::Null,
        "case {case:?}: expected no response body from UpdateRunCache, got {body:?}"
    );
}

/// Assert the modelled 400 `ValidationException` a value outside a published constraint
/// answers.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from UpdateRunCache, got {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body:?}"
    );
}

/// Assert every member of `untouched` reads the same before and after an update.
fn assert_untouched(case: &str, before: &Value, after: &Value) {
    for member in RUN_CACHE_UNTOUCHED {
        assert_eq!(
            after.get(*member),
            before.get(*member),
            "case {case:?}: expected {member} to stay {:?}, got {:?}",
            before.get(*member),
            after.get(*member)
        );
    }
}

/// A row of either table: one update body and how the row is reported in a failure.
struct UpdateRow {
    case: String,
    update: Value,
}

/// The accepted table: every value sits at or inside a bound the model publishes for the
/// member carrying it. The rows vary which member carries the value, which published bound
/// it sits at, how many members one request names, and which enum value it asks for.
fn admissible_rows() -> Vec<UpdateRow> {
    let (name_min, name_max) = NAME_LENGTH;
    let (description_min, description_max) = DESCRIPTION_LENGTH;
    let mut rows = vec![
        UpdateRow {
            case: format!("a name {name_min} character long"),
            update: json!({ "name": "x".repeat(name_min) }),
        },
        UpdateRow {
            case: format!("a name {name_max} characters long"),
            update: json!({ "name": "x".repeat(name_max) }),
        },
        UpdateRow {
            case: format!("a description {description_min} character long"),
            update: json!({ "description": "d".repeat(description_min) }),
        },
        UpdateRow {
            case: format!("a description {description_max} characters long"),
            update: json!({ "description": "d".repeat(description_max) }),
        },
        UpdateRow {
            case: "a name and a description at their widest together".to_string(),
            update: json!({
                "name": "x".repeat(name_max),
                "description": "d".repeat(description_max),
            }),
        },
        UpdateRow {
            // The published pattern admits marks, separators, symbols, numbers and
            // punctuation beside letters, so a name made of them is admissible too.
            case: "a name of letters, digits, punctuation and symbols".to_string(),
            update: json!({ "name": "Nightly cache #2 (v1.0) — 50% +/-" }),
        },
    ];
    // Every value of the catalog, each as its own row, so no row stands for the enum.
    for behavior in CACHE_BEHAVIORS {
        rows.push(UpdateRow {
            case: format!("the {behavior} behavior"),
            update: json!({ "cacheBehavior": behavior }),
        });
    }
    rows
}

/// The refused table: every value is one step outside a bound the model publishes for the
/// member carrying it, or outside its published enum.
fn inadmissible_rows() -> Vec<UpdateRow> {
    let (name_min, name_max) = NAME_LENGTH;
    let (description_min, description_max) = DESCRIPTION_LENGTH;
    vec![
        UpdateRow {
            case: format!("a name {} characters long", name_min - 1),
            update: json!({ "name": "" }),
        },
        UpdateRow {
            case: format!("a name {} characters long", name_max + 1),
            update: json!({ "name": "x".repeat(name_max + 1) }),
        },
        UpdateRow {
            case: format!("a description {} characters long", description_min - 1),
            update: json!({ "description": "" }),
        },
        UpdateRow {
            case: format!("a description {} characters long", description_max + 1),
            update: json!({ "description": "d".repeat(description_max + 1) }),
        },
        UpdateRow {
            case: "a behavior outside the published enum".to_string(),
            update: json!({ "cacheBehavior": "CACHE_NEVER" }),
        },
        UpdateRow {
            // The enum lists its values in upper case, so the lower-cased spelling of one
            // of them is not one of them.
            case: "a published behavior in lower case".to_string(),
            update: json!({ "cacheBehavior": CACHE_BEHAVIORS[1].to_lowercase() }),
        },
        UpdateRow {
            // One admissible member beside one that is not: the refusal is the whole
            // request's, so the admissible member is not written either.
            case: "an admissible name beside a behavior outside the enum".to_string(),
            update: json!({ "name": "renamed by a refused update", "cacheBehavior": "NEVER" }),
        },
    ]
}

#[tokio::test]
async fn a_run_cache_update_admits_every_value_at_a_published_bound() {
    let router = emulator();
    for row in admissible_rows() {
        let id = cache_for(
            &router,
            &row.case,
            &json!({
                "name": "as created",
                "description": "as created",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
        )
        .await;
        let before = stored_cache(&router, &row.case, &id).await;

        let (status, answered) = update_cache(&router, &id, &row.update).await;
        assert_accepted(&row.case, status, &answered);

        // Every member the update named reads back with exactly the value it carried, and
        // the record's own members — id, ARN, location, bucket owner, status, creation
        // time and tags — did not move.
        let after = stored_cache(&router, &row.case, &id).await;
        assert_members(&row.case, "GetRunCache", &row.update, &after);
        assert_untouched(&row.case, &before, &after);

        // A member the update did not name still reads as created.
        for member in ["name", "description", "cacheBehavior"] {
            if row.update.get(member).is_none() {
                assert_eq!(
                    after.get(member),
                    before.get(member),
                    "case {:?}: expected the unnamed {member} to stay {:?}, got {:?}",
                    row.case,
                    before.get(member),
                    after.get(member)
                );
            }
        }
    }
}

#[tokio::test]
async fn a_run_cache_update_outside_a_published_bound_is_refused_and_writes_nothing() {
    let router = emulator();
    for row in inadmissible_rows() {
        let id = cache_for(
            &router,
            &row.case,
            &json!({
                "name": "as created",
                "description": "as created",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
        )
        .await;
        let before = stored_cache(&router, &row.case, &id).await;

        let (status, body) = update_cache(&router, &id, &row.update).await;
        assert_refused(&row.case, status, &body);

        // A refused update is not a partial one: the whole record still reads as created.
        let after = stored_cache(&router, &row.case, &id).await;
        assert_members(
            &row.case,
            "GetRunCache",
            &json!({
                "name": "as created",
                "description": "as created",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
            &after,
        );
        assert_untouched(&row.case, &before, &after);
    }
}

#[tokio::test]
async fn a_run_cache_reports_the_last_value_each_member_was_updated_with() {
    let router = emulator();
    let case = "successive updates";
    let id = cache_for(&router, case, &json!({ "name": "as created" })).await;
    let before = stored_cache(&router, case, &id).await;

    // Each step names one or two members; after each, every member reads as the last
    // update naming it wrote, and the rest stand where the step before left them. The last
    // two steps repeat one update, which is what shows an update is idempotent: applying
    // it again writes the same values rather than accumulating anything.
    let steps: Vec<(String, Value, Value)> = vec![
        (
            "the name alone".to_string(),
            json!({ "name": "renamed once" }),
            json!({
                "name": "renamed once",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
        ),
        (
            "the description alone".to_string(),
            json!({ "description": "described second" }),
            json!({
                "name": "renamed once",
                "description": "described second",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
        ),
        (
            "the behavior and a second rename".to_string(),
            json!({ "name": "renamed twice", "cacheBehavior": CACHE_BEHAVIORS[1] }),
            json!({
                "name": "renamed twice",
                "description": "described second",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
        ),
        (
            "the same update once more".to_string(),
            json!({ "name": "renamed twice", "cacheBehavior": CACHE_BEHAVIORS[1] }),
            json!({
                "name": "renamed twice",
                "description": "described second",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
        ),
    ];

    for (step, update, expected) in steps {
        let (status, answered) = update_cache(&router, &id, &update).await;
        assert_accepted(&step, status, &answered);
        let after = stored_cache(&router, &step, &id).await;
        assert_members(&step, "GetRunCache", &expected, &after);
        assert_untouched(&step, &before, &after);
    }
}
