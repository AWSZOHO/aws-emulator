// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a 4xx refusal, end to end over the wire.
//!
//! THE RULE under test: a refusal's message is determined by the RULE that refused the
//! request, never by the values the request happened to carry. So:
//!
//! * a refusal decided from STORED STATE (the feed already holds an association, the
//!   feed's status admits no association, the feed is being deleted, an append would
//!   pass the output quota) carries that rule's INVARIANT sentence — byte-identical
//!   across requests and across records, and interpolating no value the handler read out
//!   of state;
//! * EXCEPT where the refusal's point is to report the state it was decided from: the
//!   service's own refusals state the status it observed (`DisassociateFeed` on a feed
//!   that holds no resource) and how many records held the request back
//!   (`DeleteDictionary` on a referenced dictionary), so those messages are BUILT from
//!   the store and move with it — the status and the count are the information the
//!   refusal exists to give;
//! * a refusal decided from a RELATION between two members (`endDate` before
//!   `startDate`) likewise carries the rule's invariant sentence, naming the members
//!   rather than the dates they carried;
//! * a refusal decided from ONE value the caller supplied — an identifier that resolved
//!   to nothing — is BUILT FROM THE REQUEST and names that identifier (`GetFixture` on
//!   a `fixtureId` the data source does not have), as a duplicated question name is
//!   (`CreateQuestionSet` and `UpdateQuestionSet` on a name used twice);
//! * and a refusal of a rule about the request AS A WHOLE (a question set with no
//!   question, a passthrough function whose request expression reads frames, a publish
//!   whose stated hash DRAFT has moved on from) carries that rule's whole sentence and
//!   nothing of the request or the store.
//!
//! Every case below is a TABLE: the rows differ along what the rule generalises over
//! (the resource names, the feed's status, how many outputs are held and added, how many
//! feeds reference a dictionary, the dates and the distance between them, the form and
//! length of the identifier), so an implementation that rebuilt a message from the
//! request, or that fixed a message the service derives from state, would answer rows
//! that differ where the rule says they must not — or answer rows alike where it says
//! they must differ.

use crate::harness::{call, create_function, function_output_config, output_config, poll_until, router};
use serde_json::{json, Value};
use service_com_amazonaws_elementalinference_elementalinference::state::{
    feed_not_associated_message, FeedStatus, END_DATE_BEFORE_START_DATE_MESSAGE,
    FEED_ALREADY_ASSOCIATED_MESSAGE, FEED_BEING_DELETED_MESSAGE, FEED_NOT_ASSOCIABLE_MESSAGE,
    MAX_OUTPUTS_PER_FEED, WRONG_ASSOCIATED_RESOURCE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// One output named `name`, in the smallest config the model admits.
fn output(name: &str) -> Value {
    json!({"name": name, "outputConfig": output_config("cropping"), "status": "ENABLED"})
}

/// `count` distinct outputs, each named `<prefix><n>`.
fn outputs(prefix: &str, count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|n| output(&format!("{prefix}{n}")))
            .collect(),
    )
}

/// Create a feed carrying `count` outputs; a created feed is settled and `AVAILABLE`.
async fn create_feed(router: &MultiServiceRouter, name: &str, count: usize) -> String {
    let (status, created) = call(
        router,
        "POST",
        "/v1/feed",
        Some(json!({"name": name, "outputs": outputs("held", count)})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {name:?}: CreateFeed answers 202, got {status} with {created}"
    );
    created["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: CreateFeed returns an id, got {created}"))
        .to_string()
}

/// Create a feed carrying `count` outputs and assert it is `AVAILABLE` — the status from
/// which a never-associated feed takes an association, and the one a create leaves it in.
async fn available_feed(router: &MultiServiceRouter, name: &str, count: usize) -> String {
    let id = create_feed(router, name, count).await;
    let (status, feed) = call(router, "GET", &format!("/v1/feed/{id}"), None).await;
    assert_eq!(
        (status, &feed["status"]),
        (200, &json!("AVAILABLE")),
        "case {name:?}: a created feed is AVAILABLE without any wait, got {feed}"
    );
    id
}

/// `POST /v1/feed/{id}/associate`.
async fn associate(
    router: &MultiServiceRouter,
    id: &str,
    resource: &str,
    outputs: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/v1/feed/{id}/associate"),
        Some(json!({"associatedResourceName": resource, "outputs": outputs})),
    )
    .await
}

/// `POST /v1/feed/{id}/disassociate`.
async fn disassociate(router: &MultiServiceRouter, id: &str, resource: &str) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/v1/feed/{id}/disassociate"),
        Some(json!({"associatedResourceName": resource})),
    )
    .await
}

