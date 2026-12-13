// SPDX-License-Identifier: CC0-1.0

//! The ONE name a CNAME prefix RESERVES: what `CheckDNSAvailability` reports for a
//! free prefix is the same name a later launch stating that prefix is refused for.
//!
//! RULE: the value this service publishes for a CNAME PREFIX is the fully qualified
//! DNS NAME that prefix forms in the Region it was asked about — that prefix as the
//! first label, the Region as the second and Elastic Beanstalk's own zone behind
//! them, with no scheme, no port and no path, since a name carries none. "The fully
//! qualified CNAME to reserve when CreateEnvironment is called with the provided
//! prefix" (`smithy_query(operation="CheckDNSAvailability")`) is what the report
//! hands a caller, and "DNS name (…) is not available." is what a launch asking for
//! a prefix another environment already holds is refused with: one prefix in one
//! Region has ONE such name, so the report and the refusal quote the same string.
//!
//! The rows span what the rule generalises over: the length of the prefix at both
//! published bounds of `DNSCnamePrefix` (@length 4..63), its character classes and
//! case, and the Region — the same prefix in two Regions is two names, which is why
//! the Region is a label of each.
//!
//! What this suite does NOT repeat: whether a prefix reports available at all
//! (`dns_availability.rs`), the member's form on its own
//! (`fully_qualified_cname_form.rs`) and what the environment taking the prefix then
//! publishes (`published_cname_agreement.rs`). What it holds is that the one name is
//! named the same way by both reads of it.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::lifecycle::{assert_reserved_cname, Emulator, SOLUTION_STACK, TEST_REGION};

/// The application every environment below is launched under.
const APPLICATION: &str = "reserved-name-app";

/// One prefix, asked about and then taken.
struct Row {
    case: &'static str,
    /// The `CNAMEPrefix` the launch states, which the reported name must carry as
    /// its leading label.
    prefix: String,
    /// The Region the calls are signed for, which the name must carry as its second
    /// label.
    region: &'static str,
    /// The environment the launch that TAKES the prefix creates.
    environment: &'static str,
    /// The environment a second launch, the refused one, asks for.
    contender: &'static str,
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix of letters and hyphens",
            prefix: "reserved-name-site".to_string(),
            region: TEST_REGION,
            environment: "reserved-plain",
            contender: "reserved-plain-again",
        },
        Row {
            case: "the shortest prefix the model admits",
            prefix: "abcd".to_string(),
            region: TEST_REGION,
            environment: "reserved-short",
            contender: "reserved-short-again",
        },
        Row {
            case: "the longest prefix the model admits",
            prefix: "z".repeat(63),
            region: TEST_REGION,
            environment: "reserved-long",
            contender: "reserved-long-again",
        },
        Row {
            case: "digits only",
            prefix: "12345".to_string(),
            region: TEST_REGION,
            environment: "reserved-digits",
            contender: "reserved-digits-again",
        },
        Row {
            case: "a mixed-case prefix, folded into one label",
            prefix: "Reserved-MIXED".to_string(),
            region: TEST_REGION,
            environment: "reserved-mixed",
            contender: "reserved-mixed-again",
        },
        Row {
            case: "another Region",
            prefix: "reserved-name-site".to_string(),
            region: "eu-central-1",
            environment: "reserved-elsewhere",
            contender: "reserved-elsewhere-again",
        },
        Row {
            case: "a Region whose name has three parts",
            prefix: "reserved-name-site".to_string(),
            region: "ap-southeast-2",
            environment: "reserved-three-parts",
            contender: "reserved-three-parts-again",
        },
    ]
}

/// The `FullyQualifiedCNAME` the report names for `prefix` in `region`, which only a
/// prefix that is still free has one of.
async fn reported_name(emulator: &Emulator, case: &str, region: &str, prefix: &str) -> String {
    let answer = emulator
        .call_in_region(region, "CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.expect("Available", case),
        "true",
        "case {case:?}: nothing holds {prefix:?} in {region} yet, got {}",
        answer.body
    );
    answer.expect("FullyQualifiedCNAME", case).to_string()
}

/// Launch `environment` under the fixture application, taking `prefix`, and answer
/// the whole answer so the caller can state what it expected of it.
async fn launch(
    emulator: &Emulator,
    region: &str,
    environment: &str,
    prefix: &str,
) -> crate::lifecycle::Answer {
    emulator
        .call_in_region(
            region,
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                ("CNAMEPrefix", prefix),
            ],
        )
        .await
}

/// RULE: the name a free prefix is reported to reserve is the DNS name it forms in
/// that Region, and it is the name a launch asking for that prefix once it is held
/// is refused for.
#[tokio::test]
async fn the_name_a_prefix_reserves_is_the_one_a_later_launch_is_refused_for() {
    let emulator = Emulator::new();

    for row in rows() {
        let created = emulator
            .call_in_region(
                row.region,
                "CreateApplication",
                &[("ApplicationName", APPLICATION)],
            )
            .await;
        assert!(
            created.status == 200 || created.error_code() == "InvalidParameterValue",
            "case {:?}: expected the fixture application, got {} and body {}",
            row.case,
            created.status,
            created.body
        );

        // What the report hands a client while the prefix is still free.
        let reserved = reported_name(&emulator, row.case, row.region, &row.prefix).await;
        assert_reserved_cname(row.case, &reserved, row.region, &row.prefix);

        // The launch that TAKES the prefix.
        let launched = launch(&emulator, row.region, row.environment, &row.prefix).await;
        assert_eq!(
            launched.status, 200,
            "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
            row.case, launched.status, launched.body
        );

        // And the one that asks for it afterwards, refused for the name the report
        // named: one prefix in one Region is one name, whoever is reading it.
        let refused = launch(&emulator, row.region, row.contender, &row.prefix).await;
        assert_eq!(
            refused.status, 400,
            "case {:?}: expected the launch to be refused a prefix an environment holds, got {} \
             and body {}",
            row.case, refused.status, refused.body
        );
        let expected = format!("DNS name ({reserved}) is not available.");
        assert_eq!(
            refused.error_message(),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            refused.error_message()
        );
    }
}
