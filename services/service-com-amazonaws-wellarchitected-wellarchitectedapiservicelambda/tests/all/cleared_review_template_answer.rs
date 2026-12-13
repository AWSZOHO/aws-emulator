// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `ReviewTemplateAnswerStatus` of a review template's
//! question and the `QuestionCounts` roll-up derived from it.
//!
//! The rule pinned here, over a TABLE of questions, lenses and both ways of taking a
//! selection away rather than one recorded request: a question is `ANSWERED` exactly while
//! its answer SAYS something about it — one of the question's own choices recorded as in
//! place or as not applying, or the question itself recorded as not applying — and
//! `UNANSWERED` otherwise. `QuestionCounts` is "a count of how many total questions are
//! answered and unanswered in the review template" (`smithy_query(query="doc",
//! shape="ReviewTemplate", member="QuestionCounts")`), so its two buckets always sum to the
//! number of questions the applied lenses list, and they follow that status: selecting a
//! best practice moves one question into `ANSWERED`, and a later
//! `UpdateReviewTemplateAnswer` that clears the selection moves it back — the empty
//! selection is a WRITE that takes the answer away, not a no-op.
//!
//! It is the same reading of "answers a question" the WORKLOAD plane derives `Risk
//! UNANSWERED` from, which `super::cleared_answer_risk` pins: a question whose answer
//! records no choice is a question nobody has answered yet, on either plane.
//!
//! The rows span the lens the review is against (the AWS-official framework lens and a
//! published custom lens), the number of best practices the question asks about, how much of
//! the selection the answer records first, and whether the selection is cleared by
//! `SelectedChoices` or by `ChoiceUpdates`.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::custom_lens_import::{import, imported_arn, lens_document};
use super::custom_lens_versions::create_version;
use super::workload_harness::{review_template, Client};

/// The alias of the AWS Well-Architected Framework lens.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The two states a `ReviewTemplateAnswerStatus` publishes.
const ANSWERED: &str = "ANSWERED";
const UNANSWERED: &str = "UNANSWERED";

/// The `QuestionCounts` of a review template, as a bucket table.
async fn template_counts(client: &Client, case: &str, template_arn: &str) -> BTreeMap<String, i64> {
    let answer = client.get_review_template(template_arn).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetReviewTemplate 200, got {answer:?}"
    );
    answer
        .body
        .get("ReviewTemplate")
        .and_then(|template| template.get("QuestionCounts"))
        .and_then(Value::as_object)
        .map(|counts| {
            counts
                .iter()
                .map(|(bucket, count)| (bucket.clone(), count.as_i64().unwrap_or(-1)))
                .collect()
        })
        .unwrap_or_default()
}

/// The bucket table a template whose `total` questions include `answered` answered ones
/// must report.
fn expected_counts(answered: i64, total: i64) -> BTreeMap<String, i64> {
    [
        (ANSWERED.to_string(), answered),
        (UNANSWERED.to_string(), total - answered),
    ]
    .into_iter()
    .collect()
}

/// The `Answer` of a successful `UpdateReviewTemplateAnswer` or `GetReviewTemplateAnswer`.
fn answer_of(case: &str, answer: &super::workload_harness::Answer) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {answer:?}"
    );
    answer
        .body
        .get("Answer")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: Answer must be present, got {answer:?}"))
}

