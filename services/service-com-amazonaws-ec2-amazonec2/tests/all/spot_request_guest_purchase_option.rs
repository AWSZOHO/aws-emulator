// SPDX-License-Identifier: CC0-1.0

//! The PURCHASE OPTION one machine's own metadata service publishes to its guest — read inside
//! the guest, over the wire the service speaks for the launches that place it (`ec2Query`,
//! through the shared [`super::ec2_query`] harness).
//!
//! ONE rule, asked of a set of instances rather than of one recorded launch: an instance's
//! metadata service publishes the purchase option of that instance at
//! `/latest/meta-data/instance-life-cycle` and names that category in the `/latest/meta-data/`
//! index — the `spot` member of `InstanceLifecycleType` for an instance launched to fulfill a
//! Spot Instance request, however that request was placed, and the on-demand market for every
//! other instance — while the INTERRUPTION NOTICE categories under `/latest/meta-data/spot/`
//! stay unpublished on a healthy machine, an interruption notice being a different fact from
//! the purchase option.
//!
//! So the table spans HOW the instance was bought, which is what the rule generalises over: a
//! Spot Instance request a caller placed through `RequestSpotInstances` (one-time and
//! persistent, on different instance types), a Spot Instance request a Spot Fleet placed, and
//! an ordinary on-demand `RunInstances`. The guest's answer is asserted against the account's
//! own report of the instance (`Instance$InstanceLifecycle`), so the two readings of one
//! instance's purchase option cannot disagree.
//!
//! Nothing here waits a fixed time: a launch owes its fulfilment, its instance's `running` and
//! its guest's boot at stored instants, so every case LOOKS AGAIN until the condition holds or
//! a generous deadline passes, and no assertion is made about elapsed time.

use std::time::Instant;

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, indexed};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The link-local address every documented metadata read of an instance is addressed to.
const METADATA: &str = "http://169.254.169.254";

/// The metadata path that publishes an instance's purchase option.
const LIFECYCLE_PATH: &str = "/latest/meta-data/instance-life-cycle";

/// The category the metadata index names it by, which is how a program that walks the tree
/// finds it.
const LIFECYCLE_CATEGORY: &str = "instance-life-cycle";

/// The two interruption-notice paths a Spot Instance's guest watches: the action taken when the
/// instance is interrupted, and the time it is interrupted at. A healthy machine has been given
/// no notice, so it publishes neither.
const INSTANCE_ACTION_PATH: &str = "/latest/meta-data/spot/instance-action";
const TERMINATION_TIME_PATH: &str = "/latest/meta-data/spot/termination-time";

/// The statuses a metadata read is answered with: the value served, and the category this
/// machine publishes no value at.
const SERVED: &str = "200";
const NOT_FOUND: &str = "404";

/// The `InstanceLifecycleType` member a Spot Instance reports, and the purchase option an
/// instance that is not a Spot Instance was bought on.
const LIFECYCLE_SPOT: &str = "spot";
const LIFECYCLE_ON_DEMAND: &str = "on-demand";

/// The ARN of the IAM role a Spot Fleet request grants the fleet. Its account is NOT this
/// emulator's: the role is the caller's.
const FLEET_ROLE: &str = "arn:aws:iam::000000000000:role/aws-ec2-spot-fleet-tagging-role";

/// When a case stops looking for the condition it waits on. Generous on purpose — many times
/// the span the service owes a transition in, and derived from that span rather than written as
/// a literal — so no case depends on how fast the host runs.
fn poll_deadline() -> Instant {
    Instant::now() + TRANSITION_DELAY * 40
}

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `SpotFleetRequestConfig.<member>` parameter.
fn c(member: &str, value: impl Into<String>) -> (String, String) {
    p(&format!("SpotFleetRequestConfig.{member}"), value)
}

/// One call that must answer 200, and the body it answered.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: Vec<(String, String)>,
) -> String {
    let (status, body) = call(router, REGION, action, &params).await;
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
        description: "the guest purchase-option suite's image".to_string(),
        ..ImageSpec::default()
    })
}

