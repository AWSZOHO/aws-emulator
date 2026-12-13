// SPDX-License-Identifier: CC0-1.0

//! Which revisions an `UpdateWebFunctionEndpoint` has the connector/endpoint-type rule
//! decided on.
//!
//! RULE: a rule about the revisions an endpoint SERVES is decided on the routing the write
//! itself leaves the endpoint on — the newest revision that BUILT, where the write
//! switches the endpoint into the auto-deployment mode ("the endpoint automatically serves
//! the newest revision", `AutoDeploymentMode`) and the function has a revision that built,
//! and the `revisionWeights` the request names in every other case — never on weights that
//! same write discards. So the compatibility rule the connector member states ("Revisions
//! that specify a network connector support only HomeRegion endpoints, not MultiRegion or
//! PerRegion", source: `smithy_query(query="shape", shape="ServiceConfig")`, member
//! `egressNetworkConnectorArn`) refuses exactly those updates that would leave an endpoint
//! serving a revision its type cannot, and accepts a request whose named weights the write
//! throws away.
//!
//! Every assertion goes over the wire, and the routing each write reports is read back
//! through `GetWebFunctionEndpoint`. The rows span what the rule generalises over: the
//! endpoint TYPE (every value of the modelled `EndpointType`), whether the write takes the
//! switch into the mode, whether the endpoint is in that mode already, whether the request
//! names weights at all, and which revision of the function — the newest one that built or
//! an older one — is the connector-pinned one.

use serde_json::{json, Value};

use super::endpoint_data_plane::poll_until_revision_active;
use super::web_function_endpoint::{
    add_revision, connector_arn, connector_endpoint_body, connector_refusal, create_endpoint,
    function_with, get_endpoint, revision_with_connector, served_revision_ids, update_endpoint,
};
use super::web_function_lifecycle::Emulator;

/// The two revisions of the function one row runs against: the one every endpoint type can
/// serve, the one only a `HomeRegion` endpoint can, and the connector that pins it.
struct Subject {
    name: String,
    /// The revision whose `serviceConfig` names no network connector.
    plain: String,
    /// The revision pinned to [`Self::connector`].
    pinned: String,
    connector: String,
}

/// A function of `name` carrying both revisions, the pinned one NEWEST when
/// `newest_is_pinned` — creation order is what makes a revision the newest one, so the
/// order the two are created in is the axis this flag selects.
///
/// The builds are only STARTED here: every subject is staged before any of them is waited
/// for, so the suite waits once for the clock rather than once per function.
async fn stage(emulator: &Emulator, name: &str, newest_is_pinned: bool) -> Subject {
    let connector = connector_arn(name, 2);
    let (older, newer) = if newest_is_pinned {
        (None, Some(connector.as_str()))
    } else {
        (Some(connector.as_str()), None)
    };
    let first = function_with(emulator, name, revision_with_connector(name, older)).await;
    let second = add_revision(emulator, name, revision_with_connector(name, newer)).await;
    let (plain, pinned) = if newest_is_pinned {
        (first, second)
    } else {
        (second, first)
    };
    Subject {
        name: name.to_string(),
        plain,
        pinned,
        connector,
    }
}

/// Wait until both revisions of `subject` are `Active`: only a revision that BUILT is one
/// the auto-deployment mode follows, so the rule under test is about a function whose
/// builds have settled. The end of a build is owed to the CLOCK, so this waits for the
/// CONDITION.
async fn settle(emulator: &Emulator, subject: &Subject) {
    poll_until_revision_active(emulator, &subject.name, &subject.plain).await;
    poll_until_revision_active(emulator, &subject.name, &subject.pinned).await;
}

/// One row of the table: the function the row needs, the endpoint it starts from, the
/// update it sends, and what the service does with it.
struct Row {
    case: &'static str,
    /// Whether the function's newest revision that BUILT is the connector-pinned one.
    newest_is_pinned: bool,
    /// The `autoDeploymentMode` the endpoint is created in.
    created_mode: &'static str,
    /// The update body, built from the plain and the pinned revision id.
    patch: fn(&str, &str) -> Value,
    /// Whether an endpoint whose type cannot serve a connector-pinned revision
    /// (`MultiRegion`, `PerRegion`) accepts this update. A `HomeRegion` endpoint serves
    /// every revision, so it accepts every row.
    accepted_off_home: bool,
    /// The revision an endpoint serves once an ACCEPTED update has been applied, built
    /// from the plain and the pinned revision id.
    served_when_accepted: fn(&str, &str) -> String,
}

