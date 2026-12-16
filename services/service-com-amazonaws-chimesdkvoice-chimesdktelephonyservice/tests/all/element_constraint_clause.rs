// SPDX-License-Identifier: CC0-1.0

//! The clause a constraint broken by a COLLECTION's ELEMENTS is refused with, end to end over
//! the wire.
//!
//! RULE: a list whose elements break a constraint their shape declares is refused with ONE
//! validation error stated at the LIST MEMBER — the value half is the whole list as the caller
//! submitted it, the member path carries no element position, and the requirement is the
//! element shape's whole declared set nested inside the member's own — however many of its
//! elements broke it, and whichever of the element shape's constraints each broke.
//!
//! The table below spans what the rule generalises over: which list member carries the
//! offending elements (two members of one operation, over two different enumerated types), how
//! many elements are offending (one, two) and where they sit (first, last, alone, both), and
//! how long the list is. A list the element shape DOES admit is not refused at all, which is
//! the rule's other edge.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine
//! and the router dispatching signed restJson1 requests to it, so routing, deserialization, the
//! modelled constraints and the response envelope are all exercised.

use serde_json::{json, Value};

use crate::voice_connector_lifecycle::{call, emulator, Reply, MODELLED_RULE_CLASS};

/// Every value `SessionBorderControllerType` admits, in the order a refusal lists them — the
/// order the layer in front of this service walks its own table of the admissible values, which
/// is neither the order the model declares them in (`RIBBON_SBC`,
/// `ORACLE_ACME_PACKET_SBC`, `AVAYA_SBCE`, `CISCO_UNIFIED_BORDER_ELEMENT`,
/// `AUDIOCODES_MEDIANT_SBC`, per `smithy_query(query="shape",
/// shape="SessionBorderControllerType")`) nor a sorted one.
const SESSION_BORDER_CONTROLLER_TYPES: &str = "ORACLE_ACME_PACKET_SBC, RIBBON_SBC, \
     AUDIOCODES_MEDIANT_SBC, CISCO_UNIFIED_BORDER_ELEMENT, AVAYA_SBCE";

/// Every value `ContactCenterSystemType` admits, in that same listing order. The model declares
/// them `GENESYS_ENGAGE_ON_PREMISES`, `AVAYA_AURA_CALL_CENTER_ELITE`,
/// `AVAYA_AURA_CONTACT_CENTER`, `CISCO_UNIFIED_CONTACT_CENTER_ENTERPRISE`
/// (`smithy_query(query="shape", shape="ContactCenterSystemType")`).
const CONTACT_CENTER_SYSTEM_TYPES: &str = "AVAYA_AURA_CONTACT_CENTER, \
     GENESYS_ENGAGE_ON_PREMISES, CISCO_UNIFIED_CONTACT_CENTER_ENTERPRISE, \
     AVAYA_AURA_CALL_CENTER_ELITE";

/// A value neither enumerated type admits.
const OUTSIDE_THE_SET: &str = "UNLISTED_SBC";

/// The `message` member a validation report travels in.
fn report(reply: &Reply, case: &str) -> String {
    reply.json(case)["message"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a lowercase `message` member, got {}",
                reply.json(case)
            )
        })
        .to_string()
}

