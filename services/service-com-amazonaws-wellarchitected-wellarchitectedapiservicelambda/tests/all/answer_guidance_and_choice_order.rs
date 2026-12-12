// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the two readings every projection of an answer shares: WHERE a
//! guidance document it points at is fetched, and in WHICH ORDER it reports the per-choice
//! answers of the question.
//!
//! The rules these pin, over TABLES of inputs rather than one recorded request:
//!
//! 1. A URL a response hands a client to fetch later is addressed at the endpoint THAT
//!    request reached this emulator at — `Answer$HelpfulResourceUrl`,
//!    `$ImprovementPlanUrl`, their `ReviewTemplateAnswer` twins and
//!    `ImprovementSummary$ImprovementPlanUrl` — never at a documentation host of AWS's own,
//!    which nothing inside the emulated account resolves. The rows differ along the endpoint
//!    the request states it dialled: none at all, a loopback address with a port, a host an
//!    operator points a client at, one of AWS's own service hosts, and the address a
//!    forwarding front end states the client dialled IT at.
//! 2. `Answer$ChoiceAnswers` / `ReviewTemplateAnswer$ChoiceAnswers` (and the
//!    `ChoiceAnswerSummaries` a listing reports) hold one entry per choice the answer
//!    ANSWERS, ordered by the status each carries in the order `ChoiceStatus` declares its
//!    members — the choices in place first, then the ones recorded as not applying — with
//!    the lens's own choice order standing inside each group. The rows differ along which
//!    statuses the answer records, where in the lens's order they sit and how many of each
//!    there are, over three questions of the lens.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{
    created_id, encode_path_segment, framework_choice_ids, minimal_create,
    review_template as template, Answer, Client,
};

/// The alias of the AWS Well-Architected Framework lens, whose question content this
/// service publishes — so its questions are the ones that carry a guidance document.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The base URL this emulator announces itself at for a request that states no endpoint of
/// its own: an emulator served on no port, which is what `ctx.endpoint()` answers a handler
/// in this harness.
const UNSERVED_BASE: &str = smithy_server_runtime::UNSERVED_URL_BASE;

/// The PATH a lens's per-question guidance document is addressed at, spelled out here in
/// full rather than assembled from the crate's own constants, so this suite pins the FORM:
/// the `_aws` namespace segment, the lens-guidance plane behind it, the `TypeII/en` segments
/// and the `.en.html` extension are the same for every one of them, and the lens's content
/// release, its alias, the `QuestionId` and which of the two documents it is are what vary.
///
/// SOURCE: the document addresses this service reports for a question of a lens AWS
/// publishes; the Smithy model states no URL for `Answer$HelpfulResourceUrl` or
/// `$ImprovementPlanUrl` (`smithy_query(query="shape", shape="Answer")`), so only the
/// length bound is modelled and the address is this service's own.
fn guidance_path(release: &str, alias: &str, question_id: &str, document: &str) -> String {
    format!(
        "/_aws/wellarchitected-lens-guidance/{release}/TypeII/en/{alias}/\
         {alias}.{question_id}.{document}.en.html"
    )
}

/// The release of the framework lens's content its documents are addressed under, read off
/// the catalog row that content IS (the row itself is pinned by
/// `super::official_lens_catalog`).
fn framework_release() -> &'static str {
    state::framework_lens()
        .content_release
        .expect("the framework lens publishes its question content")
}

/// One member of an answer's body as a string, absent when the body carries none.
fn text(body: &Value, member: &str) -> Option<String> {
    body.get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The `Answer` / `ReviewTemplateAnswer` an answer response carries.
fn answer_of(answer: &Answer) -> Value {
    answer.body.get("Answer").cloned().unwrap_or(Value::Null)
}

/// A workload reviewing the framework lens, by its `WorkloadId`.
async fn workload(client: &Client, name: &str) -> String {
    let created = client.create(minimal_create(name, &format!("tok-{name}"))).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: expected CreateWorkload 200, got {created:?}"
    );
    created_id(&created, name)
}

/// `GetAnswer` / `UpdateAnswer`, with the endpoint `dialled` stated the way a client states
/// where it dialled.
async fn answer_call(
    client: &Client,
    dialled: &[(&str, &str)],
    method: &str,
    workload_id: &str,
    question_id: &str,
    body: Option<Value>,
) -> Answer {
    client
        .send_dialled_at(
            dialled,
            method,
            &format!(
                "/workloads/{}/lensReviews/{}/answers/{}",
                encode_path_segment(workload_id),
                encode_path_segment(FRAMEWORK_LENS),
                encode_path_segment(question_id)
            ),
            body,
        )
        .await
}

