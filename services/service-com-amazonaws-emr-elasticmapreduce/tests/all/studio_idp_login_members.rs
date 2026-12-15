// SPDX-License-Identifier: CC0-1.0

//! What an EMR Studio create stores of the members that configure a FEDERATED IAM login,
//! and how the Studio listing refuses a marker it never issued — end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends. A Studio is only ever read back through `DescribeStudio`
//! and `ListStudios`.
//!
//! Three rules, each asserted over a SET of inputs:
//!
//! 1. `IdpRelayStateParameterName` is stored and read back AS SENT: the modelled bound on
//!    that member is one Amazon EMR does not enforce, so a value at the bound and one past
//!    it are both accepted and both read back byte for byte.
//! 2. The identity provider's authentication endpoint and the name it uses for its
//!    RelayState parameter configure ONE login, so an IAM-AuthMode create names both or
//!    neither: one without the other is refused with HTTP 400 `InvalidRequestException` and
//!    the Studio backend's whole sentence for the class, and no Studio is left behind.
//! 3. A `Marker` the Studio listing never issued is judged as REQUEST INPUT, so it is
//!    refused through the request-validation envelope (HTTP 400 `ValidationException`) with
//!    this service's marker sentence and no `ErrorCode` member at all.

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::{
    malformed_marker_message, unpaired_idp_login_members_message, REQUEST_ID_PLACEHOLDER,
};

use crate::input_refusals::error_message;
use crate::job_flow_lifecycle::{assert_refused, at, Emr};
use crate::refusal_messages::{message, studio_request};

/// The identity provider endpoint a federated Studio redirects its users to.
const IDP_AUTH_URL: &str = "https://idp.example.com/app/emr-studio/sso/saml";

/// The modelled bound on `IdpRelayStateParameterName`
/// (`smithy_query(query="operation", operation="CreateStudio")`: the member targets
/// `XmlStringMaxLen256`, `@length {min: 0, max: 256}`), which is the bound these cases are
/// taken at, one past, and far past.
const RELAY_STATE_BOUND: usize = 256;

/// A relay-state parameter name of `characters` characters: a name an IdP could use,
/// padded, so the value differs from every other row's in LENGTH and nothing else.
fn relay_state(characters: usize) -> String {
    let name = "RelayState";
    format!("{name}{}", "a".repeat(characters.saturating_sub(name.len())))
}

/// The Studio ids `ListStudios` reports.
async fn listed_studios(emr: &Emr, case: &str) -> Vec<String> {
    let listed = emr.ok("ListStudios", json!({})).await;
    at(&listed, &["Studios"])
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Studios list, got {listed}"))
        .iter()
        .filter_map(|studio| studio["StudioId"].as_str().map(str::to_string))
        .collect()
}

/// The Studio `studio_id`, as `DescribeStudio` reports it.
async fn described(emr: &Emr, studio_id: &str) -> Value {
    emr.ok("DescribeStudio", json!({ "StudioId": studio_id })).await["Studio"].clone()
}

/// THE RULE: the RelayState parameter name is served as sent, at the modelled bound and past
/// it, and the Studio is created either way.
#[tokio::test]
async fn a_relay_state_parameter_name_is_stored_as_sent_whatever_its_length() {
    let emr = Emr::new();
    // Rows differ in the one thing the rule generalises over: the LENGTH of the value,
    // spanning the published bound, one past it, far past it, and a short name beside them.
    let lengths = [10, RELAY_STATE_BOUND - 1, RELAY_STATE_BOUND, RELAY_STATE_BOUND + 1, 1_024];

    let mut created: Vec<(String, String)> = Vec::new();
    for length in lengths {
        let case = format!("a relay state of {length} characters");
        let sent = relay_state(length);
        let mut body = studio_request(&format!("relay-state-{length}"));
        body["IdpAuthUrl"] = json!(IDP_AUTH_URL);
        body["IdpRelayStateParameterName"] = json!(sent);

        let (status, payload) = emr.call("CreateStudio", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon EMR does not enforce that bound, so the create must be \
             answered, got {status} with {payload}"
        );
        let studio_id = at(&payload, &["StudioId"])
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a StudioId, got {payload}"))
            .to_string();
        crate::job_flow_lifecycle::assert_minted_id(&case, "es-", &studio_id);

        // Read back through the describe: the value as sent, beside the login it configures.
        let studio = described(&emr, &studio_id).await;
        assert_eq!(
            at(&studio, &["IdpRelayStateParameterName"]).as_str(),
            Some(sent.as_str()),
            "case {case:?}: the relay state must read back as sent, got {studio}"
        );
        assert_eq!(
            at(&studio, &["IdpAuthUrl"]).as_str(),
            Some(IDP_AUTH_URL),
            "case {case:?}: the IdP endpoint must read back as sent, got {studio}"
        );
        assert_eq!(
            at(&studio, &["AuthMode"]).as_str(),
            Some("IAM"),
            "case {case:?}: the Studio authenticates the way the create named, got {studio}"
        );
        created.push((case, studio_id));
    }

    // Every Studio the rows created is listed, so none of them was half-written.
    let listed = listed_studios(&emr, "every relay-state Studio").await;
    for (case, studio_id) in &created {
        assert!(
            listed.contains(studio_id),
            "case {case:?}: {studio_id} must be listed, got {listed:?}"
        );
    }
}

