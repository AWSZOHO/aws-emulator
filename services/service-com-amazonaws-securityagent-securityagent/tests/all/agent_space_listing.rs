// SPDX-License-Identifier: CC0-1.0

//! What `ListAgentSpaces` reports, end to end over the wire: the agent spaces the store
//! holds, as summaries, paged.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass
//! against a handler that answers a canned body: every summary must come back out of the
//! shared store, under the records `CreateAgentSpace` persisted there.
//!
//! The rules this suite owns:
//!
//! * a listing reports every agent space the store holds and nothing else, each summary
//!   carrying the four members the shape declares, read off the stored record;
//! * it tracks the store, so a create appears in it, an update is reflected in it and a
//!   delete disappears from it;
//! * a page holds at most `maxResults` summaries, `nextToken` is present exactly when a
//!   record remains and resumes where the page ended, so paging reaches every agent space
//!   once whatever the page size;
//! * a page request the service cannot act on is refused as a bad request rather than
//!   served;
//! * listing is REPORTING, so no listing — paged any way, repeated any number of times,
//!   its walk abandoned mid-cursor — changes what a later caller sees;
//! * a summary's timestamps go onto the wire as the RFC 3339 strings the model's
//!   `date-time` format requires, carrying the instants the record's own readers report.
//!
//! Each case asserts a rule over a TABLE of inputs: the rows differ along the number of
//! agent spaces stored, the page size asked for (one, several, the exact count, past the
//! count, past the service's ceiling, absent), the form of a bad page request, and which
//! record is deleted.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::MAX_PAGE_SIZE;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, emulator, member, ok};

/// One agent space as a summary reports it: the four members `AgentSpaceSummary`
/// declares (`smithy_query(query="shape",shape="AgentSpaceSummary",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`
/// — `agentSpaceId` and `name`, both `@required`, plus `createdAt` and `updatedAt`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Summary {
    agent_space_id: String,
    name: String,
    created_at: String,
    updated_at: String,
}

/// Where in the listing a delete case removes a record, so the rule is asserted wherever
/// the removed record sat.
#[derive(Debug, Clone, Copy)]
enum Position {
    First,
    Last,
    Middle,
}

impl Position {
    /// The index this position names among `len` records.
    fn index(self, len: usize) -> usize {
        match self {
            Self::First => 0,
            Self::Last => len - 1,
            Self::Middle => len / 2,
        }
    }
}

/// `CreateAgentSpace`, as the summary the stored record owes: the id it minted and the
/// values it echoed, which is what a later listing must report for that record.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> Summary {
    let created = ok(router, "CreateAgentSpace", &json!({"name": name}), case).await;
    summary_of(&created, case)
}

/// The summary members of one agent space payload — a create echo, an update echo or a
/// listing entry, which all carry the same four values for the same stored record.
fn summary_of(payload: &Value, case: &str) -> Summary {
    Summary {
        agent_space_id: member(payload, "agentSpaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no agentSpaceId: {payload}")),
        name: member(payload, "name")
            .unwrap_or_else(|| panic!("case {case:?}: no name: {payload}")),
        created_at: member(payload, "createdAt")
            .unwrap_or_else(|| panic!("case {case:?}: no createdAt string: {payload}")),
        updated_at: member(payload, "updatedAt")
            .unwrap_or_else(|| panic!("case {case:?}: no updatedAt string: {payload}")),
    }
}

