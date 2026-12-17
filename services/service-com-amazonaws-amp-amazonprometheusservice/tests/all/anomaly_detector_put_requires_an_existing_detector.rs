// SPDX-License-Identifier: CC0-1.0

//! `PutAnomalyDetector` addressed at an `anomalyDetectorId` the workspace holds NOTHING
//! for, end to end over HTTP. (The same operation replacing the specification of a
//! detector the workspace does hold is `tests/all/anomaly_detector_update.rs`.)
//!
//! The rule under test: an anomaly detector's id is one `CreateAnomalyDetector` MINTS, so
//! an `anomalyDetectorId` the addressed workspace holds no detector for names no resource
//! of this service — this operation refuses it with the modelled
//! `ResourceNotFoundException` (404) carrying the service's sentence for a detector that
//! is not there, and creates nothing. The shape's own documentation words the operation as
//! create-or-update; the RECORDED behaviour for an id that was never created is the
//! refusal, which is what a client using this operation as its update path branches on.
//!
//! The suite spans what the rule generalises over — the FORM of the addressed id across
//! `AnomalyDetectorId`'s published length bound (1..64) and the characters its pattern
//! allows, the specification the request carries, the workspace the id is addressed in,
//! the signing region, and HOW the id came to name nothing (never created, created in
//! another workspace, or deleted since) — rather than one request's values. The last suite
//! is the positive control: an id the workspace does hold is still updated.
//!
//! The harness (`Amp`, `text`, `wait_for_due_transition`), the `Spec` builder and the
//! route helpers are the ones the other detector suites in this target already build.

use crate::anomaly_detector_lifecycle::minimal_configuration;
use crate::anomaly_detector_listing::list_detectors;
use crate::anomaly_detector_update::{
    assert_persisted, create_detector, describe_detector, put_detector, Spec,
};
use crate::workspace_lifecycle::{text, wait_for_due_transition, Amp, Reply};
use service_com_amazonaws_amp_amazonprometheusservice::state::{
    ANOMALY_DETECTOR_NOT_FOUND_MESSAGE, ANOMALY_DETECTOR_RESOURCE_TYPE, STATUS_UPDATING,
};
use serde_json::json;

/// `AnomalyDetectorId` is modelled `len 1..64` with pattern
/// `^ad-[0-9A-Za-z][-.0-9A-Z_a-z]*$` (`PutAnomalyDetectorRequest$anomalyDetectorId`), so
/// the longest id a caller may address is the prefix plus 61 more characters.
const DETECTOR_ID_MAX_LENGTH: usize = 64;

/// The longest id that bound allows.
fn detector_id_of_length(length: usize) -> String {
    let mut id = "ad-".to_string();
    while id.len() < length {
        id.push('a');
    }
    id
}

/// Assert that `reply` is this service's not-found for the detector `detector_id`.
///
/// `pub(crate)` so the sibling suite that drives the same refusal from the other
/// directions (`tests/all/anomaly_detector_creation_by_put.rs`) reads it the same way.
pub(crate) fn assert_detector_not_found(case: &str, reply: &Reply, detector_id: &str) {
    assert_eq!(
        reply.status, 404,
        "case {case:?}: an id the workspace holds nothing for must be refused 404, \
         got {reply:?}"
    );
    assert_eq!(
        reply.error_code(),
        "ResourceNotFoundException",
        "case {case:?}: unexpected error code, got {reply:?}"
    );
    assert_eq!(
        text(&reply.body["message"]),
        ANOMALY_DETECTOR_NOT_FOUND_MESSAGE,
        "case {case:?}: unexpected message, got {reply:?}"
    );
    assert_eq!(
        text(&reply.body["resourceId"]),
        detector_id,
        "case {case:?}: the refusal must name the id it could not resolve, got {reply:?}"
    );
    assert_eq!(
        text(&reply.body["resourceType"]),
        ANOMALY_DETECTOR_RESOURCE_TYPE,
        "case {case:?}: unexpected resourceType, got {reply:?}"
    );
}

