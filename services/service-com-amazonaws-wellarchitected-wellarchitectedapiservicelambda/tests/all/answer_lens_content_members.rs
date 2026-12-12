// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the members an answer payload of this service carries for the
//! LENS CONTENT of a question or a choice, and for the state a read of a review reports
//! itself against.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded request:
//!
//! 1. The question-level documents of an answer (`Answer$ImprovementPlanUrl`,
//!    `$HelpfulResourceUrl`, the same two of `ReviewTemplateAnswer`, and
//!    `ImprovementSummary$ImprovementPlanUrl`) are reported by every path that answers one:
//!    the document the lens serves where it serves one, and the EMPTY STRING where the lens
//!    serves none. Rows differ along the lens the review is of — a lens whose content is
//!    published, a lens whose question set this emulator authored, and imported lenses that
//!    declare a question-level resource with a URL, one without a URL and none at all.
//! 2. `Choice$Description` follows the same rule on every path that projects a question's
//!    choice catalog: the prose the lens publishes for the best practice, and the empty
//!    string for a lens that publishes none — including the terminal choice, which is not a
//!    best practice.
//! 3. `GetLensReview` reports the `MilestoneNumber` of the workload state it answers: the
//!    milestone the request names, and for a read of the LIVE review the number the
//!    workload's next milestone will take. A workload that has recorded none is at no
//!    milestone and reports none.
//! 4. A review template's answer reports the acknowledgement state of the lens upgrade it
//!    is waiting on: once `UpgradeReviewTemplateLensReview` has moved the review to a later
//!    version of its lens, every answer of that review reports it, and an answer of a
//!    review nothing has moved reports no such state at all.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client, the workload and review-template seeding are the shared
//! `super::workload_harness`; the lens import and publish helpers are the ones
//! `super::custom_lens_import` and `super::custom_lens_versions` already spell.

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::custom_lens_import::{import, imported_arn, lens_document};
use super::custom_lens_versions::create_version;
use super::workload_harness::{
    created_id, encode_path_segment, minimal_create, review_template, Answer, Client,
};

/// The alias of the AWS-official lens this emulator publishes the content of.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// One question of that lens, in its own pillar.
const FRAMEWORK_QUESTION: &str = "organization-priorities";

/// An AWS-official lens whose question set this emulator AUTHORED: it publishes no question
/// description, no document and no prose for a best practice.
const AUTHORED_LENS: &str = "serverless";

/// One question of that lens.
const AUTHORED_QUESTION: &str = "serverless-ops-01";

/// The question and the first choice a document built by
/// `super::custom_lens_import::lens_document` with one `governance` pillar defines.
const CUSTOM_QUESTION: &str = "governance_q0";
const CUSTOM_CHOICE: &str = "governance_q0_c0";

/// The URL a row that declares a question-level helpful resource writes into its lens
/// document — an independent expectation, not a value read back out of the crate.
const DECLARED_RESOURCE_URL: &str = "https://example.invalid/lens/governance-resources.html";

