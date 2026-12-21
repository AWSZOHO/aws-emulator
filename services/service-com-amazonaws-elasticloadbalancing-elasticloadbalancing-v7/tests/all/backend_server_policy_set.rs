// SPDX-License-Identifier: CC0-1.0

//! The set of policies enabled on ONE port an EC2 instance behind a Classic load balancer
//! is listening on: what `SetLoadBalancerPoliciesForBackendServer` writes, what
//! `DescribeLoadBalancers` then reports for that port, and what the written set means for
//! `DeleteLoadBalancerPolicy` — end to end over the awsQuery wire.
//!
//! Every request goes through the awsQuery protocol on the multi-service router (see
//! `super::wire`), so what is asserted is the emulator's HTTP behaviour.
//!
//! The rules under test, each over a TABLE of inputs rather than one recorded request:
//!
//! * the operation REPLACES the set of policies enabled on the `InstancePort` the request
//!   names with the distinct names its `PolicyNames` carries — "replaces the set of policies
//!   associated with the specified port on which the EC2 instance is listening with a new
//!   set of policies", and "if the list is empty, then all current polices are removed from
//!   the EC2 instance" — and a later `DescribeLoadBalancers` reports exactly that set under
//!   that port's `BackendServerDescription`, leaving every OTHER port's set as it was.
//! * only a policy of a type that configures the BACK-END servers may be enabled on an
//!   instance port: "at this time, only the back-end server authentication policy type can
//!   be applied to the instance ports", beside the Proxy Protocol support the same
//!   documentation points at. A policy of a type that configures what a LISTENER terminates
//!   is refused `InvalidConfigurationRequest`, and a policy the load balancer does not hold
//!   `PolicyNotFound`; each refusal leaves the stored set as it was.
//! * while a policy is enabled on an instance port it is in use, so
//!   `DeleteLoadBalancerPolicy` refuses to remove it; the same delete once the port's set no
//!   longer names it succeeds.
//!
//! Every set is asserted on what a LATER describe reports, never on what the call answered
//! alone.

use super::wire::{call, emulator, error_message_bytes, kid_text, member_texts, members, param, parse};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for unless the case names another.
const REGION: &str = "us-east-1";

/// A second region, for the rule that a load balancer is resolved in the region the
/// request is signed for.
const OTHER_REGION: &str = "eu-west-1";

/// The two ports the instances behind the load balancers below listen on: the set is
/// written per PORT, so every case that writes one asserts the other is left alone.
const PORT: i32 = 8080;
const OTHER_PORT: i32 = 9090;

