// SPDX-License-Identifier: CC0-1.0

//! The published profile template's per-question selection bound is a REACHABLE bound.
//!
//! RULE: `ProfileTemplateQuestion$MaxSelectedChoices` is "the maximum number of choices
//! selected" for one question (`smithy_query(query="shape",
//! shape="ProfileTemplateQuestion")`), and the service enforces it — a selection past it is
//! refused `400 ValidationException` — so every question the template publishes offers MORE
//! choices than one answer may select: `1 <= MinSelectedChoices <= MaxSelectedChoices <
//! QuestionChoices`. A maximum equal to the number of choices offered publishes no bound at
//! all, because no selection a client can express exceeds it.
//!
//! The rows span what the rule generalises over: every question the published template asks,
//! whatever its bound (the questions that ask for exactly one of their choices and the one
//! that admits several), and — for each of them — the selection AT the published maximum and
//! the selection ONE choice past it, through both operations that record a profile's answers.
//!
//! The questions, their bounds and their choice ids are read off the template the service
//! SERVES (`GetProfileTemplate`, the only place a client discovers them), so the rows follow
//! a revision of the published catalog instead of restating one.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production.

use serde_json::{json, Value};

use super::workload_harness::{completed_answers, member, minimal_profile, Client};

/// One published question, as the served template reports it: its id, its bounds and the
/// choices it offers in the published order.
struct Published {
    question_id: String,
    minimum: i64,
    maximum: i64,
    choices: Vec<String>,
}

/// The questions `GetProfileTemplate` serves, read off the response rather than off the
/// table under test.
async fn published_questions(client: &Client) -> Vec<Published> {
    let answer = client.get_profile_template().await;
    assert_eq!(
        answer.status, 200,
        "case \"template\": expected GetProfileTemplate 200, got {answer:?}"
    );
    let served = answer
        .body
        .get("ProfileTemplate")
        .and_then(|template| template.get("TemplateQuestions"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !served.is_empty(),
        "case \"template\": the service publishes a template that asks questions, got {answer:?}"
    );
    served
        .iter()
        .map(|question| Published {
            question_id: question
                .get("QuestionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            minimum: question
                .get("MinSelectedChoices")
                .and_then(Value::as_i64)
                .unwrap_or(-1),
            maximum: question
                .get("MaxSelectedChoices")
                .and_then(Value::as_i64)
                .unwrap_or(-1),
            choices: question
                .get("QuestionChoices")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|choice| choice.get("ChoiceId").and_then(Value::as_str))
                .map(str::to_string)
                .collect(),
        })
        .collect()
}

/// The first `count` choices `question` offers, which is a selection of `count` distinct
/// choices of it.
fn selection(question: &Published, count: usize) -> Vec<String> {
    question.choices.iter().take(count).cloned().collect()
}

/// The `ProfileQuestions` a request carries to answer `question_id` with `selected`,
/// completed with every other question the template asks for a choice of.
fn answers(question_id: &str, selected: &[String]) -> Value {
    completed_answers(&json!([{
        "QuestionId": question_id,
        "SelectedChoiceIds": selected,
    }]))
}

/// RULE, over every published question: the bound is inside the choices the question offers,
/// so a selection one past it EXISTS — and that selection is refused while the selection of
/// exactly the maximum is recorded.
#[tokio::test]
async fn every_published_question_offers_more_choices_than_one_answer_may_select() {
    let client = Client::new();
    let served = published_questions(&client).await;

    for question in &served {
        let case = &question.question_id;
        let offered = i64::try_from(question.choices.len()).unwrap_or(i64::MAX);
        assert!(
            question.minimum >= 1 && question.minimum <= question.maximum,
            "case {case:?}: expected 1 <= Min <= Max, got {} and {}",
            question.minimum,
            question.maximum
        );
        assert!(
            question.maximum < offered,
            "case {case:?}: the published maximum must leave a selection past it, got a maximum \
             of {} over {offered} choices",
            question.maximum
        );

        let maximum = usize::try_from(question.maximum).unwrap_or(0);
        // AT the bound: a create selecting exactly `MaxSelectedChoices` choices is accepted.
        let at_the_bound = selection(question, maximum);
        let mut request = minimal_profile(&format!("bound-{case}"));
        request["ProfileQuestions"] = answers(case, &at_the_bound);
        let accepted = client.create_profile(request).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a selection of {maximum} choices is within the published bound, got \
             {accepted:?}"
        );
        let arn = member(&accepted, "ProfileArn").to_string();

        // ONE choice past it: refused, with the sentence that names the question and the
        // bound it broke, through BOTH operations that record a profile's answers.
        let past_the_bound = selection(question, maximum + 1);
        assert_eq!(
            past_the_bound.len(),
            maximum + 1,
            "case {case:?}: the question must offer a selection past its own maximum, got \
             {past_the_bound:?}"
        );
        let expected = format!(
            "[Validation] SelectedChoiceIds for '{case}' exceeded maximum size of {}.",
            question.maximum
        );
        let mut request = minimal_profile(&format!("past-{case}"));
        request["ProfileQuestions"] = answers(case, &past_the_bound);
        let refused_create = client.create_profile(request).await;
        let refused_update = client
            .update_profile(
                &arn,
                json!({
                    "ProfileQuestions": [{
                        "QuestionId": case,
                        "SelectedChoiceIds": past_the_bound,
                    }]
                }),
            )
            .await;
        for (operation, refused) in [
            ("CreateProfile", &refused_create),
            ("UpdateProfile", &refused_update),
        ] {
            assert_eq!(
                (
                    refused.status,
                    refused.error_code.as_str(),
                    member(refused, "Message")
                ),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}/{operation}: a selection of {} choices is past the published \
                 maximum of {}, got {refused:?}",
                maximum + 1,
                question.maximum
            );
        }
    }
}
