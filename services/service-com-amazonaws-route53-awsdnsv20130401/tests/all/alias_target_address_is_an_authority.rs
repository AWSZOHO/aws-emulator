// SPDX-License-Identifier: CC0-1.0

//! An `AliasTarget$DNSName` that names an ADDRESS names an AUTHORITY and nothing
//! else.
//!
//! The rule under test: **a resource of this emulator publishes its data plane as
//! the address a client dials, so an alias target is read as that address only
//! when the value is an authority — a `host[:port]` written with the characters a
//! hostname, an address literal and a port carry — and a value carrying any
//! further component of a URI (a path above all, and equally a scheme, userinfo, a
//! query or a fragment) names no address at all: it is held against the hosted
//! zone its `AliasTarget.HostedZoneId` names like any other name, and a change
//! whose target does not lie within that zone is refused with HTTP 400
//! `InvalidChangeBatch`, leaving the zone untouched.**
//!
//! `AliasTarget$DNSName` is "the DNS domain name for another resource with which
//! you want to route traffic to" — "the name of the associated CloudFront
//! distribution, such as `da1b2c3d4e5.cloudfront.net`" for the one id AWS
//! publishes for every distribution — and `AliasTarget$HostedZoneId` names the
//! zone the target lives in. A client reads the stored target back to verify a
//! binding, feeds it to a resolver, or hands it to a TLS client as the name to
//! present, so a value it would first have to take apart — one with a path inside
//! it — names neither a resource of a published zone nor an address this emulator
//! answers at.
//!
//! The rows differ along what the rule generalises over: which URI component
//! beyond the authority the value carries (a path, a bare trailing separator, a
//! scheme, userinfo, a query, a fragment), the form of the host it carries it on
//! (an IPv4 literal with a port, a bracketed IPv6 one, a hostname under the
//! published target domain), which published zone the target was declared under,
//! and — as the accepted rows — the authorities and names the same reading must go
//! on taking: an address with a port, one without, a bracketed IPv6 one, and a
//! name that really lies within the target zone.
//!
//! The harness is the sibling suites': the router, the zone create and the change
//! builders come from [`crate::hosted_zone_records`] and
//! [`crate::record_set_validation`], so every call goes through the same router a
//! socket-served request goes through.

use std::sync::Arc;

use service_common::published_data_planes::PublishedPlanes;
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{create_zone_ok, router};
use crate::record_set_validation::{change, list, message, submit, Rrset};

/// The zone every row below writes its record set in.
const ZONE: &str = "example.com";

/// The id AWS publishes for every CloudFront distribution, and the one it
/// publishes for every Global Accelerator accelerator
/// (`smithy_query(query="doc",shape="AliasTarget",member="HostedZoneId")`).
const CLOUDFRONT_ZONE: &str = "Z2FDTNDATAQYW2";
const GLOBAL_ACCELERATOR_ZONE: &str = "Z2BJ6XQ5FK7U4H";

/// One entry of the per-Region Amazon S3 WEBSITE endpoint table that member's
/// documentation links (the *Amazon S3 Website Endpoints* table of the Amazon Web
/// Services General Reference): `eu-west-1`.
const S3_WEBSITE_ZONE_EU_WEST_1: &str = "Z1BKCTXD74EZPE";

/// The signing name CloudFront records a published data-plane address under,
/// which is the `sigv4Name` of its own model.
const CLOUDFRONT: &str = "cloudfront";

/// One alias target, the published zone it is declared under, and whether the
/// batch must be refused.
struct Row {
    case: &'static str,
    /// The `AliasTarget.HostedZoneId` the change names.
    zone: &'static str,
    /// The `AliasTarget.DNSName` the change names.
    target: &'static str,
    /// Whether the batch must be refused.
    refused: bool,
}

/// The target in the form a refusal and a listing report it in: lower-cased and
/// terminated by the root dot.
fn reported(target: &str) -> String {
    format!("{}.", target.trim_end_matches('.').to_ascii_lowercase())
}

/// The whole message a refused batch carries for one row.
fn out_of_zone(target: &str, zone_id: &str) -> String {
    format!(
        "[Tried to create an alias that targets {}, type A in zone {zone_id}, but the alias \
         target name does not lie within the target zone]",
        reported(target)
    )
}

