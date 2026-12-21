// SPDX-License-Identifier: CC0-1.0

//! What a client reads back from a SPOT INSTANCE REQUEST once the clock has settled it, over
//! the wire the service speaks (`ec2Query`, through the shared [`super::ec2_query`] harness).
//!
//! Two rules, each asked of a SET of inputs rather than of one recorded call:
//!
//! 1. THE SETTLEMENT a client observes — "the state of the Spot Instance request"
//!    (`SpotInstanceRequest$State`) and "the status code and status message describing the
//!    Spot Instance request" (`SpotInstanceRequest$Status`) reach a terminal pair, reported
//!    under the element names the model gives them (`spotInstanceRequestSet`/`item`/`state`/
//!    `status`→`code`) so an SDK client that reads the modelled members finds them, and
//!    `InstanceId` is "the instance ID, if an instance has been launched to fulfill the Spot
//!    Instance request" — present exactly for the requests that launched one. The rows span
//!    the settlements the request can reach: a maximum price below the Spot price in force
//!    (`open`/`price-too-low`, no instance), no maximum at all (`active`/`fulfilled`, naming
//!    its instance), and the request a `MarketType=spot` launch mints (`active`/`fulfilled`
//!    from the moment it exists), each then cancelled — a request with nothing launched for it
//!    ends `cancelled`/`canceled-before-fulfillment`, one whose instance is left running ends
//!    `cancelled`/`request-canceled-and-instance-running`.
//!
//! 2. THE INSTANCE a fulfilment launches is placed where the launch specification put it: its
//!    primary private IPv4 address comes out of the SUBNET the specification named, the way
//!    "if you don't specify this address, we choose one from the IPv4 range of your subnet"
//!    (`RunInstancesRequest$PrivateIpAddress`) has it for every launch placed in a subnet. The
//!    rows span the subnet blocks a client builds its own network out of, and the
//!    specification that names no subnet at all.
//!
//! Nothing here waits a fixed time: the settlement is work the CLOCK owes the request, so each
//! case LOOKS AGAIN until it has happened or a generous deadline passes, and no assertion is
//! made about elapsed time.

use std::time::{Duration, Instant};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, filters, indexed};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The instance type every row requests, so one published price applies to the whole suite.
const INSTANCE_TYPE: &str = "m5.large";

/// How long a case keeps asking for a settlement the clock owes, and how often it looks.
/// Generous on purpose — many times the span this crate gives a clock-owed move — so no case
/// depends on how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The status code a request carries until the clock has evaluated it.
const PENDING_EVALUATION: &str = "pending-evaluation";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One call that must answer 200, and the body it answered.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Store one AMI and answer its id, through the store's own writer.
fn seed_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: "the spot settlement suite's image".to_string(),
        ..ImageSpec::default()
    })
}

