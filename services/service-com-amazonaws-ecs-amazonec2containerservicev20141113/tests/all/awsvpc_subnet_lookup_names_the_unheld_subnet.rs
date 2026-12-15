// SPDX-License-Identifier: CC0-1.0

//! WHICH subnet id the `awsvpc` subnet-resolution refusal names, over subnets Amazon EC2
//! itself minted, driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: a task in the `awsvpc` network mode "is allocated its own elastic
//! network interface", created IN one of the subnets the placement names
//! (`smithy_query(query="doc", shape="AwsVpcConfiguration", member="subnets")` — "The IDs of
//! the subnets associated with the task or service. There's a limit of 16 subnets that can be
//! specified."), so Amazon ECS resolves EVERY named subnet against Amazon VPC before it places
//! anything and answers `InvalidParameterException` (HTTP 400) with the lookup failure Amazon
//! VPC gave it. That sentence has two variable parts, and this suite is about the second: the
//! bracketed echo is every id the request named, in request order, and the QUOTED id is the
//! first named id the account holds no subnet for — wherever in the list it sits, and never
//! simply the head of the list. A list the account holds every subnet of names no failing id
//! at all, so the placement is made.
//!
//! The rule belongs to the configuration rather than to one operation, so the table spans the
//! inputs it generalises over — how many subnets the list names (one, a few, and the sixteen
//! the member bounds it at), the POSITION of the first id that resolves to nothing (first,
//! middle, last, and the ninth of sixteen), how many of the following ids are held, and the
//! two id forms a subnet id takes — and each row is sent to `RunTask` and to `CreateService`,
//! which place a task of the same revision and so resolve the same configuration.
//!
//! Every subnet below is minted by AMAZON EC2's OWN API over the shared engine, never written
//! into a store by hand: which subnets the account holds is that service's record, and an id
//! it never minted is exactly an id the lookup must fail on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, string,
    SIGNED_REGION,
};
use crate::task_lifecycle::container;

/// The cluster every placement below is made in.
const CLUSTER: &str = "subnetlookupscope";

/// The `awsvpc` family every placement below runs, registered Fargate-capable so a row the
/// account holds every subnet of is actually placed.
const FAMILY: &str = "subnetlookupfamily";

/// The image the revision's container starts from; irrelevant to the rule, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The one error code every refusal below carries (`CreateService` and `RunTask` both bind
/// `InvalidParameterException`, `errorKind` client, `httpError` 400).
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// How many subnets the account holds for these rows: one short of the sixteen
/// `AwsVpcConfiguration$subnets` bounds a list at, so a row can name fifteen held subnets
/// and one the account holds none of at the final position the member allows.
const HELD_SUBNETS: usize = 15;

/// Ids the account holds NO subnet for: outside the `subnet-<17 hexadecimal digits>` family
/// Amazon EC2 mints from its own counter, so no create below can ever mint one of them. The
/// last is the 8-digit form a subnet id also takes, so the rows span both forms.
const UNHELD: [&str; 9] = [
    "subnet-0fedcba987654321a",
    "subnet-0fedcba987654321b",
    "subnet-0fedcba987654321c",
    "subnet-0fedcba987654321d",
    "subnet-0fedcba987654321e",
    "subnet-0fedcba987654321f",
    "subnet-0fedcba9876543210",
    "subnet-0fedcba9876543211",
    "subnet-1a2b3c4d",
];

/// The sentence a placement naming a subnet Amazon VPC holds none of earns: the subnets it
/// asked about, then Amazon EC2's own sentence for the first id that resolved to nothing and
/// the error code that sentence came with.
fn lookup_failure(requested: &[String], missing: &str) -> String {
    format!(
        "Error retrieving subnet information for [{}]: The subnet ID '{missing}' does not \
         exist (ErrorCode: InvalidSubnetID.NotFound)",
        requested.join(", ")
    )
}

