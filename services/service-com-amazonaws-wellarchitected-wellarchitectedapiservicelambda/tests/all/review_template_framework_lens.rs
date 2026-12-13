// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the lens set a created review template carries.
//!
//! The rule pinned here, over a TABLE of lens lists rather than one recorded request: the
//! AWS Well-Architected Framework lens is part of EVERY review template. It "cannot be
//! unapplied" (`smithy_query(query="doc", shape="UpdateReviewTemplateInput",
//! member="LensesToDisassociate")`), so no stored template can lose it — and a create that
//! names other lenses, or none, carries it beside them: `GetReviewTemplate` and
//! `ListReviewTemplates` report it among `Lenses`, and the template holds its lens review,
//! which is what a client answering or upgrading the template's framework questions reaches.
//!
//! A lens is one lens however it is spelled, so a list that already names the framework lens
//! — by its alias or by an official lens ARN — keeps that name and its position rather than
//! gaining a second entry for one lens.
//!
//! The rows span the lenses the create names: none at all, the framework lens alone, another
//! AWS-official lens by alias and by ARN, a published custom lens, and lists that name the
//! framework lens in second place or by its ARN.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use serde_json::{json, Value};

use super::custom_lens_import::{import, imported_arn, lens_document};
use super::custom_lens_versions::create_version;
use super::workload_harness::{
    created_arn, minimal_template, official_lens_arn, template_lens_set, Client,
};

