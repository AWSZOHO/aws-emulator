// SPDX-License-Identifier: CC0-1.0

//! The INVARIANT behind `CheckDNSAvailability$FullyQualifiedCNAME`, held over
//! GENERATED requests rather than named rows.
//!
//! RULE: the value a reporting operation publishes for a DNS CNAME is the fully
//! qualified DNS NAME itself — the resource's own label, the Region the call was
//! signed for, and the service's zone — and never the address this emulator
//! answers that name's traffic at. Here that member is "the fully qualified CNAME
//! to reserve when `CreateEnvironment` is called with the provided prefix"
//! (`smithy_query(operation="CheckDNSAvailability")` -> output
//! `{FullyQualifiedCNAME: DNSCname @length 1..255}`), so for EVERY prefix the
//! input shape admits (`{CNAMEPrefix: DNSCnamePrefix @length 4..63}`) it leads
//! with that prefix, sits under that Region in Elastic Beanstalk's zone, carries
//! no port and no path, and reads back as exactly that prefix in that Region. A
//! client takes it and writes it into a DNS record, a certificate name or its own
//! configuration before it dials anything; WHERE the traffic sent to the name is
//! then answered is the listener's question and no part of the value.
//!
//! `fully_qualified_cname_form.rs` holds that form over a table of named rows.
//! This suite holds the same rule over DRAWN inputs — prefixes spanning the
//! modelled length bound over the label alphabet, and a spread of Region labels —
//! and adds the consequence a table of one emulator's answers cannot state: the
//! value is a function of the prefix and the Region ALONE, so two emulators, one
//! of them serving its environment plane on a socket of its own, report one name
//! for one prefix in one Region.
//!
//! The HTTP harness is the shared one (`lifecycle.rs`), so this suite adds no
//! second copy of it.

use crate::lifecycle::{assert_reserved_cname, Emulator, SOLUTION_STACK, TEST_REGION};
use crate::published_environment_name::plane_port;

/// The modelled length bounds of the prefix this report is asked about, from
/// `smithy_query(operation="CheckDNSAvailability")` -> input
/// `{CNAMEPrefix: DNSCnamePrefix @length 4..63, required}`.
const CNAME_PREFIX_LENGTH: std::ops::RangeInclusive<usize> = 4..=63;

/// The modelled length bounds of the value reported for it, from the same call ->
/// output `{FullyQualifiedCNAME: DNSCname @length 1..255}`.
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// The zone Elastic Beanstalk forms a prefix's own DNS name in — spelled out here
/// because what this suite holds is that the reported value IS a host in it, which
/// is what makes it usable as the DNS target a client reserves.
const PUBLISHED_CNAME_ZONE: &str = "elasticbeanstalk.com";

/// How many requests the invariant below draws.
const CASES: usize = 96;

/// The generator's seed, fixed and stated here so a failing case is reproducible;
/// every assertion message below prints it.
const SEED: &str = "elasticbeanstalk-reserved-cname0";

/// The characters a drawn prefix's INTERIOR is built from: the letters, digits and
/// hyphens a host name label is written with, in both cases — the alphabet
/// `CreateEnvironment$EnvironmentName` states for the value that becomes a prefix
/// when a launch supplies none ("The name can contain only letters, numbers, and
/// hyphens. It can't start or end with a hyphen.").
const PREFIX_BODY_CHARACTERS: &[char] = &['a', 'q', 'z', 'A', 'Q', 'Z', '0', '5', '9', '-'];

/// The characters its FIRST and LAST may be: that alphabet without the hyphen,
/// which a label may neither begin nor end with (same source).
const PREFIX_EDGE_CHARACTERS: &[char] = &['a', 'q', 'z', 'A', 'Q', 'Z', '0', '5', '9'];

/// The Region labels a drawn request is signed for: Regions Amazon Web Services
/// publishes, with labels of one, two and three parts, plus both ends of the
/// grammar every model's ARN pattern states for the field (1 to
/// `service_common::arn::MAX_REGION_LENGTH` characters of `[a-z0-9-]`, which
/// `service_common::arn::region_label` reads a Region by).
const DRAWN_REGIONS: &[&str] = &[
    "us-west-2",
    "us-east-1",
    "eu-central-1",
    "ap-southeast-2",
    "sa-east-1",
    "a",
    "abcdefghij-0123-4567",
];

/// The requests the invariant draws: a prefix spanning the modelled length bound
/// over the label alphabet, and the Region the call is signed for.
fn drawn_requests() -> Vec<(String, &'static str)> {
    drawn_prefixes_in_regions(SEED, CASES)
}

/// `cases` drawn `(CNAME prefix, Region)` pairs off `seed`: a prefix spanning the
/// modelled length bound over the label alphabet, and the Region a call about it
/// is signed for.
///
/// Nothing is written to disk — failure persistence is off and a drawn case is
/// plain data.
///
/// `pub(crate)` for the sibling suite in this same binary that holds the pair an
/// environment PUBLISHES over drawn launches (`published_pair_invariant.rs`), so
/// the two hold one statement of which prefixes and Regions the rule is
/// generalised over rather than a second copy of the generator.
pub(crate) fn drawn_prefixes_in_regions(seed: &str, cases: usize) -> Vec<(String, &'static str)> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        seed.len(),
        32,
        "seed {seed:?}: the generator's seed is 32 bytes, got {}",
        seed.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The count is the loop's below, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted
            // to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, seed.as_bytes()),
    );
    // The first and the last character are drawn apart from the interior, so
    // every drawn prefix is one the input shape admits AND one a host name label
    // can carry: the length is the modelled bound end to end, both of whose
    // published values are drawn.
    let interior = (CNAME_PREFIX_LENGTH.start() - 2)..=(CNAME_PREFIX_LENGTH.end() - 2);
    let prefix = (
        proptest::sample::select(PREFIX_EDGE_CHARACTERS),
        proptest::collection::vec(proptest::sample::select(PREFIX_BODY_CHARACTERS), interior),
        proptest::sample::select(PREFIX_EDGE_CHARACTERS),
    )
        .prop_map(|(first, interior, last)| {
            let mut drawn = String::from(first);
            drawn.extend(interior);
            drawn.push(last);
            drawn
        });
    let strategy = (prefix, proptest::sample::select(DRAWN_REGIONS));
    (0..cases)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {seed:?}: case {case} could not be generated: {error}")
                })
                .current()
        })
        .collect()
}