/// The first half of `name`, cut on a character boundary — a prefix of a name is one of
/// the ways a rejected `associatedResourceName` can differ from the associated one.
fn first_half(name: &str) -> String {
    name.chars().take(name.chars().count() / 2).collect()
}

/// The `message` of a refusal, after asserting its HTTP status and error code.
fn refusal(label: &str, answered: (u16, Value), expected_status: u16, expected_type: &str) -> String {
    let (status, body) = answered;
    assert_eq!(
        status, expected_status,
        "case {label:?}: expected HTTP {expected_status}, got {status} with {body}"
    );
    assert_eq!(
        body["__type"],
        json!(expected_type),
        "case {label:?}: expected {expected_type}, got {body}"
    );
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {label:?}: the refusal carries a message, got {body}"))
        .to_string()
}

/// Resource names that differ along everything `AssociatedResourceName` admits (its
/// `@pattern` is `^[\w \-\.',@:;/]*$` and its `@length` is 1..2048): the ASCII form the
/// recording used, spaces and punctuation, a long name, and a non-ASCII word character.
/// None of them is a substring of any invariant sentence this suite asserts, so a
/// message that leaked one would be caught.
fn resource_names() -> Vec<(&'static str, String)> {
    vec![
        ("the recorded form", "err-source-01".to_string()),
        ("spaces and punctuation", "Match Day 3 - West.Stand".to_string()),
        ("path-like, with a colon", "media:live/west-stand".to_string()),
        ("a long name", format!("source-{}", "x".repeat(300))),
        ("non-ASCII word characters", "quelle-vidéo-source".to_string()),
    ]
}

/// "You can associate only one resource with each feed": the refusal is decided from the
/// association the feed already holds, so every row answers ONE invariant sentence that
/// reports neither the resource holding the feed nor the feed's status.
#[tokio::test]
async fn associate_on_an_already_claimed_feed_answers_one_invariant_sentence() {
    let router = router();
    let mut seen: Vec<String> = Vec::new();

    for (label, holder) in resource_names() {
        let id = available_feed(&router, "claimed-feed", 1).await;
        let (status, claimed) = associate(&router, &id, &holder, json!([output("assoc1")])).await;
        assert_eq!(
            status, 200,
            "case {label:?}: the first claim is accepted, got {status} with {claimed}"
        );

        // A second, different resource — differing from the holder in every row.
        let other = format!("{holder}-other");
        let message = refusal(
            label,
            associate(&router, &id, &other, json!([output("subs1")])).await,
            400,
            "ValidationException",
        );
        assert_eq!(
            message, FEED_ALREADY_ASSOCIATED_MESSAGE,
            "case {label:?}: expected the invariant sentence \
             {FEED_ALREADY_ASSOCIATED_MESSAGE:?}, got {message:?}"
        );
        assert!(
            !message.contains(holder.as_str()),
            "case {label:?}: the refusal must not report the resource that holds the feed \
             ({holder:?}), got {message:?}"
        );
        assert!(
            !message.contains("ACTIVE"),
            "case {label:?}: the refusal must not report the feed's internal status, got \
             {message:?}"
        );
        seen.push(message);
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every row, got {seen:?}"
    );
}

/// From a status that admits no association at all, the refusal is likewise decided from
/// the stored feed — one invariant sentence, with no status in it.
#[tokio::test]
async fn associate_from_a_non_associable_status_answers_one_invariant_sentence() {
    let router = router();
    let mut seen: Vec<String> = Vec::new();

    // One row per non-associable status this service produces (`FeedStatus`: DELETING,
    // UPDATING, ARCHIVED; AVAILABLE and ACTIVE are the associable ones, and CREATING is
    // never reported, because a created feed is AVAILABLE at once).
    for status_under_test in ["DELETING", "UPDATING", "ARCHIVED"] {
        let id = match status_under_test {
            "DELETING" => {
                let id = available_feed(&router, "deleting-feed", 1).await;
                let (status, body) = call(&router, "DELETE", &format!("/v1/feed/{id}"), None).await;
                assert_eq!(
                    status, 202,
                    "case {status_under_test:?}: DeleteFeed answers 202, got {body}"
                );
                id
            }
            "UPDATING" => {
                let id = available_feed(&router, "updating-feed", 1).await;
                let (status, body) = call(
                    &router,
                    "PUT",
                    &format!("/v1/feed/{id}"),
                    Some(json!({"name": "updating-feed", "outputs": outputs("held", 1)})),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {status_under_test:?}: UpdateFeed answers 200, got {body}"
                );
                id
            }
            "ARCHIVED" => {
                let id = available_feed(&router, "archived-feed", 1).await;
                let (status, body) = associate(&router, &id, "released-media", json!([output("assoc1")])).await;
                assert_eq!(
                    status, 200,
                    "case {status_under_test:?}: the claim is accepted, got {body}"
                );
                let (status, body) = disassociate(&router, &id, "released-media").await;
                assert_eq!(
                    status, 200,
                    "case {status_under_test:?}: the release is accepted, got {body}"
                );
                id
            }
            other => panic!("no such status row: {other}"),
        };

        let message = refusal(
            status_under_test,
            associate(&router, &id, "would-be-media", json!([output("assoc1")])).await,
            400,
            "ValidationException",
        );
        assert_eq!(
            message, FEED_NOT_ASSOCIABLE_MESSAGE,
            "case {status_under_test:?}: expected the invariant sentence \
             {FEED_NOT_ASSOCIABLE_MESSAGE:?}, got {message:?}"
        );
        assert!(
            !message.contains(status_under_test),
            "case {status_under_test:?}: the refusal must not report the feed's internal \
             status, got {message:?}"
        );
        seen.push(message);
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every status, got {seen:?}"
    );
}