/// The rows, each named for the routing the write it sends leaves the endpoint on.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The reported case: the switch throws the named weights away, so the pinned
            // revision they name is not a revision this endpoint is left serving.
            case: "the switch discards the pinned weights the request names",
            newest_is_pinned: false,
            created_mode: "Disabled",
            patch: |_plain, pinned| {
                json!({
                    "revisionWeights": [{ "revisionId": pinned, "weight": 100 }],
                    "autoDeploymentMode": "LatestRevision",
                })
            },
            accepted_off_home: true,
            served_when_accepted: |plain, _pinned| plain.to_string(),
        },
        Row {
            case: "no switch, so the pinned weights the request names are the routing",
            newest_is_pinned: false,
            created_mode: "Disabled",
            patch: |_plain, pinned| {
                json!({ "revisionWeights": [{ "revisionId": pinned, "weight": 100 }] })
            },
            accepted_off_home: false,
            served_when_accepted: |_plain, pinned| pinned.to_string(),
        },
        Row {
            // Being IN the mode is not the switch: the endpoint keeps the weights an
            // update gives it until a newer revision becomes the one the mode follows, so
            // the named weights are the routing here too.
            case: "the endpoint is in the mode already, so the pinned weights stand",
            newest_is_pinned: false,
            created_mode: "LatestRevision",
            patch: |_plain, pinned| {
                json!({ "revisionWeights": [{ "revisionId": pinned, "weight": 100 }] })
            },
            accepted_off_home: false,
            served_when_accepted: |_plain, pinned| pinned.to_string(),
        },
        Row {
            case: "the mode is named but turned on by nothing, so the pinned weights stand",
            newest_is_pinned: false,
            created_mode: "Disabled",
            patch: |_plain, pinned| {
                json!({
                    "revisionWeights": [{ "revisionId": pinned, "weight": 100 }],
                    "autoDeploymentMode": "Disabled",
                })
            },
            accepted_off_home: false,
            served_when_accepted: |_plain, pinned| pinned.to_string(),
        },
        Row {
            case: "the switch, with weights naming the revision every type serves",
            newest_is_pinned: false,
            created_mode: "Disabled",
            patch: |plain, _pinned| {
                json!({
                    "revisionWeights": [{ "revisionId": plain, "weight": 100 }],
                    "autoDeploymentMode": "LatestRevision",
                })
            },
            accepted_off_home: true,
            served_when_accepted: |plain, _pinned| plain.to_string(),
        },
        Row {
            case: "the switch alone, onto a newest revision every type serves",
            newest_is_pinned: false,
            created_mode: "Disabled",
            patch: |_plain, _pinned| json!({ "autoDeploymentMode": "LatestRevision" }),
            accepted_off_home: true,
            served_when_accepted: |plain, _pinned| plain.to_string(),
        },
        Row {
            // The converse: here the MODE picks the pinned revision, so the switch is the
            // write that would leave the endpoint serving it.
            case: "the switch alone, onto a pinned newest revision",
            newest_is_pinned: true,
            created_mode: "Disabled",
            patch: |_plain, _pinned| json!({ "autoDeploymentMode": "LatestRevision" }),
            accepted_off_home: false,
            served_when_accepted: |_plain, pinned| pinned.to_string(),
        },
        Row {
            case: "the switch onto a pinned newest revision, with weights every type serves",
            newest_is_pinned: true,
            created_mode: "Disabled",
            patch: |plain, _pinned| {
                json!({
                    "revisionWeights": [{ "revisionId": plain, "weight": 100 }],
                    "autoDeploymentMode": "LatestRevision",
                })
            },
            accepted_off_home: false,
            served_when_accepted: |_plain, pinned| pinned.to_string(),
        },
    ]
}

/// Every value of the modelled `EndpointType` (source: `smithy_query(query="shape",
/// shape="EndpointType")`), with the `regions` its own type's rule requires — a Region
/// other than the home Region.
const ENDPOINT_TYPES: [(&str, Option<&[&str]>); 3] = [
    ("HomeRegion", None),
    ("MultiRegion", Some(&["eu-west-1"])),
    ("PerRegion", Some(&["eu-west-1", "ap-south-1"])),
];

/// The `autoDeploymentMode` an endpoint reports after `patch` was applied to an endpoint
/// created in `created_mode`: the mode the request names, or the stored one where it names
/// none ("Omit this field to keep the current auto-deployment mode").
fn mode_after(patch: &Value, created_mode: &str) -> String {
    patch
        .get("autoDeploymentMode")
        .and_then(Value::as_str)
        .unwrap_or(created_mode)
        .to_string()
}

