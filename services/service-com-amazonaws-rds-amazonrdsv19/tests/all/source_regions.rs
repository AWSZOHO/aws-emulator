// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeSourceRegions`.
//!
//! The rule under test: the report names every Amazon Web Services Region of the PARTITION
//! the request was signed for except the Region of the call itself, each named with the
//! endpoint its own RDS API is reached at here, reported available and as supporting
//! automated-backup replication into the Region of the call — so a cross-Region read
//! replica, DB snapshot copy or backup replication made from any Region this emulator serves
//! has an origin the report names, whether or not that Region holds a resource yet.
//!
//! The table below spans what the rule generalises over: the partition the Region of the
//! call belongs to (commercial, China, GovCloud, an isolated one), how many Regions that
//! partition holds (many, two, one), and where in its own partition the Region of the call
//! sits. The Region codes are the ones this emulator publishes for the wire
//! (`emulator_telemetry::policy::KNOWN_REGIONS`), and the member set and each member's
//! meaning come from the `SourceRegion` shape itself
//! (`smithy_query(query="shape",shape="SourceRegion")`).
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so the assertions
//! read the XML the emulator itself answered with.

use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::db_instances::{
    call_in, emulator, emulator_with_engine, expect_error, expect_ok, member_names, optional_text,
    subtrees, text,
};

/// A call that carries no parameters beyond the `Action` and `Version` the harness adds.
const NO_PARAMS: [(&str, &str); 0] = [];

/// The members `SourceRegion` carries, in the order this front door reports them
/// (`smithy_query(query="shape",shape="SourceRegion")`).
const SOURCE_REGION_MEMBERS: [&str; 4] = [
    "RegionName",
    "Endpoint",
    "Status",
    "SupportsDBInstanceAutomatedBackupsReplication",
];

/// One Region the report is asked for, and what it must and must not name.
struct SourcesCase {
    case: &'static str,
    /// The Region the request is signed for.
    signed_in: &'static str,
    /// Region codes the report must name.
    reported: &'static [&'static str],
    /// Region codes the report must NOT name.
    withheld: &'static [&'static str],
    /// Whether [`Self::reported`] is the WHOLE report — which only a partition every Region
    /// of which is listed here can state.
    exhaustive: bool,
}

/// The Regions of each partition, as the Region of the call sees them.
const SOURCES_CASES: &[SourcesCase] = &[
    SourcesCase {
        case: "the commercial partition, from the Region most of these tests use",
        signed_in: "us-west-2",
        reported: &[
            "af-south-1",
            "ap-southeast-4",
            "eu-central-1",
            "mx-central-1",
            "us-east-1",
        ],
        withheld: &[
            // The Region of the call is not one of its own sources.
            "us-west-2",
            // No cross-Region feature of this service crosses a partition boundary.
            "cn-north-1",
            "us-gov-west-1",
            "us-iso-east-1",
            "us-isob-east-1",
            "eu-isoe-west-1",
        ],
        exhaustive: false,
    },
    SourcesCase {
        case: "the commercial partition, from Europe",
        signed_in: "eu-central-1",
        reported: &["eu-central-2", "il-central-1", "us-west-2"],
        withheld: &["eu-central-1", "cn-northwest-1", "us-gov-east-1"],
        exhaustive: false,
    },
    SourcesCase {
        case: "the China partition, which this emulator publishes two Regions of",
        signed_in: "cn-north-1",
        reported: &["cn-northwest-1"],
        withheld: &["cn-north-1", "us-east-1", "us-gov-west-1"],
        exhaustive: true,
    },
    SourcesCase {
        case: "GovCloud, from its western Region",
        signed_in: "us-gov-west-1",
        reported: &["us-gov-east-1"],
        withheld: &["us-gov-west-1", "us-east-1", "us-iso-east-1"],
        exhaustive: true,
    },
    SourcesCase {
        case: "an isolated partition this emulator publishes two Regions of",
        signed_in: "us-isof-east-1",
        reported: &["us-isof-south-1"],
        withheld: &[
            "us-isof-east-1",
            // The other isolated partitions are partitions of their own.
            "us-iso-east-1",
            "us-isob-east-1",
            "eu-isoe-west-1",
            "us-east-1",
        ],
        exhaustive: true,
    },
    SourcesCase {
        case: "an isolated partition this emulator publishes a single Region of",
        signed_in: "eu-isoe-west-1",
        reported: &[],
        withheld: &["eu-isoe-west-1", "eu-west-1", "us-iso-east-1"],
        exhaustive: true,
    },
];

