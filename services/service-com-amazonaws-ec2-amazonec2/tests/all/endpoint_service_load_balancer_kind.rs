// SPDX-License-Identifier: CC0-1.0

//! A member that names load balancers of ONE KIND carries only ARNs of that kind.
//!
//! A load balancer's own ARN states which kind it is, in the first segment of its resource
//! name — `loadbalancer/app/<name>/<id>` for an Application Load Balancer,
//! `loadbalancer/net/<name>/<id>` for a Network Load Balancer and `loadbalancer/gwy/<name>/<id>`
//! for a Gateway Load Balancer (`arn:aws:elasticloadbalancing:…`, the resource paths Elastic
//! Load Balancing gives each) — so the kind of a load balancer this service holds none of is
//! still a fact about the value the request carried.
//!
//! The rule under test: each member documented for one kind of load balancer accepts only an
//! ARN of that kind, and refuses any other under that member's own malformed-ARN code —
//! `InvalidNetworkLoadBalancerArn.Malformed` / `InvalidGatewayLoadBalancerArn.Malformed`, HTTP
//! 400, stated by the code alone with no message beside it — creating and changing nothing:
//!
//! * `CreateVpcEndpointServiceConfiguration$NetworkLoadBalancerArns` and
//!   `$GatewayLoadBalancerArns` — "Before you create an endpoint service, you must create one
//!   of the following for your service: A Network Load Balancer. Service consumers connect to
//!   your service using an interface endpoint. A Gateway Load Balancer. Service consumers
//!   connect to your service using a Gateway Load Balancer endpoint";
//! * the four `ModifyVpcEndpointServiceConfiguration` members that add and remove the same
//!   load balancers;
//! * `CreateTrafficMirrorTarget$NetworkLoadBalancerArn` — "the Network Load Balancer that is
//!   associated with the Traffic Mirror target".
//!
//! The rows differ along what the rule generalises over: which member carries the ARN, which
//! kind the ARN names, and the ARN that carries no type code at all.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, filters, indexed};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The EC2 code a value that is not the ARN of the kind of load balancer the member names is
/// refused with, per member: the member's own malformed-ARN code. Written test-side so the
/// suite pins the CODE rather than echoing the code under test.
const INVALID_NETWORK_ARN: &str = "InvalidNetworkLoadBalancerArn.Malformed";
const INVALID_GATEWAY_ARN: &str = "InvalidGatewayLoadBalancerArn.Malformed";

/// The emulator the tests drive; the store is reached only through the wire here.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The ARN of the load balancer `name` whose resource name opens with `code` — the type code
/// the kind of load balancer carries, or no code at all for an empty `code`, which is how
/// Elastic Load Balancing's FIRST generation spells a load balancer's resource name.
fn load_balancer_arn(code: &str, name: &str) -> String {
    let resource = if code.is_empty() {
        name.to_string()
    } else {
        format!("{code}/{name}/0123456789abcdef")
    };
    format!(
        "arn:aws:elasticloadbalancing:{REGION}:{account}:loadbalancer/{resource}",
        account = engine::emulator_account_id(),
    )
}

/// Whether a refusal body carries a `<Message>` element at all: EC2 states this refusal by
/// its CODE alone, and an absent element is a different answer from an empty one.
fn carries_a_message(body: &str) -> bool {
    body.contains("<Message>") || body.contains("<Message/>")
}

/// The `ServiceId`s the account offers, read back the way a consumer reads them.
async fn account_services(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeVpcEndpointServices",
        &filters(&[("owner", &[engine::emulator_account_id()])]),
    )
    .await;
    let mut ids = elements(&body, "serviceId");
    ids.sort();
    ids
}

/// One row of the create table: the case, the member the ARN is carried in, the type code of
/// the ARN, and — for a request that must be refused — the EC2 code the refusal carries.
struct CreateRow {
    case: &'static str,
    member: &'static str,
    code: &'static str,
    refused_as: Option<&'static str>,
}

/// The rows: each member with an ARN of its own kind, of each other kind, and of none.
const CREATE_ROWS: &[CreateRow] = &[
    CreateRow {
        case: "a Network Load Balancer behind an interface service",
        member: "NetworkLoadBalancerArn",
        code: "net",
        refused_as: None,
    },
    CreateRow {
        case: "an Application Load Balancer behind an interface service",
        member: "NetworkLoadBalancerArn",
        code: "app",
        refused_as: Some(INVALID_NETWORK_ARN),
    },
    CreateRow {
        case: "a Gateway Load Balancer in the Network Load Balancer member",
        member: "NetworkLoadBalancerArn",
        code: "gwy",
        refused_as: Some(INVALID_NETWORK_ARN),
    },
    CreateRow {
        case: "an ARN carrying no type code at all in the Network Load Balancer member",
        member: "NetworkLoadBalancerArn",
        code: "",
        refused_as: Some(INVALID_NETWORK_ARN),
    },
    CreateRow {
        case: "a Gateway Load Balancer behind a gateway service",
        member: "GatewayLoadBalancerArn",
        code: "gwy",
        refused_as: None,
    },
    CreateRow {
        case: "an Application Load Balancer behind a gateway service",
        member: "GatewayLoadBalancerArn",
        code: "app",
        refused_as: Some(INVALID_GATEWAY_ARN),
    },
    CreateRow {
        case: "a Network Load Balancer in the Gateway Load Balancer member",
        member: "GatewayLoadBalancerArn",
        code: "net",
        refused_as: Some(INVALID_GATEWAY_ARN),
    },
];