/// Create one Voice Connector and hand back its id.
async fn connector(router: &smithy_server_runtime::MultiServiceRouter, name: &str) -> String {
    let created = call(
        router,
        "POST",
        "/voice-connectors",
        Some(json!({ "Name": name, "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "seeding {name:?} failed with {} and body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created.json("seed")["VoiceConnector"]["VoiceConnectorId"]
        .as_str()
        .expect("a minted id")
        .to_string()
}

/// RULE: one offending list is ONE validation error, stated at the member, quoting the whole
/// submitted list and nesting the element shape's whole declared set.
#[tokio::test]
async fn an_element_constraint_is_stated_once_at_the_list_member() {
    let router = emulator();
    let id = connector(&router, "element-clause-probe").await;
    let path = format!("/voice-connectors/{id}/external-systems-configuration");

    // (case, member, submitted list, the value set the clause nests)
    let rows: Vec<(&str, &str, Vec<&str>, &str)> = vec![
        (
            "one offending element after an admitted one",
            "SessionBorderControllerTypes",
            vec!["RIBBON_SBC", OUTSIDE_THE_SET],
            SESSION_BORDER_CONTROLLER_TYPES,
        ),
        (
            "the only element offends",
            "SessionBorderControllerTypes",
            vec![OUTSIDE_THE_SET],
            SESSION_BORDER_CONTROLLER_TYPES,
        ),
        (
            "the first of three elements offends",
            "SessionBorderControllerTypes",
            vec![OUTSIDE_THE_SET, "AVAYA_SBCE", "RIBBON_SBC"],
            SESSION_BORDER_CONTROLLER_TYPES,
        ),
        (
            "two of three elements offend",
            "SessionBorderControllerTypes",
            vec![OUTSIDE_THE_SET, "AVAYA_SBCE", "ANOTHER_UNLISTED_SBC"],
            SESSION_BORDER_CONTROLLER_TYPES,
        ),
        (
            "another list member of the same operation",
            "ContactCenterSystemTypes",
            vec!["AVAYA_AURA_CONTACT_CENTER", "UNLISTED_CONTACT_CENTER"],
            CONTACT_CENTER_SYSTEM_TYPES,
        ),
        (
            "the only element of that member offends",
            "ContactCenterSystemTypes",
            vec!["UNLISTED_CONTACT_CENTER"],
            CONTACT_CENTER_SYSTEM_TYPES,
        ),
    ];

    for (case, member, submitted, value_set) in rows {
        let reply = call(&router, "PUT", &path, Some(json!({ member: submitted }))).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(MODELLED_RULE_CLASS),
            "case {case:?}: expected the error class {MODELLED_RULE_CLASS}, got {:?}",
            reply.error_type
        );
        // The member path the clause names is the member's own, as the validating walk spells
        // it: lowerCamel, with no element position.
        let named = format!(
            "{}{}",
            member[..1].to_lowercase(),
            &member[1..]
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{named}' failed to satisfy \
             constraint: Member must satisfy constraint: [Member must satisfy enum value set: \
             [{value_set}]]",
            submitted.join(", ")
        );
        assert_eq!(
            report(&reply, case),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            report(&reply, case)
        );
    }
}

/// The rule's other edge: a list every element of which the enumerated type admits breaks no
/// element constraint, so no clause is stated about it at all — the request reaches the
/// operation behind the validating walk (which this crate has not implemented yet, and whose
/// own stub issue covers that).
#[tokio::test]
async fn a_list_the_element_shape_admits_is_not_refused() {
    let router = emulator();
    let id = connector(&router, "admitted-elements-probe").await;
    let path = format!("/voice-connectors/{id}/external-systems-configuration");

    let rows: Vec<(&str, Value)> = vec![
        (
            "one admitted session border controller",
            json!({ "SessionBorderControllerTypes": ["RIBBON_SBC"] }),
        ),
        (
            "every value the type admits",
            json!({
                "SessionBorderControllerTypes": [
                    "RIBBON_SBC",
                    "ORACLE_ACME_PACKET_SBC",
                    "AVAYA_SBCE",
                    "CISCO_UNIFIED_BORDER_ELEMENT",
                    "AUDIOCODES_MEDIANT_SBC",
                ],
            }),
        ),
        (
            "an empty list",
            json!({ "SessionBorderControllerTypes": [] }),
        ),
        (
            "both members, each admitted",
            json!({
                "SessionBorderControllerTypes": ["AVAYA_SBCE"],
                "ContactCenterSystemTypes": ["AVAYA_AURA_CONTACT_CENTER"],
            }),
        ),
    ];

    for (case, body) in rows {
        let reply = call(&router, "PUT", &path, Some(body)).await;
        assert_ne!(
            reply.status, 400,
            "case {case:?}: an admitted list was refused: {:?}",
            String::from_utf8_lossy(&reply.body)
        );
    }
}