/// One page of `ListAgentSpaces`, as the whole answer it gave.
async fn list_page(
    router: &MultiServiceRouter,
    page_size: Option<i32>,
    token: Option<&str>,
) -> crate::support::Answer {
    let mut request = json!({});
    if let Some(size) = page_size {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    call(router, "ListAgentSpaces", &request).await
}

/// The summaries one page carries. The member is always an ARRAY on a read of the store,
/// so a page that holds nothing is an empty list rather than a missing member.
fn summaries(payload: &Value, case: &str) -> Vec<Summary> {
    let entries = payload
        .get("agentSpaceSummaries")
        .unwrap_or_else(|| panic!("case {case:?}: no agentSpaceSummaries member: {payload}"));
    let entries = entries.as_array().unwrap_or_else(|| {
        panic!("case {case:?}: expected agentSpaceSummaries as an array, got {entries}")
    });
    entries
        .iter()
        .map(|entry| summary_of(entry, case))
        .collect()
}

/// Every summary the listing reports, paged to the end with `page_size` (or the service's
/// default page size when `None`), asserting the page contract on the way: a page holds at
/// most the size asked for (clamped to the service's ceiling), a page carrying a cursor is
/// not empty, and paging terminates.
async fn list_all(
    router: &MultiServiceRouter,
    page_size: Option<i32>,
    case: &str,
) -> Vec<Summary> {
    let mut all = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let answer = list_page(router, page_size, token.as_deref()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListAgentSpaces to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let page = summaries(&answer.body, case);
        if let Some(size) = page_size {
            assert!(
                page.len() <= size.min(MAX_PAGE_SIZE) as usize,
                "case {case:?}: a page held {} summaries for maxResults {size}: {page:?}",
                page.len(),
            );
        }
        let empty = page.is_empty();
        all.extend(page);
        token = member(&answer.body, "nextToken");
        if token.is_none() {
            break;
        }
        assert!(
            !empty,
            "case {case:?}: a page that carries a nextToken must not be empty: {}",
            answer.body
        );
        pages += 1;
        assert!(
            pages <= 2_000,
            "case {case:?}: pagination did not terminate, got {} summaries",
            all.len()
        );
    }
    all
}

/// The agent spaces every case seeds, as the summaries the store then owes, in the order
/// a listing walks them (by the id the service minted, which is the one stable order the
/// store holds them in).
///
/// The names differ along length, character class and repetition — a short label, a name
/// with spaces and punctuation, a long one, a non-ASCII one, and two records sharing one
/// name — so the rule is asserted over records that differ in everything a summary
/// carries beside the minted id.
async fn seed(router: &MultiServiceRouter) -> Vec<Summary> {
    let names = [
        "a",
        "payments api review space",
        "space-with.punctuation_and-dashes/42",
        "an unusually long agent space name that a client might well choose to use 0123456789",
        "sécurité-éspace",
        "payments api review space",
    ];
    let mut stored = Vec::new();
    for name in names {
        stored.push(create_agent_space(router, name, &format!("seeding {name:?}")).await);
    }
    sorted(stored)
}

/// `summaries` in the order a listing walks them: by `agentSpaceId`.
fn sorted(mut summaries: Vec<Summary>) -> Vec<Summary> {
    summaries.sort_by(|left, right| left.agent_space_id.cmp(&right.agent_space_id));
    summaries
}

/// RULE: a listing reports every agent space the store holds, each summary read off the
/// stored record, once — whatever page size the walk asks for.
#[tokio::test]
async fn a_listing_reports_every_stored_agent_space_once() {
    let router = emulator();

    // An account holding no agent space: the listing is EMPTY and owes no cursor, rather
    // than being refused or omitting the member.
    let first = list_page(&router, None, None).await;
    assert_eq!(
        first.status, 200,
        "case \"an account holding nothing\": expected 200, got {} ({}) with {}",
        first.status, first.error_code, first.body
    );
    assert_eq!(
        summaries(&first.body, "an account holding nothing"),
        Vec::new(),
        "case \"an account holding nothing\": expected an empty listing, got {}",
        first.body
    );
    assert!(
        member(&first.body, "nextToken").is_none(),
        "case \"an account holding nothing\": an empty page owes no nextToken: {}",
        first.body
    );

    let expected = seed(&router).await;

    // (case, the page size the walk asks for) — the rows differ along the size: one at a
    // time, several, the exact count, past the count, past the service's ceiling, and the
    // default (`maxResults` absent).
    let sizes: Vec<(&str, Option<i32>)> = vec![
        ("one summary per page", Some(1)),
        ("two summaries per page", Some(2)),
        ("the exact count", Some(expected.len() as i32)),
        ("one past the count", Some(expected.len() as i32 + 1)),
        ("past the service's page ceiling", Some(MAX_PAGE_SIZE + 10)),
        ("the default page size", None),
    ];

    for (case, page_size) in sizes {
        let listed = list_all(&router, page_size, case).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the stored agent spaces {expected:?}, got {listed:?}"
        );
        let ids: BTreeSet<&str> = listed
            .iter()
            .map(|summary| summary.agent_space_id.as_str())
            .collect();
        assert_eq!(
            ids.len(),
            listed.len(),
            "case {case:?}: every agent space is listed once, got {listed:?}"
        );
    }
}