/// RULE: `CreateVpcEndpointServiceConfiguration` configures a service only behind a load
/// balancer of the kind the member it was named in is for; any other kind is refused and no
/// configuration is created.
#[tokio::test]
async fn an_endpoint_service_is_configured_only_behind_its_own_kind_of_load_balancer() {
    let router = emulator();

    for (index, row) in CREATE_ROWS.iter().enumerate() {
        let case = row.case;
        let arn = load_balancer_arn(row.code, &format!("lb-{index}"));
        let before = account_services(case, &router).await;
        let params = vec![param(&format!("{}.1", row.member), &arn)];
        let (status, body) = call(&router, "CreateVpcEndpointServiceConfiguration", &params).await;
        match row.refused_as {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the configuration to be created, got {status} with \
                     body {body}"
                );
                let service_id = element(&body, "serviceId").unwrap_or_else(|| {
                    panic!("case {case:?}: an accepted create reports a serviceId, got {body}")
                });
                assert!(
                    account_services(case, &router).await.contains(&service_id),
                    "case {case:?}: the created service must be one the account offers"
                );
            }
            Some(expected) => {
                assert_eq!(
                    (status, error_code(&body)),
                    (400, expected.to_string()),
                    "case {case:?}: expected the malformed-ARN refusal of the member, got \
                     {status} with body {body}"
                );
                assert!(
                    !carries_a_message(&body),
                    "case {case:?}: this refusal is stated by its code alone, so the envelope \
                     carries no message, got {body}"
                );
                assert_eq!(
                    account_services(case, &router).await,
                    before,
                    "case {case:?}: a refused create must configure nothing"
                );
            }
        }
    }
}

/// RULE: the same clause on `ModifyVpcEndpointServiceConfiguration` — a load balancer of
/// another kind is refused whichever of the four members names it, and the stored
/// configuration keeps the load balancers it had.
#[tokio::test]
async fn a_modification_names_only_its_own_kind_of_load_balancer() {
    let router = emulator();
    let case = "the service a modification changes";
    let held = load_balancer_arn("net", "held");
    let body = ok(
        case,
        &router,
        "CreateVpcEndpointServiceConfiguration",
        &[param("NetworkLoadBalancerArn.1", &held)],
    )
    .await;
    let service_id = element(&body, "serviceId")
        .unwrap_or_else(|| panic!("case {case:?}: no serviceId in {body}"));

    // (the member, the type code of the ARN it is given, the code the refusal carries)
    let rows: &[(&str, &str, &str)] = &[
        ("AddNetworkLoadBalancerArn", "app", INVALID_NETWORK_ARN),
        ("RemoveNetworkLoadBalancerArn", "app", INVALID_NETWORK_ARN),
        ("AddGatewayLoadBalancerArn", "app", INVALID_GATEWAY_ARN),
        ("RemoveGatewayLoadBalancerArn", "net", INVALID_GATEWAY_ARN),
    ];
    for (member, code, expected) in rows {
        let case = format!("an ARN of another kind in {member}");
        let arn = load_balancer_arn(code, "other-kind");
        let (status, body) = call(
            &router,
            "ModifyVpcEndpointServiceConfiguration",
            &[
                param("ServiceId", &service_id),
                param(&format!("{member}.1"), &arn),
            ],
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, (*expected).to_string()),
            "case {case:?}: expected the malformed-ARN refusal of the member, got {status} \
             with body {body}"
        );
        let described = ok(
            &case,
            &router,
            "DescribeVpcEndpointServiceConfigurations",
            &indexed("ServiceId", &[service_id.as_str()]),
        )
        .await;
        assert_eq!(
            elements(&described, "networkLoadBalancerArnSet")
                .first()
                .map(|set| set.contains(held.as_str())),
            Some(true),
            "case {case:?}: a refused modification must leave the load balancers it had, got \
             {described}"
        );
    }
}

/// RULE: the same clause on `CreateTrafficMirrorTarget`, whose `NetworkLoadBalancerArn` names
/// "the Network Load Balancer that is associated with the Traffic Mirror target" — a load
/// balancer of another kind mirrors nothing, so it is refused and no target is created.
#[tokio::test]
async fn a_traffic_mirror_target_is_a_network_load_balancer() {
    let router = emulator();

    // (the case, the type code of the ARN, the code the refusal carries for a refused row)
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("a Network Load Balancer", "net", None),
        (
            "an Application Load Balancer",
            "app",
            Some(INVALID_NETWORK_ARN),
        ),
        ("a Gateway Load Balancer", "gwy", Some(INVALID_NETWORK_ARN)),
    ];
    for (case, code, refused_as) in rows {
        let arn = load_balancer_arn(code, "mirror");
        let (status, body) = call(
            &router,
            "CreateTrafficMirrorTarget",
            &[param("NetworkLoadBalancerArn", &arn)],
        )
        .await;
        match refused_as {
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the target to be created, got {status} with body {body}"
            ),
            Some(expected) => assert_eq!(
                (status, error_code(&body)),
                (400, (*expected).to_string()),
                "case {case:?}: expected the malformed-ARN refusal of the member, got {status} \
                 with body {body}"
            ),
        }
    }

    // And the targets the account holds are exactly the one accepted row's, so a refusal
    // created nothing.
    let body = ok(
        "the targets the account holds",
        &router,
        "DescribeTrafficMirrorTargets",
        &[],
    )
    .await;
    assert_eq!(
        elements(&body, "trafficMirrorTargetId").len(),
        1,
        "expected the one target the accepted row created, got {body}"
    );
}
