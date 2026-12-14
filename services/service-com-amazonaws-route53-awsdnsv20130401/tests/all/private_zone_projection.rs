// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: a single-zone projection reports the TIER the zone is
//! in and the status that zone is in for every feature of the `Features` container that
//! applies to it — which, for a PRIVATE hosted zone, is none of them.
//!
//! `HostedZoneConfig$HostedZoneTier`: "If you don't specify a tier when you create a hosted
//! zone, Route 53 uses `STANDARD`. Route 53 always returns this value" — so the tier is a
//! member every projection carries, and being answered only inside its VPCs is no reason
//! for a zone to report none.
//!
//! `HostedZone$Features` is the other half of the rule, and it goes the other way: "the
//! features configuration for the hosted zone, including accelerated recovery settings and
//! status information" is a configuration of features of the PUBLIC namespace — accelerated
//! recovery, which "cannot be configured" on a private zone, Change History, and the change
//! guardrails that check what a zone publishes into that namespace. A private hosted zone is
//! outside all of them, so its container is reported EMPTY, while a public zone of the same
//! account reports a status for each feature it HOLDS one for — which, for the
//! accelerated-recovery status, means none until an accepted update has configured it.
//!
//! One zone read by one operation is ONE row of that class, so the table below spans it:
//! private zones differing in label count, in the Region their VPC was created in and in
//! whether they carry a comment, each read back through the create's own answer, the single
//! read and the comment update, with a PUBLIC zone of the same account beside them as the
//! contrast — the members the two kinds of zone report differ only where the service
//! documents the difference.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::CHANGE_HISTORY_DISABLED;
use service_com_amazonaws_route53_awsdnsv20130401::state::HOSTED_ZONE_TIER_STANDARD;

use crate::hosted_zone_features_envelope::{expected_guardrail_set, update_comment};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// The guardrails Route 53 has turned on for a zone it has just created, which every row
/// below reports the statuses of.
///
/// Source: the sibling envelope suite, which pins the published set and the set a new zone
/// starts with in one place rather than agreeing with whatever the service holds.
use crate::hosted_zone_features_envelope::GUARDRAILS_ON_A_NEW_ZONE;

/// One zone of the table: how it is created, and whether it is private.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block the create carries.
    extra: &'static str,
    private: bool,
}

/// The zones the table spans: private zones differing in label count, VPC Region and
/// comment, and the public zone they are contrasted with.
fn zone_rows() -> [ZoneRow; 4] {
    [
        ZoneRow {
            case: "a private zone with one VPC",
            name: "projected-private.example.com",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            private: true,
        },
        ZoneRow {
            case: "a private zone with a comment, in another Region",
            name: "zone.sub.projected-private.example.co.uk",
            extra: "<HostedZoneConfig><Comment>private</Comment>\
                    <PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>eu-west-1</VPCRegion><VPCId>vpc-9f8e7d6c</VPCId></VPC>",
            private: true,
        },
        ZoneRow {
            case: "a private zone named with a trailing dot",
            name: "projected-private-dotted.example.net.",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-west-2</VPCRegion><VPCId>vpc-0a1b2c3d</VPCId></VPC>",
            private: true,
        },
        ZoneRow {
            case: "a public zone, the contrast",
            name: "projected-public.example.com",
            extra: "",
            private: false,
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_zone(router: &MultiServiceRouter, row: &ZoneRow, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, row.extra),
    )
    .await
}

/// The `(Name, Status)` pair of every `ChangeGuardrail` entry a reply carries, in document
/// order.
fn reported_guardrails(reply: &Reply) -> Vec<(String, String)> {
    let names = reply.all("ChangeGuardrail/Name");
    let statuses = reply.all("ChangeGuardrail/Status");
    assert_eq!(
        names.len(),
        statuses.len(),
        "every guardrail entry carries a Name and a Status, got {names:?} and {statuses:?} \
         with body {}",
        reply.body
    );
    names
        .into_iter()
        .map(str::to_string)
        .zip(statuses.into_iter().map(str::to_string))
        .collect()
}

/// Assert one projection of one row's zone reports the tier and every feature status that
/// zone is in.
fn assert_projection(case: &str, reader: &str, reply: &Reply, row: &ZoneRow) {
    let label = format!("{case} projected by {reader}");
    assert_eq!(
        reply.first("Config/HostedZoneTier"),
        Some(HOSTED_ZONE_TIER_STANDARD),
        "case {label:?}: every zone is in a tier and every projection reports it, got {:?} \
         with body {}",
        reply.first("Config/HostedZoneTier"),
        reply.body
    );
    // The container itself is reported for every zone — `<Features/>` and
    // `<Features></Features>` are the same empty container.
    assert!(
        reply.body.contains("<Features"),
        "case {label:?}: every projected zone carries its Features container; body {}",
        reply.body
    );
    // The public-DNS fallback feature's status is reported by no single-zone projection: the
    // account-wide listing is where a zone's posture is read.
    assert_eq!(
        reply.first("Features/PublicDNSFallbackStatus"),
        None,
        "case {label:?}: no single-zone projection reports a fallback status, got {:?} with \
         body {}",
        reply.first("Features/PublicDNSFallbackStatus"),
        reply.body
    );
    // Every status inside the container is a status of a PUBLIC-namespace feature, so a
    // private zone reports none of them and a public zone reports each.
    let expected_change_history = (!row.private).then_some(CHANGE_HISTORY_DISABLED);
    assert_eq!(
        reply.first("ChangeHistory/Status"),
        expected_change_history,
        "case {label:?}: expected the Change History status {expected_change_history:?}, got \
         {:?} with body {}",
        reply.first("ChangeHistory/Status"),
        reply.body
    );
    let accelerated = reply.first("Features/AcceleratedRecoveryStatus");
    // No zone of this table has had the feature configured, so none of them reports its
    // status: every value the member carries is a state an accepted
    // `UpdateHostedZoneFeatures` puts the zone into.
    assert_eq!(
        accelerated, None,
        "case {label:?}: expected no accelerated-recovery status for a zone nothing \
         configured the feature on, got {accelerated:?} with body {}",
        reply.body
    );
    let reported = reported_guardrails(reply);
    let expected_guardrails = if row.private {
        Vec::new()
    } else {
        expected_guardrail_set(row.private, &GUARDRAILS_ON_A_NEW_ZONE)
    };
    assert_eq!(
        reported, expected_guardrails,
        "case {label:?}: expected one entry per guardrail a zone of this kind reports, each \
         with the status the zone holds it in, got {reported:?} with body {}",
        reply.body
    );
}

#[tokio::test]
async fn every_single_zone_projection_reports_the_tier_and_feature_statuses_of_a_private_zone() {
    // The rule: the tier and the feature statuses a projection reports are the zone's own,
    // and a private hosted zone has them like any other zone — only the members the service
    // documents as public-only are left out of its projection. The rows span the private
    // zones; the readers span every single-zone projection of a `HostedZone`, with the
    // public row as the contrast.
    let router = router();
    for (index, row) in zone_rows().iter().enumerate() {
        let created = create_zone(&router, row, &format!("projected-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        assert_projection(row.case, "CreateHostedZone", &created, row);

        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_projection(row.case, "GetHostedZone", &read, row);

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_projection(row.case, "UpdateHostedZoneComment", &updated, row);

        // A read is a report: reading the zone again reports the same thing, so no reader
        // above changed what a later caller sees.
        let again = get_zone(&router, &zone_id).await;
        assert_projection(row.case, "GetHostedZone, read again", &again, row);
    }
}