/// An id the addressed workspace holds nothing for is REFUSED, and the call creates
/// nothing: the id still names nothing afterwards and the workspace's listing is empty.
///
/// One row per thing the rule generalises over: the form of the addressed id (the UUID
/// shape the service itself mints, the shortest the pattern allows, the longest the length
/// bound allows, one carrying the `.` and `_` the pattern allows), the specification the
/// request carries (minimal so the documented defaults would have applied, full with both
/// `ignoreNearExpected` unions and labels), and the signing region.
#[tokio::test]
async fn put_refuses_an_id_the_workspace_holds_nothing_for() {
    struct Case {
        name: &'static str,
        region: &'static str,
        detector_id: String,
        spec: Spec,
    }

    let cases = vec![
        Case {
            name: "the UUID shape the service itself mints, minimal specification",
            region: "us-east-1",
            detector_id: "ad-11111111-1111-4111-8111-111111111111".to_string(),
            spec: Spec::new("sum(rate(requests_total[5m]))"),
        },
        Case {
            name: "the shortest id the pattern allows, every optional member set",
            region: "eu-west-1",
            detector_id: "ad-7".to_string(),
            spec: Spec::new("quantile(0.99, rate(http_request_duration_seconds[1m]))")
                .sizes(16, 512)
                .ignore_above(json!({ "amount": 2.5 }))
                .ignore_below(json!({ "ratio": 0.125 }))
                .interval(30)
                .missing_data_action(json!({ "skip": true }))
                .labels(&[("service", "checkout"), ("tier", "edge")]),
        },
        Case {
            name: "the longest id the length bound allows",
            region: "ap-southeast-2",
            detector_id: detector_id_of_length(DETECTOR_ID_MAX_LENGTH),
            spec: Spec::new("max without (instance) (up)")
                .interval(86_400)
                .missing_data_action(json!({ "markAsAnomaly": true })),
        },
        Case {
            name: "an id carrying the dot and the underscore the pattern allows",
            region: "us-west-2",
            detector_id: "ad-Detector.one_2".to_string(),
            spec: Spec::new("stddev(rate(errors_total[5m]))").sizes(2, 256),
        },
    ];

    for case in cases {
        let name = case.name;
        let amp = Amp::new();
        let workspace_id = amp.active_workspace(case.region, "detectors").await;

        let refused = put_detector(
            &amp,
            case.region,
            &workspace_id,
            &case.detector_id,
            &case.spec.put_body(),
        )
        .await;
        assert_detector_not_found(name, &refused, &case.detector_id);

        // Nothing was created: the id still names nothing, and the workspace holds no
        // detector at all.
        let described =
            describe_detector(&amp, case.region, &workspace_id, &case.detector_id).await;
        assert_eq!(
            described.status, 404,
            "case {name:?}: the refused put must create nothing, got {described:?}"
        );
        let listed = list_detectors(&amp, case.region, &workspace_id, &[]).await;
        let entries = listed.body["anomalyDetectors"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {name:?}: anomalyDetectors must be a list, got {listed:?}")
            })
            .len();
        assert_eq!(
            entries, 0,
            "case {name:?}: a refused put must leave the workspace holding no detector, \
             got {listed:?}"
        );

        // Nor does the clock bring one into existence later.
        wait_for_due_transition();
        let still_absent =
            describe_detector(&amp, case.region, &workspace_id, &case.detector_id).await;
        assert_eq!(
            still_absent.status, 404,
            "case {name:?}: nothing settles into existence from a refused put, \
             got {still_absent:?}"
        );
    }
}

/// An id names a detector INSIDE one workspace, and only for as long as that detector is
/// there — the ways an id can name nothing in the addressed workspace are spanned by
/// `tests/all/anomaly_detector_creation_by_put.rs`.
///
/// The positive control: the same request on an id the workspace DOES hold is accepted and
/// replaces that detector's specification, so the refusal above is about the id resolving
/// and not about the operation refusing everything.
#[tokio::test]
async fn put_still_updates_an_id_the_workspace_holds() {
    let amp = Amp::new();
    let region = "us-west-2";
    let workspace_id = amp.active_workspace(region, "detectors").await;

    let created = create_detector(
        &amp,
        region,
        &workspace_id,
        &json!({
            "alias": "held",
            "configuration": minimal_configuration("sum(rate(requests_total[5m]))"),
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case \"seed\": CreateAnomalyDetector must answer 202, got {created:?}"
    );
    let detector_id = text(&created.body["anomalyDetectorId"]);
    wait_for_due_transition();

    let update = Spec::new("avg(rate(requests_total[1m]))").interval(120);
    let accepted = put_detector(&amp, region, &workspace_id, &detector_id, &update.put_body()).await;
    assert_eq!(
        accepted.status, 202,
        "case \"held id\": PutAnomalyDetector must answer 202, got {accepted:?}"
    );
    assert_eq!(
        text(&accepted.body["anomalyDetectorId"]),
        detector_id,
        "case \"held id\": the answer must name the detector it updated, got {accepted:?}"
    );
    assert_persisted(
        "held id",
        &describe_detector(&amp, region, &workspace_id, &detector_id).await,
        &update,
        STATUS_UPDATING,
    );
}