/// How a policy one of the cases below names was created: each of the three operations
/// that create a policy, so the rules are driven over policies of every kind the service
/// holds.
#[derive(Clone, Copy, Debug)]
enum Created {
    /// `CreateLBCookieStickinessPolicy`, carrying `CookieExpirationPeriod`.
    LbCookie(&'static str),
    /// `CreateAppCookieStickinessPolicy`, carrying `CookieName`.
    AppCookie(&'static str),
    /// `CreateLoadBalancerPolicy`, of this `PolicyTypeName`.
    Generic(&'static str),
}

/// The policies every load balancer below holds: one of each type this service predefines
/// (`state::POLICY_TYPE_NAMES`, as `DescribeLoadBalancerPolicyTypes` reports them), so the
/// type rule is driven over every type rather than over the one the issue cited.
const POLICIES: &[(&str, Created)] = &[
    (
        "backend-auth",
        Created::Generic("BackendServerAuthenticationPolicyType"),
    ),
    ("proxy-protocol", Created::Generic("ProxyProtocolPolicyType")),
    ("public-key", Created::Generic("PublicKeyPolicyType")),
    ("ssl-negotiation", Created::Generic("SSLNegotiationPolicyType")),
    ("lb-sticky", Created::LbCookie("120")),
    ("app-sticky", Created::AppCookie("JSESSIONID")),
];

/// Create a load balancer named `name` in `region` whose two listeners forward to the two
/// instance ports above, failing the test if the create does not answer 200.
async fn create_load_balancer(router: &MultiServiceRouter, region: &str, name: &str) {
    let created = call(
        router,
        region,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("AvailabilityZones.member.1", &format!("{region}a")),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", &PORT.to_string()),
            param("Listeners.member.2.Protocol", "HTTP"),
            param("Listeners.member.2.LoadBalancerPort", "8080"),
            param("Listeners.member.2.InstancePort", &OTHER_PORT.to_string()),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "creating the load balancer {name:?} in {region:?} must succeed, got {}",
        created.body
    );
}

/// Create the policy `policy_name` on `load_balancer_name` through the operation `created`
/// names, failing the test if the create does not answer 200.
async fn create_policy(
    router: &MultiServiceRouter,
    load_balancer_name: &str,
    policy_name: &str,
    created: Created,
) {
    let (action, mut params) = match created {
        Created::LbCookie(period) => (
            "CreateLBCookieStickinessPolicy",
            vec![param("CookieExpirationPeriod", period)],
        ),
        Created::AppCookie(cookie_name) => (
            "CreateAppCookieStickinessPolicy",
            vec![param("CookieName", cookie_name)],
        ),
        Created::Generic(policy_type_name) => (
            "CreateLoadBalancerPolicy",
            vec![param("PolicyTypeName", policy_type_name)],
        ),
    };
    params.insert(0, param("PolicyName", policy_name));
    params.insert(0, param("LoadBalancerName", load_balancer_name));
    let reply = call(router, REGION, action, &params).await;
    assert_eq!(
        reply.status, 200,
        "creating {policy_name:?} through {action} must answer 200, got {}",
        reply.body
    );
}

/// A load balancer named `name` holding every policy of [`POLICIES`].
async fn load_balancer_holding_every_policy(router: &MultiServiceRouter, name: &str) {
    create_load_balancer(router, REGION, name).await;
    for (policy_name, created) in POLICIES {
        create_policy(router, name, policy_name, *created).await;
    }
}

/// Ask `SetLoadBalancerPoliciesForBackendServer` to make `policy_names` the set enabled on
/// the instance port `port`.
async fn set_backend_policies(
    router: &MultiServiceRouter,
    region: &str,
    load_balancer_name: &str,
    port: i32,
    policy_names: &[&str],
) -> super::wire::Wire {
    let mut params = vec![
        param("LoadBalancerName", load_balancer_name),
        param("InstancePort", &port.to_string()),
    ];
    if policy_names.is_empty() {
        // An awsQuery client sends an EMPTY list as the list's own field carrying no
        // value, there being no `member.N` to send — which is how "if the list is empty,
        // then all current polices are removed from the EC2 instance" is asked for over
        // the wire.
        params.push(param("PolicyNames", ""));
    }
    for (index, policy_name) in policy_names.iter().enumerate() {
        params.push(param(
            &format!("PolicyNames.member.{}", index + 1),
            policy_name,
        ));
    }
    call(
        router,
        region,
        "SetLoadBalancerPoliciesForBackendServer",
        &params,
    )
    .await
}

/// Every `BackendServerDescription` `DescribeLoadBalancers` reports for
/// `load_balancer_name`, as `(InstancePort, sorted policy names)` sorted by port — so a
/// case asserts the SETS the load balancer carries rather than a serialization order.
async fn described_backend_policies(
    router: &MultiServiceRouter,
    load_balancer_name: &str,
) -> Vec<(i32, Vec<String>)> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", load_balancer_name)],
    )
    .await;
    let doc = parse(&described.body);
    let result = described.result(&doc);
    let description = *members(result, "LoadBalancerDescriptions")
        .first()
        .unwrap_or_else(|| {
            panic!(
                "no description of {load_balancer_name} in {}",
                described.body
            )
        });
    let mut reported: Vec<(i32, Vec<String>)> = members(description, "BackendServerDescriptions")
        .into_iter()
        .map(|member| {
            let port = kid_text(member, "InstancePort")
                .unwrap_or_else(|| {
                    panic!(
                        "a back-end server description of {load_balancer_name} with no \
                         InstancePort in {}",
                        described.body
                    )
                })
                .parse::<i32>()
                .expect("an InstancePort the emulator reported as an integer");
            let mut names = member_texts(member, "PolicyNames");
            names.sort();
            (port, names)
        })
        .collect();
    reported.sort();
    reported
}

/// The policy names `DescribeLoadBalancerPolicies` reports for `load_balancer_name`,
/// sorted: what the load balancer HOLDS, which enabling a policy does not change.
async fn held_policies(router: &MultiServiceRouter, load_balancer_name: &str) -> Vec<String> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancerPolicies",
        &[param("LoadBalancerName", load_balancer_name)],
    )
    .await;
    let doc = parse(&described.body);
    let result = described.result(&doc);
    let mut held: Vec<String> = members(result, "PolicyDescriptions")
        .into_iter()
        .filter_map(|member| kid_text(member, "PolicyName"))
        .collect();
    held.sort();
    held
}