/// `DisassociateFeed` under a name that is not the associated resource's: decided from
/// the stored association, so one invariant sentence that reports neither the name the
/// request carried nor the one the feed really holds.
#[tokio::test]
async fn disassociate_under_the_wrong_name_answers_one_invariant_sentence() {
    let router = router();
    let mut seen: Vec<String> = Vec::new();

    for (label, holder) in resource_names() {
        let id = available_feed(&router, "released-feed", 1).await;
        let (status, claimed) = associate(&router, &id, &holder, json!([output("assoc1")])).await;
        assert_eq!(
            status, 200,
            "case {label:?}: the claim is accepted, got {status} with {claimed}"
        );

        // The rows differ in how the rejected name differs from the holder's: a plain
        // other name, a case variation, and a prefix of the holder's.
        for (how, other) in [
            ("a plain other name", "does-not-match".to_string()),
            ("the holder in upper case", holder.to_uppercase()),
            ("a prefix of the holder", first_half(&holder)),
        ] {
            if other == holder {
                continue;
            }
            let label = format!("{label}, {how}");
            let message = refusal(
                &label,
                disassociate(&router, &id, &other).await,
                400,
                "ValidationException",
            );
            assert_eq!(
                message, WRONG_ASSOCIATED_RESOURCE_MESSAGE,
                "case {label:?}: expected the invariant sentence \
                 {WRONG_ASSOCIATED_RESOURCE_MESSAGE:?}, got {message:?}"
            );
            assert!(
                !message.contains(holder.as_str()),
                "case {label:?}: the refusal must not report the resource that holds the \
                 feed ({holder:?}), got {message:?}"
            );
            assert!(
                !message.contains(other.as_str()),
                "case {label:?}: the refusal must not echo the rejected name ({other:?}), \
                 got {message:?}"
            );
            seen.push(message);
        }
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every row, got {seen:?}"
    );
}

/// `DisassociateFeed` on a feed that holds no resource at all: the refusal REPORTS the
/// status it was decided from, so each status answers its own sentence — one a client
/// can read that status out of.
#[tokio::test]
async fn disassociate_with_nothing_to_release_reports_the_status_it_was_decided_from() {
    let router = router();
    let mut seen: Vec<String> = Vec::new();

    // One row per status that holds no resource: a created feed, one whose deletion has
    // been accepted, and one already released.
    for (status_under_test, status) in [
        ("AVAILABLE", FeedStatus::Available),
        ("DELETING", FeedStatus::Deleting),
        ("ARCHIVED", FeedStatus::Archived),
    ] {
        let id = match status_under_test {
            "AVAILABLE" => available_feed(&router, "never-associated", 1).await,
            "DELETING" => {
                let id = available_feed(&router, "never-associated", 1).await;
                let (code, body) = call(&router, "DELETE", &format!("/v1/feed/{id}"), None).await;
                assert_eq!(
                    code, 202,
                    "case {status_under_test:?}: DeleteFeed answers 202, got {body}"
                );
                id
            }
            "ARCHIVED" => {
                let id = available_feed(&router, "released-feed", 1).await;
                let (code, body) = associate(&router, &id, "released-media", json!([output("assoc1")])).await;
                assert_eq!(
                    code, 200,
                    "case {status_under_test:?}: the claim is accepted, got {body}"
                );
                let (code, body) = disassociate(&router, &id, "released-media").await;
                assert_eq!(
                    code, 200,
                    "case {status_under_test:?}: the release is accepted, got {body}"
                );
                id
            }
            other => panic!("no such status row: {other}"),
        };

        let message = refusal(
            status_under_test,
            disassociate(&router, &id, "never-associated-media").await,
            400,
            "ValidationException",
        );
        assert_eq!(
            message,
            feed_not_associated_message(status),
            "case {status_under_test:?}: expected the refusal built from the stored feed, \
             got {message:?}"
        );
        assert!(
            message.contains(status_under_test),
            "case {status_under_test:?}: the refusal reports the status it was decided \
             from, got {message:?}"
        );
        assert!(
            !message.contains("never-associated-media"),
            "case {status_under_test:?}: and it echoes no value the request carried, got \
             {message:?}"
        );
        seen.push(message);
    }

    seen.sort();
    seen.dedup();
    assert_eq!(
        seen.len(),
        3,
        "each status answers its own sentence, got {seen:?}"
    );
}