/// The Region codes one `DescribeSourceRegions` answer names, in reported order.
fn reported_regions(xml: &str) -> Vec<String> {
    subtrees(xml, "SourceRegion")
        .iter()
        .map(|record| text(record, "RegionName"))
        .collect()
}

#[tokio::test]
async fn the_report_names_its_partitions_other_regions() {
    let router = emulator();
    for case in SOURCES_CASES {
        let body = expect_ok(
            case.case,
            call_in(
                &router,
                case.signed_in,
                "DescribeSourceRegions",
                &NO_PARAMS,
            )
            .await,
        );
        let reported = reported_regions(&body);
        for expected in case.reported {
            assert!(
                reported.iter().any(|named| named == expected),
                "case {:?}: expected {expected} among the source Regions, got {reported:?}",
                case.case
            );
        }
        for withheld in case.withheld {
            assert!(
                !reported.iter().any(|named| named == withheld),
                "case {:?}: expected {withheld} to be no source Region of {}, got {reported:?}",
                case.case,
                case.signed_in
            );
        }
        if case.exhaustive {
            assert_eq!(
                reported, case.reported,
                "case {:?}: expected exactly {:?}, got {reported:?}",
                case.case, case.reported
            );
        }
        assert!(
            reported.is_sorted(),
            "case {:?}: expected the Regions in ascending code order, got {reported:?}",
            case.case
        );
    }
}

#[tokio::test]
async fn every_reported_region_carries_the_four_members_of_the_record() {
    let router = emulator();
    for case in SOURCES_CASES {
        let body = expect_ok(
            case.case,
            call_in(
                &router,
                case.signed_in,
                "DescribeSourceRegions",
                &NO_PARAMS,
            )
            .await,
        );
        for record in subtrees(&body, "SourceRegion") {
            let members = member_names(&record);
            assert_eq!(
                members, SOURCE_REGION_MEMBERS,
                "case {:?}: expected the record's four members, got {members:?} in {record}",
                case.case
            );
            let status = text(&record, "Status");
            assert_eq!(
                status, "available",
                "case {:?}: expected an available source Region, got {status:?} in {record}",
                case.case
            );
            let replicates = text(&record, "SupportsDBInstanceAutomatedBackupsReplication");
            assert_eq!(
                replicates, "true",
                "case {:?}: expected backup replication into {} to be supported, got \
                 {replicates:?} in {record}",
                case.case, case.signed_in
            );
        }
    }
}

/// One address this emulator can be served at: the source Region's endpoint names that
/// Region and not this process, so it is the same whatever address the call reached.
struct EndpointCase {
    case: &'static str,
    /// The base URL the router is served at, or `None` for a router served on no port.
    served_at: Option<&'static str>,
}

/// A served emulator and one served on no port report the same source-Region endpoints.
const ENDPOINT_CASES: &[EndpointCase] = &[
    EndpointCase {
        case: "served on no port at all",
        served_at: None,
    },
    EndpointCase {
        case: "served on a loopback port",
        served_at: Some("https://127.0.0.1:9297"),
    },
    EndpointCase {
        case: "served under a name of its own",
        served_at: Some("https://rds-emulator.localhost:8443"),
    },
];

