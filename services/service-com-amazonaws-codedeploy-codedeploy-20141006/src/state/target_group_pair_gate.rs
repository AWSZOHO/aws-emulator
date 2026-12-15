// SPDX-License-Identifier: CC0-1.0

//! The TARGET GROUP PAIR an Amazon ECS deployment moves production traffic
//! between: the one place a `loadBalancerInfo.targetGroupPairInfoList` is asked
//! whether it describes a traffic move that can be performed.
//!
//! # The rule this module implements
//!
//! `targetGroupPairInfoList` is "an array of `TargeGroupPairInfo` objects with a
//! maximum size of one" (`smithy_query(query="shape",shape="LoadBalancerInfo")`),
//! one entry of which is "one pair of target groups. One is associated with the
//! original task set. The second is associated with the task set that serves
//! traffic after the deployment is complete"
//! (`smithy_query(query="shape",shape="TargetGroupPairInfo")`), reached over the
//! `prodTrafficRoute` — "the path used by a load balancer to route production
//! traffic when an Amazon ECS deployment is complete" — whose `listenerArns` is
//! "the Amazon Resource Name (ARN) of ONE listener … an array of strings with a
//! maximum size of one"
//! (`smithy_query(query="doc",shape="TrafficRoute",member="listenerArns")`), beside
//! an optional `testTrafficRoute`, "an optional path used by a load balancer to
//! route TEST traffic after an Amazon ECS deployment".
//!
//! So a configuration describes a performable move only when it names exactly one
//! pair, that pair names exactly two target groups and a production traffic route,
//! and each route it names names exactly one listener, the test route's being a
//! different listener from the production one — a single route forwarding to both
//! groups through two listeners, or a test route on the production listener, names
//! no unambiguous path to reroute.
//!
//! A configuration that breaks one of these is therefore refused rather than
//! stored, by every operation that WRITES a deployment group, so the groups this
//! service holds all describe a move that can be made however they were written.
//! Which of the two modelled errors states the refusal follows what the value
//! breaks: the PAIR rules answer `InvalidTargetGroupPairException` (HTTP 400, "a
//! target group pair associated with this deployment is not valid") and the ROUTE
//! rules `InvalidTrafficRoutingConfigurationException` (HTTP 400, "the
//! configuration that specifies how traffic is routed during a deployment is
//! invalid"), both bound to `CreateDeploymentGroup` and `UpdateDeploymentGroup`.
//!
//! The rules are read off the member itself, not off the compute platform of the
//! application the group belongs to: the pair is the only thing `loadBalancerInfo`
//! carries that describes a move between task sets, and a group naming a malformed
//! one is refused whatever platform it would be stored under.
//!
//! Whether a target group or a listener the pair names EXISTS is another question
//! and not this one ([`super::load_balancer_gate`] reads the names, the account's
//! records are not resolved): a group may be stored naming target groups the
//! account creates afterwards.

use crate::ops::types::{LoadBalancerInfo, TargetGroupPairInfo, TrafficRoute};

/// `InvalidTargetGroupPairException` (HTTP 400): a `targetGroupPairInfoList`
/// naming more than the one pair it may carry.
///
/// Recorded behaviour, and entirely fixed text: what is wrong is the SIZE of the
/// list, so no name or value of the request stands in it.
pub const EXACTLY_ONE_PAIR: &str = "The list of target group pairs must have exactly one pair";

/// `InvalidTargetGroupPairException` (HTTP 400): a pair that does not name the two
/// target groups a pair is — one for the original task set and one for the
/// replacement.
///
/// Recorded behaviour, and entirely fixed text: the target group NAMES a request
/// carries are its variable inputs and are no part of this sentence.
pub const EXACTLY_TWO_TARGET_GROUPS: &str =
    "Target group pair must have exactly two target groups";

/// `InvalidTargetGroupPairException` (HTTP 400): a pair naming no production
/// traffic route, so nothing says where production traffic is rerouted to.
///
/// Recorded behaviour, and entirely fixed text: what is missing is the member
/// itself.
pub const PRODUCTION_TRAFFIC_ROUTE_REQUIRED: &str =
    "Target group pair must have production traffic route";