/// An append past the output quota states the BOUND, which is the rule — and not how
/// much of it the stored feed is already using.
#[tokio::test]
async fn an_append_past_the_output_quota_states_the_bound_and_no_stored_count() {
    let router = router();
    let mut seen: Vec<String> = Vec::new();

    // (held, added) rows that each exceed the bound by a different amount, from
    // different directions.
    for (held, added) in [
        (1, MAX_OUTPUTS_PER_FEED),
        (5, MAX_OUTPUTS_PER_FEED),
        (3, MAX_OUTPUTS_PER_FEED - 1),
        (MAX_OUTPUTS_PER_FEED, 1),
    ] {
        let label = format!("{held} held + {added} added");
        let id = available_feed(&router, "quota-feed", held).await;
        let message = refusal(
            &label,
            associate(&router, &id, "quota-media", outputs("added", added)).await,
            402,
            "ServiceQuotaExceededException",
        );
        assert!(
            message.contains(&MAX_OUTPUTS_PER_FEED.to_string()),
            "case {label:?}: the refusal states the bound ({MAX_OUTPUTS_PER_FEED}), got \
             {message:?}"
        );
        seen.push(message);
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the quota sentence does not depend on what the feed already holds, got {seen:?}"
    );
}

/// `UpdateFeed` on a feed whose deletion was already accepted: decided from the stored
/// feed, so one invariant sentence that names neither the feed nor its status.
#[tokio::test]
async fn update_on_a_feed_being_deleted_answers_one_invariant_sentence() {
    let router = router();

    for held in [1_usize, 3] {
        let label = format!("{held} outputs");
        let id = available_feed(&router, "deleting-feed", held).await;
        let (status, body) = call(&router, "DELETE", &format!("/v1/feed/{id}"), None).await;
        assert_eq!(status, 202, "case {label:?}: DeleteFeed answers 202, got {body}");

        let message = refusal(
            &label,
            call(
                &router,
                "PUT",
                &format!("/v1/feed/{id}"),
                Some(json!({"name": "renamed-feed", "outputs": outputs("held", held)})),
            )
            .await,
            409,
            "ConflictException",
        );
        assert_eq!(
            message, FEED_BEING_DELETED_MESSAGE,
            "case {label:?}: expected the invariant sentence {FEED_BEING_DELETED_MESSAGE:?}, \
             got {message:?}"
        );
        assert!(
            !message.contains(id.as_str()),
            "case {label:?}: the refusal must not echo the feed id {id:?}, got {message:?}"
        );
        assert!(
            !message.contains("DELETING"),
            "case {label:?}: the refusal must not report the feed's internal status, got \
             {message:?}"
        );
    }
}

/// `endDate` before `startDate` is a rule about the ORDER of the two members, so the
/// refusal names the members — the same sentence for every pair of dates, with neither
/// date in it.
#[tokio::test]
async fn an_inverted_window_answers_one_invariant_sentence_naming_the_members() {
    let router = router();
    let mut seen: Vec<String> = Vec::new();

    // Inverted windows differing in the distance between the two dates, and in whether
    // they cross a month, a year or a leap day.
    let inverted = [
        ("the recorded pair", "2024-01-10", "2024-01-01"),
        ("one day inverted", "2026-03-14", "2026-03-13"),
        ("across a month boundary", "2026-03-01", "2026-02-27"),
        ("across a year boundary", "2026-01-02", "2025-12-28"),
        ("across a leap day", "2024-03-01", "2024-02-29"),
        ("years apart", "2026-06-15", "2019-06-15"),
    ];

    // Two of the sports the model declares
    // (`smithy_query(query="shape",shape="DataSourceSport")`): the sentence is about the
    // two date members, so it must not vary with the sport either.
    for sport in ["basketball", "american-football"] {
        for (how, start, end) in inverted {
            let label = format!("{how} ({sport})");
            let message = refusal(
                &label,
                call(
                    &router,
                    "POST",
                    "/v1/fixtures",
                    Some(json!({"sport": sport, "startDate": start, "endDate": end})),
                )
                .await,
                400,
                "ValidationException",
            );
            assert_eq!(
                message, END_DATE_BEFORE_START_DATE_MESSAGE,
                "case {label:?}: expected the invariant sentence \
                 {END_DATE_BEFORE_START_DATE_MESSAGE:?}, got {message:?}"
            );
            assert!(
                !message.contains(start) && !message.contains(end),
                "case {label:?}: the refusal must not quote the dates ({start}, {end}), got \
                 {message:?}"
            );
            seen.push(message);
        }
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every inverted window, got {seen:?}"
    );
}