#[tokio::test]
async fn every_reported_region_is_named_by_its_own_regional_endpoint() {
    // The Region of the call, and the zone that Region's partition publishes its endpoints in
    // — every Region one call reports is in the caller's own partition, so one zone per row
    // (the `dnsSuffix` of `aws` and of `aws-cn`).
    const CALLS: [(&str, &str); 2] = [
        ("us-west-2", "amazonaws.com"),
        ("cn-north-1", "amazonaws.com.cn"),
    ];
    for case in ENDPOINT_CASES {
        let (mut router, _engine) = emulator_with_engine();
        if let Some(base) = case.served_at {
            router.set_url_base(EndpointUrl::parse(base).expect("the row's base URL must parse"));
        }
        for (signed_in, zone) in CALLS {
            let body = expect_ok(
                case.case,
                call_in(&router, signed_in, "DescribeSourceRegions", &NO_PARAMS).await,
            );
            let records = subtrees(&body, "SourceRegion");
            assert!(
                !records.is_empty(),
                "case {:?}: expected the source Regions of {signed_in}, got {body}",
                case.case
            );
            for record in records {
                let named = text(&record, "RegionName");
                let endpoint = text(&record, "Endpoint");
                // The endpoint identity of this service in the Region the record names: the
                // `https` scheme, this service's endpoint prefix, the Region, and the zone
                // that Region's partition publishes its endpoints in.
                let expected = format!("https://rds.{named}.{zone}");
                assert_eq!(
                    endpoint, expected,
                    "case {:?}: expected {named}'s own regional endpoint, got {endpoint:?}",
                    case.case
                );
            }
        }
    }
}

/// One `RegionName` the report is narrowed by, and the Regions it must then name.
struct NarrowingCase {
    case: &'static str,
    region_name: &'static str,
    expected: &'static [&'static str],
}

/// `RegionName` names ONE source Region to report.
const NARROWING_CASES: &[NarrowingCase] = &[
    NarrowingCase {
        case: "a Region of the caller's own partition",
        region_name: "us-east-1",
        expected: &["us-east-1"],
    },
    NarrowingCase {
        case: "the same Region, spelled in upper case",
        region_name: "US-EAST-1",
        expected: &["us-east-1"],
    },
    NarrowingCase {
        case: "another Region of the same partition",
        region_name: "ap-southeast-7",
        expected: &["ap-southeast-7"],
    },
    NarrowingCase {
        case: "the Region of the call, which is no source of itself",
        region_name: "us-west-2",
        expected: &[],
    },
    NarrowingCase {
        case: "a Region of another partition",
        region_name: "cn-north-1",
        expected: &[],
    },
    NarrowingCase {
        case: "a value that names no Region this emulator publishes",
        region_name: "xx-nowhere-9",
        expected: &[],
    },
];

#[tokio::test]
async fn region_name_narrows_the_report_to_the_region_it_names() {
    let router = emulator();
    for case in NARROWING_CASES {
        let body = expect_ok(
            case.case,
            call_in(
                &router,
                "us-west-2",
                "DescribeSourceRegions",
                &[("RegionName", case.region_name)],
            )
            .await,
        );
        let reported = reported_regions(&body);
        assert_eq!(
            reported, case.expected,
            "case {:?}: expected {:?} for RegionName {}, got {reported:?}",
            case.case, case.expected, case.region_name
        );
    }
}

