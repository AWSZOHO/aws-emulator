// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the per-question SELECTION BOUND a profile's answers are
//! judged against.
//!
//! The rule these pin, over a TABLE spanning every question the published profile template
//! asks rather than one recorded call: an answer to a profile-template question selects at
//! most the `MaxSelectedChoices` that question publishes
//! (`smithy_query(query="shape", shape="ProfileTemplateQuestion")`, whose
//! `$MaxSelectedChoices` is "The maximum number of selected choices"), so a selection of
//! exactly that many is recorded and one of a single choice more is refused `400
//! ValidationException` naming the question and the bound — in BOTH operations that record a
//! profile's answers, `CreateProfile` and `UpdateProfile`, which resolve them through one
//! place.
//!
//! The rows are every published question crossed with the selection size: the bound itself,
//! and one past it wherever the question offers enough choices to express it. The questions,
//! their bounds and their choice ids are read off `state::PROFILE_TEMPLATE_QUESTIONS` — the
//! table `GetProfileTemplate` serves, which is the only place a client discovers them — so
//! the rows follow a revision of the template instead of restating one.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production.

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{completed_answers, member, minimal_profile, Answer, Client};

/// The first `count` choices the published question `index` offers, which is a selection of
/// `count` distinct choices of it.
fn selection(question: &state::ProfileTemplateQuestionEntry, count: usize) -> Vec<&'static str> {
    question
        .choices
        .iter()
        .take(count)
        .map(|choice| choice.choice_id)
        .collect()
}

/// The `ProfileQuestions` a request carries to answer `question` with `selected`, completed
/// with every other question the template asks for a choice of so the create itself is
/// valid.
fn answers(question_id: &str, selected: &[&str]) -> Value {
    completed_answers(&json!([{
        "QuestionId": question_id,
        "SelectedChoiceIds": selected,
    }]))
}

/// The refusal an over-large selection owes: 400 `ValidationException` naming the question
/// and the bound it broke.
fn assert_above_maximum(case: &str, answer: &Answer, question_id: &str, maximum: i32) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        answer.error_code, "ValidationException",
        "case {case:?}: expected ValidationException, got {answer:?}"
    );
    assert_eq!(
        member(answer, "Message"),
        format!(
            "[Validation] SelectedChoiceIds for '{question_id}' exceeded maximum size of \
             {maximum}."
        ),
        "case {case:?}: the Message must name the question and the bound, got {answer:?}"
    );
}

/// A create selects at most the choices the question it answers publishes a maximum of: the
/// bound is served, one more is refused, and the refused create stores nothing.
#[tokio::test]
async fn a_create_selects_at_most_the_published_maximum_for_each_question() {
    for question in state::PROFILE_TEMPLATE_QUESTIONS {
        let maximum = usize::try_from(question.max_selected_choices).unwrap_or(0);
        let client = Client::new();

        // At the bound: a selection of exactly `MaxSelectedChoices` choices is recorded, and
        // reads back out of the stored profile.
        let case = format!("{}-at-the-maximum", question.question_id);
        let at_the_bound = selection(question, maximum);
        let mut request = minimal_profile(&format!("bound-{}", question.question_id));
        request["ProfileQuestions"] = answers(question.question_id, &at_the_bound);
        let accepted = client.create_profile(request).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a selection of {maximum} choices is within the bound, got \
             {accepted:?}"
        );
        let arn = member(&accepted, "ProfileArn").to_string();
        let stored = client.get_profile(&arn, None).await;
        let recorded: Vec<String> = stored
            .body
            .get("Profile")
            .and_then(|profile| profile.get("ProfileQuestions"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .find(|answered| {
                answered.get("QuestionId").and_then(Value::as_str) == Some(question.question_id)
            })
            .and_then(|answered| answered.get("SelectedChoiceIds"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|choice| choice.as_str().map(str::to_string))
            .collect();
        let mut expected: Vec<String> = at_the_bound.iter().map(|id| (*id).to_string()).collect();
        expected.sort();
        assert_eq!(
            recorded, expected,
            "case {case:?}: the stored profile must record the whole selection, got {stored:?}"
        );

        // One choice past the bound, wherever the question offers enough choices to express
        // it: refused, and nothing is stored for the refused create.
        if question.choices.len() <= maximum {
            continue;
        }
        let case = format!("{}-past-the-maximum", question.question_id);
        let listed_before = client.list_profiles("").await;
        let before = listed_before
            .body
            .get("ProfileSummaries")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        let mut request = minimal_profile(&format!("past-{}", question.question_id));
        request["ProfileQuestions"] =
            answers(question.question_id, &selection(question, maximum + 1));
        let refused = client.create_profile(request).await;
        assert_above_maximum(&case, &refused, question.question_id, question.max_selected_choices);
        let listed_after = client.list_profiles("").await;
        assert_eq!(
            listed_after
                .body
                .get("ProfileSummaries")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default(),
            before,
            "case {case:?}: a refused create must store no profile, got {listed_after:?}"
        );
    }
}

/// An update is judged by the same bound, and a refused update leaves the stored profile —
/// its answers and the version it is at — exactly as it stood.
#[tokio::test]
async fn an_update_selects_at_most_the_published_maximum_for_each_question() {
    let client = Client::new();
    let created = client.create_profile(minimal_profile("update-bound")).await;
    assert_eq!(
        created.status, 200,
        "expected CreateProfile 200, got {created:?}"
    );
    let arn = member(&created, "ProfileArn").to_string();
    let version = member(&created, "ProfileVersion").to_string();

    for question in state::PROFILE_TEMPLATE_QUESTIONS {
        let maximum = usize::try_from(question.max_selected_choices).unwrap_or(0);
        if question.choices.len() <= maximum {
            continue;
        }
        let case = format!("{}-past-the-maximum", question.question_id);
        let before = client.get_profile(&arn, None).await;
        let refused = client
            .update_profile(
                &arn,
                json!({
                    "ProfileQuestions": [{
                        "QuestionId": question.question_id,
                        "SelectedChoiceIds": selection(question, maximum + 1),
                    }]
                }),
            )
            .await;
        assert_above_maximum(&case, &refused, question.question_id, question.max_selected_choices);
        let after = client.get_profile(&arn, None).await;
        assert_eq!(
            after.body, before.body,
            "case {case:?}: a refused update must leave the stored profile alone"
        );
    }

    // …while an update selecting exactly the bound is recorded, which is what makes the
    // refusals above about the SIZE of the selection.
    let multi = state::PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .find(|question| question.max_selected_choices > 1)
        .expect("the published template asks a question that accepts several choices");
    let maximum = usize::try_from(multi.max_selected_choices).unwrap_or(0);
    let accepted = client
        .update_profile(
            &arn,
            json!({
                "ProfileQuestions": [{
                    "QuestionId": multi.question_id,
                    "SelectedChoiceIds": selection(multi, maximum),
                }]
            }),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case \"at-the-maximum\": a selection of {maximum} choices is within the bound, got \
         {accepted:?}"
    );
    assert_ne!(
        accepted
            .body
            .get("Profile")
            .and_then(|profile| profile.get("ProfileVersion"))
            .and_then(Value::as_str),
        Some(version.as_str()),
        "case \"at-the-maximum\": a recorded revision must move the profile's version, got \
         {accepted:?}"
    );
}