/// A VPC with one subnet of `cidr_block` in it, as the ids a launch names them by.
async fn network(router: &MultiServiceRouter, case: &str, cidr_block: &str) -> (String, String) {
    let created = ok(router, case, "CreateVpc", &[p("CidrBlock", cidr_block)]).await;
    let vpc = element(&created, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: the VPC must be reported: {created}"));
    let created = ok(
        router,
        case,
        "CreateSubnet",
        &[p("VpcId", vpc.clone()), p("CidrBlock", cidr_block)],
    )
    .await;
    let subnet = element(&created, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: the subnet must be reported: {created}"));
    (vpc, subnet)
}

/// What one reported Spot Instance request carries, read out of the elements the model names
/// them by: the request is an `<item>` of `<spotInstanceRequestSet>`, its state is `<state>`
/// and its status code is `<code>` inside `<status>`.
#[derive(Debug)]
struct ReportedRequest {
    state: String,
    status_code: String,
    instance_id: Option<String>,
}

/// The one request `request_id` names, as `DescribeSpotInstanceRequests` reports it.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    request_id: &str,
) -> ReportedRequest {
    let body = ok(
        router,
        case,
        "DescribeSpotInstanceRequests",
        &indexed("SpotInstanceRequestId", &[request_id]),
    )
    .await;
    reported(case, &body, request_id)
}

/// The one request `request_id` names inside `body`, pinned to the element names and the
/// nesting an `ec2Query` client reads the modelled members through.
fn reported(case: &str, body: &str, request_id: &str) -> ReportedRequest {
    let parsed = super::wire::document(case, body);
    let set = super::wire::child(parsed.root_element(), "spotInstanceRequestSet")
        .unwrap_or_else(|| {
            panic!("case {case:?}: the response must carry a <spotInstanceRequestSet>: {body}")
        });
    let items: Vec<_> = set.children().filter(roxmltree::Node::is_element).collect();
    assert!(
        items.iter().all(|node| node.tag_name().name() == "item"),
        "case {case:?}: every reported request must be an <item> of the set, got {body}"
    );
    let item = items
        .into_iter()
        .find(|node| {
            super::wire::child_text(*node, "spotInstanceRequestId").as_deref() == Some(request_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: {request_id} must be reported: {body}"));
    let status = super::wire::child(item, "status")
        .unwrap_or_else(|| panic!("case {case:?}: the request must carry a <status>: {body}"));
    ReportedRequest {
        state: super::wire::child_text(item, "state").unwrap_or_default(),
        status_code: super::wire::child_text(status, "code").unwrap_or_default(),
        instance_id: super::wire::child_text(item, "instanceId"),
    }
}

/// Look again until the clock has evaluated `request_id` — until its status code is something
/// other than the `pending-evaluation` a fresh request carries — or [`SETTLE_DEADLINE`] passes.
async fn settled(router: &MultiServiceRouter, case: &str, request_id: &str) -> ReportedRequest {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = described(router, case, request_id).await;
        if reported.status_code != PENDING_EVALUATION {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {request_id} must be evaluated, last read {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The Spot price `DescribeSpotPriceHistory` publishes for [`INSTANCE_TYPE`] in `zone`: the
/// price a row's maximum is weighed against, read through the operation that OWNS it so no row
/// writes a price of its own.
async fn published_spot_price(router: &MultiServiceRouter, zone: &str) -> f64 {
    let mut params = indexed("InstanceType", &[INSTANCE_TYPE]);
    params.extend(filters(&[("availability-zone", &[zone])]));
    params.push(p("MaxResults", "1"));
    let body = ok(router, "the published Spot price", "DescribeSpotPriceHistory", &params).await;
    let price = elements(&body, "spotPrice")
        .first()
        .unwrap_or_else(|| panic!("the history must price {INSTANCE_TYPE}: {body}"))
        .clone();
    price
        .parse()
        .unwrap_or_else(|_| panic!("a published price must be a number, got {price:?}"))
}

/// The Region's first Availability Zone, which is where a launch that names no subnet and no
/// zone is placed.
async fn first_zone(router: &MultiServiceRouter) -> String {
    let body = ok(router, "the Region's zones", "DescribeAvailabilityZones", &[]).await;
    elements(&body, "zoneName")
        .first()
        .unwrap_or_else(|| panic!("the Region must publish a zone: {body}"))
        .clone()
}

/// One row of RULE 1: a request's terms, the settlement they earn it, and how a cancellation
/// records its end.
struct Settlement {
    /// How assertions about this row name it.
    case: &'static str,
    /// The maximum price the request names, or `None` for one that names none.
    maximum: Option<String>,
    /// The `State` and the `Status.Code` the clock settles the request to.
    settles_to: (&'static str, &'static str),
    /// Whether the settlement launched an instance for the request.
    launches: bool,
    /// The status code the request carries once it has been cancelled.
    cancelled_as: &'static str,
}

/// RULE 1: an accepted request LEAVES `pending-evaluation` and reaches the terminal
/// state/status pair its own terms earn it, and names an instance exactly when one was
/// launched for it; cancelling it then records HOW it ended.
#[tokio::test]
async fn an_accepted_request_settles_and_records_how_it_was_cancelled() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "spot-settlement");
    let zone = first_zone(&router).await;
    let market = published_spot_price(&router, &zone).await;
    assert!(
        market > 0.0,
        "the published Spot price of {INSTANCE_TYPE} must be above zero, got {market}"
    );

    let rows: Vec<Settlement> = vec![
        Settlement {
            case: "a maximum far below the Spot price",
            maximum: Some(format!("{:.6}", market / 10.0)),
            settles_to: ("open", "price-too-low"),
            launches: false,
            cancelled_as: "canceled-before-fulfillment",
        },
        Settlement {
            case: "a maximum one ten-thousandth below the Spot price",
            maximum: Some(format!("{:.6}", market - 0.0001)),
            settles_to: ("open", "price-too-low"),
            launches: false,
            cancelled_as: "canceled-before-fulfillment",
        },
        Settlement {
            case: "a maximum exactly at the Spot price",
            maximum: Some(format!("{market:.6}")),
            settles_to: ("active", "fulfilled"),
            launches: true,
            cancelled_as: "request-canceled-and-instance-running",
        },
        Settlement {
            case: "no maximum price at all",
            maximum: None,
            settles_to: ("active", "fulfilled"),
            launches: true,
            cancelled_as: "request-canceled-and-instance-running",
        },
    ];

    for row in rows {
        let Settlement {
            case,
            maximum,
            settles_to: (state, code),
            launches,
            cancelled_as,
        } = row;
        let mut params = vec![
            p("LaunchSpecification.ImageId", image_id.clone()),
            p("LaunchSpecification.InstanceType", INSTANCE_TYPE),
            p("LaunchSpecification.Placement.AvailabilityZone", zone.clone()),
            p("InstanceCount", "1"),
            p("Type", "one-time"),
        ];
        if let Some(maximum) = maximum {
            params.push(p("SpotPrice", maximum));
        }
        let body = ok(&router, case, "RequestSpotInstances", &params).await;
        let request_id = element(&body, "spotInstanceRequestId")
            .unwrap_or_else(|| panic!("case {case:?}: the call must report its request: {body}"));
        // The call's own answer is read the same way a describe is, so the two cannot report
        // one request differently.
        let accepted = reported(case, &body, &request_id);
        assert_eq!(
            (accepted.state.as_str(), accepted.status_code.as_str()),
            ("open", PENDING_EVALUATION),
            "case {case:?}: an accepted request waits to be fulfilled, got {accepted:?}"
        );

        let reached = settled(&router, case, &request_id).await;
        assert_eq!(
            (reached.state.as_str(), reached.status_code.as_str()),
            (state, code),
            "case {case:?}: expected the request to settle to {state}/{code}, got {reached:?}"
        );
        assert_eq!(
            reached.instance_id.is_some(),
            launches,
            "case {case:?}: expected an instance to be named: {launches}, got {reached:?}"
        );

        // The instance the request launched, if any, is an instance of the account this
        // emulator reports, and it names the request that launched it.
        if let Some(instance_id) = reached.instance_id.as_deref() {
            let described = ok(
                &router,
                case,
                "DescribeInstances",
                &filters(&[("spot-instance-request-id", &[request_id.as_str()])]),
            )
            .await;
            assert_eq!(
                element(&described, "instanceId").as_deref(),
                Some(instance_id),
                "case {case:?}: the request's instance must be reported for it, got {described}"
            );
        } else {
            let described = ok(
                &router,
                case,
                "DescribeInstances",
                &filters(&[("spot-instance-request-id", &[request_id.as_str()])]),
            )
            .await;
            assert!(
                element(&described, "instanceId").is_none(),
                "case {case:?}: a request that launched nothing must report no instance for \
                 itself, got {described}"
            );
        }

        let cancelled = ok(
            &router,
            case,
            "CancelSpotInstanceRequests",
            &indexed("SpotInstanceRequestId", &[&request_id]),
        )
        .await;
        assert_eq!(
            element(&cancelled, "state").as_deref(),
            Some("cancelled"),
            "case {case:?}: the cancellation must answer the state it left, got {cancelled}"
        );
        let after = described(&router, case, &request_id).await;
        assert_eq!(
            (after.state.as_str(), after.status_code.as_str()),
            ("cancelled", cancelled_as),
            "case {case:?}: expected cancelled/{cancelled_as}, got {after:?}"
        );
        // "Canceling a Spot Instance request does not terminate running Spot Instances
        // associated with the request" (`CancelSpotInstanceRequests`).
        if let Some(instance_id) = after.instance_id.as_deref() {
            let described = ok(
                &router,
                case,
                "DescribeInstances",
                &indexed("InstanceId", &[instance_id]),
            )
            .await;
            assert_eq!(
                element(&described, "instanceLifecycle").as_deref(),
                Some("spot"),
                "case {case:?}: the instance the request left behind is a Spot Instance, got \
                 {described}"
            );
        }
    }
}

/// RULE 2: the instance a fulfilment launches takes its primary private IPv4 address out of the
/// SUBNET the launch specification named.
#[tokio::test]
async fn a_fulfilled_requests_instance_is_addressed_out_of_its_own_subnet() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "spot-addressing");

    // (case, the block the client's own subnet carries, the prefix its addresses start with)
    let rows: Vec<(&str, Option<(&str, &str)>)> = vec![
        ("a /16 network of the 10/8 space", Some(("10.61.0.0/16", "10.61."))),
        ("a /24 network of the 10/8 space", Some(("10.62.1.0/24", "10.62.1."))),
        ("a /20 network of the 192.168/16 space", Some(("192.168.16.0/20", "192.168."))),
        ("no subnet at all", None),
    ];

    for (case, block) in rows {
        let mut params = vec![
            p("LaunchSpecification.ImageId", image_id.clone()),
            p("LaunchSpecification.InstanceType", INSTANCE_TYPE),
            p("InstanceCount", "1"),
        ];
        if let Some((cidr_block, _)) = block {
            let (_, subnet) = network(&router, case, cidr_block).await;
            params.push(p("LaunchSpecification.SubnetId", subnet));
        }
        let body = ok(&router, case, "RequestSpotInstances", &params).await;
        let request_id = element(&body, "spotInstanceRequestId")
            .unwrap_or_else(|| panic!("case {case:?}: the call must report its request: {body}"));

        let reached = settled(&router, case, &request_id).await;
        assert_eq!(
            (reached.state.as_str(), reached.status_code.as_str()),
            ("active", "fulfilled"),
            "case {case:?}: a request with no maximum price is fulfilled, got {reached:?}"
        );
        let instance_id = reached
            .instance_id
            .unwrap_or_else(|| panic!("case {case:?}: a fulfilled request names its instance"));

        let described = ok(
            &router,
            case,
            "DescribeInstances",
            &indexed("InstanceId", &[&instance_id]),
        )
        .await;
        let address = element(&described, "privateIpAddress").unwrap_or_else(|| {
            panic!("case {case:?}: the instance must report its private address: {described}")
        });
        match block {
            Some((cidr_block, prefix)) => assert!(
                address.starts_with(prefix),
                "case {case:?}: an instance placed in {cidr_block} must be addressed out of it, \
                 got {address:?}"
            ),
            // A launch with no subnet to place it by draws from the default VPC's own block,
            // which is the only range such an instance can belong to.
            None => assert!(
                address.starts_with("172.31."),
                "case {case:?}: an instance placed in no subnet is addressed out of the default \
                 VPC's block, got {address:?}"
            ),
        }
    }
}
