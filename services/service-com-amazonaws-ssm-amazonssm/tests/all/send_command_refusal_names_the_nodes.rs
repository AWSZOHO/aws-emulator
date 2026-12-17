// SPDX-License-Identifier: CC0-1.0

//! WHAT a send's `InvalidInstanceId` refusal says about the nodes it names: NOTHING — the
//! sentence is fixed text, so this suite pins what it may not carry as much as what it does.
//!
//! RULE under test: when Run Command refuses a send because nodes it NAMED cannot take the
//! command — "SSM Agent isn't registered with the SSM endpoint … The managed node isn't in a
//! valid state" (`SendCommand`'s `InvalidInstanceId`) — the sentence it carries is FIXED TEXT:
//! "Instances not in a valid state for account", the whole statement, with no variable part at
//! all. Neither the ids the send named nor the account they were resolved in appear in it, so
//! every send refused for this class is worded identically however many nodes it named, whichever
//! of the documented states left them unusable, and in whichever spelling of the named list they
//! arrived.
//!
//! The rows differ along what the rule generalises over: HOW MANY ids the refusal is about (one,
//! two, three), WHY each cannot take the command (no node registered under it, a registered node
//! whose agent has stopped reporting, a node registered in another Region), whether usable nodes
//! were named beside them, WHICH SPELLING of the named list carried them (`InstanceIds`, a target
//! keyed by node id, a target keyed by the EC2 instance resource), and the ORDER the request
//! wrote them in — none of which the sentence may vary along.
//!
//! The sentence this suite compares against is written out here rather than read off the
//! implementation's own constant, so a wrong wording there cannot make this suite pass. The
//! refused ids and the emulator's account id are asserted ABSENT from it, which is what pins the
//! sentence as fixed text rather than as a template that happened to be filled in once.
//!
//! Every case goes through the front door a client uses, over the router this crate's other Run
//! Command suites call through ([`crate::state_manager_associations::service`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
    RESOURCE_TYPE_MANAGED_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{call, error_code, service, OTHER_REGION, REGION};

/// `AWS-UpdateSSMAgent`, every parameter of which declares a default, so a send that supplies
/// none satisfies the document and is decided about its nodes
/// (`state::documents::UPDATE_SSM_AGENT`).
const AGENT: &str = "AWS-UpdateSSMAgent";

/// An online EC2 node running Linux.
const LINUX: &str = "i-0abc1234";

/// An online hybrid node.
const HYBRID: &str = "mi-01234567890123456";

/// A registered node whose agent has stopped reporting, so it cannot take a command.
const OFFLINE: &str = "i-0dead111";

/// Well-formed node ids no node is registered under, ordered so that the order a request writes
/// them in differs from their sorted order.
const UNREGISTERED: &str = "i-0dead999";
const ALSO_UNREGISTERED: &str = "i-0aaa0001";

/// A node registered only in [`OTHER_REGION`].
const OTHER_ONLY: &str = "i-0eeee222";

/// The sentence Run Command words this refusal with, written out here: the whole statement, with
/// nothing of the request or of the caller in it.
const REFUSAL: &str = "Instances not in a valid state for account";

/// The refusal message of a failure body, from either spelling of the member.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or("<no message>")
        .to_string()
}

/// One registered node, inserted the way its own registration would.
fn register(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    id: &str,
    resource_type: &str,
    ping_status: &str,
) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut record = ManagedNodeRecord::registering(id, resource_type, at);
    record.properties.platform_type = Some("Linux".to_string());
    record.properties.ping_status = Some(ping_status.to_string());
    record.properties.computer_name = Some(format!("{id}.compute.internal"));
    record.tags = BTreeMap::new();
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_managed_node(region, record),
        "a seeded node must carry the node id it is stored under"
    );
}

/// A router with the inventory the table sends against: two online nodes spanning node kind, one
/// whose agent has stopped reporting, and one of another Region.
fn sending() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = service();
    register(&engine, REGION, LINUX, RESOURCE_TYPE_EC2_INSTANCE, "Online");
    register(
        &engine,
        REGION,
        HYBRID,
        RESOURCE_TYPE_MANAGED_INSTANCE,
        "Online",
    );
    register(
        &engine,
        REGION,
        OFFLINE,
        RESOURCE_TYPE_EC2_INSTANCE,
        "ConnectionLost",
    );
    register(
        &engine,
        OTHER_REGION,
        OTHER_ONLY,
        RESOURCE_TYPE_EC2_INSTANCE,
        "Online",
    );
    (router, engine)
}