/// `expected` as a describe reports one port's set.
fn as_set(expected: &[&str]) -> Vec<String> {
    let mut set: Vec<String> = expected.iter().map(|name| name.to_string()).collect();
    set.sort();
    set
}

/// One row of the replacement table: the case, the `PolicyNames` the request carries, and
/// the set a later describe must then report for that instance port.
struct SetCase {
    case: &'static str,
    requested: &'static [&'static str],
    enabled: &'static [&'static str],
}

/// A set REPLACES the policies enabled on that one instance port, and every other port
/// keeps its own.
#[tokio::test]
async fn a_set_replaces_the_policies_enabled_on_that_one_instance_port() {
    // The rows differ along what the rule generalises over: how many names the list
    // carries (none, one, both), which back-end type they are of, whether the new set
    // drops, keeps or adds a name the port already carried, and whether the list repeats a
    // name — a set, so a name enabled twice is enabled once.
    let cases = [
        SetCase {
            case: "one policy on a port carrying none",
            requested: &["backend-auth"],
            enabled: &["backend-auth"],
        },
        SetCase {
            case: "a second policy of the other back-end type, beside the first",
            requested: &["backend-auth", "proxy-protocol"],
            enabled: &["backend-auth", "proxy-protocol"],
        },
        SetCase {
            case: "the same two names in the other order",
            requested: &["proxy-protocol", "backend-auth"],
            enabled: &["backend-auth", "proxy-protocol"],
        },
        SetCase {
            case: "a set that drops one of the two and keeps the other",
            requested: &["proxy-protocol"],
            enabled: &["proxy-protocol"],
        },
        SetCase {
            case: "a list repeating one name: a set, so it is enabled once",
            requested: &["proxy-protocol", "proxy-protocol", "proxy-protocol"],
            enabled: &["proxy-protocol"],
        },
        SetCase {
            case: "a list repeating one of two names",
            requested: &["backend-auth", "proxy-protocol", "backend-auth"],
            enabled: &["backend-auth", "proxy-protocol"],
        },
        SetCase {
            case: "an empty list: every current policy is removed from the instance",
            requested: &[],
            enabled: &[],
        },
        SetCase {
            case: "a policy enabled again after the list emptied the set",
            requested: &["backend-auth"],
            enabled: &["backend-auth"],
        },
    ];

    let router = emulator();
    load_balancer_holding_every_policy(&router, "set-backend-lb").await;

    // The OTHER port is given a set of its own first, so every row below asserts that
    // writing one port leaves the other port's set untouched.
    let other = set_backend_policies(
        &router,
        REGION,
        "set-backend-lb",
        OTHER_PORT,
        &["proxy-protocol"],
    )
    .await;
    assert_eq!(
        other.status, 200,
        "the set on instance port {OTHER_PORT} must answer 200, got {}",
        other.body
    );

    for case in &cases {
        let reply = set_backend_policies(&router, REGION, "set-backend-lb", PORT, case.requested)
            .await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: the set must answer 200, got {} with {}",
            case.case, reply.status, reply.body
        );

        // A port whose set is empty is a port no back-end server description is reported
        // for at all, so the expected reading names only the ports that carry policies.
        let mut expected: Vec<(i32, Vec<String>)> = vec![(OTHER_PORT, as_set(&["proxy-protocol"]))];
        if !case.enabled.is_empty() {
            expected.push((PORT, as_set(case.enabled)));
        }
        expected.sort();

        let reported = described_backend_policies(&router, "set-backend-lb").await;
        assert_eq!(
            reported, expected,
            "case {:?}: the describe must report exactly the enabled sets, got {reported:?}",
            case.case
        );

        // A describe is a report: reading twice reports the same sets.
        let again = described_backend_policies(&router, "set-backend-lb").await;
        assert_eq!(
            again, reported,
            "case {:?}: a second describe must report the same sets, got {again:?}",
            case.case
        );

        // Enabling a policy does not create or remove one: the load balancer holds the
        // same policies throughout.
        let held = held_policies(&router, "set-backend-lb").await;
        assert_eq!(
            held,
            as_set(&POLICIES.iter().map(|(name, _)| *name).collect::<Vec<_>>()),
            "case {:?}: the policies the load balancer holds must not change, got {held:?}",
            case.case
        );
    }
}

