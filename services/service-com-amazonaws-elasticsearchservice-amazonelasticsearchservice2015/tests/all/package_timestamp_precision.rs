// SPDX-License-Identifier: CC0-1.0

//! The GRANULARITY every instant this surface reports an epoch-second timestamp at,
//! driven as real restJson1 requests through the router.
//!
//! The rule under test: a timestamp member of this model renders as an epoch-seconds
//! NUMBER, and this service reports such an instant to at most MILLISECOND precision
//! — three fractional digits — whichever resource the instant belongs to, so a client
//! that round-trips the number through a millisecond-precision time type writes back
//! the value it read. The host clock these instants are taken from resolves to
//! nanoseconds, so the assertion is on the number the response SERIALIZED, read out of
//! the raw body rather than through a JSON parse that would re-render it.
//!
//! The members asserted on are the ones the model declares a timestamp through on
//! these answers, read from the model rather than guessed:
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails,PackageVersionHistory,OptionStatus",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```
//!
//! Two instants of ONE write are reported identically as well: a package's revision
//! stamps the record and the version it mints from the same instant, so the
//! `UpdatePackage` answer's `LastUpdatedAt` and the version history's newest
//! `CreatedAt` are the same number, and a create's `CreatedAt` survives every later
//! read of the package unchanged.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{request, router};

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The most fractional digits an epoch-second timestamp of this surface carries:
/// millisecond granularity.
const MOST_FRACTIONAL_DIGITS: usize = 3;

/// One call, as the STATUS and the RAW response body: the body text is what the
/// response serialized, which is what the granularity is a property of.
async fn raw_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, String) {
    let response = router.dispatch(request(REGION, method, path, body)).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, text)
}

/// One call asserted to have answered 200, as its raw body.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    what: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> String {
    let (status, text) = raw_call(router, method, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {what} must answer 200, got {status} {text}"
    );
    text
}

/// Every number `raw` carries under the member `member`, as the TEXT it was
/// serialized as — the characters a JSON number is made of, taken straight after the
/// member's name.
fn serialized_numbers(raw: &str, member: &str) -> Vec<String> {
    let needle = format!("\"{member}\":");
    let mut found = Vec::new();
    let mut rest = raw;
    while let Some(at) = rest.find(&needle) {
        let tail = &rest[at + needle.len()..];
        found.push(
            tail.chars()
                .take_while(|c| matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E'))
                .collect::<String>(),
        );
        rest = tail;
    }
    found
}

/// The digits that follow the decimal point of a serialized number.
fn fractional_digits(number: &str) -> usize {
    number
        .split_once('.')
        .map(|(_, tail)| tail.chars().take_while(char::is_ascii_digit).count())
        .unwrap_or_default()
}

/// Assert every instant `raw` reports under `members` is an epoch-seconds number at
/// millisecond granularity, and that each member was reported at all.
fn assert_millisecond_granularity(case: &str, what: &str, raw: &str, members: &[&str]) {
    for member in members {
        let reported = serialized_numbers(raw, member);
        assert!(
            !reported.is_empty(),
            "case {case:?}: {what} must report {member}, got {raw}"
        );
        for number in &reported {
            let seconds: f64 = number.parse().unwrap_or_else(|error| {
                panic!("case {case:?}: {what} must report {member} as a number, got {number:?} ({error})")
            });
            assert!(
                seconds.is_finite() && seconds > 0.0,
                "case {case:?}: {what} must report {member} as epoch seconds, got {number:?}"
            );
            assert!(
                fractional_digits(number) <= MOST_FRACTIONAL_DIGITS,
                "case {case:?}: expected {what}'s {member} at millisecond granularity (at most \
                 {MOST_FRACTIONAL_DIGITS} fractional digits), got {number:?}"
            );
        }
    }
}

/// One package's life as a case: how many times its content is revised, and whether
/// each revision carries a commit message.
struct PackageCase {
    label: &'static str,
    name: &'static str,
    description: Option<&'static str>,
    commit_messages: &'static [Option<&'static str>],
}

/// Rows differ along what the rule generalises over: the number of writes the
/// package's instants come from (so the clock is read once, twice and three times),
/// whether the revision carries a commit message, and whether the package carries a
/// description.
fn package_cases() -> Vec<PackageCase> {
    vec![
        PackageCase {
            label: "a package never revised",
            name: "dict-stamp-created",
            description: None,
            commit_messages: &[],
        },
        PackageCase {
            label: "one revision, with a commit message",
            name: "dict-stamp-revised",
            description: Some("the searchable synonyms"),
            commit_messages: &[Some("the second content")],
        },
        PackageCase {
            label: "two revisions, the second without a message",
            name: "dict-stamp-twice",
            description: None,
            commit_messages: &[Some("the second content"), None],
        },
    ]
}

