// SPDX-License-Identifier: CC0-1.0

//! What `ListThreatModels` REPORTS, end to end over the wire: the threat model
//! configurations the store holds for ONE agent space, paged.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: a summary must come back out of the shared store,
//! under the records `CreateThreatModel` persisted there.
//!
//! The rules this suite owns:
//!
//! * a listing reports every threat model the named agent space holds and nothing else,
//!   each summary carrying the members `ThreatModelSummary` declares, read off the stored
//!   record — so a summary agrees with what the batch read of that id reports;
//! * it tracks the store, so a create appears in it and a batch delete disappears from it;
//! * a page holds at most `maxResults` summaries and `nextToken` resumes exactly where the
//!   page ended, so paging reaches every threat model once whatever the page size, and
//!   listing changes nothing a later caller sees;
//! * an agent space the account does not hold has no threat models to list, and a page
//!   request the service cannot act on is refused rather than served.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along how many threat
//! models the space holds, the page size asked for (one, several, the exact count, past the
//! count, absent, past the service's ceiling), which space is listed, which record is
//! deleted and which unusable page request is sent.

use std::collections::BTreeSet;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    AGENT_SPACE_NOT_FOUND, MAX_PAGE_SIZE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, emulator, member, ok, Answer};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The members `ThreatModelSummary` declares, and the only ones a summary may carry
/// (source: `smithy_query(query="shape",shape="ThreatModelSummary")` — `threatModelId`,
/// `agentSpaceId` and `title` `@required`, `createdAt` and `updatedAt` optional).
const SUMMARY_MEMBERS: [&str; 5] = [
    "threatModelId",
    "agentSpaceId",
    "title",
    "createdAt",
    "updatedAt",
];

/// One threat model as a summary reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Summary {
    threat_model_id: String,
    agent_space_id: String,
    title: String,
    created_at: String,
    updated_at: String,
}

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({
            "name": name,
            "awsResources": {"iamRoles": [LISTED_ROLE]},
        }),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// One stored threat model in `agent_space_id`, as the id the create minted.
///
/// The configuration names material the analysis READS — a source code repository — since a
/// threat model that names none of `scopeDocs`, `assets.sourceCode` or
/// `assets.integratedRepositories` has nothing to analyse and is refused rather than stored
/// (`tests/all/threat_model_analysable_inputs.rs` owns that rule). This suite is about what
/// a listing REPORTS, so its fixtures are configurations the service stores.
async fn create_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": title,
            "serviceRole": LISTED_ROLE,
            "assets": {
                "sourceCode": [{"s3Location": format!("s3://sec-agent/{title}.zip")}],
            },
        }),
        case,
    )
    .await;
    member(&created, "threatModelId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateThreatModel returned no threatModelId"))
}

