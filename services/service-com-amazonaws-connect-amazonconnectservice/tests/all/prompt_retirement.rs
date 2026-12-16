// SPDX-License-Identifier: CC0-1.0

//! What `DeletePrompt` leaves behind, and the words the prompt plane refuses and reports
//! with — driven over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * a delete is OBSERVABLE: a prompt it removed is gone from every path that reads prompts
//!   — the read of the record, the listing, the download address and a second delete — and
//!   the name it held is free for another create;
//! * which words a missing prompt is refused in follows what the instance knows of the
//!   identifier: one it held until a delete retired it NAMES that prompt (`Prompt not found:
//!   <PromptId>`), and one it never held is the service's fixed sentence (`Resource not
//!   found`), which quotes nothing the request carried — a reading that is the ADDRESSED
//!   instance's, so another instance of the account, which never held that prompt, states the
//!   fixed sentence for the very same identifier;
//! * a prompt `Name` the instance already holds is the modelled 409 carrying `A prompt with
//!   name: <Name> already exists in Amazon Connect`, with the name as the request spelled it;
//! * the `LastModifiedTime` of a prompt and of its summary is of the form the API expresses —
//!   epoch seconds carrying at most the millisecond — and the two reads agree on it.
//!
//! Nothing is mounted beside Connect here: a prompt's audio location is then one no object
//! store was asked about, which this service creates the prompt for (see
//! `prompt_lifecycle::a_location_nothing_answered_about_is_not_refused`), so these suites'
//! subject is the record's lifecycle rather than its audio.

use serde_json::{json, Value};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The sentence a prompt an earlier delete retired is reported missing in, written out here
/// rather than read off the implementation so the suite pins the text itself.
fn prompt_not_found(prompt_id: &str) -> String {
    format!("Prompt not found: {prompt_id}")
}

/// The sentence a prompt `Name` already taken inside the instance is refused in, on the same
/// terms.
fn duplicate_prompt_name(name: &str) -> String {
    format!("A prompt with name: {name} already exists in Amazon Connect")
}

/// The `Message` member of an answered error — the member name the model gives it.
fn message_of(answer: &Answer) -> String {
    answer.body["Message"]
        .as_str()
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// A `CreatePrompt` body: the name, and an audio location of the `s3://` form the member's
/// published pattern admits.
fn prompt_body(name: &str, key: &str) -> Value {
    json!({ "Name": name, "S3Uri": format!("s3://connect-prompt-audio/{key}") })
}

/// Create a prompt that must be minted, handing back its `PromptId`.
async fn created_prompt(connect: &Connect, instance_id: &str, name: &str, key: &str) -> String {
    let created = connect
        .create_prompt(instance_id, prompt_body(name, key))
        .await;
    assert_eq!(
        created.status,
        200,
        "creating the prompt {name:?}: expected HTTP 200, got {} {}",
        created.status,
        created.body
    );
    created.body["PromptId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create answers a PromptId, got {}", created.body))
        .to_string()
}

/// `DescribePrompt`: `GET /prompts/{InstanceId}/{PromptId}`.
async fn read_prompt(connect: &Connect, instance_id: &str, prompt_id: &str) -> Answer {
    connect
        .send_answer("GET", &format!("/prompts/{instance_id}/{prompt_id}"), None)
        .await
}

/// `DeletePrompt`: `DELETE /prompts/{InstanceId}/{PromptId}`.
async fn drop_prompt(connect: &Connect, instance_id: &str, prompt_id: &str) -> Answer {
    connect
        .send_answer("DELETE", &format!("/prompts/{instance_id}/{prompt_id}"), None)
        .await
}