#[tokio::test]
async fn an_update_judges_the_connector_rule_on_the_routing_the_write_leaves_in_place() {
    let emulator = Emulator::new();
    let table = rows();
    // Every function is staged first and waited for afterwards, so the suite waits once
    // for the builds rather than once per row.
    let mut subjects = Vec::with_capacity(table.len());
    for (index, row) in table.iter().enumerate() {
        subjects.push(stage(&emulator, &format!("ucr-{index}"), row.newest_is_pinned).await);
    }
    for subject in &subjects {
        settle(&emulator, subject).await;
    }

    for (row, subject) in table.iter().zip(&subjects) {
        for (type_index, (endpoint_type, regions)) in ENDPOINT_TYPES.iter().enumerate() {
            let case = format!("{} on a {endpoint_type} endpoint", row.case);
            let endpoint_name = format!("ep-{type_index}");
            // The endpoint every row starts from serves the revision EVERY type can
            // serve, so the baseline is a routing no row's refusal is about.
            let mut body = connector_endpoint_body(&endpoint_name, endpoint_type, *regions);
            body["autoDeploymentMode"] = json!(row.created_mode);
            body["revisionWeights"] = json!([{ "revisionId": subject.plain, "weight": 100 }]);
            let created = create_endpoint(&emulator, &subject.name, body).await;
            assert_eq!(
                created.status, 202,
                "case {case:?}: the baseline endpoint must be created, got {} with {:?}",
                created.status, created.body
            );
            assert_eq!(
                served_revision_ids(&created.body),
                vec![subject.plain.clone()],
                "case {case:?}: the baseline endpoint serves the revision every type can, \
                 got {:?}",
                created.body
            );

            let patch = (row.patch)(&subject.plain, &subject.pinned);
            let expected_mode = mode_after(&patch, row.created_mode);
            let accepted = *endpoint_type == "HomeRegion" || row.accepted_off_home;
            let reply = update_endpoint(&emulator, &subject.name, &endpoint_name, patch).await;
            if !accepted {
                assert_eq!(
                    reply.status, 400,
                    "case {case:?}: expected 400, got {} with {:?}",
                    reply.status, reply.body
                );
                assert_eq!(
                    reply.error(),
                    "ValidationException",
                    "case {case:?}: expected ValidationException, got {:?}",
                    reply.body
                );
                assert_eq!(
                    reply.string("message"),
                    Some(connector_refusal(endpoint_type, &subject.connector)),
                    "case {case:?}: the refusal states the rule, got {:?}",
                    reply.body
                );
                let fetched = get_endpoint(&emulator, &subject.name, &endpoint_name).await;
                assert_eq!(
                    served_revision_ids(&fetched.body),
                    vec![subject.plain.clone()],
                    "case {case:?}: a refused update leaves the routing alone, got {:?}",
                    fetched.body
                );
                assert_eq!(
                    fetched.string("autoDeploymentMode"),
                    Some(row.created_mode.to_string()),
                    "case {case:?}: a refused update leaves the mode alone, got {:?}",
                    fetched.body
                );
                continue;
            }
            assert_eq!(
                reply.status, 202,
                "case {case:?}: expected 202, got {} with {:?}",
                reply.status, reply.body
            );
            let expected = vec![(row.served_when_accepted)(&subject.plain, &subject.pinned)];
            assert_eq!(
                served_revision_ids(&reply.body),
                expected,
                "case {case:?}: expected the update to report {expected:?}, got {:?}",
                reply.body
            );
            assert_eq!(
                reply.string("autoDeploymentMode"),
                Some(expected_mode.clone()),
                "case {case:?}: expected the mode {expected_mode:?}, got {:?}",
                reply.body
            );
            // The read-back, which is what the update's own answer is held to.
            let fetched = get_endpoint(&emulator, &subject.name, &endpoint_name).await;
            assert_eq!(
                served_revision_ids(&fetched.body),
                expected,
                "case {case:?}: the stored endpoint serves {expected:?}, got {:?}",
                fetched.body
            );
            assert_eq!(
                fetched.string("autoDeploymentMode"),
                Some(expected_mode.clone()),
                "case {case:?}: the stored endpoint reports the mode {expected_mode:?}, \
                 got {:?}",
                fetched.body
            );
        }
    }
}
