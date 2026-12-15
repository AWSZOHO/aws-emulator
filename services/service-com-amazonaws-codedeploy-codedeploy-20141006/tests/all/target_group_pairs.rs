// SPDX-License-Identifier: CC0-1.0

//! The TARGET GROUP PAIR a deployment group's `loadBalancerInfo` names, driven over
//! the wire through the same front door a client uses.
//!
//! RULE: `targetGroupPairInfoList` is "an array of `TargeGroupPairInfo` objects with
//! a maximum size of one" whose entry is "one pair of target groups. One is
//! associated with the original task set. The second is associated with the task set
//! that serves traffic after the deployment is complete", reached over a
//! `prodTrafficRoute` whose `listenerArns` is "the Amazon Resource Name (ARN) of one
//! listener … an array of strings with a maximum size of one", beside an optional
//! `testTrafficRoute` of the same form
//! (`smithy_query(query="shape",shape="LoadBalancerInfo")`,
//! `…shape="TargetGroupPairInfo"`,
//! `…query="doc",shape="TrafficRoute",member="listenerArns"`). So a configuration
//! describes a traffic move that can be performed only when it names exactly one
//! pair of exactly two target groups with a production traffic route, each route it
//! names naming exactly one listener and the test route a different listener from
//! the production one; anything else is refused before anything is stored — the PAIR
//! rules with the modelled `InvalidTargetGroupPairException` (HTTP 400), the ROUTE
//! rules with `InvalidTrafficRoutingConfigurationException` (HTTP 400) — and a
//! refused update leaves the group's stored routes exactly as they were.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The role every group below runs as; this suite mounts no IAM, so the account has
/// no records to resolve it against and only the load balancer configuration is
/// judged.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The style an Amazon ECS blue/green group routes its production traffic by.
fn blue_green_style() -> Value {
    json!({"deploymentType": "BLUE_GREEN", "deploymentOption": "WITH_TRAFFIC_CONTROL"})
}

/// A listener ARN, as Elastic Load Balancing v2 spells one.
fn listener(index: u8) -> String {
    format!("arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/lb/0/{index}")
}

/// The `loadBalancerInfo` carrying `pairs`.
fn info(pairs: Value) -> Value {
    json!({"targetGroupPairInfoList": pairs})
}

/// The pair a well formed Amazon ECS blue/green group carries: two target groups and
/// the one production listener their traffic is moved over.
fn well_formed_pair() -> Value {
    json!({
        "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
        "prodTrafficRoute": {"listenerArns": [listener(1)]},
    })
}

/// The `loadBalancerInfo` every group in this suite is created with.
fn stored_info() -> Value {
    info(json!([well_formed_pair()]))
}

