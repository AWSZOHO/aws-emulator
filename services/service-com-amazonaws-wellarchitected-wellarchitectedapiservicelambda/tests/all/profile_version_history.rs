// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a profile's VERSION HISTORY.
//!
//! The rule these pin, over a run of revisions rather than one recorded call: a revision of
//! a profile PUBLISHES a new `ProfileVersion` rather than replacing the one before it, so
//! every version the profile has been published at stays readable — `GetProfile` with that
//! `ProfileVersion` (`@length(1, 32)`, `smithy_query(query="operation",
//! operation="GetProfile")`) answers 200 with the selections and the description THAT
//! version was published with, while a read that names no version reports the version the
//! profile is at. A version the profile was never published at is the modelled 404, and
//! deleting the profile takes every one of its versions with it.
//!
//! The rows are a run of revisions differing along what each one moves — one question's
//! selection, several at once, a selection cleared, the description alone — because what a
//! version reports is the state that revision published, not what the latest request
//! carried. The question and choice ids come from `state::PROFILE_TEMPLATE_QUESTIONS`, the
//! table `GetProfileTemplate` serves.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{
    assert_not_found, is_profile_version, member, minimal_profile, multi_choice_question_index,
    template_choice, template_question, Client,
};

/// What one published version reports, reduced to the members a revision moves: its
/// `ProfileDescription` and the selection recorded for each question it answers.
type PublishedState = (String, BTreeMap<String, Vec<String>>);

/// One revision under test: what the `UpdateProfile` request carries.
struct Revision {
    case: &'static str,
    body: Value,
}

/// The `Profile` a `GetProfile` answered with.
fn profile_of(answer: &super::workload_harness::Answer) -> Value {
    answer
        .body
        .get("Profile")
        .cloned()
        .unwrap_or(Value::Null)
}

/// What a read of one version has to report, reduced to the members a revision moves: the
/// description and the selection recorded for each question it answers.
fn published_state(profile: &Value) -> PublishedState {
    let description = profile
        .get("ProfileDescription")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let selections = profile
        .get("ProfileQuestions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|question| {
            (
                question
                    .get("QuestionId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                question
                    .get("SelectedChoiceIds")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|choice| choice.as_str().map(str::to_string))
                    .collect(),
            )
        })
        .collect();
    (description, selections)
}