/// `GetFixture` on a `fixtureId` the data source does not have: the rule is about the ONE
/// value the caller supplied, so the message is built from the request and NAMES that
/// identifier — a different one for a different id.
#[tokio::test]
async fn get_fixture_names_the_fixture_id_it_could_not_find() {
    let router = router();

    // Ids no fixture has, each within `FixtureId`'s modelled `@length` of 1..128 so the
    // handler is what refuses them, differing in form and length: the recorded probe, a
    // near miss on the catalog's own id form, a day that is not a date, a sport the
    // model does not declare, text with no structure, and the modelled maximum length.
    let unknown_ids: Vec<String> = vec![
        "nonexistent-fixture-probe-000".to_string(),
        "basketball-20260314-99".to_string(),
        "basketball-20260230-01".to_string(),
        "cricket-20260314-01".to_string(),
        "nonsense".to_string(),
        "0".to_string(),
        "a".repeat(128),
    ];

    let mut messages: Vec<String> = Vec::new();
    for id in &unknown_ids {
        let message = refusal(
            id,
            call(&router, "GET", &format!("/v1/fixtures/{id}"), None).await,
            400,
            "ValidationException",
        );
        assert!(
            message.contains(id.as_str()),
            "case {id:?}: the refusal names the fixtureId it could not find, got {message:?}"
        );
        assert!(
            message.contains("fixtureId"),
            "case {id:?}: the refusal names the member at fault, got {message:?}"
        );
        messages.push(message);
    }

    // Built from the request, so no two ids earn the same sentence.
    let mut distinct = messages.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        messages.len(),
        "each id earns its own message, got {messages:?}"
    );
}

/// The sentence a question set with no question in any list is refused with. Entirely
/// fixed: the rule it states ("You must specify at least one question") mentions no value
/// the request carried.
const EMPTY_QUESTION_SET: &str = "A question set must have at least one question.";

/// The sentence a publish whose stated hash is no longer DRAFT's is refused with. It
/// states that DRAFT moved on and what to do about it, and carries NO hash: the hash is
/// server-side state, not information the refusal is about.
const STALE_PUBLISH_PRECONDITION: &str =
    "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. \
     Get the question set and try again.";

/// The sentence a passthrough function's request expression that reads frames is refused
/// with: the rule, its reason and its remedy, with no part of the expression in it.
const PASSTHROUGH_FRAMES: &str =
    "A passthrough function invokes no model, so its request expression can't reference \
     media.frames. Remove it, or use a Bedrock target.";

/// One `yesNo` question named `name` (`YesNoQuestion` requires `name` and `question`).
fn yes_no(name: &str) -> Value {
    json!({"name": name, "question": "Is this live action?"})
}

/// One `yesNoPerOption` question named `name`; its `options` list admits 1 to 50 entries
/// (`smithy_query(query="shape",shape="YesNoPerOptionQuestion")`).
fn yes_no_per_option(name: &str) -> Value {
    json!({
        "name": name,
        "question": "Is this overlay visible?",
        "options": [{"name": "scoreboard", "text": "Scoreboard"}]
    })
}

/// One `chooseOne` question named `name`; its `options` list admits 2 to 26 entries
/// (`smithy_query(query="shape",shape="ChooseOneQuestion")`).
fn choose_one(name: &str) -> Value {
    json!({
        "name": name,
        "question": "What kind of shot is this?",
        "options": [{"name": "wide", "text": "Wide"}, {"name": "close", "text": "Close"}]
    })
}

/// The three question lists with `name` placed in each list `placement` names — once per
/// mention, so a list named twice carries the name twice.
fn content_with(name: &str, placement: &[&str]) -> Value {
    let mut lists: Vec<(&str, Vec<Value>)> = vec![
        ("yesNo", Vec::new()),
        ("yesNoPerOption", Vec::new()),
        ("chooseOne", Vec::new()),
    ];
    for list in placement {
        let question = match *list {
            "yesNo" => yes_no(name),
            "yesNoPerOption" => yes_no_per_option(name),
            "chooseOne" => choose_one(name),
            other => panic!("no such question list: {other}"),
        };
        lists
            .iter_mut()
            .find(|(declared, _)| declared == list)
            .unwrap_or_else(|| panic!("no such question list: {list}"))
            .1
            .push(question);
    }
    Value::Object(
        lists
            .into_iter()
            .filter(|(_, questions)| !questions.is_empty())
            .map(|(declared, questions)| (declared.to_string(), Value::Array(questions)))
            .collect(),
    )
}

