// SPDX-License-Identifier: CC0-1.0

//! The local declaration of `GetIntegration`'s response, pinned against the model itself.
//!
//! AWS answers a read of one integration with a top-level `Stats` object the published model
//! snapshot declares nowhere, so this crate declares the response and that object's shape
//! from the overlay model `smithy-model/local-additions.json` instead of editing the snapshot
//! (see `smithy-model/LOCAL-ADDITIONS.md` and `src/ops/types/integration_stats_types.rs`).
//!
//! The rules under test:
//!
//! 1. The overlay restates the snapshot's own `GetIntegrationResponse` IN FULL — every member
//!    the snapshot declares, against the same target and the same traits — and adds exactly
//!    one member the snapshot declares nowhere. A refreshed snapshot that declares that
//!    member, adds one the overlay does not restate, or changes a target fails here rather
//!    than silently narrowing what the read reports.
//! 2. The statistics structure that member targets is declared by the overlay alone: the
//!    snapshot declares no statistics shape for an integration at all.
//! 3. The member reaches the wire: a `GetIntegration` body carries the object with its
//!    counter in it.
//!
//! What the counter itself reports is in `tests/all/integration_reads.rs`; the model halves
//! of the domain's own counter are in `tests/all/domain_stats_local_member.rs`, whose
//! readers this suite shares.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::Emulator;
use crate::domain_stats_local_member::{members, shapes, without_docs, OVERLAY, SNAPSHOT};

/// The response shape the local declaration is of.
const RESPONSE_SHAPE: &str = "com.amazonaws.customerprofiles#GetIntegrationResponse";

/// The member this crate declares locally, which the snapshot does not.
const LOCAL_MEMBER: &str = "Stats";

/// The shape that member targets, which the snapshot declares nowhere.
const STATS_SHAPE: &str = "com.amazonaws.customerprofiles#IntegrationStats";

/// The one counter that shape carries.
const COUNTER: &str = "PendingIngestionObjectCount";

/// The overlay restates the snapshot's `GetIntegrationResponse` in full and adds exactly the
/// one member the snapshot declares nowhere.
#[test]
fn the_overlay_restates_the_response_and_adds_one_member() {
    let snapshot = shapes(SNAPSHOT);
    let overlay = shapes(OVERLAY);

    let modelled = members(&snapshot, RESPONSE_SHAPE);
    let local = members(&overlay, RESPONSE_SHAPE);

    assert!(
        !modelled.contains_key(LOCAL_MEMBER),
        "case \"the snapshot\": {LOCAL_MEMBER} is declared by the snapshot now, so the local \
         declaration should give way to the modelled shape: {modelled:?}"
    );

    for (name, member) in &modelled {
        let restated = local.get(name).unwrap_or_else(|| {
            panic!(
                "case {name:?}: the overlay must restate every member the snapshot declares, \
                 got {local:?}"
            )
        });
        assert_eq!(
            without_docs(restated),
            without_docs(member),
            "case {name:?}: expected the overlay to restate the snapshot's declaration"
        );
    }

    let added: Vec<&String> = local
        .keys()
        .filter(|name| !modelled.contains_key(name.as_str()))
        .collect();
    assert_eq!(
        added,
        vec![&LOCAL_MEMBER.to_string()],
        "case \"the overlay\": expected it to add only {LOCAL_MEMBER}, got {added:?}"
    );
}

/// The statistics structure the added member targets is the overlay's own: the snapshot
/// declares no statistics shape for an integration, and the overlay declares exactly the one
/// counter the recordings show.
#[test]
fn the_statistics_shape_is_declared_by_the_overlay_alone() {
    let snapshot = shapes(SNAPSHOT);
    let overlay = shapes(OVERLAY);

    assert!(
        !snapshot.contains_key(STATS_SHAPE),
        "case \"the snapshot\": {STATS_SHAPE} is declared by the snapshot now, so the local \
         declaration should give way to the modelled shape"
    );
    let stats_members = members(&overlay, STATS_SHAPE);
    let declared: Vec<&String> = stats_members.keys().collect();
    assert_eq!(
        declared,
        vec![&COUNTER.to_string()],
        "case \"the overlay\": expected exactly the one counter, got {declared:?}"
    );
    let target = overlay[STATS_SHAPE]
        .pointer(&format!("/members/{COUNTER}/target"))
        .and_then(Value::as_str);
    assert_eq!(
        target,
        Some("com.amazonaws.customerprofiles#long"),
        "case \"the counter's target\": expected the same shape the domain's counters target, \
         got {target:?}"
    );
}

/// The added member reaches the wire: a `GetIntegration` body carries the object, with its
/// counter reported as a number.
#[tokio::test]
async fn a_get_integration_body_carries_the_declared_counter() {
    let emulator = Emulator::new();
    emulator.create_domain("statsonintegration", 90).await;
    let uri = "s3://statsonintegration/inbound/";
    let (status, put) = emulator
        .send(
            "PUT",
            "/domains/statsonintegration/integrations",
            Some(json!({ "Uri": uri, "ObjectTypeName": "CTR" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the integration\": expected PutIntegration 200, got {status} {put:?}"
    );

    let (status, body) = emulator
        .post(
            "/domains/statsonintegration/integrations",
            json!({ "Uri": uri }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the read\": expected GetIntegration 200, got {status} {body:?}"
    );

    let declared = members(&shapes(OVERLAY), STATS_SHAPE);
    for name in declared.keys() {
        let reported = body.pointer(&format!("/{LOCAL_MEMBER}/{name}"));
        assert!(
            reported.is_some_and(Value::is_number),
            "case {name:?}: expected {LOCAL_MEMBER}.{name} to be reported as a number, got \
             {reported:?} in {body:?}"
        );
    }
}
