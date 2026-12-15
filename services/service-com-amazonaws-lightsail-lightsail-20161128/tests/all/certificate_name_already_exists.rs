// SPDX-License-Identifier: CC0-1.0

//! How Lightsail refuses a CERTIFICATE request under a name this account already
//! holds, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than bypassed.
//!
//! The rule under test: which words and which refusal CLASS Lightsail answers a
//! name this account already holds with follow the KIND of resource the call would
//! mint, and the certificate kind is refused HTTP 400 `InvalidInputException` whose
//! body `code` is the exception's own name, carrying `The resource <certificateName>
//! already exist` — fixed text around the name the request carried, copied verbatim
//! and unquoted, with the singular "exist" the service writes. The creates of the
//! other kinds keep the sentence and the class they share
//! (`name_already_in_use_wording.rs`, `name_collision_refusal_class.rs`), which one
//! case below contrasts against so the rule is about the kind rather than about the
//! condition alone.
//!
//! So the cases are a TABLE over what the rule generalises over — the NAME, which is
//! its only variable part: names of different lengths and shapes, each created and
//! then asked for again. Each refusal is also asserted to change nothing (the domain
//! the first call stored is still the one a reader reports) and to be repairable: the
//! same request is served once the held certificate is deleted.

use serde_json::{json, Value};

use crate::instance_lifecycle::{error_code, Emulator};

/// The wire error (awsJson `__type`) this refusal is answered in: the one
/// client-input error `CreateCertificate` models
/// (`smithy_query(query="operation",operation="CreateCertificate")`).
const INVALID_INPUT: &str = "InvalidInputException";

/// The body `code` — the CLASS a Lightsail client branches on — this refusal
/// carries: the exception's own name.
///
/// SOURCE: the recorded refusal of a second `CreateCertificate` of a name the
/// account already held, which reports `InvalidInputException` in `code` rather than
/// the `NameExists` class the other creates of this service report.
const INVALID_INPUT_CLASS: &str = "InvalidInputException";

/// How Lightsail words that refusal: fixed text around the name the request
/// carried.
///
/// SOURCE: the same recorded refusal — "The resource " and " already exist", the
/// singular "exist" included. Nothing in it is per-run: the only variable part is
/// the `certificateName` the request asked for.
fn already_exists(name: &str) -> String {
    format!("The resource {name} already exist")
}

/// The `message` of a failure body.
fn message(body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or("<no message>")
        .to_string()
}

/// One row: the name a certificate is created under, the domain the served create
/// asks for, and the DIFFERENT domain the second, refused request asks for — so a
/// refusal that silently replaced the record would be visible as a changed domain.
struct Row {
    case: &'static str,
    name: &'static str,
    domain: &'static str,
    other_domain: &'static str,
}

/// The table: one row per shape of name this service admits for a certificate (the
/// modelled `CertificateName` carries no pattern, so what varies is length and the
/// characters a name is written with).
const ROWS: &[Row] = &[
    Row {
        case: "a one-word name",
        name: "cert",
        domain: "cert.example",
        other_domain: "alt.cert.example",
    },
    Row {
        case: "a hyphenated name",
        name: "held-certificate-name",
        domain: "held-certificate.example",
        other_domain: "alt.held-certificate.example",
    },
    Row {
        case: "a name carrying digits",
        name: "cert-2026-11",
        domain: "numbered.example",
        other_domain: "alt.numbered.example",
    },
    Row {
        case: "a name carrying an underscore",
        name: "held_certificate_2",
        domain: "underscored.example",
        other_domain: "alt.underscored.example",
    },
    Row {
        case: "a long name",
        name: "a-certificate-name-long-enough-to-span-sixty-four-characters-abc",
        domain: "long.example",
        other_domain: "alt.long.example",
    },
    Row {
        case: "a name another held name is a prefix of",
        name: "cert-prefixed",
        domain: "prefixed.example",
        other_domain: "alt.prefixed.example",
    },
];