/// `body` with the question set's `name` member added — what `CreateQuestionSet`
/// requires on top of the questions.
fn named(name: &str, body: &Value) -> Value {
    let mut created = body.clone();
    created
        .as_object_mut()
        .expect("a question set body is an object")
        .insert("name".to_string(), json!(name));
    created
}

/// Create one question set holding a single `yesNo` question and return its id — the
/// record an update row patches.
async fn question_set_holding_one_question(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        "/v1/question-set",
        Some(named(name, &content_with("held_question", &["yesNo"]))),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateQuestionSet answers 200, got {status} with {created}"
    );
    created["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a created question set carries an id, got {created}"))
        .to_string()
}

/// A question name used twice is a rule about THAT name, so the refusal states the
/// duplicated name the request carried and nothing else of the request — the same
/// sentence from `CreateQuestionSet` and from `UpdateQuestionSet`, which is held to the
/// same content rules.
#[tokio::test]
async fn a_duplicated_question_name_states_the_name_it_was_used_twice() {
    let router = router();

    // The rows differ along which lists the name collides across (every pair of the three
    // types, one list against itself, all three at once) and along the form of the name
    // itself (`QuestionName`'s pattern is `^[A-Za-z_][A-Za-z0-9_]{0,63}$`, so the rows
    // span the shortest name, a leading underscore, mixed case with digits and the
    // modelled maximum length).
    let longest = format!("q{}", "x".repeat(63));
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "yesNo and chooseOne",
            "closing_titles".to_string(),
            vec!["yesNo", "chooseOne"],
        ),
        (
            "yesNo and yesNoPerOption",
            "Crowd_Shot_2".to_string(),
            vec!["yesNo", "yesNoPerOption"],
        ),
        (
            "yesNoPerOption and chooseOne",
            "_scene_mood".to_string(),
            vec!["yesNoPerOption", "chooseOne"],
        ),
        ("yesNo twice over", "a".to_string(), vec!["yesNo", "yesNo"]),
        (
            "all three types at once",
            "shot".to_string(),
            vec!["yesNo", "yesNoPerOption", "chooseOne"],
        ),
        (
            "the longest name a question may carry",
            longest,
            vec!["chooseOne", "chooseOne"],
        ),
    ];

    let mut messages: Vec<String> = Vec::new();
    for (index, (label, name, placement)) in rows.iter().enumerate() {
        let expected = format!(
            "Question name {name} is used more than once. Question names must be unique within \
             a question set."
        );
        let content = content_with(name, placement);

        let created = refusal(
            label,
            call(
                &router,
                "POST",
                "/v1/question-set",
                Some(named(&format!("qsdup{index}"), &content)),
            )
            .await,
            400,
            "ValidationException",
        );
        assert_eq!(
            created, expected,
            "case {label:?}: CreateQuestionSet states the duplicated name, expected \
             {expected:?}, got {created:?}"
        );

        let id = question_set_holding_one_question(&router, &format!("qsdupup{index}")).await;
        let patched = refusal(
            label,
            call(
                &router,
                "PATCH",
                &format!("/v1/question-set/{id}"),
                Some(content.clone()),
            )
            .await,
            400,
            "ValidationException",
        );
        assert_eq!(
            patched, expected,
            "case {label:?}: UpdateQuestionSet is held to the same rule and words it the same \
             way, expected {expected:?}, got {patched:?}"
        );
        messages.push(created);
    }

    // Built from the request's duplicated name, so two different names earn two
    // different sentences.
    let mut distinct = messages.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        messages.len(),
        "each duplicated name earns its own sentence, got {messages:?}"
    );
}