/// THE RULE: the two members that configure a federated IAM login are a pair — both or
/// neither — and a create naming one of them alone is refused with nothing stored.
#[tokio::test]
async fn the_idp_login_members_are_named_both_or_neither() {
    let emr = Emr::new();
    // (case, the members the create names beside the rest, whether it is accepted)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("neither member", json!({}), true),
        (
            "both members",
            json!({
                "IdpAuthUrl": IDP_AUTH_URL,
                "IdpRelayStateParameterName": relay_state(10),
            }),
            true,
        ),
        (
            "the relay state alone",
            json!({ "IdpRelayStateParameterName": relay_state(10) }),
            false,
        ),
        (
            "a relay state past the modelled bound, alone",
            json!({ "IdpRelayStateParameterName": relay_state(RELAY_STATE_BOUND + 1) }),
            false,
        ),
        (
            "the endpoint alone",
            json!({ "IdpAuthUrl": IDP_AUTH_URL }),
            false,
        ),
        (
            "the relay state alone, with an endpoint that names nothing",
            json!({ "IdpAuthUrl": "", "IdpRelayStateParameterName": relay_state(10) }),
            false,
        ),
    ];

    for (index, (case, members, accepted)) in rows.into_iter().enumerate() {
        let name = format!("idp-pairing-{index}");
        let mut body = studio_request(&name);
        for (member, value) in members.as_object().expect("an object of members") {
            body[member] = value.clone();
        }
        let (status, payload) = emr.call("CreateStudio", body).await;

        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: a complete login must be accepted, got {status} with {payload}"
            );
            continue;
        }

        assert_refused(case, status, &payload, "InvalidRequestException");
        let said = message(case, &payload);
        let request_id = crate::refusal_messages::wrapped_request_id(case, &said);
        let expected =
            unpaired_idp_login_members_message().replace(REQUEST_ID_PLACEHOLDER, &request_id);
        assert_eq!(
            said, expected,
            "case {case:?}: expected {expected:?}, got {said:?}"
        );

        // Nothing was stored: no Studio of that name is listed.
        let listed = emr.ok("ListStudios", json!({})).await;
        let names: Vec<&str> = at(&listed, &["Studios"])
            .as_array()
            .map(|studios| {
                studios
                    .iter()
                    .filter_map(|studio| studio["Name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !names.contains(&name.as_str()),
            "case {case:?}: a refused create leaves no Studio, got {names:?}"
        );
    }
}

/// THE RULE: a `Marker` the Studio listing never issued is refused as request input — the
/// validation envelope, the marker sentence, and no `ErrorCode` member.
///
/// Rows span the forms a marker arrives in: a well-formed token this listing never issued,
/// an id of another resource, the id of a Studio that was deleted, a Studio-shaped id no
/// Studio carries and the empty string.
#[tokio::test]
async fn an_unissued_marker_is_refused_as_request_input() {
    let emr = Emr::new();
    let studio_id = emr.ok("CreateStudio", studio_request("marker-host")).await["StudioId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let removed = emr.ok("CreateStudio", studio_request("marker-removed")).await["StudioId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emr.ok("DeleteStudio", json!({ "StudioId": &removed })).await;

    // The listing is served for the marker it DID issue: nothing here refuses the surface.
    let listed = emr.ok("ListStudios", json!({})).await;
    assert!(
        at(&listed, &["Studios"])
            .as_array()
            .is_some_and(|studios| !studios.is_empty()),
        "setup: the held Studio must be listed, got {listed}"
    );

    for marker in [
        "c2ltMnJlYWwtc3R1ZGlvLW1hcmtlci1uZXZlcg==".to_string(),
        "es-ZZZZZZZZZZZZZ".to_string(),
        removed.clone(),
        format!("{studio_id}X"),
        "j-ZZZZZZZZZZZZZ".to_string(),
        String::new(),
    ] {
        let case = format!("ListStudios with the marker {marker:?}");
        let (status, payload) = emr
            .call("ListStudios", json!({ "Marker": marker.clone() }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        let code = at(&payload, &["__type"]).as_str().unwrap_or_default();
        assert!(
            code.contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {code:?} in {payload}"
        );
        assert_eq!(
            error_message(&payload),
            malformed_marker_message(&marker),
            "case {case:?}: unexpected refusal sentence in {payload}"
        );
        assert!(
            at(&payload, &["ErrorCode"]).is_null(),
            "case {case:?}: this refusal carries no ErrorCode member, got {payload}"
        );
    }

    // The Studio the account holds is still listed, so every refusal above reported rather
    // than changed anything.
    let after = listed_studios(&emr, "after the refusals").await;
    assert!(
        after.contains(&studio_id),
        "the held Studio must still be listed, got {after:?}"
    );
}