/// One row of the rule: the case, the `loadBalancerInfo` a request names, and the
/// modelled error code and sentence it earns — `None` where the configuration
/// describes a performable move and is stored.
type Row = (&'static str, Value, Option<(&'static str, &'static str)>);

/// The error code the PAIR rules are stated with.
const PAIR_ERROR: &str = "InvalidTargetGroupPairException";

/// The error code the traffic ROUTE rules are stated with.
const ROUTE_ERROR: &str = "InvalidTrafficRoutingConfigurationException";

/// Every row of the rule.
///
/// Rows differ along the clause the configuration breaks (the number of pairs, the
/// number of target groups in a pair — below it and above it — the missing
/// production route, the number of listeners on each route, and a test route
/// sharing the production listener), and along the forms that satisfy every clause:
/// the pair as stored, the same pair with its two target groups REVERSED (a legal
/// change, not a different configuration), and a pair carrying a test route on a
/// listener of its own.
fn rows() -> Vec<Row> {
    let reversed_pair = json!({
        "targetGroups": [{"name": "tg-green"}, {"name": "tg-blue"}],
        "prodTrafficRoute": {"listenerArns": [listener(1)]},
    });
    let with_test_route = json!({
        "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
        "prodTrafficRoute": {"listenerArns": [listener(1)]},
        "testTrafficRoute": {"listenerArns": [listener(2)]},
    });
    vec![
        (
            "the pair with its target groups reversed",
            info(json!([reversed_pair])),
            None,
        ),
        (
            "a pair carrying a test route of its own",
            info(json!([with_test_route])),
            None,
        ),
        (
            "two pairs",
            info(json!([well_formed_pair(), well_formed_pair()])),
            Some((
                PAIR_ERROR,
                "The list of target group pairs must have exactly one pair",
            )),
        ),
        (
            "three pairs",
            info(json!([
                well_formed_pair(),
                well_formed_pair(),
                well_formed_pair()
            ])),
            Some((
                PAIR_ERROR,
                "The list of target group pairs must have exactly one pair",
            )),
        ),
        (
            "a pair naming one target group",
            info(json!([{
                "targetGroups": [{"name": "tg-blue"}],
                "prodTrafficRoute": {"listenerArns": [listener(1)]},
            }])),
            Some((
                PAIR_ERROR,
                "Target group pair must have exactly two target groups",
            )),
        ),
        (
            "a pair naming three target groups",
            info(json!([{
                "targetGroups": [
                    {"name": "tg-blue"},
                    {"name": "tg-green"},
                    {"name": "tg-amber"},
                ],
                "prodTrafficRoute": {"listenerArns": [listener(1)]},
            }])),
            Some((
                PAIR_ERROR,
                "Target group pair must have exactly two target groups",
            )),
        ),
        (
            "a pair naming no target group at all",
            info(json!([{
                "prodTrafficRoute": {"listenerArns": [listener(1)]},
            }])),
            Some((
                PAIR_ERROR,
                "Target group pair must have exactly two target groups",
            )),
        ),
        (
            "a pair with no production traffic route",
            info(json!([{
                "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
            }])),
            Some((
                PAIR_ERROR,
                "Target group pair must have production traffic route",
            )),
        ),
        (
            "a production route naming two listeners",
            info(json!([{
                "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
                "prodTrafficRoute": {"listenerArns": [listener(1), listener(2)]},
            }])),
            Some((
                ROUTE_ERROR,
                "Production traffic route must have exactly one listener Arn",
            )),
        ),
        (
            "a production route naming no listener",
            info(json!([{
                "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
                "prodTrafficRoute": {"listenerArns": []},
            }])),
            Some((
                ROUTE_ERROR,
                "Production traffic route must have exactly one listener Arn",
            )),
        ),
        (
            "a test route naming two listeners",
            info(json!([{
                "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
                "prodTrafficRoute": {"listenerArns": [listener(1)]},
                "testTrafficRoute": {"listenerArns": [listener(2), listener(3)]},
            }])),
            Some((
                ROUTE_ERROR,
                "Test traffic route must have exactly one listener Arn",
            )),
        ),
        (
            "a test route on the production listener",
            info(json!([{
                "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
                "prodTrafficRoute": {"listenerArns": [listener(1)]},
                "testTrafficRoute": {"listenerArns": [listener(1)]},
            }])),
            Some((
                ROUTE_ERROR,
                "Production and test traffic routes must be different",
            )),
        ),
    ]
}

/// Create an application on `platform`.
async fn given_application(emulator: &Emulator, name: &str, platform: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": name, "computePlatform": platform}),
        )
        .await;
}

/// The `loadBalancerInfo` the group under `application`/`group` holds, read back
/// through the group's own `GetDeploymentGroup`.
async fn stored_load_balancer_info(emulator: &Emulator, application: &str, group: &str) -> Value {
    let read = emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    read["deploymentGroupInfo"]["loadBalancerInfo"].clone()
}

/// Whether `emulator` holds a group under `group`.
async fn holds_group(emulator: &Emulator, application: &str, group: &str) -> bool {
    let (status, body) = emulator
        .call(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await;
    if status == 200 {
        return true;
    }
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "DeploymentGroupDoesNotExistException"),
        "group {group:?}: a group this account does not hold must read as the modelled miss, \
         got {status} with {body:?}"
    );
    false
}

