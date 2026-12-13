// SPDX-License-Identifier: CC0-1.0

//! The ALLOWED-HOST list a Voice Connector's termination settings carry, end to end over the
//! wire.
//!
//! One rule, pinned over a SET of inputs rather than one recorded request: every entry of
//! `CidrAllowedList` is an address RANGE in CIDR notation ("The IP addresses allowed to make
//! calls, in CIDR format", `smithy_query(query="shape", shape="Termination")`), so a write
//! carrying an entry that names no range is refused `BadRequestException` (HTTP 400) with the
//! sentence naming that entry, and the connector's stored configuration is left exactly as it
//! was; a write whose every entry is a range is stored and read back.
//!
//! The rows differ along what the rule generalises over: HOW an entry fails to be a range (an
//! IPv4 octet above its width, a prefix length past the address family's width, no prefix at
//! all, an empty prefix, text that is no address, an empty entry), WHERE the offending entry
//! sits in the list (alone, first, last, among several), and — on the accepting side — the
//! address family, the prefix length (both ends of the IPv4 and IPv6 ranges) and how many
//! entries the list holds.
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it, so routing,
//! deserialization, the modelled constraints, the handler and the response envelope are all
//! exercised.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::BAD_REQUEST_CODE;
use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The error class a refusal of a rule this OPERATION enforces is answered under
/// (`smithy_query(query="operation", operation="PutVoiceConnectorTermination")` lists
/// `BadRequestException`, `@httpError 400`).
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The allow list every connector below starts out with: one well-formed range, so a refused
/// write has something to leave untouched.
const STORED_BLOCKS: [&str; 1] = ["192.0.2.0/30"];

/// The sentence a write carrying an entry that is no CIDR block is refused with: fixed text
/// followed by that entry, as the request wrote it.
fn invalid_cidr_message(entry: &str) -> String {
    format!("Invalid CIDR address: {entry}")
}