/// Submit one row's alias as a `CREATE`, and assert the verdict the rule gives it
/// — and, for an accepted one, that the stored target reads back as submitted.
async fn assert_row(router: &MultiServiceRouter, zone_id: &str, index: usize, row: &Row) {
    let case = row.case;
    let record = Rrset::new(&format!("alias{index}.{ZONE}"), "A").alias(row.zone, row.target);
    let reply = submit(router, zone_id, &change("CREATE", &record)).await;
    let listed = list(router, zone_id).await;
    let names = listed.all("ResourceRecordSet/Name");
    let stands_at = record.canonical();
    if row.refused {
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidChangeBatch",
            "case {case:?}: expected InvalidChangeBatch, got {}",
            reply.body
        );
        let actual = message(&reply);
        let expected = out_of_zone(row.target, row.zone);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
        );
        assert!(
            !names.contains(&stands_at.as_str()),
            "case {case:?}: a refused batch must land nothing, but {stands_at} is listed in \
             {names:?}"
        );
        return;
    }
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected the alias to be accepted, got {} with body {}",
        reply.status, reply.body
    );
    let targets = listed.all("AliasTarget/DNSName");
    let expected = reported(row.target);
    assert!(
        targets.contains(&expected.as_str()),
        "case {case:?}: expected the alias target {expected:?} in the listing, got {targets:?}"
    );
}

#[tokio::test]
async fn an_alias_target_carrying_more_than_an_authority_names_no_address() {
    let rows: &[Row] = &[
        Row {
            case: "an authority with a reserved data-plane path appended",
            zone: CLOUDFRONT_ZONE,
            target: "127.0.0.1:41101/_aws/cloudfront/e123",
            refused: true,
        },
        Row {
            case: "an authority with nothing but the path separator appended",
            zone: CLOUDFRONT_ZONE,
            target: "127.0.0.1:41102/",
            refused: true,
        },
        Row {
            case: "a bracketed IPv6 authority with a path appended",
            zone: CLOUDFRONT_ZONE,
            target: "[::1]:41103/object.txt",
            refused: true,
        },
        Row {
            case: "a whole URL, scheme included",
            zone: GLOBAL_ACCELERATOR_ZONE,
            target: "https://127.0.0.1:41104/object.txt",
            refused: true,
        },
        Row {
            case: "an authority behind userinfo",
            zone: GLOBAL_ACCELERATOR_ZONE,
            target: "viewer@127.0.0.1:41105",
            refused: true,
        },
        Row {
            case: "an authority with a query appended",
            zone: S3_WEBSITE_ZONE_EU_WEST_1,
            target: "127.0.0.1:41106?versionId=1",
            refused: true,
        },
        Row {
            case: "an authority with a fragment appended",
            zone: S3_WEBSITE_ZONE_EU_WEST_1,
            target: "127.0.0.1:41107#top",
            refused: true,
        },
        Row {
            case: "a name under the published target domain with a path appended",
            zone: CLOUDFRONT_ZONE,
            target: "d111111abcdef8.cloudfront.net/index.html",
            refused: true,
        },
        Row {
            // An address this emulator published nothing at: no service to hold
            // the target against, so it is accepted whatever zone it names.
            case: "an authority with a port",
            zone: CLOUDFRONT_ZONE,
            target: "127.0.0.1:41110",
            refused: false,
        },
        Row {
            case: "an authority with no port at all",
            zone: CLOUDFRONT_ZONE,
            target: "127.0.0.2",
            refused: false,
        },
        Row {
            case: "a bracketed IPv6 authority",
            zone: GLOBAL_ACCELERATOR_ZONE,
            target: "[::1]:41111",
            refused: false,
        },
        Row {
            case: "a name that lies within the published target zone",
            zone: CLOUDFRONT_ZONE,
            target: "d111111abcdef8.cloudfront.net",
            refused: false,
        },
    ];

    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "alias-target-address-is-an-authority").await;
    for (index, row) in rows.iter().enumerate() {
        assert_row(&router, &zone_id, index, row).await;
    }
}

#[tokio::test]
async fn the_address_a_service_published_is_taken_but_a_path_on_it_is_not() {
    // The address CloudFront published for one of its resources: the authority
    // itself lies within the zone AWS publishes for that service's resources, and
    // the same authority with the emulator's reserved data-plane path appended
    // names no resource of it.
    let published = "127.0.0.1:41120";
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let planes = PublishedPlanes::of(&*engine).expect("the engine vends the register");
    planes.publish(published, CLOUDFRONT);
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(engine),
    );

    let zone_id = create_zone_ok(&router, ZONE, "alias-target-published-authority").await;
    let rows: &[Row] = &[
        Row {
            case: "the published authority itself",
            zone: CLOUDFRONT_ZONE,
            target: published,
            refused: false,
        },
        Row {
            case: "the published authority with a data-plane path appended",
            zone: CLOUDFRONT_ZONE,
            target: "127.0.0.1:41120/_aws/cloudfront/e123",
            refused: true,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        assert_row(&router, &zone_id, index, row).await;
    }
}
