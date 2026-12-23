// SPDX-License-Identifier: CC0-1.0

//! The `operator` every PROJECTION of an EBS volume carries, driven over the wire the service
//! speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML —
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: a projection of a volume reports that volume's own answer to the `Operator`
//! question — "describes whether the resource is managed by a service provider and, if so,
//! describes the service provider that manages it" (`OperatorResponse`). A volume no service
//! provider manages answers `managed` false and `hiddenByDefault` false and names no
//! principal; that is an ANSWER, not an absent member, so every shape of this service that
//! models the member carries it: the volume itself (`DescribeVolumes`), its MODIFICATION
//! (`ModifyVolume`, `DescribeVolumesModifications`) and its STATUS (`DescribeVolumeStatus`).
//! A client that filters out operator-managed resources can only do so if the member is on
//! the wire wherever the volume is reported.
//!
//! The rows differ along what the rule generalises over: the volume's type, its size, its
//! provisioned IOPS and throughput, and which attribute the modification changes — so no row
//! is the specification. Bodies are read through the XML DOCUMENT rather than by substring,
//! because `operator` occurs at several depths of these answers.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, indexed};
use super::volume_lifecycle::{p, zone_name, REGION};
use super::wire::{child, child_text, document};

/// One row: the case, the volume's type and size, the IOPS and throughput it is created with,
/// and the size the modification grows it to.
struct Row {
    case: &'static str,
    volume_type: &'static str,
    size: i32,
    iops: Option<i32>,
    throughput: Option<i32>,
    target_size: i32,
}

/// The rows: a general purpose volume at the smallest size, one with provisioned IOPS and
/// throughput, a provisioned-IOPS volume, and a throughput-optimised one — four volume types,
/// four sizes and three kinds of configuration.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a gp2 volume",
            volume_type: "gp2",
            size: 1,
            iops: None,
            throughput: None,
            target_size: 2,
        },
        Row {
            case: "a gp3 volume with provisioned IOPS and throughput",
            volume_type: "gp3",
            size: 100,
            iops: Some(3_000),
            throughput: Some(125),
            target_size: 200,
        },
        Row {
            case: "an io1 volume",
            volume_type: "io1",
            size: 8,
            iops: Some(400),
            throughput: None,
            target_size: 16,
        },
        Row {
            case: "an st1 volume",
            volume_type: "st1",
            size: 125,
            iops: None,
            throughput: None,
            target_size: 250,
        },
    ]
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One call signed for `REGION` that must succeed, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The `(managed, principal, hiddenByDefault)` the `<operator>` of the one element of `body`
/// that carries `member` reports, and `None` when that element carries no `<operator>` at all
/// — the absence a client reading the member cannot tell from "not managed".
fn reported_operator(
    case: &str,
    body: &str,
    member: &str,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let parsed = document(case, body);
    let holder = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, member).is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no element carrying <{member}> in {body}"));
    child(holder, "operator").map(|operator| {
        (
            child_text(operator, "managed"),
            child_text(operator, "principal"),
            child_text(operator, "hiddenByDefault"),
        )
    })
}

/// The answer a volume of this account gives the `Operator` question: managed by nobody, named
/// after nobody, hidden by nothing.
fn unmanaged() -> Option<(Option<String>, Option<String>, Option<String>)> {
    Some((
        Some("false".to_string()),
        None,
        Some("false".to_string()),
    ))
}

#[tokio::test]
async fn every_projection_of_a_volume_reports_its_operator() {
    let router = emulator();
    let zone = zone_name(0);

    for row in rows() {
        let case = row.case;
        let mut params = vec![
            p("AvailabilityZone", zone.clone()),
            p("Size", row.size.to_string()),
            p("VolumeType", row.volume_type),
        ];
        if let Some(iops) = row.iops {
            params.push(p("Iops", iops.to_string()));
        }
        if let Some(throughput) = row.throughput {
            params.push(p("Throughput", throughput.to_string()));
        }
        let created = ok(&router, case, "CreateVolume", &params).await;
        let volume_id = element(&created, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: the create must report its volume: {created}"));
        let named = indexed("VolumeId", &[volume_id.as_str()]);

        // The volume itself: the answer every other projection below must agree with.
        let described = ok(&router, case, "DescribeVolumes", &named).await;
        assert_eq!(
            reported_operator(case, &described, "volumeId"),
            unmanaged(),
            "case {case:?}: the volume must answer the Operator question, got {described}"
        );

        // Its STATUS.
        let status = ok(&router, case, "DescribeVolumeStatus", &named).await;
        assert_eq!(
            reported_operator(case, &status, "volumeStatus"),
            unmanaged(),
            "case {case:?}: the status item reports the volume's operator, got {status}"
        );

        // Its MODIFICATION, as the modify answers it and as the describe reports it.
        let modified = ok(
            &router,
            case,
            "ModifyVolume",
            &[
                p("VolumeId", volume_id.clone()),
                p("Size", row.target_size.to_string()),
            ],
        )
        .await;
        assert_eq!(
            reported_operator(case, &modified, "modificationState"),
            unmanaged(),
            "case {case:?}: the modification reports the volume's operator, got {modified}"
        );
        let modifications = ok(
            &router,
            case,
            "DescribeVolumesModifications",
            &named,
        )
        .await;
        assert_eq!(
            reported_operator(case, &modifications, "modificationState"),
            unmanaged(),
            "case {case:?}: the reported modification carries the same operator, got \
             {modifications}"
        );
    }
}

/// The member is the ANSWER to a question, so a volume whose stored record holds no operator
/// at all still has the question answered about it wherever it is projected — the one place
/// the answer is written ([`ec2::state::unmanaged_operator`]) decides it for every reader.
#[tokio::test]
async fn the_operator_answer_is_the_volumes_own() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "a stored volume";
    let created = ok(
        &router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", zone_name(0)), p("Size", "8")],
    )
    .await;
    let volume_id = element(&created, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report its volume: {created}"));

    // What the stored volume answers is what every projection of it reports, so the two
    // cannot be read from two places.
    let stored = {
        let state = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
        let guard = state.lock();
        guard
            .volumes
            .get(&volume_id)
            .and_then(|record| record.view.operator.clone())
            .unwrap_or_else(|| panic!("case {case:?}: the store must hold the volume"))
    };
    assert_eq!(
        (stored.managed, stored.principal, stored.hidden_by_default),
        (Some(false), None, Some(false)),
        "case {case:?}: a volume of this account is managed by no service provider"
    );

    let status = ok(
        &router,
        case,
        "DescribeVolumeStatus",
        &indexed("VolumeId", &[volume_id.as_str()]),
    )
    .await;
    assert_eq!(
        reported_operator(case, &status, "volumeStatus"),
        unmanaged(),
        "case {case:?}: the status item reports exactly that answer, got {status}"
    );
}