/// A version with no question at all breaks a rule about the content as a whole, so the
/// refusal is ONE sentence with nothing of the request in it — however the request
/// managed to carry no question.
#[tokio::test]
async fn a_question_set_with_no_questions_answers_one_invariant_sentence() {
    let router = router();

    // The rows differ along HOW the request arrives with no question: every list omitted,
    // every list supplied and empty, and each mixture of the two.
    let rows: Vec<(&str, Value)> = vec![
        ("every list omitted", json!({})),
        (
            "every list supplied and empty",
            json!({"yesNo": [], "yesNoPerOption": [], "chooseOne": []}),
        ),
        ("one empty list, two omitted", json!({"yesNo": []})),
        (
            "two empty lists, one omitted",
            json!({"yesNoPerOption": [], "chooseOne": []}),
        ),
    ];

    let mut seen: Vec<String> = Vec::new();
    for (index, (label, content)) in rows.iter().enumerate() {
        let message = refusal(
            label,
            call(
                &router,
                "POST",
                "/v1/question-set",
                Some(named(&format!("qsempty{index}"), content)),
            )
            .await,
            400,
            "ValidationException",
        );
        assert_eq!(
            message, EMPTY_QUESTION_SET,
            "case {label:?}: expected the invariant sentence {EMPTY_QUESTION_SET:?}, got \
             {message:?}"
        );
        seen.push(message);
    }

    // An update that empties the one list DRAFT holds is judged on the same outcome, so
    // it answers the same sentence.
    let id = question_set_holding_one_question(&router, "qsemptied").await;
    let message = refusal(
        "an update that empties DRAFT",
        call(
            &router,
            "PATCH",
            &format!("/v1/question-set/{id}"),
            Some(json!({"yesNo": []})),
        )
        .await,
        400,
        "ValidationException",
    );
    assert_eq!(
        message, EMPTY_QUESTION_SET,
        "case \"an update that empties DRAFT\": expected the invariant sentence \
         {EMPTY_QUESTION_SET:?}, got {message:?}"
    );
    seen.push(message);

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every row, got {seen:?}"
    );
}

/// `CreateQuestionSetVersion` with a `sha256` DRAFT has moved on from: the refusal states
/// that DRAFT changed, and states NO hash — neither the one the request carried nor the
/// one DRAFT now has.
#[tokio::test]
async fn a_stale_publish_precondition_answers_one_sentence_carrying_no_hash() {
    let router = router();

    // The rows differ along WHAT moved DRAFT on since the caller read its hash: the
    // questions, the name, both at once, and two updates in a row (the hash covers the
    // name and the questions alike).
    let rows: Vec<(&str, Vec<Value>)> = vec![
        (
            "the questions changed",
            vec![json!({"yesNo": [yes_no("is_replay")]})],
        ),
        ("the name changed", vec![json!({"name": "qsrenamed"})]),
        (
            "the name and the questions changed",
            vec![json!({"name": "qsboth", "chooseOne": [choose_one("shot_type")]})],
        ),
        (
            "two updates in a row",
            vec![
                json!({"yesNo": [yes_no("is_replay")]}),
                json!({"yesNoPerOption": [yes_no_per_option("overlay")]}),
            ],
        ),
    ];

    let mut seen: Vec<String> = Vec::new();
    for (index, (label, patches)) in rows.iter().enumerate() {
        let (status, created) = call(
            &router,
            "POST",
            "/v1/question-set",
            Some(named(
                &format!("qsstale{index}"),
                &content_with("is_live", &["yesNo"]),
            )),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateQuestionSet answers 200, got {status} with {created}"
        );
        let id = created["id"].as_str().unwrap_or_default().to_string();
        let stale = created["sha256"].as_str().unwrap_or_default().to_string();

        let mut current = stale.clone();
        for patch in patches {
            let (status, patched) = call(
                &router,
                "PATCH",
                &format!("/v1/question-set/{id}"),
                Some(patch.clone()),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: the update is accepted, got {status} with {patched}"
            );
            current = patched["sha256"].as_str().unwrap_or_default().to_string();
        }
        assert_ne!(
            current, stale,
            "case {label:?}: the update moved DRAFT's hash on, got {current:?}"
        );

        let message = refusal(
            label,
            call(
                &router,
                "POST",
                &format!("/v1/question-set/{id}/versions"),
                Some(json!({"sha256": stale})),
            )
            .await,
            409,
            "ConflictException",
        );
        assert_eq!(
            message, STALE_PUBLISH_PRECONDITION,
            "case {label:?}: expected the invariant sentence {STALE_PUBLISH_PRECONDITION:?}, \
             got {message:?}"
        );
        assert!(
            !message.contains(stale.as_str()) && !message.contains(current.as_str()),
            "case {label:?}: the refusal states no hash, got {message:?}"
        );
        seen.push(message);
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every row, got {seen:?}"
    );
}

/// One feed named `name` carrying a single output, at `status`, whose function config
/// names `function_arn`.
async fn feed_referencing(
    router: &MultiServiceRouter,
    name: &str,
    function_arn: &str,
    status: &str,
) -> String {
    let (code, created) = call(
        router,
        "POST",
        "/v1/feed",
        Some(json!({
            "name": name,
            "outputs": [{
                "name": "fn1",
                "outputConfig": function_output_config(function_arn),
                "status": status
            }]
        })),
    )
    .await;
    assert_eq!(
        code, 202,
        "case {name:?}: CreateFeed answers 202, got {code} with {created}"
    );
    created["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a created feed carries an id, got {created}"))
        .to_string()
}

