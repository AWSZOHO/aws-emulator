// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the lens set a created WORKLOAD carries.
//!
//! The rule pinned here, over a TABLE of lens lists rather than one recorded request: the
//! AWS Well-Architected Framework lens is part of EVERY workload. It "cannot be removed
//! from a workload" (the `DisassociateLenses` doc, which `super::workload_lens_disassociation`
//! pins for a stored workload), so a create that names other lenses, or none, carries it
//! beside them: `GetWorkload` and `ListWorkloads` report it among `Lenses`, the workload
//! holds its lens review, and every projection OF the workload — a milestone's
//! `WorkloadSummary` included — reports the same list.
//!
//! A lens is one lens however it is spelled, so a list that already names the framework lens
//! — by its alias, by an official lens ARN or by such an ARN with a version pinned after the
//! alias — keeps that name and its position rather than gaining a second entry for one lens.
//!
//! `super::review_template_framework_lens` pins the same rule for a review template, through
//! the same shared expectation (`super::workload_harness::applied_lens_set`).
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`; the lens import and publish helpers are the ones
//! `super::custom_lens_import` and `super::custom_lens_versions` already spell.

use serde_json::{json, Value};

use super::custom_lens_import::{import, imported_arn, lens_document, wait_for_the_import_to_land};
use super::custom_lens_versions::create_version;
use super::workload_harness::{
    applied_lens_set, created_id, encode_path_segment, minimal_create, official_lens_arn, Answer,
    Client,
};

/// The alias AWS publishes the Well-Architected Framework lens under.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The Region the harness signs every request for.
const SIGNED_REGION: &str = "us-west-2";

/// The `Lenses` a JSON object reports, in the order it reports them.
fn lenses_of(resource: &Value) -> Vec<String> {
    resource
        .get("Lenses")
        .and_then(Value::as_array)
        .map(|lenses| {
            lenses
                .iter()
                .map(|lens| lens.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A workload created over HTTP attaching `lenses` as sent.
async fn workload_attaching(client: &Client, slug: &str, lenses: &[String]) -> String {
    let mut request = minimal_create(&format!("wl-{slug}"), &format!("tok-wl-{slug}"));
    request["Lenses"] = json!(lenses);
    created_id(&client.create(request).await, slug)
}

/// `GET /workloads/{WorkloadId}/lensReviews/{LensAlias}`, the wire form of `GetLensReview`.
async fn lens_review(client: &Client, workload_id: &str, lens: &str) -> Answer {
    client
        .send(
            "GET",
            &format!(
                "/workloads/{}/lensReviews/{}",
                encode_path_segment(workload_id),
                encode_path_segment(lens)
            ),
            None,
        )
        .await
}

/// The `Lenses` the summary `ListWorkloads` reports for one workload carries.
async fn summarized_lenses(client: &Client, workload_id: &str, case: &str) -> Vec<String> {
    let answer = client.list(json!({})).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListWorkloads 200, got {answer:?}"
    );
    let summary = answer
        .body
        .get("WorkloadSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| {
                    summary.get("WorkloadId").and_then(Value::as_str) == Some(workload_id)
                })
                .cloned()
        })
        .unwrap_or(Value::Null);
    lenses_of(&summary)
}

/// A published custom lens of this account, by the ARN its import minted.
async fn published_custom_lens(client: &Client, slug: &str) -> String {
    let document = lens_document(
        &format!("A workload lens for {slug}"),
        None,
        &[("governance", 2, 3)],
    )
    .to_string();
    let lens_arn = imported_arn(
        &import(client, &document, None, &format!("tok-import-{slug}"), None).await,
        slug,
    );
    wait_for_the_import_to_land();
    let published = create_version(client, &lens_arn, "1.0", Some(true), &format!("tok-pub-{slug}"))
        .await;
    assert_eq!(
        published.status, 200,
        "case {slug:?}: the lens under test must publish, got {published:?}"
    );
    lens_arn
}

/// Every created workload reports the framework lens among its lenses and holds its lens
/// review, whatever the create named.
///
/// The rows span the lenses a create names: none at all, the framework lens alone, another
/// AWS-official lens by alias and by ARN, a published custom lens, two lenses that are
/// neither, and lists that name the framework lens in second place, by its ARN, or by an
/// ARN with a version pinned after the alias.
#[tokio::test]
async fn every_created_workload_carries_the_framework_lens() {
    let client = Client::new();
    let custom_lens = published_custom_lens(&client, "framework-workload").await;
    let framework_arn = official_lens_arn("us-east-1", FRAMEWORK_LENS);

    // (case, the lenses the create names)
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("no-lenses", vec![]),
        ("the-framework-lens-alone", vec![FRAMEWORK_LENS.to_string()]),
        ("another-official-lens-by-alias", vec!["serverless".to_string()]),
        (
            "another-official-lens-by-arn",
            vec![official_lens_arn("us-east-1", "serverless")],
        ),
        ("a-published-custom-lens", vec![custom_lens.clone()]),
        (
            "two-lenses-neither-of-them-the-framework-lens",
            vec!["serverless".to_string(), custom_lens.clone()],
        ),
        (
            "the-framework-lens-named-second",
            vec!["serverless".to_string(), FRAMEWORK_LENS.to_string()],
        ),
        (
            "the-framework-lens-named-by-its-arn",
            vec![framework_arn.clone()],
        ),
        (
            "the-framework-lens-named-by-a-version-pinned-arn",
            vec![format!("{}/2023-10-03", official_lens_arn(SIGNED_REGION, FRAMEWORK_LENS))],
        ),
    ];

    for (case, sent) in rows {
        // The expectation is the rule's own (`applied_lens_set`): the lenses as sent, plus
        // the framework lens at the head unless some spelling of it is already there.
        let expected = applied_lens_set(&sent);
        assert!(
            expected
                .iter()
                .any(|lens| lens == FRAMEWORK_LENS || lens.contains(&format!("lens/{FRAMEWORK_LENS}"))),
            "case {case:?}: the rule must put the framework lens in every workload's list, \
             got {expected:?}"
        );

        let workload_id = workload_attaching(&client, case, &sent).await;
        let workload = super::workload_harness::stored_workload(&client, &workload_id, case).await;
        assert_eq!(
            lenses_of(&workload),
            expected,
            "case {case:?}: a workload created naming {sent:?} must report Lenses {expected:?}, \
             got {workload:?}"
        );
        assert_eq!(
            summarized_lenses(&client, &workload_id, case).await,
            expected,
            "case {case:?}: the list summary must report the same lens set as the workload"
        );

        // Every lens the workload reports has a lens review under the name it reports …
        for lens in &expected {
            let review = lens_review(&client, &workload_id, lens).await;
            assert_eq!(
                review.status, 200,
                "case {case:?}: lens {lens:?} is reported applied, so its lens review must be \
                 readable, got {review:?}"
            );
        }

        // … and the framework lens's review is reachable by the alias too, whichever name
        // the workload records it under, with the framework's questions outstanding in it.
        let framework_review = lens_review(&client, &workload_id, FRAMEWORK_LENS).await;
        assert_eq!(
            framework_review.status, 200,
            "case {case:?}: the framework lens review must be readable, got {framework_review:?}"
        );
        let unanswered = framework_review
            .body
            .get("LensReview")
            .and_then(|review| review.get("RiskCounts"))
            .and_then(|counts| counts.get("UNANSWERED"))
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        assert!(
            unanswered > 0,
            "case {case:?}: the framework lens review must ask questions, got \
             {framework_review:?}"
        );
    }
}

/// A milestone records the workload AS IT STOOD, so every projection of that recorded
/// workload reports the same lens list a read of the live workload does — the framework lens
/// among them.
///
/// The rows span the lenses the create names, as above, because what the milestone reports
/// is the workload's own list however it was named.
#[tokio::test]
async fn a_milestone_reports_the_whole_lens_list_of_the_workload_it_recorded() {
    let client = Client::new();
    let custom_lens = published_custom_lens(&client, "milestone-workload").await;

    let rows: Vec<(&str, Vec<String>)> = vec![
        ("milestone-no-lenses", vec![]),
        ("milestone-custom-lens", vec![custom_lens.clone()]),
        (
            "milestone-two-lenses",
            vec![custom_lens.clone(), "serverless".to_string()],
        ),
        (
            "milestone-framework-lens-named",
            vec![FRAMEWORK_LENS.to_string(), custom_lens.clone()],
        ),
    ];

    for (case, sent) in rows {
        let expected = applied_lens_set(&sent);
        let workload_id = workload_attaching(&client, case, &sent).await;

        let recorded = client
            .send(
                "POST",
                &format!("/workloads/{workload_id}/milestones"),
                Some(json!({
                    "MilestoneName": format!("milestone of {case}"),
                    "ClientRequestToken": format!("tok-ms-{case}"),
                })),
            )
            .await;
        assert_eq!(
            recorded.status, 200,
            "case {case:?}: expected CreateMilestone 200, got {recorded:?}"
        );

        // The listing's embedded WorkloadSummary …
        let listed = client
            .send(
                "POST",
                &format!("/workloads/{workload_id}/milestonesSummaries"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListMilestones 200, got {listed:?}"
        );
        let summaries = listed
            .body
            .get("MilestoneSummaries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: exactly the one recorded milestone must be listed, got {listed:?}"
        );
        let summarized = summaries[0]
            .get("WorkloadSummary")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            lenses_of(&summarized),
            expected,
            "case {case:?}: the milestone's WorkloadSummary must report Lenses {expected:?}, \
             got {summarized:?}"
        );

        // … and the whole recorded workload a single read of the milestone answers with.
        let fetched = client
            .send("GET", &format!("/workloads/{workload_id}/milestones/1"), None)
            .await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected GetMilestone 200, got {fetched:?}"
        );
        let frozen = fetched
            .body
            .get("Milestone")
            .and_then(|milestone| milestone.get("Workload"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            lenses_of(&frozen),
            expected,
            "case {case:?}: the recorded workload must report the same lens list as the live \
             one, got {frozen:?}"
        );
    }
}
