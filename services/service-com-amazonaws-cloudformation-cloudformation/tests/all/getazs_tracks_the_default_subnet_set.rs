// SPDX-License-Identifier: CC0-1.0

//! What a deployed stack's `Fn::GetAZs` resolves to, end to end over the awsQuery wire, and
//! what moves it.
//!
//! The rule under test: **`Fn::GetAZs` for the Region a stack deploys in lists the Availability
//! Zones of that Region in which the ACCOUNT holds a DEFAULT SUBNET, in alphabetical order — so
//! a zone whose default subnet the account removed in Amazon EC2 is not listed and one whose
//! default subnet it created again is listed; the set is resolved where the template DEPLOYS and
//! kept by the stack, so a stack goes on reporting what its own deployment resolved until it is
//! deployed again; and an `Fn::Select` past the end of that list selects nothing, so the
//! deployment is refused and the stack rolls back.**
//!
//! Why it matters: a template reads `Fn::GetAZs` to place what it declares — a subnet, an
//! instance, an Auto Scaling group — in a zone the account can really use. A list derived from
//! the Region's name alone names zones the account has nothing in, so the deploy-then-use
//! pattern places resources in zones a client has withdrawn, and a client that withdraws one
//! cannot tell the emulator about it at all.
//!
//! The account's default subnets are Amazon EC2's own resources, so the case drives BOTH
//! services — CloudFormation and the Amazon EC2 this target's router already mounts beside it
//! (`harness::router_with_engine`) — through their own wires. The evaluation on its own, over a
//! wider table, is `getazs_resolves_the_zones_the_deployment_read`.
//!
//! The phases differ along what the rule generalises over: which default subnets the account
//! holds when the template deploys (every one of them, one withdrawn, one withdrawn and created
//! again), where the index of a selection falls in the list that leaves, and whether the stack
//! is read again or DEPLOYED again after the set moved. Every expected zone set is computed from
//! Amazon EC2's own `DescribeAvailabilityZones` — the zones that Region publishes — less exactly
//! the zones the phase withdrew, so nothing is read back out of the answer under test and no
//! zone name is written down.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_stack, member, router, xml_text, xml_texts};
use crate::stack_lifecycle::{acknowledging_iam, describe_stack, ec2, output_value, settled_stack};

/// The output keys the templates below publish.
const ZONES_OUTPUT: &str = "Zones";
const FIRST_ZONE_OUTPUT: &str = "FirstZone";
const SUBNET_OUTPUT: &str = "SubnetId";

/// The blocks the VPC and its subnet take.
const VPC_CIDR: &str = "10.0.0.0/16";
const SUBNET_CIDR: &str = "10.0.0.0/24";

/// The sentence CloudFormation refuses a selection standing past the end of its list with, as
/// this service words it: the function's name, two spaces, and the rest of the sentence, around
/// the index the template asked for.
fn cannot_select_nonexistent_value(index: usize) -> String {
    format!("Template error: Fn::Select  cannot select nonexistent value at index {index}")
}

/// The zone names the Region PUBLISHES, read off Amazon EC2's own
/// `DescribeAvailabilityZones` — the ground truth each expectation is computed from.
async fn published_zones(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = ec2(router, "DescribeAvailabilityZones", &[]).await;
    assert_eq!(
        status, 200,
        "expected Amazon EC2 to publish this Region's zones, got HTTP {status} with {body}"
    );
    let mut zones = xml_texts(&body, "zoneName");
    zones.sort();
    zones.dedup();
    assert!(
        zones.len() >= 3,
        "expected the Region to publish at least three zones to vary the phases over, got \
         {zones:?}"
    );
    zones
}

/// The id of the default subnet of `zone`, read off Amazon EC2 through the filter that service
/// publishes for the question ("default-for-az — Indicates whether this is the default subnet
/// for the Availability Zone"), or `None` when that zone holds none.
async fn default_subnet_in(router: &MultiServiceRouter, zone: &str) -> Option<String> {
    let (_, body) = ec2(
        router,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
            ("Filter.2.Name", "availability-zone"),
            ("Filter.2.Value.1", zone),
        ],
    )
    .await;
    xml_texts(&body, "subnetId").into_iter().next()
}