/// `GetReviewTemplateAnswer` / `UpdateReviewTemplateAnswer`, stating the same.
async fn template_answer_call(
    client: &Client,
    dialled: &[(&str, &str)],
    method: &str,
    template_arn: &str,
    question_id: &str,
    body: Option<Value>,
) -> Answer {
    client
        .send_dialled_at(
            dialled,
            method,
            &format!(
                "/reviewTemplates/{}/lensReviews/{}/answers/{}",
                encode_path_segment(template_arn),
                encode_path_segment(FRAMEWORK_LENS),
                encode_path_segment(question_id)
            ),
            body,
        )
        .await
}

/// One row of the guidance-address table: the headers a request states the endpoint it
/// DIALLED in, and the base URL every address in the response must then be built on.
struct DialledCase {
    case: &'static str,
    dialled: &'static [(&'static str, &'static str)],
    base: &'static str,
}

/// RULE: every guidance URL an answer projection reports is addressed at the endpoint the
/// request reached this emulator at, followed by the document's own path — on every path
/// that reports one, whatever endpoint the client states it dialled.
#[tokio::test]
async fn a_guidance_url_is_addressed_at_the_endpoint_the_request_reached() {
    // The rows span what the reading generalises over: a request that states no endpoint, a
    // loopback address carrying a port, an IPv6 literal (whose own colons an address reader
    // has to keep), a host of AWS's own (a caller that resolves AWS's hostnames, which is
    // announced the address this process answers on rather than the host it dialled), and
    // the address a forwarding front end states the client dialled it at, scheme included.
    let rows: &[DialledCase] = &[
        DialledCase {
            case: "no endpoint stated",
            dialled: &[],
            base: UNSERVED_BASE,
        },
        DialledCase {
            case: "the loopback endpoint with a port",
            dialled: &[("host", "127.0.0.1:9297")],
            base: "https://127.0.0.1:9297",
        },
        DialledCase {
            case: "an IPv6 literal with a port",
            dialled: &[("host", "[::1]:9297")],
            base: "https://[::1]:9297",
        },
        DialledCase {
            case: "a caller that resolves AWS's own hosts",
            dialled: &[("host", "wellarchitected.us-west-2.amazonaws.com")],
            base: UNSERVED_BASE,
        },
        DialledCase {
            case: "a front end that states where the client dialled it",
            dialled: &[
                ("x-forwarded-host", "10.1.2.3"),
                ("x-forwarded-port", "8080"),
                ("x-forwarded-proto", "http"),
            ],
            base: "http://10.1.2.3:8080",
        },
    ];

    let client = Client::new();
    let question_id = "cloud-financial-management";
    let choices = framework_choice_ids(question_id);
    let workload_id = workload(&client, "guidance-urls").await;
    let template_arn = template(&client, "guidance-urls", &[FRAMEWORK_LENS]).await;
    // One best practice in place leaves the rest out, so this question is in the review's
    // improvement plan too — the third place a guidance URL is reported.
    let selection = json!({ "SelectedChoices": [choices[0]] });

    let release = framework_release();
    let helpful = guidance_path(release, FRAMEWORK_LENS, question_id, "helpful-resources");
    let plan = guidance_path(release, FRAMEWORK_LENS, question_id, "improvement-plan");

    for row in rows {
        let case = row.case;
        let dialled = row.dialled;
        let expected_helpful = format!("{}{helpful}", row.base);
        let expected_plan = format!("{}{plan}", row.base);

        let read = answer_call(
            &client,
            dialled,
            "GET",
            &workload_id,
            question_id,
            None,
        )
        .await;
        let written = answer_call(
            &client,
            dialled,
            "PATCH",
            &workload_id,
            question_id,
            Some(selection.clone()),
        )
        .await;
        let template_read = template_answer_call(
            &client,
            dialled,
            "GET",
            &template_arn,
            question_id,
            None,
        )
        .await;
        let template_written = template_answer_call(
            &client,
            dialled,
            "PATCH",
            &template_arn,
            question_id,
            Some(selection.clone()),
        )
        .await;

        for (operation, answer) in [
            ("GetAnswer", &read),
            ("UpdateAnswer", &written),
            ("GetReviewTemplateAnswer", &template_read),
            ("UpdateReviewTemplateAnswer", &template_written),
        ] {
            let case = format!("{case}/{operation}");
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200, got {answer:?}"
            );
            let projection = answer_of(answer);
            assert_eq!(
                (
                    text(&projection, "HelpfulResourceUrl"),
                    text(&projection, "ImprovementPlanUrl"),
                ),
                (
                    Some(expected_helpful.clone()),
                    Some(expected_plan.clone())
                ),
                "case {case:?}: the guidance documents must be addressed at the endpoint \
                 this request reached, got {projection:?}"
            );
        }

        // `ListLensReviewImprovements` reports the same per-question improvement plan for
        // every question its answer leaves a risk in, so it is announced the same way.
        let improvements = client
            .send_dialled_at(
                dialled,
                "GET",
                &format!(
                    "/workloads/{}/lensReviews/{}/improvements",
                    encode_path_segment(&workload_id),
                    encode_path_segment(FRAMEWORK_LENS)
                ),
                None,
            )
            .await;
        assert_eq!(
            improvements.status, 200,
            "case {case:?}: expected ListLensReviewImprovements 200, got {improvements:?}"
        );
        let summary = improvements
            .body
            .get("ImprovementSummaries")
            .and_then(Value::as_array)
            .and_then(|summaries| {
                summaries
                    .iter()
                    .find(|summary| {
                        summary.get("QuestionId").and_then(Value::as_str) == Some(question_id)
                    })
                    .cloned()
            })
            .unwrap_or(Value::Null);
        assert_eq!(
            text(&summary, "ImprovementPlanUrl"),
            Some(expected_plan.clone()),
            "case {case:?}: an improvement summary's plan is addressed the same way, got \
             {summary:?}"
        );
    }
}