/// `ListPrompts`: `GET /prompts-summary/{InstanceId}`, as the identifiers it summarises.
async fn listed_prompt_ids(connect: &Connect, instance_id: &str) -> Vec<String> {
    let listed = connect
        .send_answer("GET", &format!("/prompts-summary/{instance_id}"), None)
        .await;
    assert_eq!(
        listed.status,
        200,
        "ListPrompts: expected HTTP 200, got {} {}",
        listed.status,
        listed.body
    );
    listed.body["PromptSummaryList"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .map(|summary| summary["Id"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `answer` is this service's modelled 404 carrying `message`.
fn assert_not_found(case: &str, answer: &Answer, message: &str) {
    let actual = message_of(answer);
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code, "ResourceNotFoundException",
        "case {case:?}: expected error code \"ResourceNotFoundException\", got {:?} {}",
        answer.error_code, answer.body
    );
    assert_eq!(
        actual, message,
        "case {case:?}: expected message {message:?}, got {actual:?}"
    );
}

/// RULE: a prompt a delete removed is gone from every path that reads prompts, and a prompt
/// identifier the instance held until that delete retired it is reported missing by NAMING
/// the prompt, while one it never held takes the service's fixed not-found sentence.
///
/// The rows differ along what the rule generalises over: which prompt of the instance is
/// dropped (the first, one in the middle, the last, the only one left), so the rule is not
/// keyed to a store holding exactly one record.
#[tokio::test]
async fn a_deleted_prompt_is_gone_from_every_read_and_is_reported_by_name() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("prompt-retirement"))
        .await;

    // Every prompt of the instance, in creation order; each row below drops one of them.
    let names = ["opening", "hold-music", "closing", "after-hours"];
    let mut live: Vec<(String, String)> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let id = created_prompt(
            &connect,
            &instance_id,
            name,
            &format!("audio/{index}-{name}.wav"),
        )
        .await;
        live.push(((*name).to_string(), id));
    }

    // Which of the prompts the instance still holds a row drops: the first, one in the
    // middle, or the last of them.
    #[derive(Debug, Clone, Copy)]
    enum Dropped {
        First,
        Middle,
        Last,
    }

    impl Dropped {
        /// The position this row drops, among `held` prompts.
        fn position(self, held: usize) -> usize {
            match self {
                Self::First => 0,
                Self::Middle => held / 2,
                Self::Last => held - 1,
            }
        }
    }

    let rows: [(&str, Dropped); 3] = [
        ("the first prompt the instance holds", Dropped::First),
        (
            "a prompt in the middle of the instance's prompts",
            Dropped::Middle,
        ),
        ("the last prompt the instance holds", Dropped::Last),
    ];
    for (case, dropped_row) in rows {
        let (name, prompt_id) = live.remove(dropped_row.position(live.len()));

        let dropped = drop_prompt(&connect, &instance_id, &prompt_id).await;
        assert_eq!(
            dropped.status, 200,
            "case {case:?}: the delete is served, got {} {}",
            dropped.status, dropped.body
        );

        // Every path that reads prompts answers the retired identifier alike, and names it.
        let expected = prompt_not_found(&prompt_id);
        assert_not_found(
            &format!("{case}: DescribePrompt after the delete"),
            &read_prompt(&connect, &instance_id, &prompt_id).await,
            &expected,
        );
        assert_not_found(
            &format!("{case}: a second DeletePrompt"),
            &drop_prompt(&connect, &instance_id, &prompt_id).await,
            &expected,
        );
        assert_not_found(
            &format!("{case}: GetPromptFile after the delete"),
            &connect.get_prompt_file(&instance_id, &prompt_id).await,
            &expected,
        );

        // The listing projects the live prompts only.
        let listed = listed_prompt_ids(&connect, &instance_id).await;
        let mut still_live: Vec<String> = live.iter().map(|(_, id)| id.clone()).collect();
        still_live.sort();
        let mut answered = listed.clone();
        answered.sort();
        assert_eq!(
            answered, still_live,
            "case {case:?}: ListPrompts projects the live prompts only, got {listed:?}"
        );
        assert!(
            !listed.contains(&prompt_id),
            "case {case:?}: the deleted prompt {prompt_id} is still listed, got {listed:?}"
        );

        // The name the record held is free again: a create takes it, under a NEW identifier.
        let recreated = created_prompt(&connect, &instance_id, &name, "audio/again.wav").await;
        assert_ne!(
            recreated, prompt_id,
            "case {case:?}: the recreated prompt is a new resource, got {recreated}"
        );
        let read = read_prompt(&connect, &instance_id, &recreated).await;
        assert_eq!(
            read.body["Prompt"]["Name"].as_str(),
            Some(name.as_str()),
            "case {case:?}: the recreated prompt reads back, got {}",
            read.body
        );
        live.push((name, recreated));
    }

    // The last prompt of an instance is no different: deleting every one of them leaves a
    // listing with no summaries at all, and each retired identifier is still named.
    while let Some((_, prompt_id)) = live.pop() {
        let dropped = drop_prompt(&connect, &instance_id, &prompt_id).await;
        assert_eq!(
            dropped.status, 200,
            "emptying the instance: the delete is served, got {} {}",
            dropped.status, dropped.body
        );
        assert_not_found(
            "DescribePrompt of a prompt deleted while emptying the instance",
            &read_prompt(&connect, &instance_id, &prompt_id).await,
            &prompt_not_found(&prompt_id),
        );
    }
    let emptied = listed_prompt_ids(&connect, &instance_id).await;
    assert!(
        emptied.is_empty(),
        "once every prompt is deleted the listing carries no summaries, got {emptied:?}"
    );
}

