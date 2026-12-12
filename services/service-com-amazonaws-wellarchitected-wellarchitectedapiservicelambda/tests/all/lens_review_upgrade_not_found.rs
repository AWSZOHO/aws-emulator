// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the refusal an UPGRADE of a lens review gets when the resource
//! under review is not reviewed against the lens the request names.
//!
//! The rule pinned here, over a TABLE of lens spellings on both resources that hold lens
//! reviews rather than one recorded request: an upgrade MOVES the lens review it addresses
//! to the lens's latest published version, so the review is the resource it has to resolve
//! — and a lens the reviewed resource does not carry holds no such review. The refusal is a
//! 404 `ResourceNotFoundException` naming the LENS resource type, carrying the lens AS THE
//! REQUEST SPELLED IT in `ResourceId`, and stating that lens and the precondition that has
//! to hold before it can be upgraded in `Message`:
//!
//! ```text
//! [ResourceNotFound] LENS with id <lens as sent> not found. Lens <lens as sent> is not associated with this <review template|workload>
//! ```
//!
//! It is the one operation of the lens-review family that answers a 404 for such a lens: the
//! reads and the answer writes of a lens review refuse the VALUE instead, which
//! `super::lens_content_validation` pins. Nothing is written either way, which each test
//! re-reads.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the workload/template seeding are the shared
//! `super::workload_harness`.

use serde_json::{json, Value};

use super::workload_harness::{
    created_id, encode_path_segment, minimal_create, official_lens_arn, review_template, Answer,
    Client,
};

/// The AWS-official lens every resource under test IS reviewed against, so each refusal
/// below is the lens the request names rather than a resource with no reviews at all.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// A lens ARN of the custom form that no import minted, so it names no lens at all.
const ABSENT_CUSTOM_LENS_ARN: &str =
    "arn:aws:wellarchitected:us-west-2:000000000000:lens/0123456789abcdef0123456789abcdef";

/// `PUT /workloads/{WorkloadId}/lensReviews/{LensAlias}/upgrade`, the wire form of
/// `UpgradeLensReview`. `MilestoneName` is `@required`, so every request carries one.
async fn upgrade_workload_review(
    client: &Client,
    workload_id: &str,
    lens: &str,
    milestone_name: &str,
) -> Answer {
    client
        .send(
            "PUT",
            &format!(
                "/workloads/{workload_id}/lensReviews/{}/upgrade",
                encode_path_segment(lens)
            ),
            Some(json!({ "MilestoneName": milestone_name })),
        )
        .await
}

/// `PUT /reviewTemplates/{TemplateArn}/lensReviews/{LensAlias}/upgrade`, the wire form of
/// `UpgradeReviewTemplateLensReview`.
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

/// A workload reviewed against the framework lens, by `WorkloadId`.
async fn workload_reviewing_the_framework_lens(client: &Client, name: &str) -> String {
    let body = minimal_create(name, &format!("tok-{name}"));
    created_id(&client.create(body).await, name)
}

/// The lens names a request can carry that name no lens review of the resource it
/// addresses: a lens Amazon Web Services publishes that is simply not applied (under either
/// spelling of its name), a bare word that names no lens at all, and a custom-form ARN
/// nothing was imported under. A lens review exists exactly while the lens is applied, so
/// all of them are one refusal.
fn unreviewed_lens_names() -> Vec<(&'static str, String)> {
    vec![
        ("published-lens-not-applied", "serverless".to_string()),
        (
            "published-lens-not-applied-by-arn",
            official_lens_arn("us-east-1", "serverless"),
        ),
        (
            "published-lens-without-content",
            "mergersandacquisitions".to_string(),
        ),
        ("name-of-no-lens-at-all", "not-a-lens".to_string()),
        (
            "custom-arn-nothing-was-imported-under",
            ABSENT_CUSTOM_LENS_ARN.to_string(),
        ),
    ]
}

