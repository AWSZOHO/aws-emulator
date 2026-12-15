// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a workload reports ABOUT the profile it is reviewed
//! against: the association's own members, and the prioritized risk roll-up that
//! association brings with it.
//!
//! The two rules these pin, over tables of inputs rather than one recorded call:
//!
//! 1. An association reports the associated profile by the four members `WorkloadProfile`
//!    carries — `ProfileArn` and the `ProfileVersion` the association pinned, plus that
//!    profile's OWN `ProfileName` and `ProfileDescription`, taken from the profile the
//!    association is pinned to and not from the request that made it. Every read that
//!    reports an association reports the same four: `GetWorkload`, `ListWorkloads`,
//!    `GetLensReview`, `ListLensReviews` and the workload a milestone froze.
//! 2. A workload reviewed against a profile reports `PrioritizedRiskCounts` — the risk
//!    roll-up over the questions that profile prioritizes, with one bucket for every `Risk`
//!    the enum publishes — beside every `RiskCounts` of that workload's reads, and it moves
//!    with the answers recorded against THOSE questions. The per-question view agrees with
//!    it: `ListAnswers` reports those questions' `QuestionType` as `PRIORITIZED` and its
//!    `QuestionPriority=PRIORITIZED` filter selects exactly them, while `NONE` narrows
//!    nothing. A workload no profile is associated with has no prioritized review: it
//!    reports no such map at all, before the association and again after it is removed, and
//!    the `QuestionPriority` filter is refused for it.
//!
//! The rows of rule 1 differ along the profile's own text, which is what the association
//! carries: each published bound of `ProfileName`/`ProfileDescription` (`@length(3, 100)`,
//! `smithy_query(query="shape", shape="ProfileName,ProfileDescription")`) and a name
//! carrying punctuation and spaces.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{
    created_id, encode_path_segment, framework_choice_ids, member, minimal_create, minimal_profile,
    Answer, Client,
};

/// The alias of the AWS Well-Architected Framework lens, and a second AWS-official lens, so
/// a case can check that every lens review of one workload reports the same association.
const FRAMEWORK_LENS: &str = "wellarchitected";
const SECOND_LENS: &str = "serverless";

/// Every member the `Risk` enum publishes (`smithy_query(query="shape", shape="Risk")`): a
/// prioritized roll-up is checked for ALL its buckets, not just the one a case moved.
const RISKS: [&str; 5] = ["HIGH", "MEDIUM", "NONE", "NOT_APPLICABLE", "UNANSWERED"];

/// One row of the association table: the profile's own name and description, which are what
/// the association reports beside the ARN and the pinned version.
struct ProfileTextCase {
    case: &'static str,
    /// Built per row so one row's text cannot leak into another's.
    name: fn() -> String,
    description: fn() -> String,
}

/// A workload created over HTTP from `lenses`, with nothing associated with it yet.
async fn created_workload(client: &Client, name: &str, lenses: &[&str]) -> String {
    let mut request = minimal_create(name, &format!("tok-{name}"));
    request["Lenses"] = json!(lenses);
    created_id(&client.create(request).await, name)
}

/// A profile created over HTTP carrying `name` and `description`: its
/// `(ProfileArn, ProfileVersion)`.
async fn created_profile_with_text(
    client: &Client,
    token: &str,
    name: &str,
    description: &str,
) -> (String, String) {
    let mut request = minimal_profile(name);
    request["ProfileDescription"] = json!(description);
    request["ClientRequestToken"] = json!(format!("tok-{token}"));
    let answer = client.create_profile(request).await;
    assert_eq!(
        answer.status, 200,
        "case {token:?}: expected CreateProfile 200, got {answer:?}"
    );
    (
        member(&answer, "ProfileArn").to_string(),
        member(&answer, "ProfileVersion").to_string(),
    )
}

/// `AssociateProfiles`: `PATCH /workloads/{WorkloadId}/associateProfiles`.
async fn associate(client: &Client, workload_id: &str, profile_arn: &str) -> Answer {
    client
        .send(
            "PATCH",
            &format!("/workloads/{workload_id}/associateProfiles"),
            Some(json!({ "ProfileArns": [profile_arn] })),
        )
        .await
}