/// What the two document members of an answer must carry for the question under test.
#[derive(Debug, Clone, Copy)]
enum Documents {
    /// The lens serves neither document for the question, so both members carry the empty
    /// string — present, and saying that the lens sets nothing there.
    Empty,
    /// The lens document declares a question-level helpful resource at this URL. The lens
    /// JSON format declares no question-level improvement plan (that content is per
    /// choice), so the improvement-plan member is empty.
    Declared(&'static str),
    /// The lens publishes its own content, so each member addresses the question's own
    /// document under that lens's content release.
    Published,
}

/// The lens a row reviews: one AWS-official lens by alias, or a custom lens imported from
/// a document and published as a version.
enum Lens {
    Official(&'static str),
    Imported(Value),
}

/// Resolve a row's lens to the `LensAlias` a request names it by: the alias itself for an
/// official lens, and the minted ARN of a freshly imported and published lens for a custom
/// one.
async fn lens_under_test(client: &Client, case: &str, lens: &Lens) -> String {
    match lens {
        Lens::Official(alias) => (*alias).to_string(),
        Lens::Imported(document) => {
            let imported =
                import(client, &document.to_string(), None, &format!("imp-{case}"), None).await;
            let arn = imported_arn(&imported, case);
            let published = create_version(client, &arn, "1.0", Some(true), &format!("pub-{case}"))
                .await;
            assert_eq!(
                published.status, 200,
                "case {case:?}: expected CreateLensVersion 200, got {published:?}"
            );
            arn
        }
    }
}

/// `GetAnswer`: `GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers/{QuestionId}`.
async fn get_answer(client: &Client, workload_id: &str, lens: &str, question_id: &str) -> Answer {
    client
        .send(
            "GET",
            &format!(
                "/workloads/{}/lensReviews/{}/answers/{}",
                encode_path_segment(workload_id),
                encode_path_segment(lens),
                encode_path_segment(question_id)
            ),
            None,
        )
        .await
}

/// `UpdateAnswer`: the same path with `PATCH`.
async fn update_answer(
    client: &Client,
    workload_id: &str,
    lens: &str,
    question_id: &str,
    body: Value,
) -> Answer {
    client
        .send(
            "PATCH",
            &format!(
                "/workloads/{}/lensReviews/{}/answers/{}",
                encode_path_segment(workload_id),
                encode_path_segment(lens),
                encode_path_segment(question_id)
            ),
            Some(body),
        )
        .await
}

/// `ListAnswers`: `GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers`.
async fn list_answers(client: &Client, workload_id: &str, lens: &str) -> Answer {
    client
        .send(
            "GET",
            &format!(
                "/workloads/{}/lensReviews/{}/answers",
                encode_path_segment(workload_id),
                encode_path_segment(lens)
            ),
            None,
        )
        .await
}

/// `ListLensReviewImprovements`:
/// `GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/improvements`.
async fn list_improvements(client: &Client, workload_id: &str, lens: &str) -> Answer {
    client
        .send(
            "GET",
            &format!(
                "/workloads/{}/lensReviews/{}/improvements",
                encode_path_segment(workload_id),
                encode_path_segment(lens)
            ),
            None,
        )
        .await
}

/// `GetLensReview`: `GET /workloads/{WorkloadId}/lensReviews/{LensAlias}`, with the optional
/// `MilestoneNumber` bound to the query string.
async fn get_lens_review(
    client: &Client,
    workload_id: &str,
    lens: &str,
    milestone: Option<i64>,
) -> Answer {
    let suffix = milestone
        .map(|number| format!("?MilestoneNumber={number}"))
        .unwrap_or_default();
    client
        .send(
            "GET",
            &format!(
                "/workloads/{}/lensReviews/{}{suffix}",
                encode_path_segment(workload_id),
                encode_path_segment(lens)
            ),
            None,
        )
        .await
}

/// `CreateMilestone`: `POST /workloads/{WorkloadId}/milestones`.
async fn create_milestone(client: &Client, workload_id: &str, name: &str) -> Answer {
    client
        .send(
            "POST",
            &format!("/workloads/{}/milestones", encode_path_segment(workload_id)),
            Some(json!({ "MilestoneName": name, "ClientRequestToken": format!("tok-{name}") })),
        )
        .await
}

/// `UpgradeReviewTemplateLensReview`:
/// `PUT /reviewTemplates/{TemplateArn}/lensReviews/{LensAlias}/upgrade`.
async fn upgrade_template_review(client: &Client, template_arn: &str, lens: &str) -> Answer {
    client
        .send(
            "PUT",
            &format!(
                "/reviewTemplates/{}/lensReviews/{}/upgrade",
                encode_path_segment(template_arn),
                encode_path_segment(lens)
            ),
            None,
        )
        .await
}

/// A workload reviewing `lens`, by its minted `WorkloadId`.
async fn workload_reviewing(client: &Client, lens: &str, case: &str) -> String {
    let mut request = minimal_create(&format!("wl-{case}"), &format!("tok-wl-{case}"));
    request["Lenses"] = json!([lens]);
    created_id(&client.create(request).await, case)
}

/// The `Answer` object of a 200 answer payload.
fn answer_of(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {answer:?}"
    );
    answer
        .body
        .get("Answer")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the payload must carry an Answer, got {answer:?}"))
}

/// One string member of a JSON object, absent when the object does not carry it.
fn text(value: &Value, member: &str) -> Option<String> {
    value
        .get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The `Description` every entry of a projected `Choices` catalog carries, by `ChoiceId` —
/// `None` where the entry does not carry the member at all.
fn descriptions_by_choice(value: &Value, case: &str) -> Vec<(String, Option<String>)> {
    value
        .get("Choices")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the projection must carry Choices, got {value:?}"))
        .iter()
        .map(|choice| {
            (
                text(choice, "ChoiceId").unwrap_or_else(|| {
                    panic!("case {case:?}: a choice must carry its ChoiceId, got {choice:?}")
                }),
                text(choice, "Description"),
            )
        })
        .collect()
}

/// The summary `ListAnswers` / `ListReviewTemplateAnswers` reports for one question.
fn summary_of(answer: &Answer, question_id: &str, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {answer:?}"
    );
    answer
        .body
        .get("AnswerSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the page must carry AnswerSummaries, got {answer:?}"))
        .iter()
        .find(|summary| text(summary, "QuestionId").as_deref() == Some(question_id))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the page must report {question_id:?}, got {answer:?}"))
}