/// HOW one row's instance is bought, which is the whole of what the rule generalises over.
#[derive(Debug)]
enum Bought {
    /// A Spot Instance request a caller places through `RequestSpotInstances`, of that type and
    /// with that interruption behaviour (`None` for the member left out of the request).
    SpotRequest {
        request_type: &'static str,
        interruption_behavior: Option<&'static str>,
    },
    /// A Spot Instance request a SPOT FLEET places, which the caller never names itself.
    SpotFleet,
    /// An ordinary on-demand `RunInstances`, which places no Spot Instance request at all.
    OnDemand,
}

/// One row of the table: how the instance is bought, the instance type it is bought as, and the
/// purchase option its guest must then read.
#[derive(Debug)]
struct Row {
    /// What the row is called in every assertion of it.
    case: &'static str,
    /// The instance type the row's launch asks for. No two rows share one, so no row can be
    /// satisfied by another's instance.
    instance_type: &'static str,
    /// How the instance is bought.
    bought: Bought,
    /// The purchase option the guest must read at the metadata service.
    published: &'static str,
}

/// What a row's placement left behind to resolve its instance from: the Spot Instance request a
/// caller placed, the Spot Fleet request that places one of its own, or the instance an
/// on-demand launch already answered with.
#[derive(Debug)]
enum Placed {
    SpotRequest(String),
    SpotFleet(String),
    Instance(String),
}

/// Place one row's launch and answer what it left behind, without waiting for anything: every
/// row is placed before any is resolved, so the spans the service owes them run together.
async fn place(router: &MultiServiceRouter, row: &Row, image_id: &str) -> Placed {
    let case = row.case;
    match &row.bought {
        Bought::SpotRequest {
            request_type,
            interruption_behavior,
        } => {
            let mut params = vec![
                p("LaunchSpecification.ImageId", image_id),
                p("LaunchSpecification.InstanceType", row.instance_type),
                p("InstanceCount", "1"),
                p("Type", *request_type),
            ];
            if let Some(behavior) = interruption_behavior {
                params.push(p("InstanceInterruptionBehavior", *behavior));
            }
            let body = ok(router, case, "RequestSpotInstances", params).await;
            Placed::SpotRequest(element(&body, "spotInstanceRequestId").unwrap_or_else(|| {
                panic!("case {case:?}: the call must report its request: {body}")
            }))
        }
        Bought::SpotFleet => {
            let params = vec![
                c("IamFleetRole", FLEET_ROLE),
                c("TargetCapacity", "1"),
                c("LaunchSpecifications.1.ImageId", image_id),
                c("LaunchSpecifications.1.InstanceType", row.instance_type),
            ];
            let body = ok(router, case, "RequestSpotFleet", params).await;
            Placed::SpotFleet(element(&body, "spotFleetRequestId").unwrap_or_else(|| {
                panic!("case {case:?}: the call must report its fleet: {body}")
            }))
        }
        Bought::OnDemand => {
            let params = vec![
                p("ImageId", image_id),
                p("InstanceType", row.instance_type),
                p("MinCount", "1"),
                p("MaxCount", "1"),
            ];
            let body = ok(router, case, "RunInstances", params).await;
            Placed::Instance(element(&body, "instanceId").unwrap_or_else(|| {
                panic!("case {case:?}: the launch reported no instance: {body}")
            }))
        }
    }
}

