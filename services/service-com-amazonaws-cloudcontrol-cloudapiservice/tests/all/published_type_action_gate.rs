// SPDX-License-Identifier: CC0-1.0

//! A resource type the registry PUBLISHES whose provider answers only some of the five
//! events.
//!
//! The rule every case here holds the service to: **the CloudFormation registry holds a
//! record for every resource type Amazon Web Services publishes, so an operation naming one
//! is never refused as a type that cannot be found; whether that operation is served is
//! decided from the `handlers` block the type's provider declares — the one record the
//! registry reports that block from — so an action whose handler the block omits is refused
//! with the modelled `UnsupportedActionException`, naming the type the request carried and
//! the action the operation performs, while every action whose handler the block DOES declare
//! is served.**
//!
//! "This type cannot be listed" and "this type does not exist" are different facts about a
//! call: the second tells a caller its type name is wrong, when the resource is in fact
//! reachable through the actions the type's provider does answer for — which the round trip
//! below carries out, creating and reading a resource of a type whose listing stays refused.
//!
//! The table spans the AWS Elemental MediaTailor family, whose handler blocks are the
//! workspace's one record of them (`service_common::cfn_provisioning`, the catalogue the
//! registry reports a type's `handlers` from, so this suite cannot target a type the registry
//! publishes differently): five types whose provider answers every event, and the channel
//! POLICY, which is the access policy OF ONE CHANNEL and which the owning service publishes
//! no listing operation for at all — `PutChannelPolicy`, `GetChannelPolicy` and
//! `DeleteChannelPolicy`, and nothing that enumerates them — so its provider declares no
//! `list` handler. The rows therefore differ along which handler is the missing one, and each
//! is asked for all five actions.
//!
//! The sibling suite `unsupported_actions` states the action gate itself; this one is about a
//! published type reaching that gate at all rather than being reported absent.

use serde_json::{json, Value};

use super::emulator::{code, element, Emulator};
use super::unsupported_actions::{answer_for, assert_unsupported};

/// The modelled refusal of a type the registry holds no record for — the answer none of the
/// rows below may get, because the registry publishes every one of them.
const TYPE_NOT_FOUND: &str = "TypeNotFoundException";

/// One row: a published resource type and the handlers its provider declares, in the order a
/// provider definition schema lists them.
///
/// Source for each row: the `handlers` block of that type's resource provider definition
/// schema, as CloudFormation publishes it (`DescribeType`), which for this family follows the
/// owning service's own API — a type whose resources that service enumerates declares a
/// `list` handler, and the channel policy, which it publishes no listing operation for, does
/// not.
const PUBLISHED_FAMILY: &[(&str, &[&str])] = &[
    (
        "AWS::MediaTailor::Channel",
        &["create", "read", "update", "delete", "list"],
    ),
    (
        "AWS::MediaTailor::ChannelPolicy",
        &["create", "read", "update", "delete"],
    ),
    (
        "AWS::MediaTailor::LiveSource",
        &["create", "read", "update", "delete", "list"],
    ),
    (
        "AWS::MediaTailor::PlaybackConfiguration",
        &["create", "read", "update", "delete", "list"],
    ),
    (
        "AWS::MediaTailor::SourceLocation",
        &["create", "read", "update", "delete", "list"],
    ),
    (
        "AWS::MediaTailor::VodSource",
        &["create", "read", "update", "delete", "list"],
    ),
];

/// The handler each action of this service calls, with the action word the refusal names it
/// by.
const ACTIONS: &[(&str, &str)] = &[
    ("create", "CREATE"),
    ("read", "READ"),
    ("update", "UPDATE"),
    ("delete", "DELETE"),
    ("list", "LIST"),
];

#[tokio::test]
async fn a_published_type_is_gated_on_its_handlers_rather_than_reported_absent() {
    let emulator = Emulator::new();

    for (type_name, handlers) in PUBLISHED_FAMILY {
        for (handler, action) in ACTIONS {
            let case = format!("{type_name} ({action})");
            let (status, body) = answer_for(&emulator, type_name, action).await;
            assert!(
                !code(&body).contains(TYPE_NOT_FOUND),
                "case {case:?}: the registry publishes this type, so no operation may report \
                 it absent, got {body:?}"
            );
            if handlers.contains(handler) {
                assert!(
                    !code(&body).contains("UnsupportedActionException"),
                    "case {case:?}: the type declares the {handler} handler, so the action \
                     must not be refused as unsupported, got {body:?}"
                );
            } else {
                assert_unsupported(status, &body, type_name, action, &case);
            }
        }
    }
}

#[tokio::test]
async fn an_unlistable_type_is_created_and_read_while_its_listing_stays_refused() {
    let emulator = Emulator::with_cloudformation();
    let type_name = "AWS::MediaTailor::ChannelPolicy";
    // The policy of ONE channel, so the channel is what identifies it: the desired state
    // carries the channel's name and the policy document written on it.
    let channel = "sim2real-probe-cc-channel";
    let desired = json!({
        "ChannelName": channel,
        "Policy": "{\"Version\":\"2012-10-17\",\"Statement\":[]}",
    });

    let identifier = emulator.provision(type_name, &desired).await;
    assert_eq!(
        identifier, channel,
        "case \"a created channel policy\": expected the channel to identify its policy, got \
         {identifier:?}"
    );
    let stored = emulator.properties(type_name, &identifier).await;
    assert_eq!(
        stored, desired,
        "case \"a created channel policy\": expected the resource to read back, got {stored:?}"
    );

    // The resource exists and is readable, and the listing of its type is STILL refused as an
    // action the type does not support: the refusal is decided from the type's handler block,
    // not from what the store holds.
    let (status, body) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(type_name, None, None, None),
        )
        .await;
    assert_unsupported(
        status,
        &body,
        type_name,
        "LIST",
        "a listing of a type whose resource exists",
    );

    // And the registry reports the very handler block that refusal was decided from, so a
    // client reading the type's schema and this service cannot disagree about which events the
    // type's provider answers.
    let described = emulator
        .cfn_ok(
            "DescribeType",
            &[("Type", "RESOURCE"), ("TypeName", type_name)],
        )
        .await;
    let schema = element(&described, "Schema");
    let schema: Value = serde_json::from_str(&schema).unwrap_or_else(|error| {
        panic!("case \"the registry record\": expected a JSON schema, got {schema:?} ({error})")
    });
    let mut declared: Vec<String> = schema["handlers"]
        .as_object()
        .map(|handlers| handlers.keys().cloned().collect())
        .unwrap_or_default();
    declared.sort();
    assert_eq!(
        declared,
        vec!["create", "delete", "read", "update"],
        "case \"the registry record\": expected the schema to declare every handler but \
         `list`, got {declared:?} from {schema:?}"
    );
}