/// RULE: a listing reports the store as it is NOW, so a record created appears in it, a
/// record updated is reported with the values the update wrote, and a record deleted is
/// gone from it while every other record is left alone.
#[tokio::test]
async fn a_listing_tracks_the_store() {
    let router = emulator();
    let mut expected = seed(&router).await;

    // A create appears in the listing.
    let added = create_agent_space(&router, "added-after-the-first-listing", "a later create").await;
    expected = sorted([expected, vec![added.clone()]].concat());
    let listed = list_all(&router, Some(2), "after a later create").await;
    assert_eq!(
        listed, expected,
        "case \"after a later create\": expected {expected:?}, got {listed:?}"
    );

    // An update is reflected in it: the summary reports the name the update wrote and the
    // instant it wrote it, read off the same stored record.
    let patched = ok(
        &router,
        "UpdateAgentSpace",
        &json!({"agentSpaceId": added.agent_space_id, "name": "renamed space"}),
        "after an update",
    )
    .await;
    let patched = summary_of(&patched, "after an update");
    assert_eq!(
        patched.name, "renamed space",
        "case \"after an update\": the update echo must report the new name, got {patched:?}"
    );
    expected = sorted(
        expected
            .into_iter()
            .map(|summary| {
                if summary.agent_space_id == patched.agent_space_id {
                    patched.clone()
                } else {
                    summary
                }
            })
            .collect(),
    );
    let listed = list_all(&router, Some(3), "after an update").await;
    assert_eq!(
        listed, expected,
        "case \"after an update\": expected {expected:?}, got {listed:?}"
    );

    // (case, which record the delete removes) — the rows differ along where in the
    // listing the removed record sat.
    for position in [Position::First, Position::Middle, Position::Last] {
        let case = format!("after deleting the {position:?} listed agent space");
        let removed = expected.remove(position.index(expected.len()));
        ok(
            &router,
            "DeleteAgentSpace",
            &json!({"agentSpaceId": removed.agent_space_id}),
            &case,
        )
        .await;
        let listed = list_all(&router, Some(2), &case).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the remaining {expected:?}, got {listed:?}"
        );
        assert!(
            listed
                .iter()
                .all(|summary| summary.agent_space_id != removed.agent_space_id),
            "case {case:?}: the deleted {:?} must not be listed, got {listed:?}",
            removed.agent_space_id
        );
    }
}

