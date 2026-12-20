// SPDX-License-Identifier: CC0-1.0

//! The RANGE of launch template versions `DescribeLaunchTemplateVersions` reports, driven end
//! to end over the wire the service speaks (`ec2Query`) through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! The rule under test: `MinVersion` and `MaxVersion`
//! (`smithy_query(query="operation",operation="DescribeLaunchTemplateVersions")`, both plain
//! strings carrying a version NUMBER) bound the range of version numbers reported, and a bound is
//! one of the versions in its own range — so a request bounded below at a version reports that
//! version, one bounded above at it reports it too, and naming one number as both edges reports
//! exactly that version. A request that names a bound outside the versions held reports the
//! versions on the inside of it, and one whose bounds cross reports none.
//!
//! Each row is a distinct input along what the rule generalises over: which edge is named, where
//! each edge sits relative to the versions held (below them, on the oldest, inside, on the
//! newest, past them) and whether the two edges meet or cross — so no row is the specification on
//! its own.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, owned};

/// The Region every call here is signed for. A launch template carries no Region member, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// An AMI id of the right FORM for the launch parameters the versions carry: a launch template
/// stores its parameters without resolving them, so which image it names is not the subject.
const SOME_AMI: &str = "ami-00000000000000001";

/// How many versions the template under test holds, so a row can name an edge below every
/// version, on either end, inside, and past them all.
const VERSIONS_HELD: i64 = 4;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One call that has to succeed, as the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One template holding [`VERSIONS_HELD`] versions, answering its id.
async fn template_with_versions(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(
        case,
        router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", "version.range"),
            p("LaunchTemplateData.ImageId", SOME_AMI),
            p("LaunchTemplateData.InstanceType", "t3.micro"),
        ],
    )
    .await;
    let launch_template_id = element(&body, "launchTemplateId").unwrap_or_else(|| {
        panic!("case {case:?}: the create must report the id it minted: {body}")
    });
    for number in 2..=VERSIONS_HELD {
        ok(
            case,
            router,
            "CreateLaunchTemplateVersion",
            &[
                p("LaunchTemplateId", launch_template_id.clone()),
                p("LaunchTemplateData.InstanceType", "t3.small"),
                p("VersionDescription", format!("version {number}")),
            ],
        )
        .await;
    }
    launch_template_id
}

/// One range row: what it covers, the bounds the request names, and the version numbers the
/// answer must carry (newest first, the order this operation reports in).
struct RangeRow {
    case: &'static str,
    min_version: Option<&'static str>,
    max_version: Option<&'static str>,
    expected: Vec<&'static str>,
}

/// The rule, over the bounds a request may name.
#[tokio::test]
async fn the_version_bounds_name_the_oldest_and_newest_version_reported() {
    let (router, _engine) = super::ec2_query::emulator();
    let launch_template_id = template_with_versions("setup", &router).await;

    let rows: Vec<RangeRow> = vec![
        RangeRow {
            case: "no bound at all reports every version",
            min_version: None,
            max_version: None,
            expected: vec!["4", "3", "2", "1"],
        },
        RangeRow {
            case: "MinVersion on the oldest version held",
            min_version: Some("1"),
            max_version: None,
            expected: vec!["4", "3", "2", "1"],
        },
        RangeRow {
            case: "MinVersion inside the versions held reports it and the newer ones",
            min_version: Some("3"),
            max_version: None,
            expected: vec!["4", "3"],
        },
        RangeRow {
            case: "MinVersion on the newest version held reports exactly it",
            min_version: Some("4"),
            max_version: None,
            expected: vec!["4"],
        },
        RangeRow {
            case: "MinVersion past every version held reports none",
            min_version: Some("5"),
            max_version: None,
            expected: Vec::new(),
        },
        RangeRow {
            case: "MinVersion below every version held reports them all",
            min_version: Some("0"),
            max_version: None,
            expected: vec!["4", "3", "2", "1"],
        },
        RangeRow {
            case: "MaxVersion on the oldest version held reports exactly it",
            min_version: None,
            max_version: Some("1"),
            expected: vec!["1"],
        },
        RangeRow {
            case: "MaxVersion inside the versions held reports it and the older ones",
            min_version: None,
            max_version: Some("2"),
            expected: vec!["2", "1"],
        },
        RangeRow {
            case: "MaxVersion past every version held reports them all",
            min_version: None,
            max_version: Some("9"),
            expected: vec!["4", "3", "2", "1"],
        },
        RangeRow {
            case: "both edges, each on a version held",
            min_version: Some("2"),
            max_version: Some("3"),
            expected: vec!["3", "2"],
        },
        RangeRow {
            case: "one version named as both edges",
            min_version: Some("2"),
            max_version: Some("2"),
            expected: vec!["2"],
        },
        RangeRow {
            case: "edges that cross report none",
            min_version: Some("3"),
            max_version: Some("2"),
            expected: Vec::new(),
        },
    ];

    for row in rows {
        let case = row.case;
        let mut params = vec![p("LaunchTemplateId", launch_template_id.clone())];
        if let Some(min_version) = row.min_version {
            params.push(p("MinVersion", min_version));
        }
        if let Some(max_version) = row.max_version {
            params.push(p("MaxVersion", max_version));
        }
        let body = ok(case, &router, "DescribeLaunchTemplateVersions", &params).await;
        let reported = elements(&body, "versionNumber");
        let expected = owned(&row.expected);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the version numbers {expected:?}, got {reported:?} in body \
             {body}"
        );
    }
}
