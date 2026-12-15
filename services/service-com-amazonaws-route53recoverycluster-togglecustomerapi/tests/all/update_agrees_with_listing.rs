// SPDX-License-Identifier: CC0-1.0

//! WHETHER the WRITE path of this API and its listing agree about what ONE cluster endpoint
//! serves, end to end over both planes.
//!
//! The rule under test: this is Route 53 ARC's CLUSTER data plane and a client reaches it at
//! an endpoint of ONE cluster ("You access one of the endpoints for the cluster to get or
//! update the routing control state", "You must specify Regional endpoints when you work with
//! API cluster operations to get or update routing control states"), so WHICH routing
//! controls an address serves is a property of the address and not of the operation asked at
//! it: at one address `UpdateRoutingControlState` moves a switch exactly when the unfiltered
//! `ListRoutingControls` sent to that same address reports it, and refuses every other
//! routing control the account holds as one it serves none of — writing nothing anywhere
//! (`smithy_query(query="doc",shape="UpdateRoutingControlState",model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
//! `crate::state_read_agrees_with_listing` pins the same agreement for the READ; this suite
//! pins the single update, the one operation of this API that MOVES a switch on its own, so a
//! write path that resolves against the account's whole registry while the listing narrows it
//! to the addressed cluster is a failure here: a control the update moved would not be one the
//! listing at that address reports, and the listing filtered by that control's own panel is
//! refused there.
//!
//! Every call goes to the address the CONTROL plane published for the cluster
//! (`Cluster.ClusterEndpoints[].Endpoint`), over the wire the real SDK uses (`POST` with
//! `X-Amz-Target: ToggleCustomerAPI.<Op>` and an awsJson1_0 body).
//!
//! The rows span what the rule generalises over: three clusters differing in how much they
//! host (two panels with three controls between them, one panel with two, and a cluster
//! hosting nothing); every routing control of the account named at every one of those
//! addresses, so each row is sent both where it is served and where it is not; a target state
//! that is always the opposite of the state the switch is in, so a served row really moves it
//! and both modelled states are written; both path forms an SDK sends a published endpoint
//! under; and the address that names no cluster, which is this emulator's own endpoint.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call_at, create_cluster, create_control_panel, create_routing_control, emulator_at,
    error_code, error_message, listed_arns, published_endpoint, Control, REGION,
    RESOURCE_NOT_FOUND_STATUS,
};

/// The base this emulator is reachable at for these rows: the published endpoints are
/// addresses on it, and every row dials exactly what was published.
const BASE: &str = "https://127.0.0.1:39811";

/// The path forms an SDK sends a published endpoint under: the endpoint's own path, and that
/// path with this protocol's bare `/` request URI appended to it.
const SUFFIXES: &[&str] = &["", "/"];

/// One cluster of the fixture: its ARN, the address it publishes for this data plane, and
/// every routing control created on it.
struct Cluster {
    /// The name the cluster was created under, which names the case.
    name: &'static str,
    arn: String,
    /// The address `DescribeCluster` published for it.
    endpoint: String,
    controls: Vec<Control>,
}