/// RULE: a page holds at most the page size, clamped to the service's ceiling, and
/// `nextToken` is present exactly when a record remains and resumes where the page ended.
#[tokio::test]
async fn a_page_is_bounded_and_its_cursor_resumes_where_it_ended() {
    let router = emulator();
    let expected = seed(&router).await;
    let count = expected.len();

    // (case, page size, how many summaries the first page owes, whether a cursor is due)
    let rows: Vec<(&str, Option<i32>, usize, bool)> = vec![
        ("one at a time", Some(1), 1, true),
        ("two at a time", Some(2), 2, true),
        ("one short of the count", Some(count as i32 - 1), count - 1, true),
        ("the exact count", Some(count as i32), count, false),
        ("one past the count", Some(count as i32 + 1), count, false),
        ("past the service's ceiling", Some(MAX_PAGE_SIZE + 10), count, false),
        ("the default page size", None, count, false),
    ];

    for (case, page_size, owed, cursor_due) in rows {
        let answer = list_page(&router, page_size, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let page = summaries(&answer.body, case);
        assert_eq!(
            page.len(),
            owed,
            "case {case:?}: expected {owed} summaries on the first page, got {page:?}"
        );
        assert_eq!(
            page.as_slice(),
            &expected[..owed],
            "case {case:?}: expected the first {owed} stored records, got {page:?}"
        );
        let token = member(&answer.body, "nextToken");
        assert_eq!(
            token.is_some(),
            cursor_due,
            "case {case:?}: expected nextToken present={cursor_due}, got {token:?}"
        );
        // The cursor resumes AT the next record, so the page after it starts exactly where
        // this one ended: no record is skipped and none is repeated.
        if let Some(token) = token {
            let next = list_page(&router, page_size, Some(&token)).await;
            assert_eq!(
                next.status, 200,
                "case {case:?}: expected the resumed page to answer 200, got {} with {}",
                next.status, next.body
            );
            let resumed = summaries(&next.body, case);
            let remaining = expected.len() - owed;
            let taken = resumed.len().min(remaining);
            assert_eq!(
                resumed.as_slice(),
                &expected[owed..owed + taken],
                "case {case:?}: expected the resumed page to start at record {owed}, got \
                 {resumed:?}"
            );
            assert!(
                !resumed.is_empty(),
                "case {case:?}: a cursor was due, so the resumed page must carry a record"
            );
        }
    }
}

/// RULE: a page size above the service's ceiling is CLAMPED, not refused — the page holds
/// the ceiling's worth of summaries and carries a cursor, so every record is still
/// reachable one page at a time.
#[tokio::test]
async fn a_page_size_above_the_ceiling_is_clamped() {
    let router = emulator();
    // One record more than the ceiling, which is the smallest store that can show the
    // clamp at all.
    let ceiling = MAX_PAGE_SIZE as usize;
    let mut stored = Vec::new();
    for index in 0..=ceiling {
        stored.push(create_agent_space(&router, &format!("space-{index}"), "the clamp store").await);
    }
    let expected = sorted(stored);

    for size in [MAX_PAGE_SIZE + 1, MAX_PAGE_SIZE + 10, i32::MAX] {
        let case = format!("maxResults {size}");
        let answer = list_page(&router, Some(size), None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let page = summaries(&answer.body, &case);
        assert_eq!(
            page.len(),
            ceiling,
            "case {case:?}: expected the page clamped to {ceiling} summaries, got {}",
            page.len()
        );
        assert!(
            member(&answer.body, "nextToken").is_some(),
            "case {case:?}: a record remains, so a nextToken is due: {}",
            answer.body
        );
        // And the walk still reaches every record exactly once.
        let listed = list_all(&router, Some(size), &case).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the walk to reach all {} records, got {}",
            expected.len(),
            listed.len()
        );
    }
}

/// RULE: a page request this service cannot act on is refused with HTTP 400
/// `ValidationException` — a `nextToken` this listing never minted, or a page size that
/// cannot bound a page — and the refusal changes nothing.
#[tokio::test]
async fn a_page_request_the_service_cannot_act_on_is_refused() {
    let router = emulator();
    let expected = seed(&router).await;

    // A cursor ANOTHER paginated listing of this service minted: it names a resume point
    // in another key space, so it is not a cursor for this listing.
    ok(
        &router,
        "CreateApplication",
        &json!({"roleArn": "arn:aws:iam::000000000000:role/First"}),
        "a stored application",
    )
    .await;
    ok(
        &router,
        "CreateApplication",
        &json!({"roleArn": "arn:aws:iam::000000000000:role/Second"}),
        "a second stored application",
    )
    .await;
    let applications = ok(
        &router,
        "ListApplications",
        &json!({"maxResults": 1}),
        "another listing's cursor",
    )
    .await;
    let foreign = member(&applications, "nextToken")
        .expect("two applications exist, so ListApplications owes a nextToken");

    // Rows differ along the form of the bad token: free text, a hex body without this
    // listing's prefix, this listing's prefix with a body that is not hex, JSON, the empty
    // string, and a cursor minted by another listing.
    for token in [
        "not-a-token",
        "deadbeef",
        "agentspace-v1:zzzz",
        "{\"page\":2}",
        "",
        foreign.as_str(),
    ] {
        let answer = list_page(&router, None, Some(token)).await;
        assert_eq!(
            answer.status, 400,
            "case token {token:?}: expected HTTP 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case token {token:?}: expected ValidationException, got {:?} with {}",
            answer.error_code, answer.body
        );
    }

    // A page size that cannot bound a page: zero, and below zero.
    for size in [0, -1, i32::MIN] {
        let answer = list_page(&router, Some(size), None).await;
        assert_eq!(
            answer.status, 400,
            "case maxResults {size}: expected HTTP 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case maxResults {size}: expected ValidationException, got {:?} with {}",
            answer.error_code, answer.body
        );
    }

    let listed = list_all(&router, None, "after the refusals").await;
    assert_eq!(
        listed, expected,
        "case \"after the refusals\": a refused page request must not change the store, \
         expected {expected:?}, got {listed:?}"
    );
}

/// RULE: listing the account's agent spaces is REPORTING
/// (`smithy_query(query="operation",operation="ListAgentSpaces")`: `@readonly`), so no
/// listing changes what a later caller sees — however it is paged, however many times it
/// is repeated, and whether its walk is finished or abandoned with a cursor in hand.
#[tokio::test]
async fn a_listing_reports_without_changing_what_a_later_caller_sees() {
    let router = emulator();
    let baseline = seed(&router).await;

    // (case, the page size each walk asks for) — the rows differ along the size, which is
    // what decides how many calls one walk takes and how many cursors it mints.
    let sizes: Vec<(String, Option<i32>)> = vec![
        ("one summary per page".to_string(), Some(1)),
        ("two summaries per page".to_string(), Some(2)),
        ("the exact count".to_string(), Some(baseline.len() as i32)),
        (
            "one past the count".to_string(),
            Some(baseline.len() as i32 + 1),
        ),
        (
            "past the service's page ceiling".to_string(),
            Some(MAX_PAGE_SIZE + 10),
        ),
        ("the default page size".to_string(), None),
    ];

    for (case, page_size) in sizes {
        for round in 1..=3 {
            let walk = format!("{case}, walk {round}");
            let listed = list_all(&router, page_size, &walk).await;
            assert_eq!(
                listed, baseline,
                "case {walk:?}: expected the listing to still report {baseline:?}, got {listed:?}"
            );
        }

        // A walk ABANDONED after its first page: the cursor it minted names a resume point
        // in the store and nothing in the listing, so replaying it answers the same page
        // twice and never finishing the walk removes nothing.
        let first = list_page(&router, page_size, None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected the first page to answer 200, got {} ({}) with {}",
            first.status, first.error_code, first.body
        );
        if let Some(token) = member(&first.body, "nextToken") {
            let mut replays = Vec::new();
            for round in 1..=2 {
                let replay = format!("{case}, the abandoned cursor replayed {round}");
                let page = list_page(&router, page_size, Some(&token)).await;
                assert_eq!(
                    page.status, 200,
                    "case {replay:?}: expected 200, got {} with {}",
                    page.status, page.body
                );
                replays.push(summaries(&page.body, &replay));
            }
            assert_eq!(
                replays[0], replays[1],
                "case {case:?}: replaying one cursor must answer the same page, got {:?} then \
                 {:?}",
                replays[0], replays[1]
            );
        }
    }

    // And the records themselves are untouched: the agent space reader reports every one
    // of them, with the names and the instants the listing reported.
    let read = ok(
        &router,
        "BatchGetAgentSpaces",
        &json!({
            "agentSpaceIds": baseline
                .iter()
                .map(|summary| summary.agent_space_id.clone())
                .collect::<Vec<_>>(),
        }),
        "the records after every listing",
    )
    .await;
    let found = read
        .get("agentSpaces")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case \"the records after every listing\": no agentSpaces: {read}"))
        .iter()
        .map(|space| summary_of(space, "the records after every listing"))
        .collect::<Vec<_>>();
    assert_eq!(
        sorted(found.clone()),
        baseline,
        "case \"the records after every listing\": expected {baseline:?}, got {found:?}"
    );
}

