// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the stage this API's front door takes once it knows who is
//! calling: WHICH resources a search is authorized against, and what it answers a search that
//! names none.
//!
//! RULE under test: a search is authorized against the resources its body names — the fleets a
//! worker search covers, the queues a job, step or task search covers — so a search that names
//! none of them gives that layer nothing to authorize the caller against and is refused there:
//! HTTP 401 with the one fixed sentence `Unauthorized` under a lowercase `message`, the wire
//! code `UnauthorizedException` in `x-amzn-errortype`, and nothing of the request in the body.
//! The refusal is taken ahead of the body-schema layer and ahead of every handler, so it does
//! not matter what else the request carries or whether the resources its path names exist.
//!
//! The other half of the rule, and what tells the two layers apart: a search that DOES name a
//! resource is judged by the layers behind this stage, which answer 400 `ValidationException`
//! with the body-schema layer's own findings about the rest of the body — including a value
//! outside a modelled bound, for a caller this endpoint accepts exactly as the refused rows'
//! caller is accepted.
//!
//! The rows span the class rather than one request: all four searches and both members that
//! carry a search's scope (`fleetIds`, `queueIds`), every way a body can name no resource (the
//! member empty, absent, null, not a list, carrying blanks alone), bodies that break the model
//! elsewhere as well, paths naming a farm this service holds, one it does not and one outside
//! the modelled form, and scopes carrying one identifier and several.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator, DEFAULT_ACCESS_KEY_ID};
use crate::fleet::create_fleet;

/// The status, wire code and sentence the stage ahead of this service refuses a call it has no
/// resource to authorize the caller against with. No model of this service declares that code:
/// the layer that states the refusal is not the service, which is what tells a client which
/// stage answered.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_CODE: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// Findings this service's body-schema validator states about a body it read — the answers the
/// layers BEHIND this stage give a search that reaches them: a list shorter than the `@length
/// min 1` the model declares for it, and a number past the `@range` ceiling the model publishes
/// for it.
const TOO_SHORT: &str =
    "[array is too short: must have at least 1 elements but instance has 0 elements]";
const OVER_THE_PAGE_CEILING: &str =
    "[numeric instance is greater than the required maximum (maximum: 100, found: 101)]";

/// The path a search of `kind` runs on, as the model binds it
/// (`smithy_query(query="operation", operation="SearchWorkers")`: POST
/// `/2023-10-12/farms/{farmId}/search/workers`, and the sibling route per search).
fn search_path(farm_id: &str, kind: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/search/{kind}")
}

/// The whole answer one search earned: its status, its `x-amzn-errortype` header and its
/// parsed body.
///
/// The header is read here rather than through the shared harness's `post`, because the stage
/// under test names its code in that header alone — the body it writes carries nothing but the
/// sentence.
async fn search(emulator: &Emulator, path: &str, body: Value) -> (u16, Option<String>, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://deadline.us-east-1.amazonaws.com{path}"))
        // The same presentation the shared harness signs with: the routing key every front
        // door reads is the 4th field of the SigV4 credential scope. Every row of this suite
        // is therefore a caller this endpoint accepts, refused rows included.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={DEFAULT_ACCESS_KEY_ID}/20231012/us-east-1/deadline/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("host", "deadline.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("serializable body"),
        ))
        .expect("valid request");
    let response = emulator.responded(request).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let parsed: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, code, parsed)
}