/// RULE: the refusal carries the fixed sentence, and names neither the nodes nor the account.
#[tokio::test]
async fn a_refused_send_carries_the_fixed_sentence_and_names_no_node_or_account() {
    let (router, _engine) = sending();
    let account = ::engine::emulator_account_id();

    // (case, the send, the ids this send named that cannot take the command)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "one id no node is registered under",
            json!({"DocumentName": AGENT, "InstanceIds": [UNREGISTERED]}),
            vec![UNREGISTERED],
        ),
        (
            "one registered node whose agent has stopped reporting",
            json!({"DocumentName": AGENT, "InstanceIds": [OFFLINE]}),
            vec![OFFLINE],
        ),
        (
            "one node registered only in another Region",
            json!({"DocumentName": AGENT, "InstanceIds": [OTHER_ONLY]}),
            vec![OTHER_ONLY],
        ),
        (
            "two unregistered ids, in the order the request wrote them",
            json!({"DocumentName": AGENT, "InstanceIds": [UNREGISTERED, ALSO_UNREGISTERED]}),
            vec![UNREGISTERED, ALSO_UNREGISTERED],
        ),
        (
            "three ids, one per way a node cannot take the command",
            json!({
                "DocumentName": AGENT,
                "InstanceIds": [UNREGISTERED, OFFLINE, OTHER_ONLY],
            }),
            vec![UNREGISTERED, OFFLINE, OTHER_ONLY],
        ),
        (
            "usable nodes named beside the ones that cannot take it",
            json!({
                "DocumentName": AGENT,
                "InstanceIds": [LINUX, OFFLINE, HYBRID, UNREGISTERED],
            }),
            vec![OFFLINE, UNREGISTERED],
        ),
        (
            "a target keyed by node id carrying one unregistered id",
            json!({
                "DocumentName": AGENT,
                "Targets": [{"Key": "InstanceIds", "Values": [UNREGISTERED]}],
            }),
            vec![UNREGISTERED],
        ),
        (
            "a target keyed by node id carrying a usable node beside two that are not",
            json!({
                "DocumentName": AGENT,
                "Targets": [{
                    "Key": "InstanceIds",
                    "Values": [LINUX, UNREGISTERED, ALSO_UNREGISTERED],
                }],
            }),
            vec![UNREGISTERED, ALSO_UNREGISTERED],
        ),
        (
            "a target keyed by the EC2 instance resource",
            json!({
                "DocumentName": AGENT,
                "Targets": [{"Key": "AWS::EC2::Instance", "Values": [OTHER_ONLY]}],
            }),
            vec![OTHER_ONLY],
        ),
    ];

    for (case, body, named) in rows {
        let (status, refused) = call(&router, "SendCommand", &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidInstanceId"),
            "case {case:?}: expected 400 InvalidInstanceId, got {status} with {refused:?}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message, REFUSAL,
            "case {case:?}: expected {REFUSAL:?}, got {message:?}"
        );
        // The sentence is fixed text: whatever the send named, none of it is in the message,
        // and neither is the account the ids were resolved in.
        for id in &named {
            assert!(
                !message.contains(id),
                "case {case:?}: the sentence must not carry the node id {id:?}, got {message:?}"
            );
        }
        assert!(
            !message.contains(account),
            "case {case:?}: the sentence must not carry the account id {account:?}, got \
             {message:?}"
        );
    }
}

/// The other side of the same rule: a send every named node can take is not refused at all, so
/// the sentence above is worded only about nodes that could not take the command.
#[tokio::test]
async fn a_send_every_named_node_can_take_is_not_refused() {
    let (router, _engine) = sending();

    // The rows differ along which usable nodes the send names, in both spellings of that list.
    let rows: Vec<(&str, Value)> = vec![
        (
            "one online EC2 node",
            json!({"DocumentName": AGENT, "InstanceIds": [LINUX]}),
        ),
        (
            "an online EC2 node beside an online hybrid node",
            json!({"DocumentName": AGENT, "InstanceIds": [LINUX, HYBRID]}),
        ),
        (
            "a target keyed by node id carrying only online nodes",
            json!({
                "DocumentName": AGENT,
                "Targets": [{"Key": "InstanceIds", "Values": [HYBRID, LINUX]}],
            }),
        ),
    ];

    for (case, body) in rows {
        let (status, accepted) = call(&router, "SendCommand", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the send to be accepted, got {status} with {accepted:?}"
        );
        assert!(
            accepted["Command"]["CommandId"]
                .as_str()
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: an accepted send mints a command, got {accepted:?}"
        );
    }
}