/// Every assertion the refusal of an upgrade of a review that does not exist owes:
/// `reviewed` is the noun for the resource that would hold the review.
fn assert_lens_not_associated(case: &str, answer: &Answer, lens: &str, reviewed: &str) {
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: an upgrade of a review that does not exist must be a 404 \
         ResourceNotFoundException, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("ResourceType").and_then(Value::as_str),
        Some("LENS"),
        "case {case:?}: the refusal must name the LENS resource type, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("ResourceId").and_then(Value::as_str),
        Some(lens),
        "case {case:?}: ResourceId must be the lens as sent, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Message").and_then(Value::as_str),
        Some(
            format!(
                "[ResourceNotFound] LENS with id {lens} not found. Lens {lens} is not \
                 associated with this {reviewed}"
            )
            .as_str()
        ),
        "case {case:?}: unexpected Message, got {answer:?}"
    );
}

/// The rule on the REVIEW TEMPLATE plane, over every form the lens name can take, with the
/// template and its own lens review re-read afterwards.
#[tokio::test]
async fn upgrading_a_template_lens_review_that_does_not_exist_names_the_lens() {
    let client = Client::new();
    let template_arn = review_template(&client, "upgrade-not-found", &[FRAMEWORK_LENS]).await;

    let before_template = client.get_review_template(&template_arn).await;
    let before_review = client
        .get_review_template_lens_review(&template_arn, FRAMEWORK_LENS)
        .await;

    for (case, lens) in unreviewed_lens_names() {
        let answer = upgrade_template_review(&client, &template_arn, &lens).await;
        assert_lens_not_associated(case, &answer, &lens, "review template");
    }

    let after_template = client.get_review_template(&template_arn).await;
    let after_review = client
        .get_review_template_lens_review(&template_arn, FRAMEWORK_LENS)
        .await;
    assert_eq!(
        (after_template.status, &after_template.body),
        (before_template.status, &before_template.body),
        "case \"after-the-refusals\": a refused upgrade must not touch the template, got \
         {after_template:?}"
    );
    assert_eq!(
        (after_review.status, &after_review.body),
        (before_review.status, &before_review.body),
        "case \"after-the-refusals\": a refused upgrade must not touch the lens review, got \
         {after_review:?}"
    );

    // The review the template DOES hold still upgrades, so every refusal above is the lens
    // it names rather than a path nothing answers.
    let applied = upgrade_template_review(&client, &template_arn, FRAMEWORK_LENS).await;
    assert_eq!(
        applied.status, 200,
        "case \"applied-lens\": the review the template holds must upgrade, got {applied:?}"
    );
}

/// The same rule on the WORKLOAD plane: the other resource that holds lens reviews, with
/// the workload's own review and its milestones re-read afterwards — a refused upgrade
/// records no milestone either.
#[tokio::test]
async fn upgrading_a_workload_lens_review_that_does_not_exist_names_the_lens() {
    let client = Client::new();
    let workload_id = workload_reviewing_the_framework_lens(&client, "upgrade-not-found").await;

    let before_review = client
        .send(
            "GET",
            &format!("/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}"),
            None,
        )
        .await;
    let before_milestones = client
        .send("GET", &format!("/workloads/{workload_id}/milestones"), None)
        .await;

    for (case, lens) in unreviewed_lens_names() {
        let answer =
            upgrade_workload_review(&client, &workload_id, &lens, &format!("ms-{case}")).await;
        assert_lens_not_associated(case, &answer, &lens, "workload");
    }

    let after_review = client
        .send(
            "GET",
            &format!("/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}"),
            None,
        )
        .await;
    let after_milestones = client
        .send("GET", &format!("/workloads/{workload_id}/milestones"), None)
        .await;
    assert_eq!(
        (after_review.status, &after_review.body),
        (before_review.status, &before_review.body),
        "case \"after-the-refusals\": a refused upgrade must not touch the lens review, got \
         {after_review:?}"
    );
    assert_eq!(
        (after_milestones.status, &after_milestones.body),
        (before_milestones.status, &before_milestones.body),
        "case \"after-the-refusals\": a refused upgrade must record no milestone, got \
         {after_milestones:?}"
    );
}
