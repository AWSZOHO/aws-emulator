// SPDX-License-Identifier: CC0-1.0

//! WHERE the values an environment publishes RESOLVE TO, over this service's
//! awsQuery surface.
//!
//! RULE under test: every value an operation of this service publishes for a client
//! to reach an environment resolves to THIS PROCESS — its host names the interface
//! this emulator's listeners are bound on — and never into a zone Amazon Web
//! Services serves. `EnvironmentDescription$CNAME` is "the URL to the CNAME for this
//! environment" and `EndpointURL` is "for load-balanced, autoscaling environments,
//! the URL to the LoadBalancer. For single-instance environments, the IP address of
//! the instance" (`smithy_query(query="operation",
//! operation="DescribeEnvironments")`): a client READS either, writes it into a URL
//! and sends its traffic there, so a value naming a host in `elasticbeanstalk.com`,
//! `elb.amazonaws.com` or any other zone AWS answers in sends that traffic — and
//! the credentials it is carrying — out of the emulated environment, or simply
//! nowhere, since a client here resolves no such name.
//!
//! The rows span what the rule generalises over: what the environment is MADE of —
//! behind the documented default load balancer, or a single instance with no load
//! balancer in front of it, which is what decides which of the `EndpointURL`'s two
//! documented forms AWS would publish — and the Region, which is a label of every
//! name AWS publishes for an environment and so the other way such a value could
//! leave this process.
//!
//! What this suite does NOT repeat: the FORM of each published value and the prefix
//! a client reads back out of it (`published_host_identities.rs`), the name a prefix
//! RESERVES (`fully_qualified_cname_form.rs`) and the dial of a published address
//! (`published_endpoint_is_dialable.rs`). What it holds is the one property every
//! one of those values shares: it leads back here.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, published_authority, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "published-form-app";

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// The zones Amazon Web Services publishes an environment's own addresses in — the
/// service's own CNAME zone, and the one a load balancer's host sits under
/// (`<prefix>.<region>.elasticbeanstalk.com`,
/// `<balancer>.<region>.elb.amazonaws.com`) — neither of which resolves anywhere
/// near this process.
const ZONES_AWS_SERVES: &[&str] = &["elasticbeanstalk.com", "amazonaws.com", "amazonaws.com.cn"];

/// One launch, and what the environment it launches is made of.
struct FormRow {
    case: &'static str,
    region: &'static str,
    environment_name: &'static str,
    cname_prefix: &'static str,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented
    /// default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<FormRow> {
    vec![
        FormRow {
            case: "behind the default load balancer",
            region: TEST_REGION,
            environment_name: "form-supplied",
            cname_prefix: "form-supplied-site",
            environment_type: None,
        },
        FormRow {
            case: "a single instance, with no load balancer in front of it",
            region: TEST_REGION,
            environment_name: "form-single",
            cname_prefix: "form-single-site",
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
        },
        FormRow {
            case: "another Region",
            region: "eu-central-1",
            environment_name: "form-elsewhere",
            cname_prefix: "form-elsewhere-site",
            environment_type: None,
        },
    ]
}

/// Call `action` signed for `region`, failing the named case unless it answered
/// 200.
async fn ok_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answer = emulator.call_in_region(region, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// Hold `value` to resolving to THIS PROCESS: its host is the interface this
/// emulator's listeners are bound on, and it sits in no zone Amazon Web Services
/// answers in.
fn assert_resolves_here(case: &str, member: &str, value: &str) {
    assert_published_address(case, member, value);
    let host = service_common::data_plane_addressing::host_only(published_authority(
        case, member, value,
    ))
    .trim_end_matches('.')
    .to_ascii_lowercase();
    for zone in ZONES_AWS_SERVES {
        assert!(
            !host.ends_with(zone) && host != *zone,
            "case {case:?}: the published {member} resolves to this process, so its host sits in \
             no zone Amazon Web Services answers in, got {value:?}"
        );
    }
}

/// RULE: both values an environment publishes resolve to this process — their host
/// names the interface this emulator's listeners are bound on and sits in no zone
/// Amazon Web Services answers in — whatever the environment is made of and
/// whichever Region it was launched in.
#[tokio::test]
async fn the_published_pair_resolves_to_this_emulator() {
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for row in rows() {
        let case = row.case;
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("CNAMEPrefix", row.cname_prefix),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(environment_type) = row.environment_type {
            params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
            params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
            params.push(("OptionSettings.member.1.Value", environment_type));
        }
        let launched = ok_in(&emulator, case, row.region, "CreateEnvironment", &params).await;
        // The launch STATED its prefix, so its own response already carries the
        // name it takes — held to the rule here as well, since it is a value a
        // client reads and dials. The `EndpointURL` is answered by resources the
        // launch provisions, so it is reported once that has finished.
        assert_resolves_here(
            case,
            "CNAME",
            launched.expect("CNAME", case),
        );
        assert!(
            launched.value("EndpointURL").is_none(),
            "case {case:?}: a launching environment publishes no EndpointURL, got {:?} in body {}",
            launched.value("EndpointURL"),
            launched.body
        );
        // The resources the published `EndpointURL` is answered by are provisioned
        // by the launch, so the environment is waited on as the CONDITION it
        // reaches, never as a fixed time.
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

        let described = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", row.environment_name)],
        )
        .await;
        // What the environment is MADE of, which is what would decide which host
        // AWS publishes for it: the inventory the owning read reports.
        let load_balancer = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironmentResources",
            &[("EnvironmentName", row.environment_name)],
        )
        .await
        .value("EnvironmentResources/LoadBalancers/member/Name")
        .map(str::to_string);
        assert_eq!(
            load_balancer.is_none(),
            row.environment_type == Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
            "case {case:?}: only a single-instance environment has no load balancer, got \
             {load_balancer:?}"
        );
        for member in ["CNAME", "EndpointURL"] {
            let value = described
                .expect(&format!("Environments/member/{member}"), case)
                .to_string();
            assert_resolves_here(case, member, &value);
        }
    }
}