/// Create one Voice Connector and hand back its minted id.
async fn create_connector(router: &MultiServiceRouter, case: &str) -> String {
    let created = call(
        router,
        "POST",
        "/voice-connectors",
        Some(json!({ "Name": "cidr-connector", "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected HTTP 201 from the connector create, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created.json(case)["VoiceConnector"]["VoiceConnectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted VoiceConnectorId"))
        .to_string()
}

/// Write `blocks` as the connector's allowed-host list, with the one calling region every row
/// carries, and hand the answer back unjudged.
async fn put_termination(router: &MultiServiceRouter, id: &str, blocks: &[&str]) -> Reply {
    call(
        router,
        "PUT",
        &format!("/voice-connectors/{id}/termination"),
        Some(json!({
            "Termination": {
                "CallingRegions": ["US"],
                "CidrAllowedList": blocks,
                "CpsLimit": 1,
                "Disabled": true,
            }
        })),
    )
    .await
}

/// The termination configuration the service reports for `id`.
async fn fetch_termination(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let reply = call(
        router,
        "GET",
        &format!("/voice-connectors/{id}/termination"),
        None,
    )
    .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected the settings to still be readable, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json(case)["Termination"].clone()
}

/// Seed a connector whose termination settings hold [`STORED_BLOCKS`], and hand back its id
/// together with the configuration a later read must still report.
async fn connector_with_stored_blocks(router: &MultiServiceRouter, case: &str) -> (String, Value) {
    let id = create_connector(router, case).await;
    let written = put_termination(router, &id, &STORED_BLOCKS).await;
    assert_eq!(
        written.status,
        200,
        "case {case:?}: expected HTTP 200 seeding the allow list, got {} with body {:?}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );
    let stored = fetch_termination(router, case, &id).await;
    (id, stored)
}

/// Every allow list a row refuses, as `(label, list, the entry the refusal must name)`.
///
/// The offending entries are the ways an entry fails to be one address range; each list places
/// one of them alone, first, last or among several, and the entry the sentence names is the
/// FIRST one the list holds that is not a range.
fn refused_rows() -> Vec<(String, Vec<&'static str>, &'static str)> {
    let malformed: [(&str, &str); 6] = [
        ("an IPv4 octet above its width", "192.0.2.300/32"),
        ("a prefix length past the IPv4 width", "192.0.2.0/33"),
        ("a prefix length past the IPv6 width", "2001:db8::/129"),
        ("an address with no prefix at all", "203.0.113.7"),
        ("text that is no address", "not-an-address/24"),
        ("an empty entry", ""),
    ];
    let mut rows = Vec::new();
    for (why, entry) in malformed {
        rows.push((format!("{why}, alone in the list"), vec![entry], entry));
        rows.push((
            format!("{why}, after a range that is well formed"),
            vec!["198.51.100.0/24", entry],
            entry,
        ));
        rows.push((
            format!("{why}, before a range that is well formed"),
            vec![entry, "198.51.100.0/24"],
            entry,
        ));
    }
    // Two offending entries: the sentence names the FIRST of them, whatever follows.
    rows.push((
        "two entries that are no range".to_string(),
        vec!["10.0.0.0/8", "192.0.2.300/32", "not-an-address/24"],
        "192.0.2.300/32",
    ));
    rows
}

/// Every allow list a row accepts: both address families, the ends of each family's prefix
/// range, a single host, and lists of one and of several entries.
fn accepted_rows() -> Vec<(String, Vec<&'static str>)> {
    vec![
        ("no entry at all".to_string(), vec![]),
        ("one IPv4 range".to_string(), vec!["192.0.2.0/24"]),
        (
            "the whole IPv4 space, the shortest prefix".to_string(),
            vec!["0.0.0.0/0"],
        ),
        (
            "a single IPv4 host, the longest prefix".to_string(),
            vec!["198.51.100.7/32"],
        ),
        ("one IPv6 range".to_string(), vec!["2001:db8::/32"]),
        (
            "a single IPv6 host, the longest prefix".to_string(),
            vec!["2001:db8::1/128"],
        ),
        (
            "several ranges of both families".to_string(),
            vec!["10.24.34.0/23", "2001:db8:abcd::/48", "203.0.113.0/27"],
        ),
    ]
}

/// RULE (the refusal half): a write whose allowed-host list holds an entry that is no CIDR
/// block is refused 400 with the sentence naming that entry, and the connector's stored
/// configuration is untouched.
#[tokio::test]
async fn a_malformed_allowed_host_entry_is_refused_and_writes_nothing() {
    let router = emulator();
    let (id, stored) = connector_with_stored_blocks(&router, "the connector every row writes").await;

    for (case, blocks, named) in refused_rows() {
        let reply = put_termination(&router, &id, &blocks).await;
        assert_eq!(
            reply.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.error_code(&case),
            BAD_REQUEST_CLASS,
            "case {case:?}: expected the {BAD_REQUEST_CLASS} class, got {}",
            reply.error_code(&case)
        );
        let body = reply.json(&case);
        assert_eq!(
            body["Code"],
            json!(BAD_REQUEST_CODE),
            "case {case:?}: expected the {BAD_REQUEST_CODE} code, got {body}"
        );
        assert_eq!(
            body["Message"],
            json!(invalid_cidr_message(named)),
            "case {case:?}: expected {:?}, got {body}",
            invalid_cidr_message(named)
        );
        assert_eq!(
            fetch_termination(&router, &case, &id).await,
            stored,
            "case {case:?}: the refused write changed the stored configuration"
        );
    }
}

/// RULE (the accepting half): a list whose every entry is an address range is stored whole and
/// reported back by a read, so the check refuses what is no range and nothing else.
#[tokio::test]
async fn every_well_formed_allowed_host_list_is_stored_and_read_back() {
    let router = emulator();

    for (case, blocks) in accepted_rows() {
        let id = create_connector(&router, &case).await;
        let written = put_termination(&router, &id, &blocks).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        assert_eq!(
            written.json(&case)["Termination"]["CidrAllowedList"],
            json!(blocks),
            "case {case:?}: expected the list the request named, got {}",
            written.json(&case)["Termination"]
        );
        assert_eq!(
            fetch_termination(&router, &case, &id).await["CidrAllowedList"],
            json!(blocks),
            "case {case:?}: the read-back does not report the list the write stored"
        );
    }
}
