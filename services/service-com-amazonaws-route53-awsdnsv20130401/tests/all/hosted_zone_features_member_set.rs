// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of WHICH members a single-zone projection's `Features` container
//! carries, as the whole member set rather than one member at a time.
//!
//! THE RULE: `HostedZone$Features` is "the features configuration for the hosted zone", so
//! every projected zone carries the container, and what is INSIDE it is the status of each
//! feature that applies to a zone of THAT KIND:
//!
//! * a PUBLIC zone carries the Change History status its tier decides and one entry per
//!   change guardrail of the service's catalog, plus the accelerated-recovery status of the
//!   setting an accepted `UpdateHostedZoneFeatures` left — which a zone no features request
//!   has touched holds none of, so the member is left out of its container;
//! * a PRIVATE zone carries the public-DNS fallback status, the feature "supported only for
//!   private hosted zones" (`CreateHostedZone$EnablePublicDNSFallback`), the same Change
//!   History status, and one entry per guardrail that applies to it — all but the one that
//!   "applies only to public hosted zones" (`ChangeGuardrail$Name`);
//! * no single-zone projection carries `FailureReasons`, because no features change this
//!   store accepts fails, and none carries the member its kind of zone has no feature for.
//!
//! The member names are written out here from
//! `smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneFeatures")` rather
//! than read off the service, so a projection that grows or drops a member fails.
//!
//! The rows span what the rule generalises over: public and private zones, one to three
//! labels, with and without a comment, with and without a trailing dot, and the VPC Region
//! a private zone names; the readers span every single-zone projection of a `HostedZone`,
//! with the account-wide listing beside them as the contrast.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_features_envelope::{features_blocks, features_of, update_comment};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// The member of `HostedZoneFeatures` a container carries only once an accepted
/// `UpdateHostedZoneFeatures` has configured that feature: every status it can carry is a
/// state such an update puts the zone into, so a zone nothing configured reports none. The
/// feature is a PUBLIC zone's, which the update refuses to configure on a private zone at
/// all.
const MEMBER_ONLY_A_CONFIGURED_ZONE_CARRIES: &str = "AcceleratedRecoveryStatus";

/// The members of `HostedZoneFeatures` a PRIVATE zone's container carries and a public
/// one's does not.
const PRIVATE_ZONE_MEMBERS: [&str; 1] = ["PublicDNSFallbackStatus"];

/// The members of `HostedZoneFeatures` EVERY single-zone projection carries, whatever kind
/// of zone it projects.
const MEMBERS_EVERY_ZONE_CARRIES: [&str; 2] = ["ChangeHistory", "ChangeGuardrails"];

/// The member of `HostedZoneFeatures` no single-zone projection carries: the failure
/// reasons of a features change that failed.
const MEMBERS_NO_READER_CARRIES: [&str; 1] = ["FailureReasons"];

/// One zone of the table: how it is created, and whether it is private.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block the create carries.
    extra: &'static str,
    private: bool,
}

/// The zones the table spans.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "member-set-plain.example.com",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone with a comment",
            name: "zone.sub.member-set.example.net",
            extra: "<HostedZoneConfig><Comment>commented</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a public zone named with a trailing dot",
            name: "member-set-dotted.example.org.",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a private zone with one VPC",
            name: "member-set-private.example.com",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            private: true,
        },
        ZoneRow {
            case: "a private zone with a comment, in another Region",
            name: "member-set-private-commented.example.co.uk",
            extra: "<HostedZoneConfig><Comment>private</Comment>\
                    <PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>eu-west-1</VPCRegion><VPCId>vpc-9f8e7d6c</VPCId></VPC>",
            private: true,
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

/// Assert one container carries exactly the members a zone of this kind reports. `private`
/// is the zone's kind; no zone of the table has had a feature configured on it, so none
/// carries [`MEMBER_ONLY_A_CONFIGURED_ZONE_CARRIES`].
fn assert_member_set(case: &str, container: &str, private: bool) {
    for member in MEMBERS_NO_READER_CARRIES {
        assert!(
            !container.contains(&format!("<{member}>")),
            "case {case:?}: no single-zone projection reports {member}, got {container:?}"
        );
    }
    for member in MEMBERS_EVERY_ZONE_CARRIES {
        assert!(
            container.contains(&format!("<{member}>")),
            "case {case:?}: {member} is reported for every zone, got {container:?}"
        );
    }
    assert!(
        !container.contains(&format!("<{MEMBER_ONLY_A_CONFIGURED_ZONE_CARRIES}>")),
        "case {case:?}: nothing configured accelerated recovery on this zone, so its \
         container reports no {MEMBER_ONLY_A_CONFIGURED_ZONE_CARRIES}, got {container:?}"
    );
    for member in PRIVATE_ZONE_MEMBERS {
        let carried = container.contains(&format!("<{member}>"));
        assert_eq!(
            carried, private,
            "case {case:?}: {member} is reported for a private zone and for no public one, \
             got {container:?}"
        );
    }
}

#[tokio::test]
async fn every_single_zone_projection_carries_the_member_set_of_its_kind_of_zone() {
    let router = router();
    let rows = zone_rows();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(&router, row, &format!("member-set-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );

        for (reader, reply) in [
            ("CreateHostedZone", &created),
            ("GetHostedZone", &read),
            ("UpdateHostedZoneComment", &updated),
        ] {
            let case = format!("{} projected by {reader}", row.case);
            // The container itself is reported for every zone, carrying that zone's own
            // statuses.
            assert!(
                reply.body.contains("<Features"),
                "case {case:?}: every projected zone opens its Features container; body {}",
                reply.body
            );
            let container = features_of(&case, reply, 1)[0];
            assert_member_set(&case, container, row.private);
        }
    }

    // The CONTRAST: the account-wide listing reports the public-DNS fallback posture for
    // every zone of the account, public ones included — a summary row reports the posture a
    // zone's state holds rather than the features of its kind.
    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        listed.status, 200,
        "the account-wide listing: expected 200, got {} with body {}",
        listed.status, listed.body
    );
    let containers = features_blocks(&listed.body);
    assert_eq!(
        containers.len(),
        rows.len(),
        "the account-wide listing: expected one container per zone of the account ({}), got \
         {}; body {}",
        rows.len(),
        containers.len(),
        listed.body
    );
    for container in containers {
        assert!(
            container.contains("<PublicDNSFallbackStatus>"),
            "the account-wide listing: every row reports the zone's fallback posture, got \
             {container:?}"
        );
    }
}