/// Rule 1: every path that answers with one answer of a question reports both of the
/// question's document members — the lens's own document, or the empty string where the
/// lens serves none.
#[tokio::test]
async fn an_answers_question_documents_are_reported_empty_where_the_lens_serves_none() {
    // (case, the lens the review is of, QuestionId, a ChoiceId of it, the expectation)
    let rows: [(&str, Lens, &str, &str, Documents); 5] = [
        (
            "published-content",
            Lens::Official(FRAMEWORK_LENS),
            FRAMEWORK_QUESTION,
            "ops_priorities_ext_cust_needs",
            Documents::Published,
        ),
        (
            "authored-content",
            Lens::Official(AUTHORED_LENS),
            AUTHORED_QUESTION,
            "serverless-ops-01-bp-01",
            Documents::Empty,
        ),
        (
            "declared-resource-with-a-url",
            Lens::Imported(question_resource_lens(
                "Lens declaring a resource",
                Some(json!({ "displayText": "What this question is about", "url": DECLARED_RESOURCE_URL })),
            )),
            CUSTOM_QUESTION,
            CUSTOM_CHOICE,
            Documents::Declared(DECLARED_RESOURCE_URL),
        ),
        (
            "declared-resource-without-a-url",
            Lens::Imported(question_resource_lens(
                "Lens declaring a text-only resource",
                Some(json!({ "displayText": "What this question is about" })),
            )),
            CUSTOM_QUESTION,
            CUSTOM_CHOICE,
            Documents::Empty,
        ),
        (
            "no-declared-resource",
            Lens::Imported(question_resource_lens("Lens declaring no resource", None)),
            CUSTOM_QUESTION,
            CUSTOM_CHOICE,
            Documents::Empty,
        ),
    ];

    for (case, lens, question_id, choice_id, expected) in rows {
        let client = Client::new();
        let alias = lens_under_test(&client, case, &lens).await;
        let workload_id = workload_reviewing(&client, &alias, case).await;
        let template_arn = review_template(&client, &format!("tpl-{case}"), &[alias.as_str()]).await;
        let selection = json!({ "SelectedChoices": [choice_id] });

        let projections = [
            (
                "GetAnswer",
                answer_of(&get_answer(&client, &workload_id, &alias, question_id).await, case),
            ),
            (
                "UpdateAnswer",
                answer_of(
                    &update_answer(
                        &client,
                        &workload_id,
                        &alias,
                        question_id,
                        selection.clone(),
                    )
                    .await,
                    case,
                ),
            ),
            (
                "GetReviewTemplateAnswer",
                answer_of(
                    &client
                        .get_review_template_answer(&template_arn, &alias, question_id)
                        .await,
                    case,
                ),
            ),
            (
                "UpdateReviewTemplateAnswer",
                answer_of(
                    &client
                        .update_review_template_answer(
                            &template_arn,
                            &alias,
                            question_id,
                            selection.clone(),
                        )
                        .await,
                    case,
                ),
            ),
        ];

        for (path, answer) in projections {
            let case = format!("{case}/{path}");
            let helpful = text(&answer, "HelpfulResourceUrl");
            let improvement = text(&answer, "ImprovementPlanUrl");
            match expected {
                Documents::Empty => assert_eq!(
                    (helpful.as_deref(), improvement.as_deref()),
                    (Some(""), Some("")),
                    "case {case:?}: a lens that serves no document reports both members \
                     empty, got {answer:?}"
                ),
                Documents::Declared(url) => assert_eq!(
                    (helpful.as_deref(), improvement.as_deref()),
                    (Some(url), Some("")),
                    "case {case:?}: the helpful resource is the document's own and the lens \
                     declares no question-level improvement plan, got {answer:?}"
                ),
                Documents::Published => {
                    for (member, url) in [
                        ("HelpfulResourceUrl", helpful.as_deref()),
                        ("ImprovementPlanUrl", improvement.as_deref()),
                    ] {
                        let url = url.unwrap_or_else(|| {
                            panic!("case {case:?}: {member} must be reported, got {answer:?}")
                        });
                        assert!(
                            url.starts_with("https://") && url.contains(question_id),
                            "case {case:?}: {member} must address the question's own \
                             published document, got {url:?}"
                        );
                    }
                }
            }
        }
    }
}