/// One `ListThreatModels` call, as the whole answer the emulator gave.
async fn list_page(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    page_size: Option<i32>,
    token: Option<&str>,
) -> Answer {
    let mut request = json!({"agentSpaceId": agent_space_id});
    if let Some(size) = page_size {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    call(router, "ListThreatModels", &request).await
}

/// A string member a summary must carry.
fn text(entry: &Value, name: &str, case: &str) -> String {
    member(entry, name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {name} on {entry}"))
}

/// RULE: a `@timestampFormat("date-time")` member travels as an RFC 3339 instant STRING
/// on this service's restJson1 wire, never as an epoch number, so the value a summary
/// carries parses as one.
fn instant(entry: &Value, name: &str, case: &str) -> String {
    let text = text(entry, name, case);
    DateTime::from_str(&text, Format::DateTime).unwrap_or_else(|e| {
        panic!("case {case:?}: expected {name} to be an RFC 3339 instant, got {text:?} ({e})")
    });
    text
}

/// The summaries one 200 page reported, read off the payload.
///
/// Also the place the SHAPE of a summary is checked: `threatModelSummaries` is present on
/// every answer — even an empty one — and each entry carries only the members
/// [`SUMMARY_MEMBERS`] names.
fn page_summaries(payload: &Value, case: &str) -> Vec<Summary> {
    array(payload, "threatModelSummaries", case)
        .iter()
        .map(|entry| {
            let object = entry
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: a summary is not an object: {entry}"));
            for name in object.keys() {
                assert!(
                    SUMMARY_MEMBERS.contains(&name.as_str()),
                    "case {case:?}: a summary carries the undeclared member {name:?}: {entry}"
                );
            }
            Summary {
                threat_model_id: text(entry, "threatModelId", case),
                agent_space_id: text(entry, "agentSpaceId", case),
                title: text(entry, "title", case),
                created_at: instant(entry, "createdAt", case),
                updated_at: instant(entry, "updatedAt", case),
            }
        })
        .collect()
}

/// Every summary a space's listing reports, walked page by page with `page_size`, beside
/// the pages it took: the cursor is followed until the answer carries none.
///
/// Each page is required to hold at most `page_size` summaries and to carry a `nextToken`
/// exactly when another record remains, which is what makes the walk terminate.
async fn walk(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    page_size: Option<i32>,
    case: &str,
) -> Vec<Summary> {
    let mut collected = Vec::new();
    let mut token: Option<String> = None;
    // A page always carries at least one record when one remains, so a space holding
    // `MAX_THREAT_MODELS_PER_AGENT_SPACE` records needs at most that many pages; one more
    // than the ceiling bounds the walk whatever the page size.
    for _ in 0..=MAX_PAGE_SIZE {
        let answer = list_page(router, agent_space_id, page_size, token.as_deref()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListThreatModels to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let summaries = page_summaries(&answer.body, case);
        if let Some(size) = page_size {
            assert!(
                summaries.len() <= size.max(0) as usize,
                "case {case:?}: expected at most {size} summaries on a page, got {}",
                summaries.len()
            );
        }
        collected.extend(summaries);
        token = member(&answer.body, "nextToken");
        if token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: paging ListThreatModels did not terminate")
}

/// RULE: a listing reports every threat model the named agent space holds and nothing else,
/// each summary projected from the stored record — so what it reports for an id is what the
/// batch read of that id reports, member for member.
#[tokio::test]
async fn a_listing_reports_the_threat_models_of_the_named_space_from_the_stored_records() {
    // The rows differ along how many threat models the listed space holds, beside a
    // neighbouring space that always holds two of its own.
    for held in [0_usize, 1, 2, 5] {
        let case = format!("{held} threat models held");
        let router = emulator();
        let listed = create_agent_space(&router, "listed-space", &case).await;
        let neighbour = create_agent_space(&router, "neighbour-space", &case).await;

        let mut created = Vec::new();
        for index in 0..held {
            created.push(create_threat_model(&router, &listed, &format!("tm-{index}"), &case).await);
        }
        let mut neighbour_ids = Vec::new();
        for index in 0..2 {
            neighbour_ids
                .push(create_threat_model(&router, &neighbour, &format!("nb-{index}"), &case).await);
        }

        let summaries = walk(&router, &listed, None, &case).await;
        let reported: Vec<String> = summaries
            .iter()
            .map(|summary| summary.threat_model_id.clone())
            .collect();
        assert_eq!(
            reported.iter().collect::<BTreeSet<_>>(),
            created.iter().collect::<BTreeSet<_>>(),
            "case {case:?}: expected the listing to report exactly the ids the space holds, \
             got {reported:?}"
        );
        for id in &neighbour_ids {
            assert!(
                !reported.contains(id),
                "case {case:?}: the listing reported {id:?}, a threat model of another space: \
                 {reported:?}"
            );
        }

        // Every summary is the stored record, narrowed: the batch read of that id reports
        // the same five values.
        let read = ok(
            &router,
            "BatchGetThreatModels",
            &json!({"agentSpaceId": listed, "threatModelIds": created}),
            &case,
        )
        .await;
        for record in array(&read, "threatModels", &case) {
            let expected = Summary {
                threat_model_id: text(&record, "threatModelId", &case),
                agent_space_id: text(&record, "agentSpaceId", &case),
                title: text(&record, "title", &case),
                created_at: text(&record, "createdAt", &case),
                updated_at: text(&record, "updatedAt", &case),
            };
            let actual = summaries
                .iter()
                .find(|summary| summary.threat_model_id == expected.threat_model_id)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the listing reported no summary for {:?}",
                        expected.threat_model_id
                    )
                });
            assert_eq!(
                *actual, expected,
                "case {case:?}: expected the summary of {:?} to be the stored record, got \
                 {actual:?}",
                expected.threat_model_id
            );
            assert_eq!(
                actual.agent_space_id, listed,
                "case {case:?}: expected the summary to name the space that holds it, got \
                 {actual:?}"
            );
        }
    }
}

/// RULE: a page holds at most `maxResults` summaries and `nextToken` resumes exactly where
/// the page ended, so paging any way reaches every threat model of the space exactly once,
/// in one order, and no listing changes what a later caller sees.
#[tokio::test]
async fn paging_reaches_every_threat_model_of_the_space_exactly_once() {
    let case = "paging";
    let router = emulator();
    let space = create_agent_space(&router, "paged-space", case).await;
    let held = 4;
    for index in 0..held {
        create_threat_model(&router, &space, &format!("paged-{index}"), case).await;
    }

    // One page per call, the exact count, past the count, absent, and past the service's
    // own ceiling (clamped rather than refused).
    let whole = walk(&router, &space, None, case).await;
    assert_eq!(
        whole.len(),
        held,
        "case {case:?}: expected {held} summaries in all, got {}",
        whole.len()
    );
    for page_size in [
        Some(1),
        Some(2),
        Some(3),
        Some(held as i32),
        Some(held as i32 + 1),
        Some(MAX_PAGE_SIZE + 1),
        None,
    ] {
        let paged = walk(&router, &space, page_size, case).await;
        assert_eq!(
            paged, whole,
            "case {case:?}: expected paging with maxResults {page_size:?} to report the same \
             summaries in the same order, got {paged:?}"
        );
    }

    // Listing is REPORTING: after every walk above — including the ones abandoned
    // mid-cursor below — the store reports exactly what it did before.
    let first = list_page(&router, &space, Some(1), None).await;
    assert_eq!(
        first.status, 200,
        "case {case:?}: expected a first page, got {} with {}",
        first.status, first.body
    );
    assert!(
        member(&first.body, "nextToken").is_some(),
        "case {case:?}: expected a nextToken while {held} records remain, got {}",
        first.body
    );
    let after = walk(&router, &space, None, case).await;
    assert_eq!(
        after, whole,
        "case {case:?}: expected the listing to be unchanged by reading it, got {after:?}"
    );
}

/// RULE: a listing tracks the store, so a threat model created in the space appears in it
/// and one the batch delete removed disappears from it, wherever in the listing it sat.
#[tokio::test]
async fn a_listing_tracks_what_the_store_holds() {
    // Which of the space's threat models the delete removes, by index into the ids the
    // creates minted: the first, one in the middle, and the last.
    for position in ["first", "middle", "last"] {
        let case = format!("delete the {position} threat model");
        let router = emulator();
        let space = create_agent_space(&router, "tracking-space", &case).await;

        let mut created = Vec::new();
        for index in 0..3 {
            created.push(create_threat_model(&router, &space, &format!("track-{index}"), &case).await);
        }
        // Order the listing itself reports them in, so "first" and "last" name positions in
        // the listing rather than in the creation sequence.
        let listed: Vec<String> = walk(&router, &space, None, &case)
            .await
            .iter()
            .map(|summary| summary.threat_model_id.clone())
            .collect();
        assert_eq!(
            listed.len(),
            created.len(),
            "case {case:?}: expected the listing to report every created threat model, got \
             {listed:?}"
        );

        let index = match position {
            "first" => 0,
            "middle" => listed.len() / 2,
            _ => listed.len() - 1,
        };
        let removed = listed[index].clone();
        let deleted = ok(
            &router,
            "BatchDeleteThreatModels",
            &json!({"agentSpaceId": space, "threatModelIds": [removed]}),
            &case,
        )
        .await;
        assert_eq!(
            array(&deleted, "deleted", &case),
            vec![json!(removed)],
            "case {case:?}: expected the delete to report {removed:?} deleted, got {deleted}"
        );

        let after: Vec<String> = walk(&router, &space, Some(1), &case)
            .await
            .iter()
            .map(|summary| summary.threat_model_id.clone())
            .collect();
        let expected: Vec<String> = listed
            .iter()
            .filter(|id| **id != removed)
            .cloned()
            .collect();
        assert_eq!(
            after, expected,
            "case {case:?}: expected the listing to drop {removed:?} and keep the rest, got \
             {after:?}"
        );
    }
}

/// RULE: a listing of an agent space the account does not hold is refused with the
/// service's own `ResourceNotFoundException` rather than answered with an empty page, and a
/// page request the service cannot act on is refused naming the member at fault.
#[tokio::test]
async fn a_page_request_the_service_cannot_serve_is_refused() {
    let router = emulator();
    let space = create_agent_space(&router, "refusal-space", "setup").await;
    let other = create_agent_space(&router, "other-space", "setup").await;
    create_threat_model(&router, &space, "refusal-0", "setup").await;
    create_threat_model(&router, &space, "refusal-1", "setup").await;
    create_threat_model(&router, &other, "other-0", "setup").await;
    create_threat_model(&router, &other, "other-1", "setup").await;

    // A cursor this listing minted FOR ANOTHER agent space: a resume point in a walk whose
    // records are not in this one.
    let foreign_token = member(
        &list_page(&router, &other, Some(1), None).await.body,
        "nextToken",
    )
    .expect("a one-record page of a space holding two threat models carries a cursor");

    // A cursor ANOTHER listing of this service minted: `ListAgentSpaces` pages the agent
    // spaces themselves, a key space of its own.
    let spaces_page = ok(&router, "ListAgentSpaces", &json!({"maxResults": 1}), "setup").await;
    let agent_space_token = member(&spaces_page, "nextToken")
        .expect("ListAgentSpaces pages two spaces one at a time");

    // Each row: the request, and the error code and the member path (when the refusal names
    // one) the service answers it with.
    let rows: Vec<(String, Value, &str, Option<&str>)> = vec![
        (
            "an agentSpaceId that resolves to no agent space".to_string(),
            json!({"agentSpaceId": "as-00000000-0000-4000-8000-000000000000"}),
            "ResourceNotFoundException",
            None,
        ),
        (
            "an empty agentSpaceId".to_string(),
            json!({"agentSpaceId": ""}),
            "ValidationException",
            Some("agentSpaceId"),
        ),
        (
            "a zero maxResults".to_string(),
            json!({"agentSpaceId": space, "maxResults": 0}),
            "ValidationException",
            Some("maxResults"),
        ),
        (
            "a negative maxResults".to_string(),
            json!({"agentSpaceId": space, "maxResults": -1}),
            "ValidationException",
            Some("maxResults"),
        ),
        (
            "a nextToken nothing minted".to_string(),
            json!({"agentSpaceId": space, "nextToken": "not-a-cursor"}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "an empty nextToken".to_string(),
            json!({"agentSpaceId": space, "nextToken": ""}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken another listing of this service minted".to_string(),
            json!({"agentSpaceId": space, "nextToken": agent_space_token}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken this listing minted for another agent space".to_string(),
            json!({"agentSpaceId": space, "nextToken": foreign_token}),
            "ValidationException",
            Some("nextToken"),
        ),
    ];

    for (case, request, error_code, path) in rows {
        let answer = call(&router, "ListThreatModels", &request).await;
        let expected_status = if error_code == "ResourceNotFoundException" {
            404
        } else {
            400
        };
        assert_eq!(
            answer.status, expected_status,
            "case {case:?}: expected {error_code} to answer {expected_status}, got {} ({}) with \
             {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the {error_code} shape, got {} with {}",
            answer.error_code, answer.body
        );
        assert!(
            answer.body.get("threatModelSummaries").is_none(),
            "case {case:?}: a refusal reported summaries: {}",
            answer.body
        );
        match path {
            // A member refusal names the member it is about, so a client can point at it.
            Some(path) => {
                let fields = array(&answer.body, "fieldList", &case);
                let named: Vec<String> = fields
                    .iter()
                    .filter_map(|field| member(field, "path"))
                    .collect();
                assert_eq!(
                    named,
                    vec![path.to_string()],
                    "case {case:?}: expected the refusal to name {path:?}, got {}",
                    answer.body
                );
            }
            // The sentence a refusal of an agent space the account does not hold states is
            // the service's own, shared by every operation of an agent space.
            None => assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(AGENT_SPACE_NOT_FOUND),
                "case {case:?}: expected the service's sentence for an agent space it cannot \
                 resolve, got {}",
                answer.body
            ),
        }
    }
}