/// A router carrying Amazon ECS beside Amazon EC2 on one engine, a cluster, an `awsvpc`
/// revision to place, and [`HELD_SUBNETS`] subnets of one VPC — every one of them minted by
/// Amazon EC2's own `CreateSubnet`, in the Region the placements are signed for.
async fn fixture() -> (MultiServiceRouter, Vec<String>) {
    let case = "fixture";
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, case).await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["EC2", "FARGATE"],
            "containerDefinitions": [container("web", IMAGE)],
        }),
        case,
    )
    .await;
    let vpc = ec2_element(
        &ec2_form(&router, "CreateVpc", &[("CidrBlock", "10.90.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let mut held = Vec::new();
    for index in 0..HELD_SUBNETS {
        held.push(ec2_element(
            &ec2_form(
                &router,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", &format!("10.90.{index}.0/24")),
                    ("AvailabilityZone", &format!("{SIGNED_REGION}a")),
                ],
                case,
            )
            .await,
            "subnetId",
            case,
        ));
    }
    (router, held)
}

/// One row: the case, the subnets the placement names, and the id the lookup fails on —
/// `None` when the account holds every one of them, so the placement is made.
struct Row {
    case: &'static str,
    subnets: Vec<String>,
    missing: Option<String>,
}

/// The rows, over the `held` subnets Amazon EC2 minted for the account.
///
/// They differ along the length of the list, the position of the first id the account holds
/// no subnet for, how many held ids follow it, and the id form that fails to resolve — with
/// the held-only rows as the controls that show the refusal is the unheld id rather than the
/// shape of the request.
fn rows(held: &[String]) -> Vec<Row> {
    let unheld = |index: usize| UNHELD[index].to_string();
    // A list AT the member's bound whose FIRST EIGHT subnets the account holds: the lookup
    // fails on the ninth id, which is the shape of the recorded placement this rule was
    // reported on.
    let eight_then_unheld: Vec<String> = held[..8]
        .iter()
        .cloned()
        .chain((0..8).map(unheld))
        .collect();
    // The same bound with the unheld id LAST: the fifteen before it all resolve.
    let last_unheld: Vec<String> = held
        .iter()
        .cloned()
        .chain(std::iter::once(unheld(8)))
        .collect();
    // And the same bound with the account holding NONE of the sixteen: every id is one the
    // lookup failed on, so the sentence names the first.
    let none_held: Vec<String> = (0..8)
        .map(unheld)
        .chain((0..8).map(|index| format!("subnet-0abcdef98765432{index:02x}")))
        .collect();
    vec![
        Row {
            case: "one subnet the account holds",
            subnets: held[..1].to_vec(),
            missing: None,
        },
        Row {
            case: "three subnets the account holds",
            subnets: held[..3].to_vec(),
            missing: None,
        },
        Row {
            case: "one id the account holds no subnet for",
            subnets: vec![unheld(0)],
            missing: Some(unheld(0)),
        },
        Row {
            case: "an unheld id before a held subnet",
            subnets: vec![unheld(1), held[0].clone()],
            missing: Some(unheld(1)),
        },
        Row {
            case: "an unheld id after a held subnet",
            subnets: vec![held[0].clone(), unheld(2)],
            missing: Some(unheld(2)),
        },
        Row {
            case: "an unheld id in the middle, with held subnets after it",
            subnets: vec![
                held[0].clone(),
                held[1].clone(),
                unheld(3),
                held[2].clone(),
                held[3].clone(),
            ],
            missing: Some(unheld(3)),
        },
        Row {
            case: "two unheld ids, the earlier one in the middle",
            subnets: vec![
                held[0].clone(),
                unheld(4),
                held[1].clone(),
                unheld(5),
                held[2].clone(),
            ],
            missing: Some(unheld(4)),
        },
        Row {
            case: "eight held subnets, then eight the account holds none of",
            subnets: eight_then_unheld,
            missing: Some(unheld(0)),
        },
        Row {
            case: "fifteen held subnets, then one unheld in the 8-digit id form",
            subnets: last_unheld,
            missing: Some(unheld(8)),
        },
        Row {
            case: "sixteen ids the account holds none of",
            subnets: none_held.clone(),
            missing: none_held.first().cloned(),
        },
    ]
}

/// Whether the cluster holds a service under `name`.
async fn stored(router: &MultiServiceRouter, name: &str, case: &str) -> bool {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    !list(&described, "services", case).is_empty()
}

/// Assert that `body` is the refusal `expected` under the one error code these refusals
/// carry.
fn assert_refused(operation: &str, case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to be refused, got {status} with {body}"
    );
    assert_eq!(
        (
            body["__type"]
                .as_str()
                .unwrap_or_default()
                .rsplit('#')
                .next()
                .unwrap_or_default(),
            body["message"].as_str().unwrap_or_default(),
        ),
        (INVALID_PARAMETER, expected),
        "case {case:?}: expected {operation} to answer {expected:?}, got {body}"
    );
}

#[tokio::test]
async fn the_subnet_lookup_refusal_names_the_first_subnet_the_account_does_not_hold() {
    let (router, held) = fixture().await;

    for (index, row) in rows(&held).iter().enumerate() {
        let case = row.case;
        let name = format!("subnetlookupsvc{index}");
        let configuration = json!({ "awsvpcConfiguration": { "subnets": row.subnets } });

        // The same list is sent to a RUN and to a CREATE: both place a task of the revision,
        // so both resolve it against the account's Amazon VPC records.
        let (run_status, run_body) = answered(
            &router,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": FAMILY,
                "launchType": "FARGATE",
                "networkConfiguration": configuration.clone(),
            }),
        )
        .await;
        let (create_status, create_body) = answered(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": name.clone(),
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "launchType": "FARGATE",
                "networkConfiguration": configuration.clone(),
            }),
        )
        .await;

        match row.missing.as_deref() {
            Some(missing) => {
                let expected = lookup_failure(&row.subnets, missing);
                assert_refused("RunTask", case, run_status, &run_body, &expected);
                assert_refused("CreateService", case, create_status, &create_body, &expected);
                // A refused placement runs nothing and stores nothing, which is what lets the
                // caller correct the list and send the same name again.
                assert!(
                    list(&run_body, "tasks", case).is_empty(),
                    "case {case:?}: a refused run places no task, got {run_body}"
                );
                assert!(
                    !stored(&router, &name, case).await,
                    "case {case:?}: a refused create stores no service"
                );
            }
            None => {
                assert_eq!(
                    run_status, 200,
                    "case {case:?}: expected the run to be answered, got {run_status} with \
                     {run_body}"
                );
                assert_eq!(
                    create_status, 200,
                    "case {case:?}: expected the create to be answered, got {create_status} \
                     with {create_body}"
                );
                // The configuration the create was given round-trips: a list the account
                // holds every subnet of resolved, so the service carries exactly it.
                assert_eq!(
                    create_body["service"]["networkConfiguration"]["awsvpcConfiguration"]
                        ["subnets"],
                    json!(row.subnets),
                    "case {case:?}: expected the subnets to round-trip, got {create_body}"
                );
                assert!(
                    stored(&router, &name, case).await,
                    "case {case:?}: an answered create stores the service"
                );
            }
        }
    }

    // And the create of a name a refused attempt asked for is served once every id it names
    // resolves: the refusal left nothing behind under that name.
    let case = "the corrected create of a refused name";
    let corrected = ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": "subnetlookupsvc2",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": { "subnets": held[..2].to_vec() },
            },
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&corrected["service"], "serviceName", case),
        "subnetlookupsvc2",
        "case {case:?}: expected the corrected create to store the service, got {corrected}"
    );
}
