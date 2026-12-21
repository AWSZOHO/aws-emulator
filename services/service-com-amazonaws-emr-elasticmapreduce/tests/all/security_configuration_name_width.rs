// SPDX-License-Identifier: CC0-1.0

//! The `Name` the security-configuration plane accepts, and how a refusal echoes one, end to
//! end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the same
//! bytes an SDK client sends. A configuration is only ever read back through the service's own
//! operations.
//!
//! THE RULES these tables assert:
//!
//! 1. the plane accepts a `Name` of at most
//!    [`LONGEST_SECURITY_CONFIGURATION_NAME`] characters — narrower than the `len 0..10280`
//!    the member's target declares — and refuses every wider one with HTTP 400, Amazon EMR's
//!    own client error and the counted constraint envelope naming the member and echoing the
//!    value, on the create that would store it as on the read and the delete that would
//!    resolve it, so no name past that width is ever stored, read or reported absent;
//! 2. a sentence of this plane that ECHOES a name renders every control character as its
//!    escape sequence rather than as the raw byte, so the payload carries no raw control
//!    character and the name as displayed still says which bytes were sent.

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::LONGEST_SECURITY_CONFIGURATION_NAME;

use crate::job_flow_lifecycle::{assert_refused, at, Emr};
use crate::refusal_messages::message;

/// Amazon EMR's own modelled client-input error, which every operation of this plane declares.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The smallest document the create accepts, so every case below is about the NAME.
const DOCUMENT: &str = r#"{"EncryptionConfiguration":{}}"#;

/// The three operations that address a configuration by name, with a body naming `name`.
fn plane_requests(name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "CreateSecurityConfiguration",
            json!({ "Name": name, "SecurityConfiguration": DOCUMENT }),
        ),
        ("DescribeSecurityConfiguration", json!({ "Name": name })),
        ("DeleteSecurityConfiguration", json!({ "Name": name })),
    ]
}

/// The whole sentence a refusal of a name past the accepted width states.
fn width_envelope(name: &str) -> String {
    format!(
        "1 validation error detected: Value '{name}' at 'name' failed to satisfy constraint: \
         Member must have length less than or equal to {LONGEST_SECURITY_CONFIGURATION_NAME}"
    )
}

/// Every name this account holds a configuration under, read back through the listing.
async fn stored_names(emr: &Emr) -> Vec<String> {
    let payload = emr.ok("ListSecurityConfigurations", json!({})).await;
    at(&payload, &["SecurityConfigurations"])
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("Name").and_then(Value::as_str).map(String::from))
        .collect()
}

/// RULE 1: a name wider than the width the plane accepts is refused on every operation of the
/// plane, in one sentence, and nothing is stored under it.
///
/// The rows span what the rule generalises over: one character past the width, far past it,
/// and the two widths a wrong reading would use instead — the width counted in bytes rather
/// than characters, and the `len 0..10280` the member's target declares.
#[tokio::test]
async fn a_name_past_the_accepted_width_is_refused_on_every_operation_of_the_plane() {
    let emr = Emr::new();
    // A configuration the account DOES hold throughout, so every refusal below is about the
    // name sent rather than a blanket refusal of the plane.
    emr.ok(
        "CreateSecurityConfiguration",
        json!({ "Name": "held", "SecurityConfiguration": DOCUMENT }),
    )
    .await;

    let past_width = "n".repeat(LONGEST_SECURITY_CONFIGURATION_NAME + 1);
    let far_past = "n".repeat(4_096);
    let modelled_bound = "n".repeat(10_280);
    // 256 three-byte characters: 768 bytes, so a width counted in bytes would refuse it.
    let wide_in_bytes = "\u{4e2d}".repeat(LONGEST_SECURITY_CONFIGURATION_NAME + 1);
    let rows: Vec<(&str, String)> = vec![
        ("one character past the accepted width", past_width),
        ("far past the accepted width", far_past),
        ("at the bound the member's target declares", modelled_bound),
        ("past the width in characters, not bytes", wide_in_bytes),
    ];

    for (case, name) in &rows {
        for (operation, body) in plane_requests(name) {
            let case = format!("{case}, on {operation}");
            let (status, payload) = emr.call(operation, body).await;
            assert_refused(&case, status, &payload, INVALID_REQUEST_EXCEPTION);
            assert_eq!(
                message(&case, &payload),
                width_envelope(name),
                "case {case:?}: unexpected message in {payload}"
            );
            assert!(
                payload.get("ErrorCode").is_none(),
                "case {case:?}: a refused argument carries no ErrorCode, got {payload}"
            );
        }
    }

    // Every refused create stored nothing, and the configuration the account did hold is
    // still the only one it holds — so no refused delete removed it either.
    assert_eq!(
        stored_names(&emr).await,
        vec!["held".to_string()],
        "case \"after the refusals\": no name past the accepted width may reach the store"
    );
}

