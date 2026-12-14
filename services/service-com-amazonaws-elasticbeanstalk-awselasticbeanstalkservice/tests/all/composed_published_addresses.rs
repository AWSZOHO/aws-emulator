// SPDX-License-Identifier: CC0-1.0

//! The addresses a COMPOSED environment publishes.
//!
//! RULE: every `EnvironmentDescription` this service answers publishes its
//! `CNAME` ("the URL to the CNAME for this environment") and its `EndpointURL`
//! ("the URL to the LoadBalancer", "the IP address of the instance") as addresses
//! THIS EMULATOR ANSWERS AT — its own `host:port` for the environment plane, then
//! the plane path saying what the traffic is for — whichever operation answers the
//! description, once there is anything provisioned to answer there: an environment
//! still in its initial deployment ("Launching") publishes NEITHER member, and one
//! past that deployment publishes both, so the two values a composition hands back
//! for a settled environment are the two values a later `DescribeEnvironments`
//! reports for it.
//!
//! `published_address_hosts.rs` holds that rule over `CreateEnvironment`, the
//! launch this service performs, `created_environment_cname.rs` holds it across
//! that launch's own transition, and `published_environment_name.rs` holds the
//! published `CNAME` to its form over the prefixes a launch may carry. What this
//! suite adds is the operation that answers a description for each of the THREE
//! states a composition can report an environment in: one it LAUNCHED, one it
//! reported mid-launch without acting on it, and one it UPDATED once that launch
//! had settled. The rows span what the rule generalises over beside that: a
//! manifest that declares the prefix its environment is published under and one
//! that declares none, leaving the launch to derive its own.
//!
//! The manifest writer, the version upload, the application fixture and the
//! composition call are the ones the `composed_environments` suite owns; the
//! harness (the router, the form encoder, the XML reader and the polls) is
//! `lifecycle`'s, and the assertions on each published value's form are its
//! `assert_published_cname` and `assert_published_address`.

use crate::composed_environments::{compose, given_application, given_version, manifest};
use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, assert_published_cname, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One component of the composed group: the version label whose source bundle
/// carries its manifest, the environment that manifest names, and the prefix the
/// manifest declares it is published under.
struct Row {
    case: &'static str,
    version_label: &'static str,
    environment_name: &'static str,
    /// The prefix the manifest declares in `CName`, or `None` for a manifest that
    /// declares none — the launch then derives its own prefix, and the published
    /// value is held to being an address of this emulator rather than to naming a
    /// prefix the row wrote.
    cname_prefix: Option<&'static str>,
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a manifest that declares the prefix it is published under",
        version_label: "v-cpa-declared",
        environment_name: "cpa-declared",
        cname_prefix: Some("cpa-declared-live"),
    },
    Row {
        case: "a manifest that declares no prefix",
        version_label: "v-cpa-generated",
        environment_name: "cpa-generated",
        cname_prefix: None,
    },
];

/// The manifest the row's version carries: the shared writer's, with the `CName`
/// the row declares — a member of Elastic Beanstalk's environment-manifest
/// reference, written as a top-level mapping key like `EnvironmentName` beside it.
fn manifest_of(row: &Row) -> Vec<u8> {
    let mut text = manifest(
        row.environment_name,
        Some(SOLUTION_STACK.as_str()),
        None,
        &[],
        &[],
    );
    if let Some(cname_prefix) = row.cname_prefix {
        text.extend_from_slice(format!("CName: {cname_prefix}\n").as_bytes());
    }
    text
}

/// The description of the environment `row` names, out of an answer that carries
/// a list of descriptions.
fn description(answer: &Answer, case: &str, row: &Row) -> Answer {
    answer
        .elements_at("Environments/member")
        .into_iter()
        .find(|environment| environment.value("EnvironmentName") == Some(row.environment_name))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a description of {:?}, got body {}",
                row.environment_name, answer.body
            )
        })
}

/// Hold one description to the rule, deciding by the STATUS it reports: an
/// environment still in its initial deployment publishes no `EndpointURL` —
/// nothing is provisioned to answer at it yet — and publishes the value its CNAME
/// prefix names where its manifest DECLARED that prefix; one past that deployment
/// publishes both, each an address this emulator answers at, the `CNAME` naming
/// the prefix the row's manifest declared where it declared one, and the two
/// values different: the value of the NAME the environment holds and the address
/// of the environment itself.
///
/// Answers the pair where the description publishes one, so a caller can hold two
/// descriptions of the same environment to the same pair.
fn holds_the_rule(case: &str, row: &Row, described: &Answer) -> Option<(String, String)> {
    let status = described.value("Status").unwrap_or_default().to_string();
    let cname = described.value("CNAME").map(str::to_string);
    let endpoint_url = described.value("EndpointURL").map(str::to_string);
    if status == eb::state::STATUS_LAUNCHING {
        assert_eq!(
            cname.is_some(),
            row.cname_prefix.is_some(),
            "case {case:?}: an environment still {status} publishes the value a DECLARED prefix \
             names and nothing for a generated one, got CNAME {cname:?}"
        );
        assert!(
            endpoint_url.is_none(),
            "case {case:?}: an environment still {status} has nothing provisioned to answer at, \
             so it publishes no EndpointURL, got {endpoint_url:?}"
        );
        if let (Some(cname), Some(prefix)) = (cname.as_deref(), row.cname_prefix) {
            assert_published_cname(case, cname, TEST_REGION, prefix);
        }
        return None;
    }
    let (Some(cname), Some(endpoint_url)) = (cname.clone(), endpoint_url.clone()) else {
        panic!(
            "case {case:?}: an environment reporting {status} publishes both addresses, got \
             CNAME {cname:?} and EndpointURL {endpoint_url:?} in body {}",
            described.body
        )
    };
    match row.cname_prefix {
        Some(prefix) => assert_published_cname(case, &cname, TEST_REGION, prefix),
        None => assert_published_address(case, "CNAME", &cname),
    }
    assert_published_address(case, "EndpointURL", &endpoint_url);
    assert_ne!(
        cname, endpoint_url,
        "case {case:?}: the EndpointURL addresses the environment itself, not the name it holds"
    );
    Some((cname, endpoint_url))
}