/// `InvalidTrafficRoutingConfigurationException` (HTTP 400): a production traffic
/// route that does not name the one listener a traffic route is.
///
/// Recorded behaviour, and entirely fixed text: the listener ARNs a request
/// carries are its variable inputs and are no part of this sentence.
pub const PRODUCTION_ROUTE_ONE_LISTENER: &str =
    "Production traffic route must have exactly one listener Arn";

/// `InvalidTrafficRoutingConfigurationException` (HTTP 400): a TEST traffic route
/// that does not name the one listener a traffic route is.
///
/// The bound is `listenerArns`' own ("an array of strings with a maximum size of
/// one"), which the member states for every traffic route rather than for the
/// production one alone, so the test route is read by the same rule. Its SENTENCE
/// is this service's, stated as the recorded production one is with the route it
/// speaks of — no recording of this refusal's wording was available, and this is
/// the one place it has to change if one appears.
pub const TEST_ROUTE_ONE_LISTENER: &str = "Test traffic route must have exactly one listener Arn";

/// `InvalidTrafficRoutingConfigurationException` (HTTP 400): a test traffic route
/// that names the production listener, so test traffic and production traffic
/// would travel the same path and validating one would validate the other.
///
/// Recorded behaviour, and entirely fixed text.
pub const ROUTES_MUST_DIFFER: &str = "Production and test traffic routes must be different";