/// RULE: a summary's `createdAt` and `updatedAt` carry `@timestampFormat("date-time")`,
/// so each is an RFC 3339 instant STRING on the wire — never the epoch NUMBER the
/// protocol defaults to — and reports the instant the record's own readers report.
#[tokio::test]
async fn a_summary_renders_its_timestamps_as_date_time_strings() {
    let router = emulator();
    let created = seed(&router).await;

    for page_size in [Some(1), Some(2), None] {
        let case = format!("page size {page_size:?}");
        let answer = list_page(&router, page_size, None).await;
        let entries = answer
            .body
            .get("agentSpaceSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no agentSpaceSummaries: {}", answer.body))
            .clone();
        for entry in &entries {
            for name in ["createdAt", "updatedAt"] {
                let value = entry
                    .get(name)
                    .unwrap_or_else(|| panic!("case {case:?}: no {name} on {entry}"));
                let text = value.as_str().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {name} as an RFC 3339 date-time string, got the \
                         {} {value}",
                        if value.is_number() {
                            "epoch number"
                        } else {
                            "value"
                        }
                    )
                });
                aws_smithy_types::DateTime::from_str(
                    text,
                    aws_smithy_types::date_time::Format::DateTime,
                )
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: {name} {text:?} is not an RFC 3339 date-time: {error}")
                });
            }
        }
        // The same instants the create echo reported for the same records, so the listing
        // reports the stored record rather than a clock reading of its own.
        let listed = sorted(
            entries
                .iter()
                .map(|entry| summary_of(entry, &case))
                .collect(),
        );
        assert_eq!(
            listed.as_slice(),
            &created[..listed.len()],
            "case {case:?}: expected the stored instants {:?}, got {listed:?}",
            &created[..listed.len()]
        );
    }
}