/// Every version a profile has been published at keeps its own answers: each is read back
/// at its own `ProfileVersion` after the profile has moved several revisions past it.
#[tokio::test]
async fn every_published_profile_version_keeps_its_own_selections() {
    let client = Client::new();
    let multi = multi_choice_question_index();
    let created = client
        .create_profile(minimal_profile("version-history"))
        .await;
    assert_eq!(
        created.status, 200,
        "expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();

    // The revisions differ along WHAT each one publishes, because what a version reports is
    // the state that revision left behind.
    let revisions = [
        Revision {
            case: "one-question-replaced",
            body: json!({
                "ProfileQuestions": [{
                    "QuestionId": template_question(0),
                    "SelectedChoiceIds": [template_choice(0, 2)],
                }]
            }),
        },
        Revision {
            case: "several-questions-at-once",
            body: json!({
                "ProfileQuestions": [
                    {
                        "QuestionId": template_question(1),
                        "SelectedChoiceIds": [template_choice(1, 3)],
                    },
                    {
                        "QuestionId": template_question(multi),
                        "SelectedChoiceIds": [
                            template_choice(multi, 0), template_choice(multi, 1),
                        ],
                    },
                ]
            }),
        },
        Revision {
            case: "a-selection-cleared",
            body: json!({
                "ProfileQuestions": [{
                    "QuestionId": template_question(multi),
                    "SelectedChoiceIds": [],
                }]
            }),
        },
        Revision {
            case: "the-description-alone",
            body: json!({ "ProfileDescription": "a profile revised in its description" }),
        },
    ];

    // Each version as it was published, by the `ProfileVersion` it was published at.
    let mut published: Vec<(String, PublishedState)> = Vec::new();
    let read = client.get_profile(&arn, None).await;
    published.push((
        member(&created, "ProfileVersion").to_string(),
        published_state(&profile_of(&read)),
    ));

    for revision in &revisions {
        let answer = client.update_profile(&arn, revision.body.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected UpdateProfile 200, got {answer:?}",
            revision.case
        );
        let revised = profile_of(&answer);
        let version = revised
            .get("ProfileVersion")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            is_profile_version(&version),
            "case {:?}: a published version is a dotted MAJOR.MINOR.PATCH, got {version:?}",
            revision.case
        );
        assert!(
            !published.iter().any(|(earlier, _)| *earlier == version),
            "case {:?}: a revision publishes a version of its own, got {version:?} again",
            revision.case
        );
        published.push((version, published_state(&revised)));
    }

    // Every version the profile was published at still resolves, carrying the state that
    // version was published with — the latest included, which is also what a read naming no
    // version reports.
    let latest = published
        .last()
        .cloned()
        .expect("the run published at least one version");
    for (version, state_at_version) in &published {
        let answer = client.get_profile(&arn, Some(version)).await;
        assert_eq!(
            answer.status, 200,
            "case {version:?}: a published version must still resolve, got {answer:?}"
        );
        let profile = profile_of(&answer);
        assert_eq!(
            profile.get("ProfileVersion").and_then(Value::as_str),
            Some(version.as_str()),
            "case {version:?}: the read must report the version it was asked for, got {profile:?}"
        );
        assert_eq!(
            &published_state(&profile),
            state_at_version,
            "case {version:?}: the version must keep the state it was published with, got \
             {profile:?}"
        );
        // Every version reports the members no revision moves — the profile's own identity —
        // the same way.
        assert_eq!(
            profile.get("ProfileArn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {version:?}: every version is a version OF this profile, got {profile:?}"
        );
    }
    assert_eq!(
        published_state(&profile_of(&client.get_profile(&arn, None).await)),
        latest.1,
        "a read naming no version reports the version the profile is at"
    );

    // A version the profile was never published at resolves to nothing…
    let never = "9.9.9";
    assert_not_found(
        "a version never published",
        &client.get_profile(&arn, Some(never)).await,
        "PROFILE",
        &format!("{arn}.{never}"),
        &format!("version {never} of a profile with ARN {arn}"),
    );

    // …and deleting the profile takes every version it published with it.
    let deleted = client.delete_profile(&arn, "tok-version-history-delete").await;
    assert_eq!(
        deleted.status, 200,
        "expected DeleteProfile 200, got {deleted:?}"
    );
    for (version, _) in &published {
        let answer = client.get_profile(&arn, Some(version)).await;
        assert_eq!(
            answer.status, 404,
            "case {version:?}: no version of a deleted profile resolves, got {answer:?}"
        );
    }
}

/// A profile revised without end carries a BOUNDED history: the emulator keeps at most
/// `MAX_RETAINED_PROFILE_VERSIONS` prior revisions, so a further one displaces the OLDEST —
/// the version the profile is at, and the most recent revisions, keep resolving.
#[tokio::test]
async fn the_retained_history_of_one_profile_is_bounded() {
    let client = Client::new();
    let created = client
        .create_profile(minimal_profile("version-quota"))
        .await;
    assert_eq!(
        created.status, 200,
        "expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();
    let first = member(&created, "ProfileVersion").to_string();

    // One revision past the ceiling, each publishing a version of its own by moving the
    // description — the member an update writes without touching the answers.
    let revisions = state::MAX_RETAINED_PROFILE_VERSIONS + 1;
    let mut published = vec![first.clone()];
    for revision in 0..revisions {
        let answer = client
            .update_profile(
                &arn,
                json!({ "ProfileDescription": format!("revision number {revision}") }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {revision}: expected UpdateProfile 200, got {answer:?}"
        );
        published.push(
            profile_of(&answer)
                .get("ProfileVersion")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        );
    }

    // The oldest version is the one the ceiling displaced…
    let displaced = published
        .first()
        .cloned()
        .expect("the run published a first version");
    assert_eq!(
        client.get_profile(&arn, Some(&displaced)).await.status,
        404,
        "case {displaced:?}: the oldest revision is displaced once the ceiling is reached"
    );
    // …while the version the profile is at, and the revisions still retained, resolve.
    for version in published
        .iter()
        .skip(published.len() - state::MAX_RETAINED_PROFILE_VERSIONS)
    {
        assert_eq!(
            client.get_profile(&arn, Some(version)).await.status,
            200,
            "case {version:?}: a retained revision must still resolve"
        );
    }
}

/// A request that revises NOTHING publishes no version: the profile stays at the version it
/// is at, and no second version appears for a read to resolve.
#[tokio::test]
async fn a_revision_that_records_nothing_publishes_no_version() {
    let client = Client::new();
    let created = client
        .create_profile(minimal_profile("version-no-op"))
        .await;
    assert_eq!(
        created.status, 200,
        "expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();
    let version = member(&created, "ProfileVersion").to_string();

    // Each row asks for exactly what the profile already holds, so none of them is a
    // revision: the answers as stored, the description as stored, and nothing at all.
    let stored_answers = profile_of(&client.get_profile(&arn, None).await)
        .get("ProfileQuestions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|question| {
            json!({
                "QuestionId": question.get("QuestionId"),
                "SelectedChoiceIds": question.get("SelectedChoiceIds"),
            })
        })
        .collect::<Vec<Value>>();
    let rows = [
        ("nothing-asked-for", json!({})),
        ("the-answers-already-stored", json!({ "ProfileQuestions": stored_answers })),
        (
            "the-description-already-stored",
            json!({ "ProfileDescription": super::workload_harness::PROFILE_DESCRIPTION }),
        ),
    ];

    for (case, body) in rows {
        let answer = client.update_profile(&arn, body).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected UpdateProfile 200, got {answer:?}"
        );
        assert_eq!(
            profile_of(&answer)
                .get("ProfileVersion")
                .and_then(Value::as_str),
            Some(version.as_str()),
            "case {case:?}: a request that records nothing must not publish a version, got \
             {answer:?}"
        );
    }

    // The next version is still unpublished, so a read of it resolves to nothing.
    let next = format!(
        "{}.0.0",
        version
            .split('.')
            .next()
            .and_then(|major| major.parse::<u64>().ok())
            .unwrap_or(1)
            + 1
    );
    assert_eq!(
        client.get_profile(&arn, Some(&next)).await.status,
        404,
        "case \"unpublished-version\": no revision published {next:?}"
    );
}