/// Which operation of this plane ADDRESSES a prompt: the read of the record, the delete, and
/// the read of the download address. The naming rule is the plane's, so it holds for each of
/// them alike.
#[derive(Debug, Clone, Copy)]
enum Addressing {
    Read,
    Delete,
    Download,
}

impl Addressing {
    /// Ask this operation for `prompt_id` of `instance_id`.
    async fn ask(self, connect: &Connect, instance_id: &str, prompt_id: &str) -> Answer {
        match self {
            Self::Read => read_prompt(connect, instance_id, prompt_id).await,
            Self::Delete => drop_prompt(connect, instance_id, prompt_id).await,
            Self::Download => connect.get_prompt_file(instance_id, prompt_id).await,
        }
    }
}

/// RULE: which prompt a missing-prompt refusal NAMES follows the instance the request
/// addressed and the `PromptId` that request carried — the instance that held the prompt until
/// a delete retired it names it (`Prompt not found: <PromptId>`), and another instance of the
/// same account, which never held it, states the service's fixed sentence for that very same
/// identifier.
///
/// The rows differ along what the rule generalises over: which instance the request addresses
/// (the one that held the prompt, one that never did), which operation of the plane addresses
/// it (the read, the delete, the download address), and how many prompts the holder still holds
/// while it is asked (several, down to none).
#[tokio::test]
async fn a_retired_prompt_is_named_only_by_the_instance_that_held_it() {
    let connect = Connect::new();
    let (holder, _arn) = connect
        .create_instance(connect_managed("prompt-holder"))
        .await;
    let (bystander, _arn) = connect
        .create_instance(connect_managed("prompt-bystander"))
        .await;

    // The prompts the holder is given, and one of the bystander's own, which no refusal below
    // may disturb.
    let mut held: Vec<String> = Vec::new();
    for (index, name) in ["opening", "hold-music", "closing"].iter().enumerate() {
        held.push(created_prompt(&connect, &holder, name, &format!("audio/{index}.wav")).await);
    }
    let bystanders_own =
        created_prompt(&connect, &bystander, "opening", "audio/bystander.wav").await;

    while let Some(prompt_id) = held.pop() {
        let dropped = drop_prompt(&connect, &holder, &prompt_id).await;
        assert_eq!(
            dropped.status, 200,
            "the delete of {prompt_id} is served, got {} {}",
            dropped.status, dropped.body
        );
        let remaining = held.len();

        for addressing in [Addressing::Read, Addressing::Delete, Addressing::Download] {
            assert_not_found(
                &format!(
                    "{addressing:?} of the retired prompt, asked of the instance that held it \
                     with {remaining} prompt(s) left"
                ),
                &addressing.ask(&connect, &holder, &prompt_id).await,
                &prompt_not_found(&prompt_id),
            );
            assert_not_found(
                &format!(
                    "{addressing:?} of that same identifier, asked of an instance that never \
                     held it"
                ),
                &addressing.ask(&connect, &bystander, &prompt_id).await,
                RESOURCE_NOT_FOUND,
            );
        }

        // None of those refusals touched a prompt that IS there — the holder's remaining ones,
        // or the bystander's own.
        for still_held in &held {
            let read = read_prompt(&connect, &holder, still_held).await;
            assert_eq!(
                read.body["Prompt"]["PromptId"].as_str(),
                Some(still_held.as_str()),
                "the prompt {still_held} the holder still holds reads back, got {}",
                read.body
            );
        }
        let read = read_prompt(&connect, &bystander, &bystanders_own).await;
        assert_eq!(
            read.body["Prompt"]["PromptId"].as_str(),
            Some(bystanders_own.as_str()),
            "the bystander's own prompt reads back, got {}",
            read.body
        );
    }
}