/// One control panel of the fixture's layout: its name and the routing controls created in
/// it.
type PanelLayout = (&'static str, &'static [&'static str]);

/// One address a row is sent to: how the case names it, the endpoint dialled and the path
/// suffix an SDK appends to it.
struct Address {
    label: String,
    endpoint: String,
    suffix: &'static str,
}

/// The fixture: three clusters created through the CONTROL plane — the only way a routing
/// control exists — each with the address it publishes for this data plane.
///
/// They differ in how much they host: two panels with three controls between them, one panel
/// with two, and a cluster whose only panel is the one it was created with, hosting nothing.
/// Control names repeat across clusters, so nothing can be told apart by name.
async fn fixture(router: &MultiServiceRouter) -> Vec<Cluster> {
    let layout: &[(&'static str, &'static [PanelLayout])] = &[
        (
            "alpha",
            &[
                ("alpha-panel-one", &["control-a", "control-b"]),
                ("alpha-panel-two", &["control-a"]),
            ],
        ),
        ("beta", &[("beta-panel-one", &["control-a", "control-b"])]),
        ("gamma", &[]),
    ];

    let mut clusters = Vec::new();
    for (name, panels) in layout {
        let arn = create_cluster(router, &format!("write-agreeing-{name}")).await;
        let mut controls = Vec::new();
        for (panel_name, control_names) in *panels {
            let panel = create_control_panel(router, &arn, panel_name).await;
            for control_name in *control_names {
                controls.push(create_routing_control(router, &panel, control_name).await);
            }
        }
        let endpoint = published_endpoint(router, &arn, REGION, name).await;
        clusters.push(Cluster {
            name,
            arn,
            endpoint,
            controls,
        });
    }
    clusters
}

/// Every address the rows are sent to: each cluster's own published endpoint under both path
/// forms, and this emulator's own endpoint, which names no cluster.
fn addresses(clusters: &[Cluster]) -> Vec<Address> {
    let mut addresses: Vec<Address> = clusters
        .iter()
        .flat_map(|cluster| {
            SUFFIXES.iter().copied().map(move |suffix| Address {
                label: format!(
                    "cluster {}'s endpoint {}{suffix}",
                    cluster.name, cluster.endpoint
                ),
                endpoint: cluster.endpoint.clone(),
                suffix,
            })
        })
        .collect();
    addresses.push(Address {
        label: format!("this emulator's own endpoint {BASE}, which names no cluster"),
        endpoint: BASE.to_string(),
        suffix: "/",
    });
    addresses
}

/// Every `RoutingControl` an unfiltered `ListRoutingControls` reports at `address`, following
/// `NextToken` to the end of the set.
///
/// `bound` is one page more than the account's whole set can need, so a token that never
/// terminates fails the case instead of hanging.
async fn listed_at(router: &MultiServiceRouter, address: &Address, bound: usize) -> Vec<Value> {
    let mut collected = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..(bound + 2) {
        let mut request = serde_json::Map::new();
        if let Some(token) = &next_token {
            request.insert("NextToken".to_string(), json!(token));
        }
        let (status, body) = call_at(
            router,
            &address.endpoint,
            address.suffix,
            "ListRoutingControls",
            &Value::Object(request),
            &address.label,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {}: expected ListRoutingControls 200, got {status} with {body}",
            address.label
        );
        let page = body
            .get("RoutingControls")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {}: RoutingControls is required, got {body}",
                    address.label
                )
            })
            .clone();
        collected.extend(page);
        next_token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return collected;
        }
    }
    panic!(
        "case {}: ListRoutingControls kept issuing a NextToken past the end of the set",
        address.label
    );
}

/// Assert every switch of the fixture reads `expected` at its OWN cluster's endpoint — where
/// a switch is served whoever moved it — so a row that wrote somewhere it may not have
/// written fails here rather than going unseen.
async fn assert_every_switch(
    router: &MultiServiceRouter,
    clusters: &[Cluster],
    expected: &BTreeMap<String, &'static str>,
    case: &str,
) {
    for cluster in clusters {
        for control in &cluster.controls {
            let (status, body) = call_at(
                router,
                &cluster.endpoint,
                "/",
                "GetRoutingControlState",
                &json!({ "RoutingControlArn": control.arn }),
                case,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: {} is served at its own cluster {}'s endpoint, got {status} with \
                 {body}",
                control.arn, cluster.name
            );
            assert_eq!(
                body["RoutingControlState"].as_str(),
                Some(expected[&control.arn]),
                "case {case}: {} on cluster {} must read {}, got {body}",
                control.arn,
                cluster.name,
                expected[&control.arn]
            );
        }
    }
}