/// RULE: every epoch-second timestamp the package answers report is serialized at
/// millisecond granularity, and the instants of one write are reported identically
/// wherever they are read.
#[tokio::test]
async fn package_answers_report_epoch_seconds_at_millisecond_granularity() {
    for case in package_cases() {
        let router = router();
        let label = case.label;

        let mut create_body = json!({
            "PackageName": case.name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": "v1.txt"}
        });
        if let Some(description) = case.description {
            create_body["PackageDescription"] = json!(description);
        }
        let created = served(
            &router,
            label,
            "CreatePackage",
            "POST",
            "/2015-01-01/packages",
            Some(&create_body),
        )
        .await;
        assert_millisecond_granularity(
            label,
            "CreatePackage",
            &created,
            &["CreatedAt", "LastUpdatedAt"],
        );
        let created_at = serialized_numbers(&created, "CreatedAt");
        let package_id = serde_json::from_str::<Value>(&created)
            .expect("the create answers JSON")
            .pointer("/PackageDetails/PackageID")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {label:?}: the create must mint a PackageID"))
            .to_string();

        let mut newest_update: Option<String> = None;
        for (ordinal, commit_message) in case.commit_messages.iter().enumerate() {
            let what = format!("UpdatePackage #{}", ordinal + 1);
            let mut update_body = json!({
                "PackageID": package_id,
                "PackageSource": {
                    "S3BucketName": "pkg-bucket",
                    "S3Key": format!("v{}.txt", ordinal + 2)
                }
            });
            if let Some(message) = commit_message {
                update_body["CommitMessage"] = json!(message);
            }
            let updated = served(
                &router,
                label,
                &what,
                "POST",
                "/2015-01-01/packages/update",
                Some(&update_body),
            )
            .await;
            assert_millisecond_granularity(
                label,
                &what,
                &updated,
                &["CreatedAt", "LastUpdatedAt"],
            );
            assert_eq!(
                serialized_numbers(&updated, "CreatedAt"),
                created_at,
                "case {label:?}: {what} must report the package's own CreatedAt unchanged, got \
                 {updated}"
            );
            let last_updated = serialized_numbers(&updated, "LastUpdatedAt");
            assert_eq!(
                last_updated.len(),
                1,
                "case {label:?}: {what} reports one package, got {updated}"
            );
            newest_update = Some(last_updated[0].clone());
        }

        let described = served(
            &router,
            label,
            "DescribePackages",
            "POST",
            "/2015-01-01/packages/describe",
            Some(&json!({"Filters": [{"Name": "PackageID", "Value": [package_id.clone()]}]})),
        )
        .await;
        assert_millisecond_granularity(
            label,
            "DescribePackages",
            &described,
            &["CreatedAt", "LastUpdatedAt"],
        );
        assert_eq!(
            serialized_numbers(&described, "CreatedAt"),
            created_at,
            "case {label:?}: the describe must report the create's CreatedAt, got {described}"
        );

        let history = served(
            &router,
            label,
            "GetPackageVersionHistory",
            "GET",
            &format!("/2015-01-01/packages/{package_id}/history"),
            None,
        )
        .await;
        assert_millisecond_granularity(label, "GetPackageVersionHistory", &history, &["CreatedAt"]);
        let versions = serialized_numbers(&history, "CreatedAt");
        assert_eq!(
            versions.len(),
            case.commit_messages.len() + 1,
            "case {label:?}: the history must carry one entry per version, got {history}"
        );
        // The history reports its entries newest first, so the newest entry's instant
        // is the one the last revision stamped — the same instant that revision
        // reported as the package's LastUpdatedAt.
        if let Some(last_updated) = &newest_update {
            assert_eq!(
                &versions[0], last_updated,
                "case {label:?}: the newest version's CreatedAt must be the instant the update \
                 reported as LastUpdatedAt, got {history}"
            );
        }
    }
}

/// RULE (the same granularity on another resource): a domain's per-option
/// `OptionStatus` reports its `CreationDate` and `UpdateDate` as epoch seconds at
/// millisecond granularity too — the instants come from the same clock and the same
/// conversion.
#[tokio::test]
async fn domain_option_statuses_report_epoch_seconds_at_millisecond_granularity() {
    // Rows differ along how much of the configuration the create names, and so along
    // how many option statuses the answer carries instants for.
    for (label, name, extra) in [
        ("only the required member", "stamp-minimal", json!({})),
        (
            "a cluster and a volume",
            "stamp-configured",
            json!({
                "ElasticsearchVersion": "7.10",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "t2.small.elasticsearch",
                    "InstanceCount": 1
                },
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 10}
            }),
        ),
        (
            "a snapshot hour and an advanced option",
            "stamp-snapshots",
            json!({
                "SnapshotOptions": {"AutomatedSnapshotStartHour": 11},
                "AdvancedOptions": {"rest.action.multi.allow_explicit_index": "false"}
            }),
        ),
    ] {
        let router = router();
        let mut body = json!({"DomainName": name});
        if let Some(members) = extra.as_object() {
            for (member, value) in members {
                body[member] = value.clone();
            }
        }

        // A create's own `DomainStatus` carries no instant; the per-option statuses
        // the create wrote are what the config read below reports them through.
        served(
            &router,
            label,
            "CreateElasticsearchDomain",
            "POST",
            "/2015-01-01/es/domain",
            Some(&body),
        )
        .await;

        let config = served(
            &router,
            label,
            "DescribeElasticsearchDomainConfig",
            "GET",
            &format!("/2015-01-01/es/domain/{name}/config"),
            None,
        )
        .await;
        assert_millisecond_granularity(
            label,
            "DescribeElasticsearchDomainConfig",
            &config,
            &["CreationDate", "UpdateDate"],
        );
    }
}
