// SPDX-License-Identifier: CC0-1.0

//! CREATION BY `PutAnomalyDetector`: there is none.
//!
//! An anomaly detector's id is one `CreateAnomalyDetector` MINTS, so this operation never
//! brings a detector into existence for an id a caller supplies — whichever way that id
//! came to name nothing in the addressed workspace. The suite spans those ways: an id no
//! create ever minted, an id minted for ANOTHER workspace of the same account and region,
//! and an id whose detector this workspace held until it was deleted. Each is refused with
//! the modelled `ResourceNotFoundException` (404) and leaves the workspace holding exactly
//! the detectors it held.
//!
//! The refusal itself — its code, message and the members that identify the missing
//! resource — and what a refused put leaves behind are pinned by
//! `tests/all/anomaly_detector_put_requires_an_existing_detector.rs`, whose helper this
//! suite shares; the UPDATE path is `tests/all/anomaly_detector_update.rs`.

use crate::anomaly_detector_lifecycle::{delete_detector, minimal_configuration};
use crate::anomaly_detector_listing::list_detectors;
use crate::anomaly_detector_put_requires_an_existing_detector::assert_detector_not_found;
use crate::anomaly_detector_update::{create_detector, put_detector, Spec};
use crate::workspace_lifecycle::{text, wait_for_due_transition, Amp};
use serde_json::json;

/// An id names a detector INSIDE one workspace, and only for as long as that detector is
/// there: a put addressed at any other id creates nothing and is refused.
#[tokio::test]
async fn put_creates_nothing_for_an_id_the_addressed_workspace_does_not_hold() {
    let amp = Amp::new();
    let region = "eu-central-1";
    let left = amp.active_workspace(region, "left").await;
    let right = amp.active_workspace(region, "right").await;

    // A detector of the OTHER workspace: its id is a real one, minted by a create.
    let created = create_detector(
        &amp,
        region,
        &right,
        &json!({
            "alias": "neighbour",
            "configuration": minimal_configuration("sum(rate(requests_total[5m]))"),
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case \"seed\": CreateAnomalyDetector must answer 202, got {created:?}"
    );
    let neighbour = text(&created.body["anomalyDetectorId"]);

    // A detector of THIS workspace, deleted again — so its id named something once.
    let own = create_detector(
        &amp,
        region,
        &left,
        &json!({
            "alias": "own",
            "configuration": minimal_configuration("sum(rate(requests_total[5m]))"),
        }),
    )
    .await;
    assert_eq!(
        own.status, 202,
        "case \"seed\": CreateAnomalyDetector must answer 202, got {own:?}"
    );
    let deleted_id = text(&own.body["anomalyDetectorId"]);
    wait_for_due_transition();
    let deleted = delete_detector(&amp, region, &left, &deleted_id, None).await;
    assert_eq!(
        deleted.status, 202,
        "case \"seed\": DeleteAnomalyDetector must answer 202, got {deleted:?}"
    );
    wait_for_due_transition();

    for (case, detector_id) in [
        (
            "never created anywhere",
            "ad-00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("created in another workspace", neighbour.clone()),
        ("deleted since it was created", deleted_id),
    ] {
        let refused = put_detector(
            &amp,
            region,
            &left,
            &detector_id,
            &Spec::new("avg(rate(requests_total[1m]))").put_body(),
        )
        .await;
        assert_detector_not_found(case, &refused, &detector_id);

        // Nothing was created in the addressed workspace, and nothing of the neighbour's
        // was touched either: each workspace still holds exactly its own detectors.
        let listed = list_detectors(&amp, region, &left, &[]).await;
        let ids: Vec<String> = listed.body["anomalyDetectors"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: anomalyDetectors must be a list, got {listed:?}"))
            .iter()
            .map(|entry| text(&entry["anomalyDetectorId"]))
            .collect();
        assert!(
            ids.is_empty(),
            "case {case:?}: the refused put must leave this workspace holding no detector, \
             got {ids:?}"
        );
    }

    // The neighbour's detector is still the one its own workspace holds.
    let neighbours = list_detectors(&amp, region, &right, &[]).await;
    let ids: Vec<String> = neighbours.body["anomalyDetectors"]
        .as_array()
        .unwrap_or_else(|| panic!("anomalyDetectors must be a list, got {neighbours:?}"))
        .iter()
        .map(|entry| text(&entry["anomalyDetectorId"]))
        .collect();
    assert_eq!(
        ids,
        vec![neighbour],
        "the other workspace must still hold its own detector, got {ids:?}"
    );
}