/// THE OTHER HALF of rule 1: every width the plane DOES accept is stored, read back and
/// deleted, so the width the refusal teaches is the width that is enforced.
///
/// The rows span the accepted width, one character below it, a one-character name, the empty
/// string the member's `@length` floor admits, and a name of that width in multi-byte
/// characters.
#[tokio::test]
async fn every_name_the_accepted_width_admits_is_stored_and_read_back() {
    let emr = Emr::new();
    let at_width = "n".repeat(LONGEST_SECURITY_CONFIGURATION_NAME);
    let below_width = "n".repeat(LONGEST_SECURITY_CONFIGURATION_NAME - 1);
    let wide = "\u{4e2d}".repeat(LONGEST_SECURITY_CONFIGURATION_NAME);
    let rows: Vec<(&str, String)> = vec![
        ("at the accepted width", at_width),
        ("one character below it", below_width),
        ("a one-character name", "x".to_string()),
        ("the empty name the floor admits", String::new()),
        ("multi-byte characters at the accepted width", wide),
    ];

    for (case, name) in &rows {
        let created = emr
            .ok(
                "CreateSecurityConfiguration",
                json!({ "Name": name, "SecurityConfiguration": DOCUMENT }),
            )
            .await;
        assert_eq!(
            at(&created, &["Name"]).as_str(),
            Some(name.as_str()),
            "case {case:?}: the create must report the submitted name, got {created}"
        );
        let read = emr
            .ok("DescribeSecurityConfiguration", json!({ "Name": name }))
            .await;
        assert_eq!(
            at(&read, &["SecurityConfiguration"]).as_str(),
            Some(DOCUMENT),
            "case {case:?}: the read must answer the stored document, got {read}"
        );
        emr.ok("DeleteSecurityConfiguration", json!({ "Name": name }))
            .await;
    }

    assert!(
        stored_names(&emr).await.is_empty(),
        "case \"after the deletes\": every accepted name must be deletable"
    );
}

/// RULE 2: the sentence that reports a named configuration as absent renders a control
/// character in the name as its escape sequence, on the read and on the delete alike.
///
/// The rows span the three control characters the member's `@pattern` admits, each alone and
/// inside a name, together, and the characters a rendering must leave alone — a name carrying
/// none, a backslash and a character outside ASCII.
#[tokio::test]
async fn an_echoed_name_renders_a_control_character_as_its_escape_sequence() {
    let emr = Emr::new();
    // (case, the name as sent, the name as the sentence echoes it)
    let rows: [(&str, &str, &str); 9] = [
        ("a name carrying no control character", "never-created", "never-created"),
        ("a tab inside the name", "probe\tname", "probe\\tname"),
        ("a tab alone", "\t", "\\t"),
        ("a tab trailing the name", "probe\t", "probe\\t"),
        ("a carriage return inside the name", "probe\rname", "probe\\rname"),
        ("a line feed inside the name", "probe\nname", "probe\\nname"),
        ("every admitted control character at once", "\t\r\n", "\\t\\r\\n"),
        ("a backslash, which is no control character", "probe\\name", "probe\\name"),
        ("a character outside ASCII", "конфигурация", "конфигурация"),
    ];

    for (case, sent, echoed) in rows {
        for operation in ["DescribeSecurityConfiguration", "DeleteSecurityConfiguration"] {
            let case = format!("{case}, on {operation}");
            let (status, payload) = emr.call(operation, json!({ "Name": sent })).await;
            assert_refused(&case, status, &payload, INVALID_REQUEST_EXCEPTION);
            assert_eq!(
                message(&case, &payload),
                format!("Security configuration with name \"{echoed}\" does not exist."),
                "case {case:?}: unexpected message in {payload}"
            );
            let said = message(&case, &payload);
            assert!(
                !said.chars().any(char::is_control),
                "case {case:?}: no raw control character may reach the payload, got {said:?}"
            );
        }
    }
}

/// The escaping is the SENTENCE's, not the store's: a name carrying a control character is
/// stored and read back byte for byte, and only the refusal that echoes an absent one renders
/// it.
#[tokio::test]
async fn a_control_character_in_a_stored_name_is_kept_as_sent() {
    let emr = Emr::new();
    for name in ["probe\tname", "probe\rname", "probe\nname"] {
        let created = emr
            .ok(
                "CreateSecurityConfiguration",
                json!({ "Name": name, "SecurityConfiguration": DOCUMENT }),
            )
            .await;
        assert_eq!(
            at(&created, &["Name"]).as_str(),
            Some(name),
            "case {name:?}: the create reports the name as sent, got {created}"
        );
        let read = emr
            .ok("DescribeSecurityConfiguration", json!({ "Name": name }))
            .await;
        assert_eq!(
            at(&read, &["Name"]).as_str(),
            Some(name),
            "case {name:?}: the read answers the stored name as sent, got {read}"
        );
    }
}