/// A one-pillar, one-question, two-choice lens document whose question declares `resource`
/// as its `helpfulResource` — the question-level content of the lens JSON format
/// specification (`super::custom_lens_import::lens_document` declares none).
fn question_resource_lens(name: &str, resource: Option<Value>) -> Value {
    let mut document = lens_document(name, None, &[("governance", 1, 2)]);
    if let Some(resource) = resource {
        document["pillars"][0]["questions"][0]["helpfulResource"] = resource;
    }
    document
}

/// Rule 2: every projection of a question's choice catalog reports each choice's
/// `Description` — the lens's published prose, and the empty string where the lens publishes
/// none for that choice.
///
/// The rows are a question of the lens whose content is published, one of a lens whose
/// question set this emulator authored, and an imported lens's question: the lens JSON
/// format specification declares no per-choice prose, so a custom lens publishes none.
#[tokio::test]
async fn every_choice_reports_a_description_empty_where_the_lens_publishes_no_prose() {
    // (case, the lens, QuestionId, a ChoiceId of it, whether the lens publishes its prose)
    let rows: [(&str, Lens, &str, &str, bool); 3] = [
        (
            "published-prose",
            Lens::Official(FRAMEWORK_LENS),
            FRAMEWORK_QUESTION,
            "ops_priorities_ext_cust_needs",
            true,
        ),
        (
            "authored-content",
            Lens::Official(AUTHORED_LENS),
            AUTHORED_QUESTION,
            "serverless-ops-01-bp-01",
            false,
        ),
        (
            "imported-lens",
            Lens::Imported(lens_document(
                "Lens whose choices carry no prose",
                None,
                &[("governance", 1, 2)],
            )),
            CUSTOM_QUESTION,
            CUSTOM_CHOICE,
            false,
        ),
    ];

    for (case, lens, question_id, choice_id, publishes_prose) in rows {
        let client = Client::new();
        let alias = lens_under_test(&client, case, &lens).await;
        let workload_id = workload_reviewing(&client, &alias, case).await;
        let template_arn = review_template(&client, &format!("tpl-{case}"), &[alias.as_str()]).await;
        let selection = json!({ "SelectedChoices": [choice_id] });

        let read = get_answer(&client, &workload_id, &alias, question_id).await;
        let written = update_answer(
            &client,
            &workload_id,
            &alias,
            question_id,
            selection.clone(),
        )
        .await;
        let listed = list_answers(&client, &workload_id, &alias).await;
        let template_read = client
            .get_review_template_answer(&template_arn, &alias, question_id)
            .await;
        let template_listed = client
            .list_review_template_answers(&template_arn, &alias, "")
            .await;

        let projections = [
            ("GetAnswer", answer_of(&read, case)),
            ("UpdateAnswer", answer_of(&written, case)),
            ("ListAnswers", summary_of(&listed, question_id, case)),
            ("GetReviewTemplateAnswer", answer_of(&template_read, case)),
            (
                "ListReviewTemplateAnswers",
                summary_of(&template_listed, question_id, case),
            ),
        ];

        for (path, projection) in projections {
            let case = format!("{case}/{path}");
            let reported = descriptions_by_choice(&projection, &case);
            assert!(
                !reported.is_empty(),
                "case {case:?}: the question must offer choices, got {projection:?}"
            );
            for (id, description) in &reported {
                let description = description.as_deref().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: every choice reports its Description, got {reported:?}"
                    )
                });
                // The terminal choice is not a best practice, so no lens publishes prose
                // for it; a lens that publishes no prose at all publishes none for any of
                // its choices.
                let terminal = id.ends_with(state::NONE_OF_THESE_ID_SUFFIX);
                if publishes_prose && !terminal {
                    assert!(
                        !description.is_empty(),
                        "case {case:?}: the lens publishes prose for {id:?}, got \
                         {description:?}"
                    );
                } else {
                    assert!(
                        description.is_empty(),
                        "case {case:?}: no prose is published for {id:?}, so the member \
                         carries none, got {description:?}"
                    );
                }
            }
        }
    }
}