/// The domain the certificate `name` reports, as `GetCertificates` reports it.
async fn reported_domain(emulator: &Emulator, case: &str, name: &str) -> String {
    let body = emulator
        .ok(
            "GetCertificates",
            json!({"certificateName": name, "includeCertificateDetails": true}),
        )
        .await;
    let certificates = body["certificates"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        certificates.len(),
        1,
        "case {case}: expected exactly the one held certificate {name}, got {body:?}"
    );
    certificates[0]["certificateDetail"]["domainName"]
        .as_str()
        .unwrap_or("<no domain>")
        .to_string()
}

/// RULE: whatever the name, a certificate request under a name this account already
/// holds is refused 400 `InvalidInputException`, with the exception's own name as
/// the body's class and the certificate family's sentence naming the requested name,
/// and the held record is untouched.
#[tokio::test]
async fn a_held_certificate_name_is_refused_with_the_certificate_sentence() {
    let emulator = Emulator::new();
    for row in ROWS {
        let case = row.case;
        emulator
            .ok(
                "CreateCertificate",
                json!({"certificateName": row.name, "domainName": row.domain}),
            )
            .await;

        let (status, refused) = emulator
            .call(
                "CreateCertificate",
                json!({"certificateName": row.name, "domainName": row.other_domain}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for a name the account holds, got {status} \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            INVALID_INPUT,
            "case {case}: expected the wire error {INVALID_INPUT}, got {refused:?}"
        );
        assert_eq!(
            refused["code"].as_str(),
            Some(INVALID_INPUT_CLASS),
            "case {case}: expected the body class {INVALID_INPUT_CLASS}, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            already_exists(row.name),
            "case {case}: expected the certificate family's already-exists sentence, got \
             {refused:?}"
        );

        // The refused request changed nothing: the domain the FIRST call stored is
        // still the one a reader reports, not the one the refused request asked for.
        let domain = reported_domain(&emulator, case, row.name).await;
        assert_eq!(
            domain, row.domain,
            "case {case}: expected the held certificate's own domain, got {domain:?}"
        );
    }
}

/// RULE (the repair the class names): the held name is the only thing wrong with
/// the request, so the identical request is served once the certificate holding
/// that name is deleted.
#[tokio::test]
async fn the_same_request_is_served_once_the_held_name_is_free() {
    let emulator = Emulator::new();
    let name = "released-certificate";
    emulator
        .ok(
            "CreateCertificate",
            json!({"certificateName": name, "domainName": "released.example"}),
        )
        .await;

    let (status, refused) = emulator
        .call(
            "CreateCertificate",
            json!({"certificateName": name, "domainName": "second.released.example"}),
        )
        .await;
    assert_eq!(
        (status, message(&refused)),
        (400, already_exists(name)),
        "case \"a held name\": expected the already-exists refusal, got {status} {refused:?}"
    );

    emulator
        .ok("DeleteCertificate", json!({"certificateName": name}))
        .await;
    emulator
        .ok(
            "CreateCertificate",
            json!({"certificateName": name, "domainName": "second.released.example"}),
        )
        .await;
    let domain = reported_domain(&emulator, "a name created again", name).await;
    assert_eq!(
        domain, "second.released.example",
        "case \"a name created again\": expected the second request's own domain, got {domain:?}"
    );
}

/// RULE (the other half): the wording and the class follow the KIND of resource the
/// call would mint, so a create of another kind refused for the very same condition
/// keeps the sentence and the class those creates share.
#[tokio::test]
async fn another_kind_of_resource_keeps_the_sentence_its_own_creates_share() {
    let emulator = Emulator::new();
    let name = "contrasted-static-ip";
    emulator
        .ok("AllocateStaticIp", json!({"staticIpName": name}))
        .await;

    let (status, refused) = emulator
        .call("AllocateStaticIp", json!({"staticIpName": name}))
        .await;
    assert_eq!(
        status, 400,
        "case \"a held static IP name\": expected HTTP 400, got {status} {refused:?}"
    );
    assert_eq!(
        (
            message(&refused),
            refused["code"].as_str().unwrap_or_default().to_string()
        ),
        (
            format!("Some names are already in use: {name}"),
            "NameExists".to_string()
        ),
        "case \"a held static IP name\": expected the sentence and class the other creates \
         share, got {refused:?}"
    );
}