/// Which modelled error states a refusal this gate answers.
///
/// The two are the model's own split: what the PAIR is gets
/// `InvalidTargetGroupPairException`, how its traffic is ROUTED gets
/// `InvalidTrafficRoutingConfigurationException`. The caller maps each onto the
/// variant its operation's error channel names, so the sentences live here once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetGroupPairRefusal {
    /// `InvalidTargetGroupPairException` (HTTP 400), with this sentence.
    Pair(&'static str),
    /// `InvalidTrafficRoutingConfigurationException` (HTTP 400), with this
    /// sentence.
    TrafficRouting(&'static str),
}

/// The refusal a deployment group earns for the target group pair its
/// `loadBalancerInfo` carries, or `None` when the configuration describes a
/// traffic move that can be performed.
///
/// A configuration that names NO pair at all — the member absent, or the list
/// present and empty — names nothing this gate judges: whether such a group is
/// allowed to name no load balancer is [`super::load_balancer_gate`]'s question.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored, so a refused call leaves the group's stored routes untouched.
#[must_use]
pub fn target_group_pair_refusal(
    load_balancer_info: Option<&LoadBalancerInfo>,
) -> Option<TargetGroupPairRefusal> {
    let pairs = load_balancer_info?.target_group_pair_info_list.as_deref()?;
    if pairs.is_empty() {
        return None;
    }
    // The SIZE of the list before the shape of its entries: a list naming more
    // moves than a deployment makes is refused however well formed each entry is.
    if pairs.len() > MAX_PAIRS {
        return Some(TargetGroupPairRefusal::Pair(EXACTLY_ONE_PAIR));
    }
    pairs.iter().find_map(pair_refusal)
}

/// How many pairs one `loadBalancerInfo` may name: "an array of `TargeGroupPairInfo`
/// objects with a maximum size of one"
/// (`smithy_query(query="shape",shape="LoadBalancerInfo")`,
/// `targetGroupPairInfoList`), which is also the pair a deployment moves traffic
/// between — one original task set, one replacement.
const MAX_PAIRS: usize = 1;

/// How many target groups ONE pair names: "one pair of target groups. One is
/// associated with the original task set. The second is associated with the task
/// set that serves traffic after the deployment is complete"
/// (`smithy_query(query="shape",shape="TargetGroupPairInfo")`, `targetGroups`).
const TARGET_GROUPS_PER_PAIR: usize = 2;

/// How many listeners ONE traffic route names: "the Amazon Resource Name (ARN) of
/// one listener … This is an array of strings with a maximum size of one"
/// (`smithy_query(query="doc",shape="TrafficRoute",member="listenerArns")`).
const LISTENERS_PER_ROUTE: usize = 1;

/// The refusal ONE pair earns, or `None` when it describes a performable move.
///
/// The clauses are read in the order the pair is built up: what the pair IS (its two
/// target groups, then the production route it must have), then how each route it
/// names routes traffic (one listener each, and the test route somewhere else).
fn pair_refusal(pair: &TargetGroupPairInfo) -> Option<TargetGroupPairRefusal> {
    if pair.target_groups.as_deref().map_or(0, <[_]>::len) != TARGET_GROUPS_PER_PAIR {
        return Some(TargetGroupPairRefusal::Pair(EXACTLY_TWO_TARGET_GROUPS));
    }
    let Some(prod_route) = pair.prod_traffic_route.as_ref() else {
        return Some(TargetGroupPairRefusal::Pair(
            PRODUCTION_TRAFFIC_ROUTE_REQUIRED,
        ));
    };
    let prod_listeners = listeners(prod_route);
    if prod_listeners.len() != LISTENERS_PER_ROUTE {
        return Some(TargetGroupPairRefusal::TrafficRouting(
            PRODUCTION_ROUTE_ONE_LISTENER,
        ));
    }
    // A pair naming no test route at all names nothing more to judge: the member is
    // optional ("an OPTIONAL path used by a load balancer to route test traffic").
    let test_route = pair.test_traffic_route.as_ref()?;
    let test_listeners = listeners(test_route);
    if test_listeners.len() != LISTENERS_PER_ROUTE {
        return Some(TargetGroupPairRefusal::TrafficRouting(
            TEST_ROUTE_ONE_LISTENER,
        ));
    }
    test_listeners
        .iter()
        .any(|arn| prod_listeners.contains(arn))
        .then_some(TargetGroupPairRefusal::TrafficRouting(ROUTES_MUST_DIFFER))
}

/// The listeners one traffic route NAMES.
///
/// A blank entry names no listener — the member is an ARN, and surrounding space is
/// not part of one — so it is dropped here rather than counted: a route carrying one
/// names as few listeners as a route carrying none.
fn listeners(route: &TrafficRoute) -> Vec<&str> {
    route
        .listener_arns
        .iter()
        .flatten()
        .map(|arn| arn.trim())
        .filter(|arn| !arn.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        target_group_pair_refusal, TargetGroupPairRefusal, EXACTLY_ONE_PAIR,
        EXACTLY_TWO_TARGET_GROUPS, PRODUCTION_ROUTE_ONE_LISTENER,
        PRODUCTION_TRAFFIC_ROUTE_REQUIRED, ROUTES_MUST_DIFFER, TEST_ROUTE_ONE_LISTENER,
    };
    use crate::ops::types::{
        ELBInfo, LoadBalancerInfo, TargetGroupInfo, TargetGroupPairInfo, TrafficRoute,
    };

    /// A listener ARN, as Elastic Load Balancing v2 spells one.
    fn listener(index: u8) -> String {
        format!("arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/lb/0/{index}")
    }

    /// A traffic route naming each of `indexes`' listeners.
    fn route(indexes: &[u8]) -> TrafficRoute {
        TrafficRoute {
            listener_arns: Some(indexes.iter().copied().map(listener).collect()),
        }
    }

    /// `count` target groups, each one named.
    fn target_groups(count: usize) -> Vec<TargetGroupInfo> {
        (0..count)
            .map(|index| TargetGroupInfo {
                name: Some(format!("tg-{index}")),
            })
            .collect()
    }

    /// The pair a well formed Amazon ECS blue/green group carries.
    fn well_formed_pair() -> TargetGroupPairInfo {
        TargetGroupPairInfo {
            target_groups: Some(target_groups(2)),
            prod_traffic_route: Some(route(&[1])),
            test_traffic_route: None,
        }
    }

    /// The configuration carrying `pairs`.
    fn info(pairs: Vec<TargetGroupPairInfo>) -> LoadBalancerInfo {
        LoadBalancerInfo {
            target_group_pair_info_list: Some(pairs),
            ..LoadBalancerInfo::default()
        }
    }

    /// RULE: a `targetGroupPairInfoList` describes a performable traffic move only
    /// when it names exactly one pair of exactly two target groups with a production
    /// traffic route, each route it names naming exactly one listener and the test
    /// route a different listener from the production one.
    ///
    /// Rows differ along which clause the configuration breaks (the pair count, the
    /// target group count below and above the pair, the missing production route,
    /// each route's listener count, the shared listener), along the member carrying
    /// it, and along the form that satisfies every clause.
    #[test]
    fn a_pair_that_describes_no_performable_move_is_refused() {
        // (case, the loadBalancerInfo, the refusal it earns)
        let rows: Vec<(&str, Option<LoadBalancerInfo>, Option<TargetGroupPairRefusal>)> = vec![
            ("no loadBalancerInfo at all", None, None),
            (
                "a configuration naming no pair",
                Some(LoadBalancerInfo {
                    elb_info_list: Some(vec![ELBInfo {
                        name: Some("classic-elb".to_string()),
                    }]),
                    ..LoadBalancerInfo::default()
                }),
                None,
            ),
            (
                "a pair list present but empty",
                Some(info(Vec::new())),
                None,
            ),
            ("one well formed pair", Some(info(vec![well_formed_pair()])), None),
            (
                "one well formed pair with a test route of its own",
                Some(info(vec![TargetGroupPairInfo {
                    test_traffic_route: Some(route(&[2])),
                    ..well_formed_pair()
                }])),
                None,
            ),
            (
                "two well formed pairs",
                Some(info(vec![well_formed_pair(), well_formed_pair()])),
                Some(TargetGroupPairRefusal::Pair(EXACTLY_ONE_PAIR)),
            ),
            (
                "three well formed pairs",
                Some(info(vec![
                    well_formed_pair(),
                    well_formed_pair(),
                    well_formed_pair(),
                ])),
                Some(TargetGroupPairRefusal::Pair(EXACTLY_ONE_PAIR)),
            ),
            (
                "a pair naming one target group",
                Some(info(vec![TargetGroupPairInfo {
                    target_groups: Some(target_groups(1)),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::Pair(EXACTLY_TWO_TARGET_GROUPS)),
            ),
            (
                "a pair naming three target groups",
                Some(info(vec![TargetGroupPairInfo {
                    target_groups: Some(target_groups(3)),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::Pair(EXACTLY_TWO_TARGET_GROUPS)),
            ),
            (
                "a pair naming no target group at all",
                Some(info(vec![TargetGroupPairInfo {
                    target_groups: None,
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::Pair(EXACTLY_TWO_TARGET_GROUPS)),
            ),
            (
                "a pair with no production traffic route",
                Some(info(vec![TargetGroupPairInfo {
                    prod_traffic_route: None,
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::Pair(
                    PRODUCTION_TRAFFIC_ROUTE_REQUIRED,
                )),
            ),
            (
                "a production route naming two listeners",
                Some(info(vec![TargetGroupPairInfo {
                    prod_traffic_route: Some(route(&[1, 2])),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::TrafficRouting(
                    PRODUCTION_ROUTE_ONE_LISTENER,
                )),
            ),
            (
                "a production route naming no listener",
                Some(info(vec![TargetGroupPairInfo {
                    prod_traffic_route: Some(route(&[])),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::TrafficRouting(
                    PRODUCTION_ROUTE_ONE_LISTENER,
                )),
            ),
            (
                "a production route whose one listener is blank",
                Some(info(vec![TargetGroupPairInfo {
                    prod_traffic_route: Some(TrafficRoute {
                        listener_arns: Some(vec!["   ".to_string()]),
                    }),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::TrafficRouting(
                    PRODUCTION_ROUTE_ONE_LISTENER,
                )),
            ),
            (
                "a test route naming two listeners",
                Some(info(vec![TargetGroupPairInfo {
                    test_traffic_route: Some(route(&[2, 3])),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::TrafficRouting(
                    TEST_ROUTE_ONE_LISTENER,
                )),
            ),
            (
                "a test route on the production listener",
                Some(info(vec![TargetGroupPairInfo {
                    test_traffic_route: Some(route(&[1])),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::TrafficRouting(ROUTES_MUST_DIFFER)),
            ),
            (
                // Surrounding space is no part of an ARN, so this names the
                // production listener too.
                "a test route on the production listener, spelled with space",
                Some(info(vec![TargetGroupPairInfo {
                    test_traffic_route: Some(TrafficRoute {
                        listener_arns: Some(vec![format!(" {} ", listener(1))]),
                    }),
                    ..well_formed_pair()
                }])),
                Some(TargetGroupPairRefusal::TrafficRouting(ROUTES_MUST_DIFFER)),
            ),
        ];

        for (case, load_balancer_info, expected) in rows {
            let answered = target_group_pair_refusal(load_balancer_info.as_ref());
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