/// Rule 1, on the improvement plan of a lens review: an `ImprovementSummary` reports the
/// question's improvement-plan document, empty where the lens serves none.
///
/// The rows are a lens whose content is published and an imported lens, which declares its
/// remediation per CHOICE and so serves no question-level document.
#[tokio::test]
async fn an_improvement_summary_reports_the_questions_improvement_plan_document() {
    // (case, the lens, QuestionId, the choices an at-risk answer records as in place,
    //  whether the lens serves the question's document)
    let rows: [(&str, Lens, &str, &[&str], bool); 2] = [
        (
            "published-content",
            Lens::Official(FRAMEWORK_LENS),
            FRAMEWORK_QUESTION,
            // The terminal choice: the answer that none of the question's best practices
            // are in place, which is what leaves the question at risk.
            &["ops_priorities_no"],
            true,
        ),
        (
            "imported-lens",
            Lens::Imported(lens_document(
                "Lens with a per-choice plan",
                None,
                &[("governance", 1, 2)],
            )),
            CUSTOM_QUESTION,
            // One of the question's two choices: the lens's own risk rules clear the
            // question only when every one of them is in place.
            &[CUSTOM_CHOICE],
            false,
        ),
    ];

    for (case, lens, question_id, in_place, serves_document) in rows {
        let client = Client::new();
        let alias = lens_under_test(&client, case, &lens).await;
        let workload_id = workload_reviewing(&client, &alias, case).await;

        // An answer that leaves best practices out is at risk, which is what puts the
        // question in the review's improvement plan.
        let written = update_answer(
            &client,
            &workload_id,
            &alias,
            question_id,
            json!({ "SelectedChoices": in_place }),
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected UpdateAnswer 200, got {written:?}"
        );

        let listed = list_improvements(&client, &workload_id, &alias).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListLensReviewImprovements 200, got {listed:?}"
        );
        let summary = listed
            .body
            .get("ImprovementSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the page must carry ImprovementSummaries, got {listed:?}")
            })
            .iter()
            .find(|summary| text(summary, "QuestionId").as_deref() == Some(question_id))
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the at-risk question must be listed, got {listed:?}")
            });

        let url = text(&summary, "ImprovementPlanUrl").unwrap_or_else(|| {
            panic!("case {case:?}: ImprovementPlanUrl must be reported, got {summary:?}")
        });
        if serves_document {
            assert!(
                url.starts_with("https://") && url.contains(question_id),
                "case {case:?}: the summary must address the question's own published \
                 document, got {url:?}"
            );
        } else {
            assert!(
                url.is_empty(),
                "case {case:?}: a lens that serves no such document reports the member \
                 empty, got {url:?}"
            );
        }
    }
}

/// Rule 3: the `MilestoneNumber` a lens review read reports.
#[tokio::test]
async fn a_lens_review_read_reports_the_milestone_the_state_it_answers_is_at() {
    // (case, milestones recorded before the read, the MilestoneNumber the request names,
    //  the number the read must report)
    let rows: [(&str, usize, Option<i64>, Option<i64>); 5] = [
        ("no-milestone-live-read", 0, None, None),
        ("one-milestone-live-read", 1, None, Some(2)),
        ("two-milestones-live-read", 2, None, Some(3)),
        ("scoped-to-the-first", 2, Some(1), Some(1)),
        ("scoped-to-the-last", 2, Some(2), Some(2)),
    ];

    for (case, milestones, requested, expected) in rows {
        let client = Client::new();
        let workload_id = workload_reviewing(&client, FRAMEWORK_LENS, case).await;
        for number in 1..=milestones {
            let recorded =
                create_milestone(&client, &workload_id, &format!("{case}-milestone-{number}")).await;
            assert_eq!(
                recorded.status, 200,
                "case {case:?}: expected CreateMilestone 200, got {recorded:?}"
            );
        }

        let answer = get_lens_review(&client, &workload_id, FRAMEWORK_LENS, requested).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected GetLensReview 200, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("MilestoneNumber").and_then(Value::as_i64),
            expected,
            "case {case:?}: expected MilestoneNumber {expected:?}, got {answer:?}"
        );
    }
}