/// RULE: at one address, the single state update moves exactly the routing controls the
/// unfiltered listing at that same address reports — leaving the state that listing then
/// reports — and refuses every other routing control the account holds with this API's
/// not-found refusal, moving no switch anywhere; at that same address the listing filtered by
/// the refused control's own panel is refused too, so the write path and the listing never
/// disagree about what the endpoint serves.
#[tokio::test]
async fn the_single_update_moves_exactly_what_the_listing_at_the_same_address_reports() {
    let router = emulator_at(BASE);
    let clusters = fixture(&router).await;

    let account: Vec<&Control> = clusters
        .iter()
        .flat_map(|cluster| cluster.controls.iter())
        .collect();

    // A routing control is created `Off`, and only a served update moves it, so this is the
    // state every switch must read at its own cluster's endpoint after each row.
    let mut expected: BTreeMap<String, &'static str> = account
        .iter()
        .map(|control| (control.arn.clone(), "Off"))
        .collect();

    // Non-vacuity of the rows themselves: the loop must reach both answers.
    let mut moved = 0usize;
    let mut refused = 0usize;

    for address in addresses(&clusters) {
        let listed = listed_at(&router, &address, account.len() + 1).await;
        let served = listed_arns(&listed);

        // The listing is not vacuous: a cluster's endpoint reports exactly that cluster's
        // controls, and the address naming no cluster the account's whole set. Without this,
        // a listing and a write path that both served nothing would agree.
        let mut reported = served.clone();
        reported.sort();
        let mut hosted: Vec<String> = clusters
            .iter()
            .filter(|cluster| address.endpoint == BASE || address.endpoint == cluster.endpoint)
            .flat_map(|cluster| cluster.controls.iter().map(|control| control.arn.clone()))
            .collect();
        hosted.sort();
        assert_eq!(
            reported, hosted,
            "case {}: the listing must report the routing controls this address serves, got \
             {reported:?}",
            address.label
        );

        for control in &account {
            // Always the opposite of the state the switch is in, so a served row really moves
            // it and a refused row cannot be mistaken for a write that changed nothing.
            let target = if expected[&control.arn] == "Off" {
                "On"
            } else {
                "Off"
            };
            let case = format!("moving {} to {target} at {}", control.arn, address.label);
            let (status, body) = call_at(
                &router,
                &address.endpoint,
                address.suffix,
                "UpdateRoutingControlState",
                &json!({
                    "RoutingControlArn": control.arn,
                    "RoutingControlState": target,
                }),
                &case,
            )
            .await;

            if served.contains(&control.arn) {
                moved += 1;
                assert_eq!(
                    status, 200,
                    "case {case}: a routing control the listing reports here is moved here, got \
                     {status} with {body}"
                );
                expected.insert(control.arn.clone(), target);

                // The state the update left is the state the listing at this same address
                // reports for it.
                let after = listed_at(&router, &address, account.len() + 1).await;
                let entry = after
                    .iter()
                    .find(|entry| {
                        entry["RoutingControlArn"].as_str() == Some(control.arn.as_str())
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case}: the listing here must still report a control it just \
                             moved, got {after:?}"
                        )
                    });
                assert_eq!(
                    entry["RoutingControlState"].as_str(),
                    Some(target),
                    "case {case}: the listing must report the state the update left, got {entry}"
                );
            } else {
                refused += 1;
                assert_eq!(
                    status, RESOURCE_NOT_FOUND_STATUS,
                    "case {case}: a routing control the listing does not report here is not \
                     moved here, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case}: expected the not-found class, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!("Routing Control '{}' not found", control.arn),
                    "case {case}: expected the routing-control not-found sentence, got {body}"
                );
                assert_eq!(
                    body["resourceId"].as_str(),
                    Some(control.arn.as_str()),
                    "case {case}: the refusal reports the ARN the request carried, got {body}"
                );
                assert_eq!(
                    body["resourceType"].as_str(),
                    Some("RoutingControl"),
                    "case {case}: the refusal reports the kind of resource looked up, got {body}"
                );

                // The listing at this same address is held to the same answer: the panel
                // hosting that control is not one this address serves either.
                let (filtered_status, filtered) = call_at(
                    &router,
                    &address.endpoint,
                    address.suffix,
                    "ListRoutingControls",
                    &json!({ "ControlPanelArn": control.panel_arn }),
                    &case,
                )
                .await;
                assert_eq!(
                    filtered_status, RESOURCE_NOT_FOUND_STATUS,
                    "case {case}: the panel of a control this address does not serve is not \
                     served here either, got {filtered_status} with {filtered}"
                );
                assert_eq!(
                    error_code(&filtered),
                    "ResourceNotFoundException",
                    "case {case}: expected the not-found class for the panel filter, got \
                     {filtered}"
                );
                assert_eq!(
                    error_message(&filtered),
                    format!("Control panel not found: '{}'", control.panel_arn),
                    "case {case}: expected the control-panel not-found sentence, got {filtered}"
                );
            }

            // Whatever this row answered, every switch of the account reads the state its own
            // cluster's endpoint was last told to set — so a refused row wrote nothing, and a
            // served one moved only the switch it named.
            assert_every_switch(&router, &clusters, &expected, &case).await;
        }
    }

    assert!(
        moved > 0 && refused > 0,
        "case \"the rows\": the fixture must reach both answers — a control served at the \
         address and one served elsewhere — got {moved} moved and {refused} refused"
    );

    // And the account's controls really do span more than one cluster, which is what makes
    // the refused rows rows about a cluster OTHER than the one dialled.
    let hosts: Vec<&str> = clusters
        .iter()
        .filter(|cluster| !cluster.controls.is_empty())
        .map(|cluster| cluster.arn.as_str())
        .collect();
    assert!(
        hosts.len() > 1,
        "case \"the fixture\": the account's routing controls must span more than one cluster, \
         got {hosts:?}"
    );
}