/// `DisassociateProfiles`: `PATCH /workloads/{WorkloadId}/disassociateProfiles`.
async fn disassociate(client: &Client, workload_id: &str, profile_arn: &str) -> Answer {
    client
        .send(
            "PATCH",
            &format!("/workloads/{workload_id}/disassociateProfiles"),
            Some(json!({ "ProfileArns": [profile_arn] })),
        )
        .await
}

/// The `Workload` a `GetWorkload` answered with.
async fn workload(client: &Client, workload_id: &str, case: &str) -> Value {
    let answer = client.get(workload_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetWorkload 200, got {answer:?}"
    );
    answer.body.get("Workload").cloned().unwrap_or(Value::Null)
}

/// The `LensReview` a `GetLensReview` answered with.
async fn lens_review(client: &Client, workload_id: &str, lens: &str, case: &str) -> Value {
    let answer = client
        .send(
            "GET",
            &format!(
                "/workloads/{workload_id}/lensReviews/{}",
                encode_path_segment(lens)
            ),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetLensReview 200, got {answer:?}"
    );
    answer.body.get("LensReview").cloned().unwrap_or(Value::Null)
}

/// The `LensReviewSummaries` a `ListLensReviews` pages over.
async fn listed_lens_reviews(client: &Client, workload_id: &str, case: &str) -> Vec<Value> {
    let answer = client
        .send("GET", &format!("/workloads/{workload_id}/lensReviews"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListLensReviews 200, got {answer:?}"
    );
    answer
        .body
        .get("LensReviewSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `WorkloadSummary` `ListWorkloads` reports for the workload named `name`.
async fn listed_workload(client: &Client, name: &str, case: &str) -> Value {
    let answer = client.list(json!({ "WorkloadNamePrefix": name })).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListWorkloads 200, got {answer:?}"
    );
    answer
        .body
        .get("WorkloadSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| summaries.first())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report the workload, got {answer:?}"))
}

/// The `Workload` a milestone of `workload_id` froze, recorded over HTTP and read back.
async fn milestone_workload(client: &Client, workload_id: &str, case: &str) -> Value {
    let recorded = client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/milestones"),
            Some(json!({
                "MilestoneName": "the profiled review",
                "ClientRequestToken": format!("tok-milestone-{workload_id}"),
            })),
        )
        .await;
    assert_eq!(
        recorded.status, 200,
        "case {case:?}: expected CreateMilestone 200, got {recorded:?}"
    );
    let answer = client
        .send("GET", &format!("/workloads/{workload_id}/milestones/1"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetMilestone 200, got {answer:?}"
    );
    answer
        .body
        .get("Milestone")
        .and_then(|milestone| milestone.get("Workload"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `Profiles` list of any shape that reports an association.
fn profiles(value: &Value) -> Vec<Value> {
    value
        .get("Profiles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// One risk map of a response, as a sorted map — `None` when the member is absent, which is
/// what a workload with no prioritized review reports.
fn counts(value: &Value, member_name: &str) -> Option<BTreeMap<String, i64>> {
    value
        .get(member_name)
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(risk, count)| (risk.clone(), count.as_i64().unwrap_or(-1)))
                .collect()
        })
}

/// The `AnswerSummaries` `ListAnswers` reports for one lens review, with `query` sent as
/// given — the per-question view of what the associated profile prioritizes.
async fn listed_answers(
    client: &Client,
    workload_id: &str,
    lens: &str,
    query: &str,
    case: &str,
) -> Vec<Value> {
    let answer = answers_answer(client, workload_id, lens, query).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListAnswers 200, got {answer:?}"
    );
    answer
        .body
        .get("AnswerSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The raw `ListAnswers` answer, for a case that asserts a REFUSAL rather than a page.
async fn answers_answer(client: &Client, workload_id: &str, lens: &str, query: &str) -> Answer {
    let suffix = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    client
        .send(
            "GET",
            &format!("/workloads/{workload_id}/lensReviews/{lens}/answers{suffix}"),
            None,
        )
        .await
}

/// The `QuestionId` of every summary of `summaries`, in the order the page reported them.
fn question_ids(summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .map(|summary| {
            summary
                .get("QuestionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The questions of the framework lens the profile `profile_arn` PRIORITIZES: the questions
/// of the pillars that profile's own selections name.
///
/// The profile is read back over HTTP and its selections run through the published mapping
/// (`state::prioritized_pillars_of`) rather than restated here, so the expectation follows
/// the profile template and the mapping instead of pinning one profile's answers.
async fn prioritized_question_ids(client: &Client, profile_arn: &str, case: &str) -> Vec<String> {
    let answer = client.get_profile(profile_arn, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetProfile 200, got {answer:?}"
    );
    let selections: BTreeMap<String, std::collections::BTreeSet<String>> = answer
        .body
        .get("Profile")
        .and_then(|profile| profile.get("ProfileQuestions"))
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
    let pillars = state::prioritized_pillars_of(&selections);
    state::FRAMEWORK_LENS_QUESTIONS
        .iter()
        .filter(|question| pillars.contains(question.pillar_id))
        .map(|question| question.question_id.to_string())
        .collect()
}

/// Record an answer selecting every best practice of one question of the framework lens, so
/// the question leaves the `UNANSWERED` bucket for `NONE`.
async fn answer_question(client: &Client, workload_id: &str, question_id: &str, case: &str) {
    let answered = client
        .send(
            "PATCH",
            &format!(
                "/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}/answers/{}",
                encode_path_segment(question_id)
            ),
            Some(json!({ "SelectedChoices": framework_choice_ids(question_id) })),
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected UpdateAnswer 200 for {question_id}, got {answered:?}"
    );
}

/// Rule 2: the prioritized roll-up exists exactly while a profile is associated, covers the
/// questions that profile prioritizes — a non-empty part of the review rather than all of it
/// — and moves with the answers recorded against those questions.
#[tokio::test]
async fn the_prioritized_roll_up_follows_the_association_and_the_recorded_answers() {
    let client = Client::new();
    let case = "the prioritized roll-up";
    let workload_name = "prioritized-rollup";
    let workload_id = created_workload(&client, workload_name, &[FRAMEWORK_LENS]).await;
    let (arn, _) = created_profile_with_text(
        &client,
        "prioritized-rollup",
        "prioritized rollup profile",
        "a profile whose review is prioritized",
    )
    .await;

    // Before the association there is no prioritized review to report, on any of the reads.
    let before = workload(&client, &workload_id, case).await;
    assert_eq!(
        counts(&before, "PrioritizedRiskCounts"),
        None,
        "case {case:?}: a workload with no profile reports no prioritized roll-up, got \
         {before:?}"
    );
    let review_before = lens_review(&client, &workload_id, FRAMEWORK_LENS, case).await;
    assert_eq!(
        counts(&review_before, "PrioritizedRiskCounts"),
        None,
        "case {case:?}: its lens review reports none either, got {review_before:?}"
    );
    // …and the per-question view agrees: nothing prioritizes a question of a review no
    // profile is associated with, so every question is reported non-prioritized…
    let unprofiled = listed_answers(&client, &workload_id, FRAMEWORK_LENS, "", case).await;
    assert_eq!(
        question_types(&unprofiled),
        vec!["NON_PRIORITIZED".to_string()],
        "case {case:?}: a review with no profile carries no prioritized question, got \
         {unprofiled:?}"
    );
    // …while the filter itself cannot be answered at all: a workload with no profile has no
    // prioritized review to narrow to, whichever value the filter carries.
    for priority in ["PRIORITIZED", "NONE"] {
        let refused = answers_answer(
            &client,
            &workload_id,
            FRAMEWORK_LENS,
            &format!("QuestionPriority={priority}"),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}/{priority}: expected HTTP 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code, "ValidationException",
            "case {case:?}/{priority}: expected ValidationException, got {refused:?}"
        );
        assert_eq!(
            member(&refused, "Message"),
            "[Validation] Cannot set QuestionPriority if workload is not associated with a \
             profile",
            "case {case:?}/{priority}: unexpected Message, got {refused:?}"
        );
    }

    let associated = associate(&client, &workload_id, &arn).await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: expected AssociateProfiles 200, got {associated:?}"
    );

    // What the association prioritizes: the questions of the pillars the profile's own
    // selections name — some of the review's questions, not all of them.
    let prioritized_ids = prioritized_question_ids(&client, &arn, case).await;
    let reviewed_questions = i64::try_from(state::FRAMEWORK_LENS_QUESTIONS.len()).unwrap_or(0);
    assert!(
        !prioritized_ids.is_empty()
            && i64::try_from(prioritized_ids.len()).unwrap_or(0) < reviewed_questions,
        "case {case:?}: a profile prioritizes a non-empty part of the review's \
         {reviewed_questions} questions, got {prioritized_ids:?}"
    );

    // The per-question view: `PRIORITIZED` selects exactly those questions and reports them
    // as prioritized, while `NONE` narrows nothing at all.
    let prioritized_page = listed_answers(
        &client,
        &workload_id,
        FRAMEWORK_LENS,
        "QuestionPriority=PRIORITIZED&MaxResults=50",
        case,
    )
    .await;
    assert_eq!(
        question_ids(&prioritized_page),
        prioritized_ids,
        "case {case:?}: the filter must select the questions the profile prioritizes, got \
         {prioritized_page:?}"
    );
    assert_eq!(
        question_types(&prioritized_page),
        vec!["PRIORITIZED".to_string()],
        "case {case:?}: each of them is reported prioritized, got {prioritized_page:?}"
    );
    assert_eq!(
        question_ids(
            &listed_answers(
                &client,
                &workload_id,
                FRAMEWORK_LENS,
                "QuestionPriority=NONE",
                case,
            )
            .await
        ),
        question_ids(&listed_answers(&client, &workload_id, FRAMEWORK_LENS, "", case).await),
        "case {case:?}: QuestionPriority=NONE narrows nothing"
    );
    let every_type = question_types(&listed_answers(
        &client,
        &workload_id,
        FRAMEWORK_LENS,
        "MaxResults=50",
        case,
    )
    .await);
    assert_eq!(
        every_type,
        vec!["NON_PRIORITIZED".to_string(), "PRIORITIZED".to_string()],
        "case {case:?}: the review carries both priorities, got {every_type:?}"
    );

    // With a profile associated the roll-up is reported, over the questions that profile
    // prioritizes, with one bucket for every published `Risk`.
    let profiled = workload(&client, &workload_id, case).await;
    let prioritized = counts(&profiled, "PrioritizedRiskCounts").unwrap_or_else(|| {
        panic!("case {case:?}: a profiled workload must report a prioritized roll-up, got {profiled:?}")
    });
    assert_eq!(
        prioritized.keys().cloned().collect::<Vec<String>>(),
        RISKS
            .iter()
            .map(|risk| (*risk).to_string())
            .collect::<Vec<String>>(),
        "case {case:?}: the prioritized roll-up carries one bucket per published Risk, got \
         {prioritized:?}"
    );
    let prioritized_count = i64::try_from(prioritized_ids.len()).unwrap_or(0);
    assert_eq!(
        prioritized.values().sum::<i64>(),
        prioritized_count,
        "case {case:?}: the roll-up counts the prioritized questions and no others, got \
         {prioritized:?}"
    );
    assert_eq!(
        counts(&profiled, "RiskCounts").unwrap_or_default().values().sum::<i64>(),
        reviewed_questions,
        "case {case:?}: the review's own roll-up still counts every question, got {profiled:?}"
    );
    assert_eq!(
        prioritized.get("UNANSWERED").copied(),
        Some(prioritized_count),
        "case {case:?}: nothing has been answered yet, so every prioritized question is \
         UNANSWERED, got {prioritized:?}"
    );

    // Answering a PRIORITIZED question moves the prioritized roll-up with it: the counts are
    // derived from the stored answers, not fixed when the profile was associated.
    let prioritized_question = prioritized_ids
        .first()
        .cloned()
        .expect("the profile prioritizes at least one question");
    answer_question(&client, &workload_id, &prioritized_question, case).await;

    let moved = workload(&client, &workload_id, case).await;
    let after = counts(&moved, "PrioritizedRiskCounts").unwrap_or_default();
    assert_eq!(
        after.get("UNANSWERED").copied(),
        Some(prioritized_count - 1),
        "case {case:?}: the answered question leaves the UNANSWERED bucket, got {after:?}"
    );
    assert_eq!(
        after.get("NONE").copied(),
        Some(1),
        "case {case:?}: a question with every best practice in place is rated NONE, got {after:?}"
    );

    // Answering a question the profile does NOT prioritize moves the review's own roll-up
    // and leaves the prioritized one exactly where it stood.
    let other_question = state::FRAMEWORK_LENS_QUESTIONS
        .iter()
        .map(|question| question.question_id.to_string())
        .find(|question_id| !prioritized_ids.contains(question_id))
        .expect("the review asks a question the profile does not prioritize");
    answer_question(&client, &workload_id, &other_question, case).await;
    let unprioritized_answer = workload(&client, &workload_id, case).await;
    assert_eq!(
        counts(&unprioritized_answer, "PrioritizedRiskCounts"),
        Some(after.clone()),
        "case {case:?}: an answer outside the prioritized review must not move its roll-up, \
         got {unprioritized_answer:?}"
    );
    assert_eq!(
        counts(&unprioritized_answer, "RiskCounts")
            .unwrap_or_default()
            .get("NONE")
            .copied(),
        Some(2),
        "case {case:?}: the review's own roll-up counts both answers, got \
         {unprioritized_answer:?}"
    );

    // The review of the lens, each of its pillar summaries and the listing all report the
    // prioritized roll-up of the question set they are about.
    let review = lens_review(&client, &workload_id, FRAMEWORK_LENS, case).await;
    assert_eq!(
        counts(&review, "PrioritizedRiskCounts"),
        Some(after.clone()),
        "case {case:?}: the lens review reports its own prioritized roll-up, got {review:?}"
    );
    let pillars = review
        .get("PillarReviewSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !pillars.is_empty(),
        "case {case:?}: the review must summarise its pillars, got {review:?}"
    );
    let mut pillar_total = 0;
    for pillar in &pillars {
        let pillar_counts = counts(pillar, "PrioritizedRiskCounts").unwrap_or_else(|| {
            panic!("case {case:?}: a pillar of a profiled review reports one too, got {pillar:?}")
        });
        let pillar_id = pillar
            .get("PillarId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let prioritizes_pillar = state::FRAMEWORK_LENS_QUESTIONS.iter().any(|question| {
            question.pillar_id == pillar_id
                && prioritized_ids.contains(&question.question_id.to_string())
        });
        if prioritizes_pillar {
            assert_eq!(
                Some(pillar_counts.clone()),
                counts(pillar, "RiskCounts"),
                "case {case:?}: a prioritized pillar's two roll-ups must agree, got {pillar:?}"
            );
        } else {
            assert_eq!(
                pillar_counts.values().sum::<i64>(),
                0,
                "case {case:?}: no question of pillar {pillar_id} is prioritized, so its \
                 prioritized roll-up counts nothing, got {pillar:?}"
            );
        }
        pillar_total += pillar_counts.values().sum::<i64>();
    }
    assert_eq!(
        pillar_total, prioritized_count,
        "case {case:?}: the pillars' prioritized roll-ups cover the prioritized questions, got \
         {pillars:?}"
    );
    for listed in listed_lens_reviews(&client, &workload_id, case).await {
        assert_eq!(
            counts(&listed, "PrioritizedRiskCounts"),
            Some(after.clone()),
            "case {case:?}: a listed review reports the prioritized roll-up too, got {listed:?}"
        );
    }
    let summary = listed_workload(&client, workload_name, case).await;
    assert_eq!(
        counts(&summary, "PrioritizedRiskCounts"),
        Some(after),
        "case {case:?}: a listed workload reports the prioritized roll-up too, got {summary:?}"
    );

    // Removing the association removes the prioritized review with it: there is no profile
    // left to prioritize anything.
    let removed = disassociate(&client, &workload_id, &arn).await;
    assert_eq!(
        removed.status, 200,
        "case {case:?}: expected DisassociateProfiles 200, got {removed:?}"
    );
    let detached = workload(&client, &workload_id, case).await;
    assert_eq!(
        counts(&detached, "PrioritizedRiskCounts"),
        None,
        "case {case:?}: a workload whose profile was removed reports no prioritized roll-up, \
         got {detached:?}"
    );
    let detached_review = lens_review(&client, &workload_id, FRAMEWORK_LENS, case).await;
    assert_eq!(
        counts(&detached_review, "PrioritizedRiskCounts"),
        None,
        "case {case:?}: its lens review reports none either, got {detached_review:?}"
    );
    let detached_page = listed_answers(&client, &workload_id, FRAMEWORK_LENS, "", case).await;
    assert_eq!(
        question_types(&detached_page),
        vec!["NON_PRIORITIZED".to_string()],
        "case {case:?}: its questions are no longer prioritized, got {detached_page:?}"
    );
    let refused = answers_answer(
        &client,
        &workload_id,
        FRAMEWORK_LENS,
        "QuestionPriority=PRIORITIZED",
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: the filter is refused again once the profile is detached, got \
         {refused:?}"
    );
}

/// The `QuestionType` every summary of `summaries` carries, as a set, so a case asserts the
/// priority of the whole page rather than of one row.
fn question_types(summaries: &[Value]) -> Vec<String> {
    let mut types: Vec<String> = summaries
        .iter()
        .map(|summary| {
            summary
                .get("QuestionType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    types.sort();
    types.dedup();
    types
}

/// Rule 1: every read that reports an association reports the associated profile's own name
/// and description beside the ARN and the pinned version, whatever that profile's text.
#[tokio::test]
async fn an_association_reports_the_associated_profiles_own_name_and_description() {
    // The rows differ along the profile's own text — the published `@length(3, 100)` bounds
    // of `ProfileName` and `ProfileDescription` from both ends, and a name a caller would
    // actually write — because what the association carries is that text, read from the
    // profile rather than from the association request.
    let rows = [
        ProfileTextCase {
            case: "text at the published minimum length",
            name: || "abc".to_string(),
            description: || "xyz".to_string(),
        },
        ProfileTextCase {
            case: "text at the published maximum length",
            name: || "n".repeat(100),
            description: || "d".repeat(100),
        },
        ProfileTextCase {
            case: "text carrying punctuation and spaces",
            name: || "Prod & core (tier 1)".to_string(),
            description: || "Reviews of the production tier, EU + US.".to_string(),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let client = Client::new();
        let profile_name = (row.name)();
        let profile_description = (row.description)();
        let workload_name = format!("profile-text-workload-{index}");
        let workload_id =
            created_workload(&client, &workload_name, &[FRAMEWORK_LENS, SECOND_LENS]).await;
        let (arn, version) = created_profile_with_text(
            &client,
            &format!("profile-text-{index}"),
            &profile_name,
            &profile_description,
        )
        .await;

        let associated = associate(&client, &workload_id, &arn).await;
        assert_eq!(
            associated.status, 200,
            "case {:?}: expected AssociateProfiles 200, got {associated:?}",
            row.case
        );

        // The one association every read of this workload has to report.
        let expected = vec![json!({
            "ProfileArn": arn,
            "ProfileVersion": version,
            "ProfileName": profile_name,
            "ProfileDescription": profile_description,
        })];

        let read = workload(&client, &workload_id, row.case).await;
        assert_eq!(
            profiles(&read),
            expected,
            "case {:?}: GetWorkload must report the profile's own name and description, got \
             {read:?}",
            row.case
        );
        let summary = listed_workload(&client, &workload_name, row.case).await;
        assert_eq!(
            profiles(&summary),
            expected,
            "case {:?}: a listed workload must report the same association, got {summary:?}",
            row.case
        );
        for lens in [FRAMEWORK_LENS, SECOND_LENS] {
            let review = lens_review(&client, &workload_id, lens, row.case).await;
            assert_eq!(
                profiles(&review),
                expected,
                "case {:?}: the review of lens {lens:?} must report the same association, got \
                 {review:?}",
                row.case
            );
        }
        let listed = listed_lens_reviews(&client, &workload_id, row.case).await;
        assert_eq!(
            listed.len(),
            2,
            "case {:?}: the workload must list one review per lens, got {listed:?}",
            row.case
        );
        for listed_review in &listed {
            assert_eq!(
                profiles(listed_review),
                expected,
                "case {:?}: a listed review must report the same association, got \
                 {listed_review:?}",
                row.case
            );
        }
        let frozen = milestone_workload(&client, &workload_id, row.case).await;
        assert_eq!(
            profiles(&frozen),
            expected,
            "case {:?}: the workload a milestone froze must report the same association, got \
             {frozen:?}",
            row.case
        );

        // The text comes from the PROFILE: the profile reads back carrying exactly what the
        // association reports, so neither read invented it.
        let profile = client.get_profile(&arn, Some(&version)).await;
        assert_eq!(
            profile.status, 200,
            "case {:?}: expected GetProfile 200, got {profile:?}",
            row.case
        );
        let stored = profile.body.get("Profile").cloned().unwrap_or(Value::Null);
        assert_eq!(
            (
                stored.get("ProfileName").and_then(Value::as_str),
                stored.get("ProfileDescription").and_then(Value::as_str),
            ),
            (
                Some(profile_name.as_str()),
                Some(profile_description.as_str())
            ),
            "case {:?}: the association must report the stored profile's text, got {stored:?}",
            row.case
        );
    }
}