/// The `AnswerStatus` of one question, read back through `GetReviewTemplateAnswer`.
async fn read_status(
    client: &Client,
    case: &str,
    template_arn: &str,
    lens: &str,
    question_id: &str,
) -> String {
    let answer = client
        .get_review_template_answer(template_arn, lens, question_id)
        .await;
    answer_of(case, &answer)
        .get("AnswerStatus")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `AnswerStatus` the LISTING reports for the same question, which cannot disagree with
/// the answer itself.
async fn listed_status(
    client: &Client,
    case: &str,
    template_arn: &str,
    lens: &str,
    question_id: &str,
) -> String {
    let answer = client
        .list_review_template_answers(template_arn, lens, "MaxResults=50")
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListReviewTemplateAnswers 200, got {answer:?}"
    );
    answer
        .body
        .get("AnswerSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| summary.get("QuestionId").and_then(Value::as_str) == Some(question_id))
                .cloned()
        })
        .and_then(|summary| {
            summary
                .get("AnswerStatus")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_default()
}

/// The `ChoiceId`s one question of a template's lens review offers, in the lens's own order.
async fn offered_choices(
    client: &Client,
    case: &str,
    template_arn: &str,
    lens: &str,
    question_id: &str,
) -> Vec<String> {
    let answer = client
        .get_review_template_answer(template_arn, lens, question_id)
        .await;
    answer_of(case, &answer)
        .get("Choices")
        .and_then(Value::as_array)
        .map(|choices| {
            choices
                .iter()
                .map(|choice| {
                    choice
                        .get("ChoiceId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The questions of a template's lens review, with the choices each offers, in the order the
/// review lists them — the question set as a CLIENT discovers it.
async fn review_questions(
    client: &Client,
    case: &str,
    template_arn: &str,
    lens: &str,
) -> Vec<(String, Vec<String>)> {
    let answer = client
        .list_review_template_answers(template_arn, lens, "MaxResults=50")
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListReviewTemplateAnswers 200, got {answer:?}"
    );
    answer
        .body
        .get("AnswerSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            let question_id = summary
                .get("QuestionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let choices = summary
                .get("Choices")
                .and_then(Value::as_array)
                .map(|choices| {
                    choices
                        .iter()
                        .map(|choice| {
                            choice
                                .get("ChoiceId")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        })
                        .collect()
                })
                .unwrap_or_default();
            (question_id, choices)
        })
        .collect()
}

/// How the request that takes the selection away is spelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clearing {
    /// `SelectedChoices` naming no choice: "the values entered replace the previously
    /// selected choices" (`SelectedChoices` doc).
    EmptySelectedChoices,
    /// Every choice that was in place recorded `UNSELECTED` through `ChoiceUpdates`.
    UnselectEveryChoice,
}

impl Clearing {
    /// The `UpdateReviewTemplateAnswer` body that clears `in_place`.
    fn body(self, in_place: &[String]) -> Value {
        match self {
            Clearing::EmptySelectedChoices => json!({ "SelectedChoices": [] }),
            Clearing::UnselectEveryChoice => {
                let updates: BTreeMap<String, Value> = in_place
                    .iter()
                    .map(|choice_id| (choice_id.clone(), json!({ "Status": "UNSELECTED" })))
                    .collect();
                json!({ "ChoiceUpdates": updates })
            }
        }
    }
}

/// How much of a question's choice set the answer records before it is cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    First,
    Every,
}

/// One cycle under test: which question of which lens review of which template is
/// answered, how much of its choice set the answer records, how the selection is then taken
/// away, and how many questions the template's roll-up counts in all.
struct Cycle<'a> {
    case: &'a str,
    template_arn: &'a str,
    lens: &'a str,
    question: &'a (String, Vec<String>),
    selection: Selection,
    clearing: Clearing,
    total: i64,
}

/// One cycle — answered, cleared, answered again — over one question of one lens review of
/// a template whose questions nothing else has answered.
async fn assert_clearing_unanswers(client: &Client, cycle: &Cycle<'_>) {
    let Cycle {
        case,
        template_arn,
        lens,
        question,
        selection,
        clearing,
        total,
    } = *cycle;
    let (question_id, choices) = question;
    let in_place: Vec<String> = match selection {
        Selection::First => choices[..1].to_vec(),
        Selection::Every => choices.clone(),
    };

    // Nothing has answered this template yet, so every question counts as unanswered.
    assert_eq!(
        template_counts(client, case, template_arn).await,
        expected_counts(0, total),
        "case {case:?}: a template nothing has answered counts every question {UNANSWERED}"
    );

    // Answered: the question moves into ANSWERED, in the write's own answer, in a later
    // read, in the listing and in the roll-up.
    let written = client
        .update_review_template_answer(
            template_arn,
            lens,
            question_id,
            json!({ "SelectedChoices": in_place }),
        )
        .await;
    assert_eq!(
        answer_of(case, &written)
            .get("AnswerStatus")
            .and_then(Value::as_str),
        Some(ANSWERED),
        "case {case:?}: recording {} best practices in place answers the question, got \
         {written:?}",
        in_place.len()
    );
    assert_eq!(
        read_status(client, case, template_arn, lens, question_id).await,
        ANSWERED,
        "case {case:?}: the answer read back must report the question answered"
    );
    assert_eq!(
        listed_status(client, case, template_arn, lens, question_id).await,
        ANSWERED,
        "case {case:?}: the listing must report the question answered too"
    );
    assert_eq!(
        template_counts(client, case, template_arn).await,
        expected_counts(1, total),
        "case {case:?}: one answered question moves one out of the {UNANSWERED} bucket"
    );

    // Cleared: the answer records no choice, so the question is unanswered again and the
    // counts are exactly the ones the template reported before anything answered it.
    let cleared = client
        .update_review_template_answer(template_arn, lens, question_id, clearing.body(&in_place))
        .await;
    let cleared_answer = answer_of(case, &cleared);
    assert_eq!(
        cleared_answer.get("AnswerStatus").and_then(Value::as_str),
        Some(UNANSWERED),
        "case {case:?}: clearing the selection unanswers the question, got {cleared:?}"
    );
    assert_eq!(
        cleared_answer.get("SelectedChoices"),
        Some(&json!([])),
        "case {case:?}: the cleared answer selects nothing, got {cleared:?}"
    );
    assert_eq!(
        read_status(client, case, template_arn, lens, question_id).await,
        UNANSWERED,
        "case {case:?}: the answer read back must report the question unanswered"
    );
    assert_eq!(
        listed_status(client, case, template_arn, lens, question_id).await,
        UNANSWERED,
        "case {case:?}: the listing must report the question unanswered too"
    );
    assert_eq!(
        template_counts(client, case, template_arn).await,
        expected_counts(0, total),
        "case {case:?}: a template whose only answer was cleared counts as it did before it"
    );

    // And the question is answerable again: clearing took the selection away, not the
    // question.
    let again = client
        .update_review_template_answer(
            template_arn,
            lens,
            question_id,
            json!({ "SelectedChoices": in_place }),
        )
        .await;
    assert_eq!(
        answer_of(case, &again)
            .get("AnswerStatus")
            .and_then(Value::as_str),
        Some(ANSWERED),
        "case {case:?}: selecting the same best practices again answers the question, got \
         {again:?}"
    );
    assert_eq!(
        template_counts(client, case, template_arn).await,
        expected_counts(1, total),
        "case {case:?}: the roll-up follows the answer back into {ANSWERED}"
    );
}

/// The rule over the AWS-official framework lens: questions whose choice catalogs differ in
/// size, each cleared both ways, from both a partial and a full selection. A fresh template
/// per row, so each row's roll-up is moved by its own answer alone.
#[tokio::test]
async fn clearing_a_template_answer_moves_the_question_counts_back() {
    let client = Client::new();
    let listing = review_template(&client, "counts-listing", &[FRAMEWORK_LENS]).await;
    // The total the buckets sum to is the template's own roll-up, not the page of questions
    // the listing served: `MaxResults` bounds the page, and the lens asks more questions
    // than one page carries.
    let total = template_counts(&client, "listing", &listing)
        .await
        .values()
        .sum::<i64>();
    let questions = review_questions(&client, "listing", &listing, FRAMEWORK_LENS).await;
    assert!(
        total > questions.len() as i64 || questions.len() > 1,
        "the framework lens must ask several questions, got {questions:?}"
    );

    // One question per DISTINCT number of best practices the lens's questions ask about, so
    // the table spans the choice counts the lens really publishes.
    let mut by_choice_count: BTreeMap<usize, (String, Vec<String>)> = BTreeMap::new();
    for (question_id, choices) in questions {
        by_choice_count
            .entry(choices.len())
            .or_insert((question_id, choices));
    }
    let spanning: Vec<(String, Vec<String>)> = by_choice_count.into_values().collect();
    assert!(
        spanning.len() > 1,
        "the framework lens must ask questions of differing choice counts, got {spanning:?}"
    );

    for (index, question) in spanning.iter().enumerate() {
        for selection in [Selection::First, Selection::Every] {
            for clearing in [Clearing::EmptySelectedChoices, Clearing::UnselectEveryChoice] {
                let case = format!(
                    "{}/{}-choices/{selection:?}/{clearing:?}",
                    question.0,
                    question.1.len()
                );
                let template_arn = review_template(
                    &client,
                    &format!("counts-{index}-{selection:?}-{clearing:?}"),
                    &[FRAMEWORK_LENS],
                )
                .await;
                assert_clearing_unanswers(
                    &client,
                    &Cycle {
                        case: &case,
                        template_arn: &template_arn,
                        lens: FRAMEWORK_LENS,
                        question,
                        selection,
                        clearing,
                        total,
                    },
                )
                .await;
            }
        }
    }
}

/// The same rule over a published custom lens the template applies: the questions and the
/// choices are the ones the lens DOCUMENT defines, and the template's roll-up counts the
/// framework lens's questions beside them, so the total is both lenses'.
#[tokio::test]
async fn clearing_a_template_answer_of_a_custom_lens_moves_the_counts_back() {
    let client = Client::new();
    let document = lens_document("A counted lens", None, &[("governance", 2, 3)]).to_string();
    let lens_arn = imported_arn(
        &import(&client, &document, None, "tok-counts-import", None).await,
        "import",
    );
    let published = create_version(&client, &lens_arn, "1.0", None, "tok-counts-publish").await;
    assert_eq!(
        published.status, 200,
        "the lens under test must publish, got {published:?}"
    );

    let listing = review_template(&client, "counts-custom-listing", &[&lens_arn]).await;
    let total = template_counts(&client, "listing", &listing)
        .await
        .values()
        .sum::<i64>();
    let questions = review_questions(&client, "listing", &listing, &lens_arn).await;
    assert_eq!(
        questions.len(),
        2,
        "the document under test defines two questions, got {questions:?}"
    );
    assert!(
        total > questions.len() as i64,
        "the template's total must count the framework lens's questions too, got {total}"
    );

    for (index, question) in questions.iter().enumerate() {
        for clearing in [Clearing::EmptySelectedChoices, Clearing::UnselectEveryChoice] {
            let case = format!("{}/{clearing:?}", question.0);
            let template_arn = review_template(
                &client,
                &format!("counts-custom-{index}-{clearing:?}"),
                &[&lens_arn],
            )
            .await;
            assert_clearing_unanswers(
                &client,
                &Cycle {
                    case: &case,
                    template_arn: &template_arn,
                    lens: &lens_arn,
                    question,
                    selection: Selection::First,
                    clearing,
                    total,
                },
            )
            .await;
        }
    }
}

/// The states that are NOT a cleared selection stay answered: a question recorded as not
/// applying to the review is answered though it selects nothing, and notes alone answer
/// nothing — in both cases the two buckets still sum to the lens's question count.
#[tokio::test]
async fn a_question_that_does_not_apply_is_answered_and_notes_alone_answer_nothing() {
    let client = Client::new();
    let template_arn = review_template(&client, "counts-states", &[FRAMEWORK_LENS]).await;
    let questions = review_questions(&client, "states", &template_arn, FRAMEWORK_LENS).await;
    let total = template_counts(&client, "states", &template_arn)
        .await
        .values()
        .sum::<i64>();

    // (case, the body, the status it records, how many questions are answered afterwards)
    let rows: Vec<(&str, Value, &str, i64)> = vec![
        (
            "notes-only",
            json!({ "Notes": "something to come back to" }),
            UNANSWERED,
            0,
        ),
        (
            "does-not-apply",
            json!({ "IsApplicable": false, "Reason": "OUT_OF_SCOPE" }),
            ANSWERED,
            1,
        ),
        (
            "applies-again",
            json!({ "IsApplicable": true }),
            UNANSWERED,
            0,
        ),
    ];

    let (question_id, choices) = questions
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the lens must ask a question, got {questions:?}"));
    assert!(
        !choices.is_empty(),
        "the question must offer choices, got {choices:?}"
    );

    for (case, body, expected_status, answered) in rows {
        let written = client
            .update_review_template_answer(&template_arn, FRAMEWORK_LENS, &question_id, body)
            .await;
        assert_eq!(
            answer_of(case, &written)
                .get("AnswerStatus")
                .and_then(Value::as_str),
            Some(expected_status),
            "case {case:?}: expected AnswerStatus {expected_status}, got {written:?}"
        );
        assert_eq!(
            read_status(&client, case, &template_arn, FRAMEWORK_LENS, &question_id).await,
            expected_status,
            "case {case:?}: the answer read back must report {expected_status}"
        );
        assert_eq!(
            template_counts(&client, case, &template_arn).await,
            expected_counts(answered, total),
            "case {case:?}: expected {answered} of {total} questions answered"
        );
    }

    // The choices the question offers are untouched by any of it: the answer never named
    // one, so there is none to report as in place.
    let read = client
        .get_review_template_answer(&template_arn, FRAMEWORK_LENS, &question_id)
        .await;
    assert_eq!(
        answer_of("selection", &read).get("SelectedChoices"),
        Some(&json!([])),
        "case \"selection\": none of these writes selects a choice, got {read:?}"
    );
    assert_eq!(
        offered_choices(&client, "selection", &template_arn, FRAMEWORK_LENS, &question_id).await,
        choices,
        "case \"selection\": the question's own choice catalog must be unchanged"
    );
}