/// The description `DescribeEnvironments` reports for the row's environment, read
/// back from the stored record.
async fn described(emulator: &Emulator, case: &str, row: &Row) -> Answer {
    let answer = emulator
        .call(
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", row.environment_name)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        answer.status, answer.body
    );
    description(&answer, case, row)
}

/// Compose the group the rows describe, and answer what the call reported.
async fn composed(emulator: &Emulator, case: &str) -> Answer {
    let labels: Vec<&str> = ROWS.iter().map(|row| row.version_label).collect();
    let answer = compose(emulator, None, &labels).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from ComposeEnvironments, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// The fixture every test here composes from: the application and one processed
/// version per row, each carrying that row's manifest.
async fn given_group(emulator: &Emulator, case: &str) {
    given_application(emulator, case).await;
    for row in ROWS {
        given_version(
            emulator,
            case,
            row.version_label,
            &[("env.yaml", &manifest_of(row))],
        )
        .await;
    }
}

/// Wait for every row's environment to have finished the launch the composition
/// started — the CONDITION, never a fixed time.
async fn settled(emulator: &Emulator) {
    for row in ROWS {
        wait_for_status(
            emulator,
            row.case,
            row.environment_name,
            eb::state::STATUS_READY,
        )
        .await;
    }
}

/// RULE: the description a composition answers for an environment it LAUNCHED
/// publishes no `EndpointURL` — nothing is provisioned for it yet — and once that
/// launch has finished the environment publishes the addresses this emulator
/// answers it at, which is what the stored record reads back as.
#[tokio::test]
async fn a_composed_launch_publishes_addresses_once_it_has_settled() {
    let case = "the launch a composition performs";
    let emulator = Emulator::with_object_storage();
    given_group(&emulator, case).await;

    let answer = composed(&emulator, case).await;
    for row in ROWS {
        let launched = description(&answer, row.case, row);
        assert_eq!(
            launched.value("Status"),
            Some(eb::state::STATUS_LAUNCHING),
            "case {:?}: a composed launch starts Launching, got body {}",
            row.case,
            launched.body
        );
        assert!(
            holds_the_rule(row.case, row, &launched).is_none(),
            "case {:?}: a launching environment publishes no EndpointURL",
            row.case
        );
    }

    settled(&emulator).await;
    for row in ROWS {
        let read = described(&emulator, row.case, row).await;
        let published = holds_the_rule(row.case, row, &read);
        assert!(
            published.is_some(),
            "case {:?}: a settled environment publishes both addresses, got body {}",
            row.case,
            read.body
        );
        assert_eq!(
            holds_the_rule(
                row.case,
                row,
                &described(&emulator, row.case, row).await
            ),
            published,
            "case {:?}: the stored environment reads back as those same addresses",
            row.case
        );
    }
}

/// RULE: the rule holds for a description a composition answers for an
/// environment it did NOT launch either — one whose launch the clock still owes,
/// reported exactly as it stands, and one already settled that the composition
/// UPDATES.
#[tokio::test]
async fn composing_again_publishes_the_same_addresses() {
    let case = "a composition over the group it already composed";
    let emulator = Emulator::with_object_storage();
    given_group(&emulator, case).await;

    composed(&emulator, case).await;
    // Composed again straight away: the launch above is still owed, so each
    // environment takes nothing and is reported as it stands.
    let in_flight = composed(&emulator, case).await;
    settled(&emulator).await;
    // And once every launch has settled, the composition UPDATES each
    // environment: the version its label names and the configuration its
    // manifest declares, over the environment that already answers at those
    // addresses.
    let settled_at = {
        let mut published = Vec::new();
        for row in ROWS {
            published.push(holds_the_rule(row.case, row, &described(&emulator, row.case, row).await));
        }
        published
    };
    let updated = composed(&emulator, case).await;

    for (row, published_once_settled) in ROWS.iter().zip(settled_at) {
        // The report of an environment the composition did not act on holds to
        // the rule for whatever status it reported it in.
        let reported = description(&in_flight, row.case, row);
        let mid_launch = format!("{}, reported mid-launch", row.case);
        if let Some(pair) = holds_the_rule(&mid_launch, row, &reported) {
            assert_eq!(
                Some(pair),
                published_once_settled,
                "case {mid_launch:?}: a report of an environment past its launch publishes the \
                 addresses it answers at"
            );
        }
        let after_update = format!("{}, updated", row.case);
        assert_eq!(
            holds_the_rule(&after_update, row, &description(&updated, &after_update, row)),
            published_once_settled,
            "case {after_update:?}: a later composition publishes the addresses the environment \
             already answers at"
        );
        assert_eq!(
            holds_the_rule(row.case, row, &described(&emulator, row.case, row).await),
            published_once_settled,
            "case {:?}: the stored environment reads back as those same addresses",
            row.case
        );
    }
}
