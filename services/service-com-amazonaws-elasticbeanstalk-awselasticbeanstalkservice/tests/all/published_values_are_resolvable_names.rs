// SPDX-License-Identifier: CC0-1.0

//! WHERE the values an environment publishes RESOLVE TO, over this service's
//! awsQuery surface.
//!
//! RULE under test: every value an operation of this service publishes for a client
//! to reach an environment is an ADDRESS OF THE MACHINE THIS EMULATOR RUNS ON — an
//! address literal with no port and no path — and THIS EMULATOR answers a request
//! stating it for the environment that published it.
//! `EnvironmentDescription$CNAME` is "the URL to the CNAME for this
//! environment" and `EndpointURL` is "for load-balanced, autoscaling environments,
//! the URL to the LoadBalancer. For single-instance environments, the IP address of
//! the instance" (`smithy_query(query="operation",
//! operation="DescribeEnvironments")`): a client READS either and dials it, or
//! writes it into a DNS record, a `Host` header or a health check first, so a value
//! carrying a port or a path is useless for every one of those — and a host nothing
//! here answers for is useless too.
//!
//! The rows span what the rule generalises over: what the environment is MADE of —
//! behind the documented default load balancer, or a single instance with no load
//! balancer in front of it, which is what decides which of the `EndpointURL`'s two
//! documented forms is published — and the Region, which is a label of every
//! name published for an environment.
//!
//! What this suite does NOT repeat: the FORM of each published value and the prefix
//! a client reads back out of it (`published_host_identities.rs`), the name a prefix
//! RESERVES (`fully_qualified_cname_form.rs`) and the dial of a published address
//! (`published_endpoint_is_dialable.rs`). What it holds is the one property every
//! one of those values shares: it is a name, and it leads back here.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, TEST_REGION};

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

/// The zones a published value may NOT sit in — this service's own CNAME zone, and
/// the one a load balancer's host sits under
/// (`<prefix>.<region>.elasticbeanstalk.com`,
/// `<balancer>.<region>.elb.amazonaws.com`): both are Amazon Web Services's, and a
/// client handed a host under either reaches nothing near this process.
const PUBLISHED_ZONES: &[&str] = &["elasticbeanstalk.com", "amazonaws.com"];

/// What this emulator answers a request it serves for an environment running no
/// application: the status a proxy answers for a request it has no upstream for
/// (`src/service/environment_plane.rs`, `NO_APPLICATION_STATUS`) — an answer FOR
/// that environment, as opposed to the 404 a host no environment of this store
/// answers at is given.
const NO_APPLICATION_STATUS: u16 = 502;

/// And the status a host no environment of this store answers at is given (same
/// module, `NOT_SERVED_STATUS`).
const NOT_SERVED_STATUS: u16 = 404;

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

/// Hold `value` to being an ADDRESS of the machine this emulator runs on which it
/// answers for: a host with no port and no path, in none of the zones Amazon Web
/// Services serves ([`PUBLISHED_ZONES`]), and one a request stating it is answered
/// for this environment at.
async fn assert_resolves_here(emulator: &Emulator, case: &str, member: &str, value: &str) {
    assert_published_address(case, member, value);
    let host = value.trim_end_matches('.').to_ascii_lowercase();
    assert!(
        !PUBLISHED_ZONES.iter().any(|zone| host.ends_with(zone)),
        "case {case:?}: the published {member} names a host in a zone Amazon Web Services serves, \
         which nothing here is reached at, got {value:?}"
    );
    assert!(
        host.parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback()),
        "case {case:?}: the published {member} is an address of the machine this emulator runs \
         on, got {value:?}"
    );
    let answered = emulator.get_url(&format!("http://{value}/")).await;
    assert_eq!(
        answered.status, NO_APPLICATION_STATUS,
        "case {case:?}: a request stating the published {member} {value:?} must be answered for \
         the environment that published it, got {} and body {}",
        answered.status, answered.body
    );
}

/// RULE: both values an environment publishes are addresses of this machine which
/// this emulator answers for — no port, no path, and a request stating either is
/// answered for the environment that published it — whatever the environment is made
/// of and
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
        assert_resolves_here(&emulator, case, "CNAME", launched.expect("CNAME", case)).await;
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
            assert_resolves_here(&emulator, case, member, &value).await;
        }
        // And a name of the same shape that no environment of this store answers at
        // is served nothing, so what makes a published value reachable is the
        // environment behind it and not the shape of the host.
        let unheld = format!("{}-unheld.{}.elasticbeanstalk.com", row.cname_prefix, row.region);
        let answered = emulator.get_url(&format!("http://{unheld}/")).await;
        assert_eq!(
            answered.status, NOT_SERVED_STATUS,
            "case {case:?}: a name no environment carries must be served nothing, got {} for \
             {unheld:?}",
            answered.status
        );
    }
}