/// The alias of the AWS Well-Architected Framework lens.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The `Lenses` of a stored template, as `GetReviewTemplate` reports them.
async fn template_lenses(client: &Client, case: &str, template_arn: &str) -> Vec<String> {
    let answer = client.get_review_template(template_arn).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected GetReviewTemplate 200, got {answer:?}"
    );
    answer
        .body
        .get("ReviewTemplate")
        .and_then(|template| template.get("Lenses"))
        .and_then(Value::as_array)
        .map(|lenses| {
            lenses
                .iter()
                .map(|lens| lens.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The `Lenses` of the same template as `ListReviewTemplates` summarises them.
async fn summarized_lenses(client: &Client, case: &str, template_arn: &str) -> Vec<String> {
    let answer = client.list_review_templates("MaxResults=50").await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListReviewTemplates 200, got {answer:?}"
    );
    answer
        .body
        .get("ReviewTemplates")
        .and_then(Value::as_array)
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| {
                    summary.get("TemplateArn").and_then(Value::as_str) == Some(template_arn)
                })
                .cloned()
        })
        .and_then(|summary| summary.get("Lenses").cloned())
        .and_then(|lenses| {
            lenses.as_array().map(|lenses| {
                lenses
                    .iter()
                    .map(|lens| lens.as_str().unwrap_or_default().to_string())
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// The `UNANSWERED` bucket of a `QuestionCounts` map, which is every question of a lens
/// review nothing has answered.
fn unanswered(counts: Option<&Value>) -> i64 {
    counts
        .and_then(|counts| counts.get("UNANSWERED"))
        .and_then(Value::as_i64)
        .unwrap_or(-1)
}

/// A published custom lens of this account, by the ARN its import minted.
async fn published_custom_lens(client: &Client) -> String {
    let document = lens_document("A template lens", None, &[("governance", 2, 3)]).to_string();
    let lens_arn = imported_arn(
        &import(client, &document, None, "tok-framework-lens-import", None).await,
        "import",
    );
    let published = create_version(client, &lens_arn, "1.0", None, "tok-framework-lens-publish").await;
    assert_eq!(
        published.status, 200,
        "the lens under test must publish, got {published:?}"
    );
    lens_arn
}

#[tokio::test]
async fn every_created_review_template_carries_the_framework_lens() {
    let client = Client::new();
    let custom_lens = published_custom_lens(&client).await;
    let framework_arn = official_lens_arn("us-east-1", FRAMEWORK_LENS);

    // (case, the lenses the create names, the lenses the template must report)
    let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
        ("no-lenses", vec![], vec![FRAMEWORK_LENS.to_string()]),
        (
            "the-framework-lens-alone",
            vec![FRAMEWORK_LENS.to_string()],
            vec![FRAMEWORK_LENS.to_string()],
        ),
        (
            "another-official-lens-by-alias",
            vec!["serverless".to_string()],
            vec![FRAMEWORK_LENS.to_string(), "serverless".to_string()],
        ),
        (
            "another-official-lens-by-arn",
            vec![official_lens_arn("us-east-1", "serverless")],
            vec![
                FRAMEWORK_LENS.to_string(),
                official_lens_arn("us-east-1", "serverless"),
            ],
        ),
        (
            "a-published-custom-lens",
            vec![custom_lens.clone()],
            vec![FRAMEWORK_LENS.to_string(), custom_lens.clone()],
        ),
        (
            "two-lenses-neither-of-them-the-framework-lens",
            vec!["serverless".to_string(), custom_lens.clone()],
            vec![
                FRAMEWORK_LENS.to_string(),
                "serverless".to_string(),
                custom_lens.clone(),
            ],
        ),
        // Already named: the list keeps the name it used and the position it used it in.
        (
            "the-framework-lens-named-second",
            vec!["serverless".to_string(), FRAMEWORK_LENS.to_string()],
            vec!["serverless".to_string(), FRAMEWORK_LENS.to_string()],
        ),
        (
            "the-framework-lens-named-by-its-arn",
            vec![framework_arn.clone()],
            vec![framework_arn.clone()],
        ),
        (
            "the-framework-lens-named-by-its-arn-beside-another-lens",
            vec!["serverless".to_string(), framework_arn.clone()],
            vec!["serverless".to_string(), framework_arn.clone()],
        ),
    ];

    for (case, sent, expected) in rows {
        // The expectation is the rule's own (`template_lens_set`) as well as the row's, so a
        // row cannot state one the rule does not produce.
        assert_eq!(
            template_lens_set(&sent),
            expected,
            "case {case:?}: the row's expectation must be the rule's"
        );

        let mut request = minimal_template(&format!("framework-{case}"), &format!("tok-{case}"));
        request["Lenses"] = json!(sent);
        let template_arn = created_arn(&client.create_review_template(request).await, case);

        assert_eq!(
            template_lenses(&client, case, &template_arn).await,
            expected,
            "case {case:?}: a template created naming {sent:?} must report Lenses {expected:?}"
        );
        assert_eq!(
            summarized_lenses(&client, case, &template_arn).await,
            expected,
            "case {case:?}: the summary must report the same lens set as the template"
        );

        // Every lens the template reports has a lens review under the name it reports …
        for lens in &expected {
            let review = client
                .get_review_template_lens_review(&template_arn, lens)
                .await;
            assert_eq!(
                review.status, 200,
                "case {case:?}: lens {lens:?} is reported applied, so its lens review must be \
                 readable, got {review:?}"
            );
        }

        // … and the framework lens's review is reachable by the alias too, whichever name
        // the template records it under, with the framework's questions in its roll-up and
        // in the template's.
        let framework_review = client
            .get_review_template_lens_review(&template_arn, FRAMEWORK_LENS)
            .await;
        assert_eq!(
            framework_review.status, 200,
            "case {case:?}: the framework lens review must be readable, got {framework_review:?}"
        );
        let review = framework_review
            .body
            .get("LensReview")
            .cloned()
            .unwrap_or(Value::Null);
        let framework_questions = unanswered(review.get("QuestionCounts"));
        assert!(
            framework_questions > 0,
            "case {case:?}: the framework lens review must ask questions, got {review:?}"
        );
        let template = client.get_review_template(&template_arn).await;
        let template_questions = unanswered(
            template
                .body
                .get("ReviewTemplate")
                .and_then(|template| template.get("QuestionCounts")),
        );
        assert!(
            template_questions >= framework_questions,
            "case {case:?}: the template's {template_questions} unanswered questions must \
             include the framework lens's {framework_questions}, got {template:?}"
        );
    }
}