/// The instance one placement ends up with: looked at AGAIN until the fulfilment the clock owes
/// has been made and the instance it launched is named, or a generous deadline passes.
async fn placed_instance(router: &MultiServiceRouter, case: &str, placed: &Placed) -> String {
    match placed {
        Placed::Instance(instance_id) => instance_id.clone(),
        Placed::SpotRequest(request_id) => {
            let deadline = poll_deadline();
            loop {
                let body = ok(
                    router,
                    case,
                    "DescribeSpotInstanceRequests",
                    indexed("SpotInstanceRequestId", &[request_id.as_str()]),
                )
                .await;
                if let Some(instance_id) = element(&body, "instanceId") {
                    // The request that launched it is `active` / `fulfilled`, which is the only
                    // way a request names an instance.
                    assert_eq!(
                        (
                            element(&body, "state").as_deref(),
                            element(&body, "code").as_deref(),
                        ),
                        (Some("active"), Some("fulfilled")),
                        "case {case:?}: a request naming an instance must be fulfilled: {body}"
                    );
                    return instance_id;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: {request_id} never launched an instance, last read {body}"
                );
                tokio::time::sleep(TRANSITION_DELAY / 10).await;
            }
        }
        Placed::SpotFleet(fleet_id) => {
            let deadline = poll_deadline();
            loop {
                let body = ok(
                    router,
                    case,
                    "DescribeSpotFleetInstances",
                    vec![p("SpotFleetRequestId", fleet_id)],
                )
                .await;
                if let Some(instance_id) = elements(&body, "instanceId").first() {
                    return instance_id.clone();
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: {fleet_id} never placed an instance, last read {body}"
                );
                tokio::time::sleep(TRANSITION_DELAY / 10).await;
            }
        }
    }
}

/// What the account's own report of `instance_id` says about its purchase option
/// (`Instance$InstanceLifecycle`), and the Spot request it names.
async fn described_purchase(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (Option<String>, Option<String>) {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        indexed("InstanceId", &[instance_id]),
    )
    .await;
    (
        element(&body, "instanceLifecycle"),
        element(&body, "spotInstanceRequestId"),
    )
}

/// Look again until the guest of `instance_id` can run a program at all.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = poll_deadline();
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// Run `script` in the guest of `instance_id` and answer the lines it wrote, the run having to
/// succeed.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> Vec<String> {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    assert_eq!(
        run.status, 0,
        "case {case:?}: expected the probe to succeed, got status {} with errors {:?} and \
         output {:?}",
        run.status, run.errors, run.output
    );
    run.output
}

/// The probe a client reads one metadata path with: an IMDSv2 session token, the read presenting
/// it with the response code asked for after a marker of the script's own, and the two told
/// apart by the shell's parameter expansion.
fn probe(path: &str) -> String {
    format!(
        "TOKEN=$(curl -s -X PUT -H \"x-aws-ec2-metadata-token-ttl-seconds: 21600\" \
         {METADATA}/latest/api/token)\n\
         ANSWERED=$(curl -s -w \"__http%{{http_code}}\" \
         -H \"x-aws-ec2-metadata-token: $TOKEN\" {METADATA}{path})\n\
         echo \"VALUE ${{ANSWERED%__http*}}\"\n\
         echo \"STATUS ${{ANSWERED##*__http}}\"\n"
    )
}

/// The probe that reads the metadata INDEX, which lists the categories the machine publishes a
/// value for.
fn index_probe() -> String {
    format!(
        "TOKEN=$(curl -s -X PUT -H \"x-aws-ec2-metadata-token-ttl-seconds: 21600\" \
         {METADATA}/latest/api/token)\n\
         curl -s -H \"x-aws-ec2-metadata-token: $TOKEN\" {METADATA}/latest/meta-data/\n"
    )
}

/// What the marker named `marker` carries in what the probe wrote.
fn marked(case: &str, written: &[String], marker: &str) -> String {
    written
        .iter()
        .find_map(|line| line.strip_prefix(&format!("{marker} ")))
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the probe wrote no {marker} line, only {written:?}")
        })
}

/// Read `path` inside the guest of `instance_id`, as `(the value, the status it was answered
/// with)`.
fn read_in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    path: &str,
) -> (String, String) {
    let case = format!("{case}, reading {path}");
    let written = in_guest(engine, &case, instance_id, &probe(path));
    (
        marked(&case, &written, "VALUE"),
        marked(&case, &written, "STATUS"),
    )
}