/// The INVARIANT over drawn requests: whatever prefix the input shape admits and
/// whatever Region the call is signed for, the reported name is the one that
/// prefix forms in that Region.
#[tokio::test]
async fn every_drawn_prefix_reserves_the_name_it_forms() {
    // The drawn Regions reach the longest label the grammar admits, stated off
    // that grammar rather than as a figure of this suite's own.
    assert_eq!(
        DRAWN_REGIONS.iter().map(|region| region.len()).max(),
        Some(service_common::arn::MAX_REGION_LENGTH),
        "the drawn Regions must reach the longest label the grammar admits, got {DRAWN_REGIONS:?}"
    );

    // The store holds no environment, so every drawn prefix is free and the
    // report carries the name each one would reserve.
    let emulator = Emulator::new();

    for (ordinal, (prefix, region)) in drawn_requests().into_iter().enumerate() {
        let case = format!("seed {SEED:?} case {ordinal} (prefix {prefix:?}, region {region:?})");
        assert!(
            CNAME_PREFIX_LENGTH.contains(&prefix.len()),
            "case {case}: the drawn prefix must be one the input shape admits, got {} characters",
            prefix.len()
        );

        let answer = emulator
            .call_in_region(
                region,
                "CheckDNSAvailability",
                &[("CNAMEPrefix", prefix.as_str())],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 from CheckDNSAvailability, got {} and body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.expect("Available", &case),
            "true",
            "case {case}: no environment holds this prefix, got {}",
            answer.body
        );

        let value = answer.expect("FullyQualifiedCNAME", &case).to_string();
        assert!(
            DNS_CNAME_LENGTH.contains(&value.len()),
            "case {case}: expected a length within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
             {value:?}",
            value.len()
        );
        // The ONE name this prefix forms in this Region: leading label the
        // prefix, then the Region, then the zone, with no port and no path, and
        // reading back as that prefix in that Region.
        assert_reserved_cname(&case, &value, region, &prefix);
        assert!(
            value.ends_with(&format!(".{PUBLISHED_CNAME_ZONE}")),
            "case {case}: expected a name under {PUBLISHED_CNAME_ZONE}, got {value:?}"
        );
    }
}

/// The prefix both emulators below are asked about: free in each of them, and
/// carrying no digits of its own, so an assertion that no part of a socket's
/// address reached the reported name cannot pass by accident.
const SHARED_PREFIX: &str = "shared-free-prefix";

/// The environment the second emulator SERVES, which is what opens the socket an
/// environment's traffic is answered on there. Its own prefix is not the one
/// asked about.
const SERVING_PREFIX: &str = "serving-env-prefix";

/// The other half of the invariant: the reported name is a function of the prefix
/// and the Region alone, so nothing about the emulator answering — in particular
/// the socket it serves an environment's traffic on — is in it.
#[tokio::test]
async fn the_reported_name_is_a_function_of_the_prefix_and_the_region_alone() {
    let case = "two emulators";
    let quiet = Emulator::new();
    let serving = Emulator::new();

    let application = serving
        .call("CreateApplication", &[("ApplicationName", "cname-mint")])
        .await;
    assert_eq!(
        application.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        application.status, application.body
    );
    let launched = serving
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", "cname-mint"),
                ("EnvironmentName", "mint-env"),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                ("CNAMEPrefix", SERVING_PREFIX),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );

    // Where that emulator answers an environment's traffic — opened by the launch
    // above, and the thing the reported name must carry no trace of.
    let authority = serving.plane_authority();
    assert!(
        !authority.is_empty(),
        "case {case:?}: the launch must have opened the socket the environment plane is served on"
    );
    let port = plane_port(&serving, case);

    let from_quiet = reported(&quiet, case).await;
    let from_serving = reported(&serving, case).await;
    assert_eq!(
        from_serving, from_quiet,
        "case {case:?}: one prefix in one Region names one CNAME, however the emulator reporting \
         it is serving, got {from_quiet:?} and {from_serving:?}"
    );
    assert!(
        !from_serving.contains(&authority),
        "case {case:?}: the reported name must carry nothing of the address this emulator answers \
         at ({authority:?}), got {from_serving:?}"
    );
    assert!(
        !from_serving.contains(&port.to_string()),
        "case {case:?}: the reported name must carry no port ({port}), got {from_serving:?}"
    );
    // And it is still the name the prefix forms, so a regression that made BOTH
    // emulators equally wrong fails here rather than passing the equality above.
    assert_reserved_cname(case, &from_serving, TEST_REGION, SHARED_PREFIX);
}

/// What `emulator` reports as the fully qualified CNAME of [`SHARED_PREFIX`] in
/// [`TEST_REGION`].
async fn reported(emulator: &Emulator, case: &str) -> String {
    let answer = emulator
        .call("CheckDNSAvailability", &[("CNAMEPrefix", SHARED_PREFIX)])
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.expect("Available", case),
        "true",
        "case {case:?}: no environment holds this prefix, got {}",
        answer.body
    );
    answer.expect("FullyQualifiedCNAME", case).to_string()
}