/// Withdraw the account's default subnet in `zone`.
async fn withdraw_the_default_subnet(router: &MultiServiceRouter, case: &str, zone: &str) {
    let subnet_id = default_subnet_in(router, zone)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: expected a default subnet in {zone}"));
    let (status, body) = ec2(router, "DeleteSubnet", &[("SubnetId", &subnet_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to delete the default subnet {subnet_id} of {zone}, \
         got HTTP {status} with {body}"
    );
    assert!(
        default_subnet_in(router, zone).await.is_none(),
        "case {case:?}: expected {zone} to hold no default subnet after {subnet_id} was deleted"
    );
}

/// The template every phase deploys: a VPC, a subnet placed in the FIRST zone the function
/// lists, and the outputs a client reads the list back through. `marker` is what makes one
/// deployment's template differ from the last.
fn template(marker: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": marker,
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": { "CidrBlock": VPC_CIDR },
            },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "CidrBlock": SUBNET_CIDR,
                    "AvailabilityZone": { "Fn::Select": [0, { "Fn::GetAZs": "" }] },
                },
            },
        },
        "Outputs": {
            ZONES_OUTPUT: { "Value": { "Fn::Join": [",", { "Fn::GetAZs": "" }] } },
            FIRST_ZONE_OUTPUT: { "Value": { "Fn::Select": [0, { "Fn::GetAZs": "" }] } },
            SUBNET_OUTPUT: { "Value": { "Ref": "Subnet" } },
        },
    })
    .to_string()
}

/// The template of the selection phase: the same VPC, and one output reading the zone at
/// `index` — an index the Region's published list still holds.
fn selecting(index: usize) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": { "CidrBlock": VPC_CIDR },
            },
        },
        "Outputs": {
            FIRST_ZONE_OUTPUT: { "Value": { "Fn::Select": [index, { "Fn::GetAZs": "" }] } },
        },
    })
    .to_string()
}

/// The value one output of a completed stack carries, failing when the entry carries none —
/// which is what a client reading `{OutputKey: OutputValue}` over the list needs.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key).unwrap_or_else(|| {
        panic!("case {case:?}: expected the output {key} to carry its OutputValue, got {described}")
    })
}

/// Deploy `template` as `stack`, and answer the `DescribeStacks` body of the completed stack.
async fn completed(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) -> String {
    let (status, body) = create_stack(router, stack, template, &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    let described = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described}"
    );
    described
}