/// One row of the per-choice ordering table: which of a question's choices the answer
/// records as in place and which as not applying, by their position in the lens's own
/// choice order.
struct OrderCase {
    case: &'static str,
    question_id: &'static str,
    selected: &'static [usize],
    not_applicable: &'static [usize],
}

/// The `ChoiceReason` a choice taken out of the review's scope is recorded with
/// (`smithy_query(query="shape", shape="ChoiceReason")` publishes it beside
/// `BUSINESS_PRIORITIES`, `ARCHITECTURE_CONSTRAINTS`, `OTHER` and `NONE`).
const OUT_OF_SCOPE: &str = "OUT_OF_SCOPE";

/// The notes recorded with such a choice: `ChoiceAnswer$Notes` is "the notes associated with
/// a choice" (`@length(max: 250)`).
const CHOICE_NOTES: &str = "not part of what this review covers";

/// RULE: a per-choice answer list reports the choices the answer ANSWERS, the ones in place
/// first and then the ones recorded as not applying — the order `ChoiceStatus` declares its
/// members — with the lens's own choice order standing inside each group, on the write that
/// records the answer and on every read of it.
#[tokio::test]
async fn per_choice_answers_are_reported_in_choice_status_order() {
    // The rows span what the ordering generalises over: a single answered choice, a choice
    // that does not apply sitting AHEAD of an answered one in the lens's order, several of
    // each interleaved, nothing in place at all, and a question whose every choice is
    // answered — over three questions of the lens, so the rule is not read off one.
    let rows: &[OrderCase] = &[
        OrderCase {
            case: "one best practice in place",
            question_id: "organization-priorities",
            selected: &[0],
            not_applicable: &[],
        },
        OrderCase {
            case: "a choice that does not apply ahead of one in place",
            question_id: "cloud-financial-management",
            selected: &[2],
            not_applicable: &[1],
        },
        OrderCase {
            case: "several of each, interleaved",
            question_id: "cloud-financial-management",
            selected: &[1, 3],
            not_applicable: &[0, 2],
        },
        OrderCase {
            case: "nothing in place, one out of scope",
            question_id: "detect-investigate-events",
            selected: &[],
            not_applicable: &[2],
        },
        OrderCase {
            case: "every choice answered",
            question_id: "organization-priorities",
            selected: &[1, 2],
            not_applicable: &[0],
        },
    ];

    let client = Client::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let choices = framework_choice_ids(row.question_id);
        // A fresh workload and template per row, so each row answers a question nothing has
        // answered and the order reported is this row's alone.
        let workload_id = workload(&client, &format!("choice-order-{index}")).await;
        let template_arn =
            template(&client, &format!("choice-order-{index}"), &[FRAMEWORK_LENS]).await;

        let mut body = json!({});
        if !row.selected.is_empty() {
            body["SelectedChoices"] = Value::Array(
                row.selected
                    .iter()
                    .map(|position| json!(choices[*position]))
                    .collect(),
            );
        }
        if !row.not_applicable.is_empty() {
            let mut updates = serde_json::Map::new();
            for position in row.not_applicable {
                updates.insert(
                    choices[*position].clone(),
                    json!({
                        "Status": state::CHOICE_STATUS_NOT_APPLICABLE,
                        "Reason": OUT_OF_SCOPE,
                        "Notes": CHOICE_NOTES,
                    }),
                );
            }
            body["ChoiceUpdates"] = Value::Object(updates);
        }

        // The entries the answer must report, in the order the rule states: the choices in
        // place in the lens's own order, then the ones recorded as not applying in that
        // same order.
        let expected: Vec<Value> = row
            .selected
            .iter()
            .map(|position| {
                json!({
                    "ChoiceId": choices[*position],
                    "Status": state::CHOICE_STATUS_SELECTED,
                    "Reason": "",
                    "Notes": "",
                })
            })
            .chain(row.not_applicable.iter().map(|position| {
                json!({
                    "ChoiceId": choices[*position],
                    "Status": state::CHOICE_STATUS_NOT_APPLICABLE,
                    "Reason": OUT_OF_SCOPE,
                    "Notes": CHOICE_NOTES,
                })
            }))
            .collect();
        let expected = Value::Array(expected);

        let written = answer_call(
            &client,
            &[],
            "PATCH",
            &workload_id,
            row.question_id,
            Some(body.clone()),
        )
        .await;
        let read = answer_call(&client, &[], "GET", &workload_id, row.question_id, None).await;
        let template_written = template_answer_call(
            &client,
            &[],
            "PATCH",
            &template_arn,
            row.question_id,
            Some(body.clone()),
        )
        .await;
        let template_read = template_answer_call(
            &client,
            &[],
            "GET",
            &template_arn,
            row.question_id,
            None,
        )
        .await;

        for (operation, answer) in [
            ("UpdateAnswer", &written),
            ("GetAnswer", &read),
            ("UpdateReviewTemplateAnswer", &template_written),
            ("GetReviewTemplateAnswer", &template_read),
        ] {
            let case = format!("{case}/{operation}");
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200, got {answer:?}"
            );
            let projection = answer_of(answer);
            assert_eq!(
                projection.get("ChoiceAnswers"),
                Some(&expected),
                "case {case:?}: expected ChoiceAnswers {expected:?}, got {projection:?}"
            );
            // The selected choices are the same choices in the same order, which is what
            // keeps the two members of one answer in agreement.
            let selected_in_place: Vec<Value> = row
                .selected
                .iter()
                .map(|position| json!(choices[*position]))
                .collect();
            assert_eq!(
                projection.get("SelectedChoices"),
                Some(&Value::Array(selected_in_place.clone())),
                "case {case:?}: expected SelectedChoices {selected_in_place:?}, got \
                 {projection:?}"
            );
        }

        // A LISTING reports the same per-choice answers of the same choices in the same
        // order, less the notes `ChoiceAnswerSummary` models no member for.
        let summaries: Vec<Value> = expected
            .as_array()
            .expect("the expected entries are a list")
            .iter()
            .map(|entry| {
                json!({
                    "ChoiceId": entry.get("ChoiceId"),
                    "Status": entry.get("Status"),
                    "Reason": entry.get("Reason"),
                })
            })
            .collect();
        let summaries = Value::Array(summaries);
        let listed = client
            .send_dialled_at(
                &[],
                "GET",
                &format!(
                    "/workloads/{}/lensReviews/{}/answers?MaxResults=50",
                    encode_path_segment(&workload_id),
                    encode_path_segment(FRAMEWORK_LENS)
                ),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListAnswers 200, got {listed:?}"
        );
        let summary = listed
            .body
            .get("AnswerSummaries")
            .and_then(Value::as_array)
            .and_then(|answers| {
                answers
                    .iter()
                    .find(|answer| {
                        answer.get("QuestionId").and_then(Value::as_str) == Some(row.question_id)
                    })
                    .cloned()
            })
            .unwrap_or(Value::Null);
        assert_eq!(
            summary.get("ChoiceAnswerSummaries"),
            Some(&summaries),
            "case {case:?}: expected ChoiceAnswerSummaries {summaries:?}, got {summary:?}"
        );
    }
}