/// RULE: an identifier the instance NEVER held is the service's fixed not-found sentence,
/// whichever operation of the prompt plane addresses it — it quotes nothing the request
/// carried — and so is an instance this account does not hold, for which the instance is the
/// container rather than the addressed resource.
#[tokio::test]
async fn an_identifier_the_instance_never_held_takes_the_fixed_sentence() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("prompt-unknown-ids"))
        .await;
    let live = created_prompt(&connect, &instance_id, "opening", "audio/opening.wav").await;

    // Identifiers of the form this service mints that name no prompt of this instance: one
    // the suite made up, the all-zero probe form, and the identifier of the INSTANCE itself.
    let never_held = [
        ("an identifier nothing was minted under", ABSENT_ID.to_string()),
        (
            "the all-zero identifier of the minted form",
            "00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("the instance's own identifier", instance_id.clone()),
    ];
    for (case, prompt_id) in never_held {
        assert_not_found(
            &format!("{case}: DescribePrompt"),
            &read_prompt(&connect, &instance_id, &prompt_id).await,
            RESOURCE_NOT_FOUND,
        );
        assert_not_found(
            &format!("{case}: DeletePrompt"),
            &drop_prompt(&connect, &instance_id, &prompt_id).await,
            RESOURCE_NOT_FOUND,
        );
        assert_not_found(
            &format!("{case}: GetPromptFile"),
            &connect.get_prompt_file(&instance_id, &prompt_id).await,
            RESOURCE_NOT_FOUND,
        );
    }

    // The instance is the CONTAINER of a prompt, so an instance this account does not hold
    // takes the fixed sentence too, whichever prompt the request names.
    assert_not_found(
        "DescribePrompt against an instance this account does not hold",
        &read_prompt(&connect, ABSENT_ID, &live).await,
        RESOURCE_NOT_FOUND,
    );
    assert_not_found(
        "DeletePrompt against an instance this account does not hold",
        &drop_prompt(&connect, ABSENT_ID, &live).await,
        RESOURCE_NOT_FOUND,
    );

    // None of those refusals touched the prompt that IS there.
    let read = read_prompt(&connect, &instance_id, &live).await;
    assert_eq!(
        read.body["Prompt"]["PromptId"].as_str(),
        Some(live.as_str()),
        "the live prompt still reads back, got {}",
        read.body
    );
}