/// Rule 4: a review template's answer reports the lens upgrade nothing has acknowledged,
/// and reports no such state while nothing has upgraded the review.
///
/// The question under test is read and written both before and after the upgrade, and both
/// an ANSWERED and an unanswered question of the review are read after it: the upgrade is
/// of the REVIEW, so every answer of it is waiting on the same acknowledgement.
#[tokio::test]
async fn a_review_template_answer_reports_an_unacknowledged_lens_upgrade() {
    let client = Client::new();
    let case = "template-lens-upgrade";
    let document = lens_document(
        "Lens a template reviews",
        None,
        &[("governance", 2, 2)],
    );
    let alias = lens_under_test(&client, case, &Lens::Imported(document.clone())).await;
    let template_arn = review_template(&client, &format!("tpl-{case}"), &[alias.as_str()]).await;

    // The answered question of the review, and a second question nothing answers.
    let answered = CUSTOM_QUESTION;
    let unanswered = "governance_q1";
    let written = client
        .update_review_template_answer(
            &template_arn,
            &alias,
            answered,
            json!({ "SelectedChoices": [CUSTOM_CHOICE] }),
        )
        .await;
    assert_eq!(
        text(&answer_of(&written, case), "Status"),
        None,
        "case {case:?}: a review nothing has upgraded reports no upgrade state, got \
         {written:?}"
    );

    // An upgrade with nothing to move leaves the review where it is, so there is still no
    // upgrade to acknowledge.
    let nothing_to_move = upgrade_template_review(&client, &template_arn, &alias).await;
    assert_eq!(
        nothing_to_move.status, 200,
        "case {case:?}: expected UpgradeReviewTemplateLensReview 200, got {nothing_to_move:?}"
    );
    let read = client
        .get_review_template_answer(&template_arn, &alias, answered)
        .await;
    assert_eq!(
        text(&answer_of(&read, case), "Status"),
        None,
        "case {case:?}: an upgrade that moved no review acknowledges nothing, got {read:?}"
    );

    // A later version of the lens, and the upgrade that moves the review onto it.
    let reimported = import(
        &client,
        &document.to_string(),
        Some(&alias),
        &format!("reimport-{case}"),
        None,
    )
    .await;
    assert_eq!(
        reimported.status, 200,
        "case {case:?}: the update import must be accepted, got {reimported:?}"
    );
    let published = create_version(
        &client,
        &alias,
        "2.0",
        Some(true),
        &format!("pub2-{case}"),
    )
    .await;
    assert_eq!(
        published.status, 200,
        "case {case:?}: publishing the later version must succeed, got {published:?}"
    );
    let upgraded = upgrade_template_review(&client, &template_arn, &alias).await;
    assert_eq!(
        upgraded.status, 200,
        "case {case:?}: expected UpgradeReviewTemplateLensReview 200, got {upgraded:?}"
    );

    // Every answer of the upgraded review reports the upgrade, on the read and on the write
    // alike, whether or not the template has answered the question.
    let after_read = client
        .get_review_template_answer(&template_arn, &alias, answered)
        .await;
    let after_unanswered = client
        .get_review_template_answer(&template_arn, &alias, unanswered)
        .await;
    let after_write = client
        .update_review_template_answer(
            &template_arn,
            &alias,
            answered,
            json!({ "Notes": "re-confirmed against the later version" }),
        )
        .await;
    for (path, answer) in [
        ("GetReviewTemplateAnswer/answered", &after_read),
        ("GetReviewTemplateAnswer/unanswered", &after_unanswered),
        ("UpdateReviewTemplateAnswer", &after_write),
    ] {
        let case = format!("{case}/{path}");
        assert_eq!(
            text(&answer_of(answer, &case), "Status").as_deref(),
            // The wire value AWS answers such an answer with, spelled out here rather than
            // read back out of the crate.
            Some("Unacknowledged"),
            "case {case:?}: an upgraded review's answer reports the upgrade nothing has \
             acknowledged, got {answer:?}"
        );
    }

    // The upgrade is of ONE review: a second template whose lens review nothing has moved
    // reports no upgrade state, however many versions the lens has published.
    let untouched = review_template(&client, &format!("tpl2-{case}"), &[alias.as_str()]).await;
    let fresh = client
        .get_review_template_answer(&untouched, &alias, answered)
        .await;
    assert_eq!(
        text(&answer_of(&fresh, case), "Status"),
        None,
        "case {case:?}: a review applied at the lens's latest version is waiting on no \
         upgrade, got {fresh:?}"
    );
}