/// RULE, at the operation that UPDATES a group's routes: a malformed replacement is
/// refused with its modelled error and sentence and the group keeps the routes it
/// had; a replacement that describes a performable move is stored and reads back.
#[tokio::test]
async fn an_update_that_describes_no_performable_move_is_refused() {
    let emulator = Emulator::new();
    let application = "pair-update";
    given_application(&emulator, application, "ECS").await;
    let group = "pair-update-group";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "deploymentStyle": blue_green_style(),
                "loadBalancerInfo": stored_info(),
            }),
        )
        .await;

    // Every refused row is driven from the SAME stored configuration, which an
    // accepted row then replaces, so each refusal is read against the routes the
    // group holds at that moment.
    let mut stored = stored_info();
    for (case, replacement, refusal) in rows() {
        let (status, body) = emulator
            .call(
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "loadBalancerInfo": replacement,
                }),
            )
            .await;
        match refusal {
            Some((code, sentence)) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (400, code, Some(sentence)),
                    "case {case:?}: expected 400 {code} with {sentence:?}, got {status} with \
                     {body:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be served, got {status} with {body:?}"
                );
                stored = replacement;
            }
        }
        let read = stored_load_balancer_info(&emulator, application, group).await;
        assert_eq!(
            read, stored,
            "case {case:?}: expected the group to carry {stored}, got {read}"
        );
    }
}

/// RULE, at the operation that CREATES a group: the same rules, judged before the
/// group exists, so a refused request stores no group at all.
#[tokio::test]
async fn a_created_group_that_describes_no_performable_move_is_refused() {
    let emulator = Emulator::new();
    let application = "pair-create";
    given_application(&emulator, application, "ECS").await;

    for (index, (case, load_balancer_info, refusal)) in rows().into_iter().enumerate() {
        let group = format!("pair-create-{index}");
        let (status, body) = emulator
            .call(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "serviceRoleArn": SERVICE_ROLE,
                    "deploymentStyle": blue_green_style(),
                    "loadBalancerInfo": load_balancer_info,
                }),
            )
            .await;
        match refusal {
            Some((code, sentence)) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (400, code, Some(sentence)),
                    "case {case:?}: expected 400 {code} with {sentence:?}, got {status} with \
                     {body:?}"
                );
                assert!(
                    !holds_group(&emulator, application, &group).await,
                    "case {case:?}: no group may exist after the refusal"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the group to be created, got {status} with {body:?}"
                );
                let read = stored_load_balancer_info(&emulator, application, &group).await;
                assert_eq!(
                    read, load_balancer_info,
                    "case {case:?}: expected the stored loadBalancerInfo to read back, got {read}"
                );
            }
        }
    }
}

/// RULE, read off the MEMBER rather than off the compute platform: the pair is the
/// only thing `loadBalancerInfo` carries that describes a move between task sets, so
/// a group naming a malformed one is refused the same way under an application of
/// another platform.
#[tokio::test]
async fn the_pair_rules_do_not_depend_on_the_compute_platform() {
    let emulator = Emulator::new();
    let application = "pair-platform";
    given_application(&emulator, application, "Server").await;

    for (index, (case, load_balancer_info, refusal)) in rows().into_iter().enumerate() {
        let Some((code, sentence)) = refusal else {
            continue;
        };
        let group = format!("pair-platform-{index}");
        let (status, body) = emulator
            .call(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "serviceRoleArn": SERVICE_ROLE,
                    "loadBalancerInfo": load_balancer_info,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str(), body["message"].as_str()),
            (400, code, Some(sentence)),
            "case {case:?}: expected 400 {code} with {sentence:?}, got {status} with {body:?}"
        );
        assert!(
            !holds_group(&emulator, application, &group).await,
            "case {case:?}: no group may exist after the refusal"
        );
    }
}