/// `DeleteFunction` while feeds reference the function: the refusal REPORTS how many
/// feeds hold it back — the count `GetFunction` lists in `references` — and carries the
/// whole rule, including that a disabled output references the function too.
#[tokio::test]
async fn delete_function_states_how_many_feeds_hold_it_back() {
    let router = router();

    // The rows differ along how many feeds reference the function and along the STATUS of
    // the output that references it: "A disabled function output still references the
    // function" (`DeleteFunction`), so a DISABLED output counts exactly as an ENABLED one
    // does.
    let rows: [(&str, usize, &str); 4] = [
        ("one enabled output", 1, "ENABLED"),
        ("one disabled output", 1, "DISABLED"),
        ("two feeds", 2, "ENABLED"),
        ("three disabled outputs", 3, "DISABLED"),
    ];

    for (index, (label, feeds, output_status)) in rows.iter().enumerate() {
        let (function_id, function_arn) =
            create_function(&router, &format!("heldfunction{index}")).await;
        for feed in 0..*feeds {
            feed_referencing(
                &router,
                &format!("fnfeed{index}x{feed}"),
                &function_arn,
                output_status,
            )
            .await;
        }

        // Read the function back once the clock has settled its creation: the references
        // the refusal is decided from are the ones the read reports.
        let function = poll_until(
            &router,
            &format!("/v1/function/{function_id}"),
            label,
            |status, function| status == 200 && function["status"] != json!("CREATING"),
        )
        .await
        .1;
        assert_eq!(
            (
                function["status"].clone(),
                function["references"].as_array().map(Vec::len)
            ),
            (json!("REFERENCED"), Some(*feeds)),
            "case {label:?}: the function reports the feeds that reference it, got {function}"
        );

        let expected = format!(
            "Cannot delete function because it is referenced by {feeds} feed(s). Remove the \
             function output from those feeds, or delete the feeds, then try again. A disabled \
             output still references the function. GetFunction lists the feeds in references."
        );
        let message = refusal(
            label,
            call(&router, "DELETE", &format!("/v1/function/{function_id}"), None).await,
            409,
            "ConflictException",
        );
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(function_id.as_str()),
            "case {label:?}: the refusal names no resource, got {message:?}"
        );
    }
}

/// A passthrough target with a request expression that reads frames: the refusal carries
/// the rule, its reason and its remedy, the same sentence from `CreateFunction` and from
/// `UpdateFunction`, and quotes no part of the expression.
#[tokio::test]
async fn a_passthrough_expression_reading_frames_answers_one_invariant_sentence() {
    let router = router();

    // The rows differ along the FORM of the reference to `media.frames`: a bare read, a
    // function over the list, an indexed element, a read beside another media path, and
    // one spelled with spaces around the `.` (insignificant in the expression language).
    let expressions: [(&str, &str); 5] = [
        ("a bare reference", "{\"frames\": media.frames}"),
        ("a function over frames", "{\"images\": $count(media.frames)}"),
        ("an indexed frame", "{\"first\": media.frames[0]}"),
        (
            "frames beside a clip reference",
            "{\"f\": media.frames, \"c\": media.clip}",
        ),
        ("a spaced path", "{\"n\": $count(media . frames)}"),
    ];

    let mut seen: Vec<String> = Vec::new();
    for (index, (label, expression)) in expressions.iter().enumerate() {
        let created = refusal(
            label,
            call(
                &router,
                "POST",
                "/v1/function",
                Some(json!({
                    "name": format!("framesfn{index}"),
                    "target": {"passthrough": {}},
                    "requestExpression": expression
                })),
            )
            .await,
            400,
            "ValidationException",
        );
        assert_eq!(
            created, PASSTHROUGH_FRAMES,
            "case {label:?}: CreateFunction expects the invariant sentence \
             {PASSTHROUGH_FRAMES:?}, got {created:?}"
        );

        // The same expression, reached by an UPDATE of a passthrough function that read
        // no frames: the rule is about the outcome, so it answers the same sentence.
        let (function_id, _arn) = create_function(&router, &format!("patchedfn{index}")).await;
        let patched = refusal(
            label,
            call(
                &router,
                "PATCH",
                &format!("/v1/function/{function_id}"),
                Some(json!({"requestExpression": expression})),
            )
            .await,
            400,
            "ValidationException",
        );
        assert_eq!(
            patched, PASSTHROUGH_FRAMES,
            "case {label:?}: UpdateFunction expects the invariant sentence \
             {PASSTHROUGH_FRAMES:?}, got {patched:?}"
        );
        assert!(
            !patched.contains("$count") && !patched.contains('{'),
            "case {label:?}: the refusal quotes no part of the expression, got {patched:?}"
        );
        seen.push(patched);
    }

    seen.dedup();
    assert_eq!(
        seen.len(),
        1,
        "the sentence is invariant across every form of the reference, got {seen:?}"
    );
}