/// Hold one completed stack to the zone set `expected`, and confirm Amazon EC2 really created
/// its subnet in the first zone of that list.
async fn holds_the_list(
    router: &MultiServiceRouter,
    case: &str,
    described: &str,
    expected: &[String],
) {
    let joined = published(case, described, ZONES_OUTPUT);
    let zones: Vec<String> = joined.split(',').map(ToString::to_string).collect();
    assert_eq!(
        zones, expected,
        "case {case:?}: expected Fn::GetAZs to list {expected:?}, got {zones:?}"
    );
    let first = published(case, described, FIRST_ZONE_OUTPUT);
    assert_eq!(
        Some(first.as_str()),
        expected.first().map(String::as_str),
        "case {case:?}: expected the first listed zone to be {:?}, got {first:?}",
        expected.first()
    );
    let subnet_id = published(case, described, SUBNET_OUTPUT);
    let (status, body) = ec2(router, "DescribeSubnets", &[("SubnetId.1", &subnet_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to hold the subnet {subnet_id} the stack published, \
         got HTTP {status} with {body}"
    );
    let placed = xml_texts(&body, "availabilityZone")
        .into_iter()
        .next()
        .unwrap_or_default();
    assert_eq!(
        placed, first,
        "case {case:?}: expected Amazon EC2 to report the stack's subnet in {first:?}, got \
         {placed:?}"
    );
}

/// RULE: the zones a deployment lists are the ones the account holds a default subnet in; the
/// stack keeps what its own deployment resolved until it is deployed again; a selection past the
/// end of that list refuses the deployment.
#[tokio::test]
async fn fn_getazs_lists_the_zones_the_account_holds_a_default_subnet_in() {
    let router = router();
    let published_set = published_zones(&router).await;
    let last = published_set.last().cloned().unwrap_or_default();

    // With every default subnet in place, the list is every zone the Region publishes.
    let case = "a default subnet in every zone";
    let described = completed(&router, case, "getazs-whole-set", &template(case)).await;
    holds_the_list(&router, case, &described, &published_set).await;

    // One zone's default subnet withdrawn: a stack deployed afterwards lists the rest...
    let case = "one zone's default subnet withdrawn";
    withdraw_the_default_subnet(&router, case, &last).await;
    let left: Vec<String> = published_set
        .iter()
        .filter(|zone| **zone != last)
        .cloned()
        .collect();
    let described = completed(&router, case, "getazs-withdrawn", &template(case)).await;
    holds_the_list(&router, case, &described, &left).await;
    // ...and the stack deployed BEFORE the withdrawal still reports what its own deployment
    // resolved: nothing is re-resolved by a read.
    let (_, body) = describe_stack(&router, "getazs-whole-set").await;
    let kept: Vec<String> = published(case, &body, ZONES_OUTPUT)
        .split(',')
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        kept, published_set,
        "case {case:?}: expected the stack deployed before the withdrawal to keep the zones its \
         own deployment resolved ({published_set:?}) until it is deployed again, got {kept:?}"
    );
    // ...until it is DEPLOYED again, which resolves the set as it now stands.
    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", "getazs-whole-set"),
            member("TemplateBody", &template("deployed again")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    let described = settled_stack(&router, case, "getazs-whole-set").await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {described}"
    );
    let after: Vec<String> = published(case, &described, ZONES_OUTPUT)
        .split(',')
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        after, left,
        "case {case:?}: expected the redeployed stack to list {left:?} — the zones left with a \
         default subnet — got {after:?}"
    );

    // A selection past the end of THAT list selects nothing: the create is accepted, judged
    // where the template deploys, and the stack rolls back with CloudFormation's own template
    // error. The index is one the Region's published list still holds, so what decides the
    // outcome is the account's own subnets.
    let case = "an index past the last zone the account can use";
    let index = published_set.len() - 1;
    let (status, body) = create_stack(
        &router,
        "getazs-select-past",
        &selecting(index),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create to be accepted and judged where the template deploys, \
         got HTTP {status} with {body}"
    );
    let described = settled_stack(&router, case, "getazs-select-past").await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected selecting index {index} of the {} zones the account can use to \
         refuse the deployment, got {described}",
        left.len()
    );
    let (_, events) = call(
        &router,
        "DescribeStackEvents",
        &[member("StackName", "getazs-select-past")],
    )
    .await;
    let expected = cannot_select_nonexistent_value(index);
    assert!(
        described.contains(&expected) || events.contains(&expected),
        "case {case:?}: expected the refusal to read {expected:?}, got {described} and {events}"
    );
    // ...while the LAST zone of that list is one a selection really reads.
    let case = "the last zone the account can use";
    let index = left.len() - 1;
    let described = completed(&router, case, "getazs-select-last", &selecting(index)).await;
    assert_eq!(
        Some(published(case, &described, FIRST_ZONE_OUTPUT).as_str()),
        left.get(index).map(String::as_str),
        "case {case:?}: expected index {index} to select {:?}, got {described}",
        left.get(index)
    );

    // A withdrawn default subnet CREATED AGAIN puts its zone back in the list, so the relation
    // tracks the account's subnets in both directions rather than only shrinking.
    let case = "a withdrawn default subnet created again";
    let (status, body) = ec2(&router, "CreateDefaultSubnet", &[("AvailabilityZone", &last)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to create the default subnet of {last} again, got \
         HTTP {status} with {body}"
    );
    let described = completed(&router, case, "getazs-restored", &template(case)).await;
    holds_the_list(&router, case, &described, &published_set).await;
}