#[tokio::test]
async fn a_marker_resumes_the_report_beyond_the_records_a_page_served() {
    let router = emulator();
    // The whole report, which the pages below have to add up to: the default page size is
    // larger than any partition this emulator publishes, so one call serves all of it.
    let whole = reported_regions(&expect_ok(
        "the whole report",
        call_in(&router, "us-west-2", "DescribeSourceRegions", &NO_PARAMS).await,
    ));
    assert!(
        whole.len() > 20,
        "the commercial partition must hold more Regions than one small page, got {whole:?}"
    );

    let page_size = 20usize;
    let mut walked: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    // Bounded by the records the report holds: each page serves at least one of them, so a
    // report that handed out a marker forever would be a defect this loop stops on.
    for _ in 0..=whole.len() {
        let mut params: Vec<(&str, String)> = vec![("MaxRecords", page_size.to_string())];
        if let Some(resume) = &marker {
            params.push(("Marker", resume.clone()));
        }
        let body = expect_ok(
            "one page of the report",
            call_in(&router, "us-west-2", "DescribeSourceRegions", &params).await,
        );
        let page = reported_regions(&body);
        assert!(
            page.len() <= page_size,
            "a page must hold at most the MaxRecords it was asked for, got {page:?}"
        );
        walked.extend(page.iter().cloned());
        marker = optional_text(&body, "Marker");
        match &marker {
            // A marker is handed out only while records remain, so a page that carried one
            // must have been full.
            Some(_) => assert_eq!(
                page.len(),
                page_size,
                "a marker was handed out beside a page that was not full: {page:?}"
            ),
            None => break,
        }
    }
    assert!(
        marker.is_none(),
        "the walk must end with no marker, got {marker:?}"
    );
    assert_eq!(
        walked, whole,
        "the pages must add up to the whole report, in its order and with no repeats"
    );
}

/// One request the report refuses, with the status and wire error code it refuses it with.
struct RefusalCase {
    case: &'static str,
    params: &'static [(&'static str, &'static str)],
    status: u16,
    code: &'static str,
}

/// What the report refuses: a `MaxRecords` outside the window the member documents
/// ("Minimum 20, maximum 100"), a `Filters` it does not serve ("This parameter isn't
/// currently supported.") and a `Marker` this front door's codec could not have produced.
const REFUSAL_CASES: &[RefusalCase] = &[
    RefusalCase {
        case: "a MaxRecords below the documented minimum",
        params: &[("MaxRecords", "19")],
        status: 400,
        code: "InvalidParameterValue",
    },
    RefusalCase {
        case: "a MaxRecords above the documented maximum",
        params: &[("MaxRecords", "101")],
        status: 400,
        code: "InvalidParameterValue",
    },
    RefusalCase {
        case: "a filter, which this report does not serve",
        params: &[
            ("Filters.Filter.1.Name", "region-name"),
            ("Filters.Filter.1.Values.Value.1", "us-east-1"),
        ],
        status: 400,
        code: "ValidationException",
    },
    RefusalCase {
        case: "a marker no page of this report handed out",
        params: &[("Marker", "@@not-a-token@@")],
        status: 400,
        code: "InvalidParameterValue",
    },
];

#[tokio::test]
async fn the_report_refuses_what_it_does_not_serve() {
    let router = emulator();
    for case in REFUSAL_CASES {
        expect_error(
            case.case,
            call_in(&router, "us-west-2", "DescribeSourceRegions", case.params).await,
            case.status,
            case.code,
        );
    }
}

/// The report is the same answer before and after a Region holds resources: it reports which
/// Regions a cross-Region feature can reach, not which of them hold anything.
#[tokio::test]
async fn the_report_does_not_depend_on_what_a_region_holds() {
    let router: MultiServiceRouter = emulator();
    let before = reported_regions(&expect_ok(
        "before any resource exists",
        call_in(&router, "us-west-2", "DescribeSourceRegions", &NO_PARAMS).await,
    ));
    expect_ok(
        "create a DB parameter group in another Region",
        call_in(
            &router,
            "us-east-1",
            "CreateDBParameterGroup",
            &[
                ("DBParameterGroupName", "emu-source-regions"),
                ("DBParameterGroupFamily", "postgres16"),
                ("Description", "a group in the source Region"),
            ],
        )
        .await,
    );
    let after = reported_regions(&expect_ok(
        "after a resource exists in one of the reported Regions",
        call_in(&router, "us-west-2", "DescribeSourceRegions", &NO_PARAMS).await,
    ));
    assert_eq!(
        after, before,
        "the source Regions of a Region are the same whatever another Region holds"
    );
}