/// RULE: a prompt `Name` the instance already holds is refused the modelled 409, in the one
/// sentence this plane states for it, carrying the name as the REQUEST spelled it.
///
/// The rows differ along the shape of the name the rule generalises over: its length at both
/// ends of the published bound (`CommonNameLength127`, `@length` 1..127, from
/// `smithy_query(query="shape",shape="CommonNameLength127")`), and the characters it carries.
#[tokio::test]
async fn a_name_the_instance_holds_is_refused_in_the_services_own_sentence() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("prompt-duplicates"))
        .await;

    let longest = "n".repeat(127);
    let names = [
        ("the shortest name the model admits", "p".to_string()),
        ("a plain name", "welcome".to_string()),
        ("a name carrying spaces and punctuation", "After hours (v2)".to_string()),
        ("a name outside ASCII", "Begrüßung".to_string()),
        ("the longest name the model admits", longest),
    ];
    for (index, (case, name)) in names.iter().enumerate() {
        let first = created_prompt(&connect, &instance_id, name, &format!("audio/{index}.wav")).await;

        let again = connect
            .create_prompt(&instance_id, prompt_body(name, "audio/again.wav"))
            .await;
        let expected = duplicate_prompt_name(name);
        let actual = message_of(&again);
        assert_eq!(
            again.status, 409,
            "case {case:?}: expected HTTP 409, got {} {}",
            again.status, again.body
        );
        assert_eq!(
            again.error_code, "DuplicateResourceException",
            "case {case:?}: expected error code \"DuplicateResourceException\", got {:?} {}",
            again.error_code, again.body
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected message {expected:?}, got {actual:?}"
        );

        // The refused create stored nothing: the instance still holds the one prompt of
        // that name, under the identifier the first create minted.
        let listed = listed_prompt_ids(&connect, &instance_id).await;
        assert_eq!(
            listed.iter().filter(|id| **id == first).count(),
            1,
            "case {case:?}: the name names one prompt, got {listed:?}"
        );
    }
}

/// RULE: the `LastModifiedTime` of a prompt is serialized as the API expresses it — epoch
/// seconds carrying at most the millisecond — and the record and its summary report the same
/// instant, since both project the one stored value.
///
/// The rows differ along what reports the member (`DescribePrompt`'s `Prompt`,
/// `ListPrompts`' `PromptSummary`) and along the prompts of the instance.
#[tokio::test]
async fn a_prompts_timestamps_carry_no_more_than_the_millisecond() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("prompt-timestamps"))
        .await;

    let mut ids: Vec<String> = Vec::new();
    for (index, name) in ["opening", "hold-music", "closing"].iter().enumerate() {
        ids.push(created_prompt(&connect, &instance_id, name, &format!("audio/{index}.wav")).await);
    }

    let listed = connect
        .send_answer("GET", &format!("/prompts-summary/{instance_id}"), None)
        .await;
    let summaries = listed.body["PromptSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("the listing carries a summary list, got {}", listed.body))
        .clone();

    for prompt_id in &ids {
        let read = read_prompt(&connect, &instance_id, prompt_id).await;
        let summary = summaries
            .iter()
            .find(|summary| summary["Id"].as_str() == Some(prompt_id.as_str()))
            .unwrap_or_else(|| panic!("the prompt {prompt_id} is listed, got {}", listed.body));

        let reported: [(&str, &Value); 2] = [
            ("DescribePrompt's Prompt", &read.body["Prompt"]["LastModifiedTime"]),
            ("ListPrompts' PromptSummary", &summary["LastModifiedTime"]),
        ];
        for (case, value) in reported {
            // Epoch seconds, so a number; and the clock the API expresses ticks in
            // milliseconds, so the rendering carries at most three fractional digits.
            let rendered = value.to_string();
            let fractional_digits = rendered.split_once('.').map_or(0, |(_, digits)| digits.len());
            assert!(
                value.is_number() && fractional_digits <= 3,
                "case {case:?} of prompt {prompt_id}: expected epoch seconds to at most the \
                 millisecond, got {rendered}"
            );
        }
        assert_eq!(
            read.body["Prompt"]["LastModifiedTime"], summary["LastModifiedTime"],
            "prompt {prompt_id}: the read and the listing report one instant, got {} and {}",
            read.body, summary
        );
    }
}