#[tokio::test]
async fn a_search_that_names_no_resource_is_refused_before_its_body_is_judged() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("searched resources").await;
    // A farm of the modelled `^farm-[0-9a-f]{32}$` form naming nothing, and a value outside
    // that form: what the path addresses cannot decide a search that names no resource.
    let absent_farm = absent_id("farm", "00000000000000000000000000000071");
    let malformed_farm = "farm-not-a-farm-id";

    // The rows differ along the search (all four), the member that carries its scope, HOW the
    // body names nothing (the list empty, the member absent, null, not a list, carrying blanks
    // alone), what else the request breaks (another empty list, an `itemOffset` outside its
    // modelled `@range`, a required member left out), and what its path addresses (a farm this
    // service holds, one it does not, one outside the modelled form). Each would be answered
    // differently by the stages behind this one; all of them are the same refusal here.
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "a worker search naming no fleet",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": [], "itemOffset": 0}),
        ),
        (
            "a worker search naming no fleet and sorting by nothing",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": [], "sortExpressions": [], "itemOffset": 0}),
        ),
        (
            "a worker search naming no fleet, offset past the modelled ceiling",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": [], "itemOffset": 10_001}),
        ),
        (
            "a worker search carrying no scope member at all",
            search_path(&farm_id, "workers"),
            json!({"itemOffset": 0}),
        ),
        (
            "a worker search sending its scope member null",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": null, "itemOffset": 0}),
        ),
        (
            "a worker search whose scope carries blanks alone",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": ["", ""], "itemOffset": 0}),
        ),
        (
            "a worker search naming no fleet, on a farm this service holds no record of",
            search_path(&absent_farm, "workers"),
            json!({"fleetIds": [], "itemOffset": 0}),
        ),
        (
            "a worker search naming no fleet, on a farm id outside the modelled form",
            search_path(malformed_farm, "workers"),
            json!({"fleetIds": [], "itemOffset": 0}),
        ),
        (
            "a job search naming no queue",
            search_path(&farm_id, "jobs"),
            json!({"queueIds": [], "itemOffset": 0}),
        ),
        (
            "a job search carrying no scope member at all",
            search_path(&farm_id, "jobs"),
            json!({"itemOffset": 0}),
        ),
        (
            "a step search naming no queue",
            search_path(&farm_id, "steps"),
            json!({"queueIds": [], "itemOffset": 0}),
        ),
        (
            "a task search naming no queue, and no offset either",
            search_path(&farm_id, "tasks"),
            json!({"queueIds": []}),
        ),
    ];

    for (case, path, body) in rows {
        let (status, code, answered) = search(&emulator, &path, body).await;
        assert_eq!(
            (status, code.as_deref()),
            (UNAUTHORIZED_STATUS, Some(UNAUTHORIZED_CODE)),
            "case {case:?}: expected the authorization stage's own refusal, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered,
            json!({ "message": UNAUTHORIZED_MESSAGE }),
            "case {case:?}: expected nothing of the request in the refusal, got {answered}"
        );
    }
}

#[tokio::test]
async fn a_search_that_names_a_resource_is_judged_by_the_stages_behind_it() {
    // The other half of the rule: with a resource named, the body is what decides the answer —
    // the very bodies above, and a value outside a modelled bound, are answered by the layers
    // this stage stands in front of. The caller is the same accepted caller the refused rows
    // use, so what tells the two answers apart is only what the request names.
    let emulator = Emulator::new();
    let farm_id = emulator.farm("named resources").await;
    let queue_id = emulator.queue(&farm_id, "named resources").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "named resources").await;
    let other_queue = absent_id("queue", "00000000000000000000000000000072");

    // The rows differ along the search, how many identifiers its scope names (one, several),
    // and which finding the body-schema layer behind this stage states — a list shorter than
    // its modelled minimum, and a page size past its modelled maximum.
    let rows: Vec<(&str, String, Value, &str)> = vec![
        (
            "a worker search naming one fleet, sorting by nothing",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": [fleet_id], "sortExpressions": [], "itemOffset": 0}),
            TOO_SHORT,
        ),
        (
            "a worker search naming one fleet, page size past the modelled ceiling",
            search_path(&farm_id, "workers"),
            json!({"fleetIds": [fleet_id], "itemOffset": 0, "pageSize": 101}),
            OVER_THE_PAGE_CEILING,
        ),
        (
            "a job search naming two queues, sorting by nothing",
            search_path(&farm_id, "jobs"),
            json!({"queueIds": [queue_id, other_queue], "sortExpressions": [], "itemOffset": 0}),
            TOO_SHORT,
        ),
        (
            "a job search naming two queues, page size past the modelled ceiling",
            search_path(&farm_id, "jobs"),
            json!({"queueIds": [queue_id, other_queue], "itemOffset": 0, "pageSize": 101}),
            OVER_THE_PAGE_CEILING,
        ),
    ];

    for (case, path, body, expected) in rows {
        let (status, _code, answered) = search(&emulator, &path, body).await;
        assert_eq!(
            (
                status,
                error_code(&answered),
                string_at(&answered, "message")
            ),
            (
                400,
                "ValidationException".to_string(),
                expected.to_string()
            ),
            "case {case:?}: expected the body stage's finding {expected:?}, got {status} with \
             {answered}"
        );
    }
}