/// One row of the refusal table: the case, the region the request is signed for, the load
/// balancer name and instance port it asks about, the names it carries, the status and
/// error code it must be refused with, and the message that refusal carries.
struct RefusalCase {
    case: &'static str,
    region: &'static str,
    load_balancer_name: &'static str,
    port: i32,
    requested: Vec<&'static str>,
    status: u16,
    code: &'static str,
    message: Option<String>,
}

/// A request the operation cannot satisfy is refused with that failure's own modelled
/// error, and the stored set is left as it was.
#[tokio::test]
async fn a_set_the_operation_cannot_satisfy_is_refused_and_writes_nothing() {
    let router = emulator();
    load_balancer_holding_every_policy(&router, "refusal-backend-lb").await;

    // The set every refusal below must leave in place.
    let before = set_backend_policies(
        &router,
        REGION,
        "refusal-backend-lb",
        PORT,
        &["backend-auth", "proxy-protocol"],
    )
    .await;
    assert_eq!(
        before.status, 200,
        "the set under test must answer 200, got {}",
        before.body
    );

    let mut cases = vec![
        RefusalCase {
            case: "a load balancer name nothing created",
            region: REGION,
            load_balancer_name: "no-such-lb",
            port: PORT,
            requested: vec!["backend-auth"],
            status: 400,
            code: "LoadBalancerNotFound",
            message: Some("There is no ACTIVE Load Balancer named 'no-such-lb'".to_string()),
        },
        RefusalCase {
            case: "a name held only in another region",
            region: OTHER_REGION,
            load_balancer_name: "refusal-backend-lb",
            port: PORT,
            requested: vec!["backend-auth"],
            status: 400,
            code: "LoadBalancerNotFound",
            message: Some(
                "There is no ACTIVE Load Balancer named 'refusal-backend-lb'".to_string(),
            ),
        },
        RefusalCase {
            case: "a policy the load balancer does not hold",
            region: REGION,
            load_balancer_name: "refusal-backend-lb",
            port: PORT,
            requested: vec!["no-such-policy"],
            status: 400,
            code: "PolicyNotFound",
            message: Some(
                "There is no policy with name no-such-policy for load balancer \
                 refusal-backend-lb"
                    .to_string(),
            ),
        },
        RefusalCase {
            case: "one unknown policy among names the load balancer does hold",
            region: REGION,
            load_balancer_name: "refusal-backend-lb",
            port: PORT,
            requested: vec!["backend-auth", "no-such-policy", "proxy-protocol"],
            status: 400,
            code: "PolicyNotFound",
            message: Some(
                "There is no policy with name no-such-policy for load balancer \
                 refusal-backend-lb"
                    .to_string(),
            ),
        },
        // The ports outside the range `BackendServerDescription$InstancePort` is modelled
        // over (`@range(min: 1, max: 65535)`): each published bound is accepted below, and
        // one past each is refused here.
        RefusalCase {
            case: "an instance port below the first port a listener can be on",
            region: REGION,
            load_balancer_name: "refusal-backend-lb",
            port: 0,
            requested: vec!["backend-auth"],
            status: 400,
            code: "ValidationError",
            message: None,
        },
        RefusalCase {
            case: "an instance port past the last port a listener can be on",
            region: REGION,
            load_balancer_name: "refusal-backend-lb",
            port: 65536,
            requested: vec!["backend-auth"],
            status: 400,
            code: "ValidationError",
            message: None,
        },
    ];

    // Every policy whose type configures what a LISTENER terminates rather than the
    // back-end servers: each one is refused on an instance port, whichever operation
    // created it.
    for policy_name in ["public-key", "ssl-negotiation", "lb-sticky", "app-sticky"] {
        cases.push(RefusalCase {
            case: "a policy of a type that cannot be applied to an instance port",
            region: REGION,
            load_balancer_name: "refusal-backend-lb",
            port: PORT,
            requested: vec![policy_name],
            status: 409,
            code: "InvalidConfigurationRequest",
            message: Some(format!("{policy_name} cannot be enabled")),
        });
    }
    // The same policy named BESIDE one that may be enabled: the set is refused whole, so
    // the acceptable name is not enabled either.
    cases.push(RefusalCase {
        case: "a listener policy named beside a back-end one",
        region: REGION,
        load_balancer_name: "refusal-backend-lb",
        port: PORT,
        requested: vec!["proxy-protocol", "lb-sticky"],
        status: 409,
        code: "InvalidConfigurationRequest",
        message: Some("lb-sticky cannot be enabled".to_string()),
    });

    for case in &cases {
        let refused = set_backend_policies(
            &router,
            case.region,
            case.load_balancer_name,
            case.port,
            &case.requested,
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (case.status, case.code),
            "case {:?} ({:?}): the set must be refused {} {}, got {} with {}",
            case.case,
            case.requested,
            case.status,
            case.code,
            refused.status,
            refused.body
        );
        if let Some(expected) = &case.message {
            let message = error_message_bytes(&refused);
            assert_eq!(
                &message, expected,
                "case {:?} ({:?}): the refusal must state the rule it broke, got {message:?}",
                case.case, case.requested
            );
        }

        let reported = described_backend_policies(&router, "refusal-backend-lb").await;
        assert_eq!(
            reported,
            vec![(PORT, as_set(&["backend-auth", "proxy-protocol"]))],
            "case {:?} ({:?}): a refused set must leave the stored set as it was, got \
             {reported:?}",
            case.case,
            case.requested
        );
    }

    // Each published bound of the port range IS a port an instance can listen on, so a set
    // written for it is reported.
    for port in [1, 65535] {
        let accepted =
            set_backend_policies(&router, REGION, "refusal-backend-lb", port, &["backend-auth"])
                .await;
        assert_eq!(
            accepted.status, 200,
            "a set on instance port {port} must answer 200, got {}",
            accepted.body
        );
        let reported = described_backend_policies(&router, "refusal-backend-lb").await;
        assert!(
            reported.contains(&(port, as_set(&["backend-auth"]))),
            "the set on instance port {port} must be reported, got {reported:?}"
        );
    }
}