/// THE RULE: every instance's own metadata service publishes the purchase option that instance
/// was bought on, and a healthy machine publishes no interruption notice — whichever way the
/// instance was bought.
#[tokio::test]
async fn a_guest_reads_the_purchase_option_of_the_instance_it_runs_on() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "guest-purchase-option");

    let rows: [Row; 4] = [
        Row {
            case: "a one-time Spot Instance request a caller placed",
            instance_type: "t3.micro",
            bought: Bought::SpotRequest {
                request_type: "one-time",
                interruption_behavior: None,
            },
            published: LIFECYCLE_SPOT,
        },
        Row {
            case: "a persistent Spot Instance request that stops on interruption",
            instance_type: "m5.large",
            bought: Bought::SpotRequest {
                request_type: "persistent",
                interruption_behavior: Some("stop"),
            },
            published: LIFECYCLE_SPOT,
        },
        Row {
            case: "a Spot Instance request a Spot Fleet placed",
            instance_type: "t3.small",
            bought: Bought::SpotFleet,
            published: LIFECYCLE_SPOT,
        },
        Row {
            case: "an on-demand launch, which places no Spot request at all",
            instance_type: "m5.xlarge",
            bought: Bought::OnDemand,
            published: LIFECYCLE_ON_DEMAND,
        },
    ];

    // Every row is placed first, so the fulfilment and the boot each of them owes runs in the
    // same span rather than one after another.
    let mut placed = Vec::new();
    for row in &rows {
        placed.push(place(&router, row, &image_id).await);
    }

    for (row, placed) in rows.iter().zip(&placed) {
        let case = row.case;
        let instance_id = placed_instance(&router, case, placed).await;

        // The ACCOUNT's reading of the same fact: an instance a Spot request launched reports
        // the `spot` lifecycle and names that request, and one no Spot request launched reports
        // neither — "indicates whether this is a Spot Instance" is a member only a Spot
        // Instance carries.
        let described = described_purchase(&router, case, &instance_id).await;
        if row.published == LIFECYCLE_SPOT {
            assert_eq!(
                described.0.as_deref(),
                Some(LIFECYCLE_SPOT),
                "case {case:?}: the account must report {instance_id} as a Spot Instance, got \
                 {described:?}"
            );
            assert!(
                described.1.is_some(),
                "case {case:?}: a Spot Instance must name the request that launched it, got \
                 {described:?}"
            );
        } else {
            assert_eq!(
                described,
                (None, None),
                "case {case:?}: an on-demand instance must report no lifecycle and no Spot \
                 request"
            );
        }

        until_the_guest_is_up(&engine, case, &instance_id).await;

        // THE GUEST's own reading of it, which is what Spot-aware software inside the machine
        // arms itself from.
        let read = read_in_guest(&engine, case, &instance_id, LIFECYCLE_PATH);
        assert_eq!(
            read,
            (row.published.to_string(), SERVED.to_string()),
            "case {case:?}: expected the guest of {instance_id} to read {:?} served, got {read:?}",
            row.published
        );

        // The index names the category, which is how a program that walks the tree finds it.
        let listed = in_guest(&engine, case, &instance_id, &index_probe());
        assert!(
            listed.contains(&LIFECYCLE_CATEGORY.to_string()),
            "case {case:?}: the index must name {LIFECYCLE_CATEGORY}, got {listed:?}"
        );

        // And a healthy machine has been given no interruption notice, so neither notice path
        // publishes anything — on a Spot Instance as much as on an on-demand one.
        for path in [INSTANCE_ACTION_PATH, TERMINATION_TIME_PATH] {
            let read = read_in_guest(&engine, case, &instance_id, path);
            assert_eq!(
                read,
                (String::new(), NOT_FOUND.to_string()),
                "case {case:?}: a healthy machine must publish nothing at {path}, got {read:?}"
            );
        }
    }
}