/// A policy enabled on an instance port is in use: the delete is refused with the one
/// sentence this service states for a policy that is still enabled, and the policy stays.
#[tokio::test]
async fn a_policy_a_back_end_server_still_enables_cannot_be_deleted() {
    let router = emulator();
    load_balancer_holding_every_policy(&router, "in-use-backend-lb").await;

    // The rows span both back-end policy types and both instance ports, so the refusal is
    // the policy's being enabled anywhere rather than one port's or one type's.
    let cases: &[(&str, &str, i32)] = &[
        (
            "a back-end server authentication policy",
            "backend-auth",
            PORT,
        ),
        ("a Proxy Protocol policy", "proxy-protocol", OTHER_PORT),
    ];

    for (case, policy_name, port) in cases {
        let enabled =
            set_backend_policies(&router, REGION, "in-use-backend-lb", *port, &[policy_name]).await;
        assert_eq!(
            enabled.status, 200,
            "case {case:?}: enabling the policy must answer 200, got {}",
            enabled.body
        );

        let refused = call(
            &router,
            REGION,
            "DeleteLoadBalancerPolicy",
            &[
                param("LoadBalancerName", "in-use-backend-lb"),
                param("PolicyName", policy_name),
            ],
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (409, "InvalidConfigurationRequest"),
            "case {case:?}: the delete must be refused 409 InvalidConfigurationRequest, got \
             {} with {}",
            refused.status,
            refused.body
        );
        let message = error_message_bytes(&refused);
        assert_eq!(
            message,
            format!(
                "You cannot delete policy [{policy_name}] since it is enabled or referred by \
                 other enabled policy."
            ),
            "case {case:?}: the refusal must state the policy is enabled, got {message:?}"
        );
        let held = held_policies(&router, "in-use-backend-lb").await;
        assert!(
            held.contains(&policy_name.to_string()),
            "case {case:?}: a refused delete must leave the policy held, got {held:?}"
        );

        // No longer enabled on that port, the same delete succeeds and the policy is gone.
        let disabled =
            set_backend_policies(&router, REGION, "in-use-backend-lb", *port, &[]).await;
        assert_eq!(
            disabled.status, 200,
            "case {case:?}: emptying the port's set must answer 200, got {}",
            disabled.body
        );
        let deleted = call(
            &router,
            REGION,
            "DeleteLoadBalancerPolicy",
            &[
                param("LoadBalancerName", "in-use-backend-lb"),
                param("PolicyName", policy_name),
            ],
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: the delete of a policy no back-end server enables must answer 200, \
             got {} with {}",
            deleted.status,
            deleted.body
        );
        let held = held_policies(&router, "in-use-backend-lb").await;
        assert!(
            !held.contains(&policy_name.to_string()),
            "case {case:?}: the deleted policy must no longer be held, got {held:?}"
        );
    }
}
