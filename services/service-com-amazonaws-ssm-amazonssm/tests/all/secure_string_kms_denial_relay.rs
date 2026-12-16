// SPDX-License-Identifier: CC0-1.0

//! How a `SecureString` call reports an authorization refusal the KEY SERVICE answered.
//!
//! The rule under test: **a refusal Parameter Store relays from the KMS call a `SecureString`
//! needs is reported as KMS's own sentence followed by the service-exception envelope of that
//! inner call — the service that refused, the status and the error code it answered under, the
//! id of that call and the proxy it came through — so a client reads off the message that the
//! KEY SERVICE withheld the operation rather than that Systems Manager withheld the call.**
//!
//! The refusal is also TOTAL: a call that has more than one value to open reports no value at
//! all when any one of their keys withholds the decrypt, and the identical call is served in
//! full once that key is granted.
//!
//! The rows span what the rule generalises over: WHICH call reaches the key — the single read,
//! the batch read, the per-version history, the hierarchy read and the WRITE, which reaches the
//! key for `kms:Encrypt` instead — and WHERE in the answer the withheld value sits (the only
//! value, one member of a batch beside a granted one, an older version beside a granted newer
//! one). Every sentence asserted is asked of the KMS crate rather than written out here, and
//! the envelope is read the way a client parsing the service, the status, the code and the
//! request id back out of the message reads it.
//!
//! KMS, IAM and STS are mounted BESIDE Systems Manager on one engine, so every key, role and
//! session a case uses is one those services' own operations created.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use ::service_com_amazonaws_kms_trentservice::state as kms_state;

use crate::parameter_store::{error_code, error_message};
use crate::secure_string_write_authorization::{assumed_role, call_as, key, Principal, ACCOUNT_KEY};

/// The error code a call is refused with when a key withholds the cryptographic operation,
/// which is also the code KMS itself answered under.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The service name KMS's own error metadata carries, which the relayed envelope names.
const KMS_SERVICE: &str = "AWSKMS";

/// The status a KMS client error is answered with, which the relayed envelope states.
const KMS_STATUS: u16 = 400;

/// The KMS action a read that reports a decrypted `SecureString` performs on the key.
const DECRYPT_ACTION: &str = "kms:Decrypt";

/// The KMS action the write that stores a `SecureString` performs on the key.
const ENCRYPT_ACTION: &str = "kms:Encrypt";

/// The base of every parameter name this suite writes.
const BASE: &str = "/relayed-denial";

/// The parameter sealed under the key the reader IS granted.
const GRANTED: &str = "/relayed-denial/granted";

/// The parameter sealed under the key the reader is NOT granted.
const WITHHELD: &str = "/relayed-denial/withheld";

/// The parameter whose version 1 is sealed under the withheld key and whose version 2 is
/// sealed under the granted one.
const ROTATED: &str = "/relayed-denial/rotated";

/// Assert `message` is `sentence` followed by the envelope of the relayed KMS call that
/// answered it, and report the request id that envelope stated.
///
/// Everything but that id is fixed by the refusal — the service, the status, the error code
/// and the proxy — so the whole prefix and suffix are asserted; the id belongs to the inner
/// call, so it is reported rather than compared with anything.
pub(crate) fn assert_relayed_denial(case: &str, message: &str, sentence: &str) -> String {
    let prefix = format!(
        "{sentence} (Service: {KMS_SERVICE}; Status Code: {KMS_STATUS}; Error Code: \
         {ACCESS_DENIED}; Request ID: "
    );
    let suffix = "; Proxy: null)";
    let request_id = message
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the refusal to read {prefix:?}<request id>{suffix:?}, \
                 got {message:?}"
            )
        });
    assert!(
        !request_id.is_empty() && request_id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
        "case {case:?}: expected a minted request id, got {request_id:?} in {message:?}"
    );
    request_id.to_string()
}

/// A `SecureString` put of `value` under `key_id`, made with the account's own credential.
async fn put_secure(router: &MultiServiceRouter, case: &str, name: &str, key_id: &str) {
    let mut body = json!({
        "Name": name,
        "Type": "SecureString",
        "Value": format!("value-of-{name}"),
        "KeyId": key_id,
    });
    if name == ROTATED {
        body["Overwrite"] = json!(true);
    }
    let (status, response) = call_as(router, ACCOUNT_KEY, "PutParameter", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the put of {name} must succeed, got {status} with {response}"
    );
}

/// The identity policy of a reader granted every read of this service and `kms:Decrypt` on
/// the keys `granted_keys` names — and on no other key.
fn reader_policy(granted_keys: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": "ssm:*", "Resource": "*"},
            {"Effect": "Allow", "Action": DECRYPT_ACTION, "Resource": granted_keys},
        ],
    })
    .to_string()
}

/// The two keys and the three parameters every case below is read against, beside the
/// router they live in.
struct Fixture {
    router: MultiServiceRouter,
    /// The ARN of the key the reader is granted the decrypt on.
    granted_key_arn: String,
    /// The ARN of the key the reader is NOT granted the decrypt on.
    withheld_key_arn: String,
    /// The id of that withheld key, which a write names.
    withheld_key_id: String,
}

/// Two customer managed keys that delegate to the account — so what decides a case is the
/// READER's own documents — and the three parameters sealed under them.
async fn fixture() -> Fixture {
    let router = crate::secure_string_write_authorization::emulator();
    let (granted_key_id, granted_key_arn) =
        key(&router, "the key the reader is granted", None).await;
    let (withheld_key_id, withheld_key_arn) =
        key(&router, "the key the reader is not granted", None).await;
    put_secure(&router, "the fixture", GRANTED, &granted_key_id).await;
    put_secure(&router, "the fixture", WITHHELD, &withheld_key_id).await;
    // Version 1 under the withheld key, version 2 under the granted one: the single read
    // resolves the granted version while the history still has to open the older one.
    put_secure(&router, "the fixture", ROTATED, &withheld_key_id).await;
    put_secure(&router, "the fixture", ROTATED, &granted_key_id).await;
    Fixture {
        router,
        granted_key_arn,
        withheld_key_arn,
        withheld_key_id,
    }
}

/// RULE: every call that has to reach a `SecureString`'s key reports a refusal that key
/// answered as KMS's own sentence followed by that call's service-exception envelope.
#[tokio::test]
async fn a_withheld_key_is_reported_as_kms_s_refusal_with_its_service_exception_envelope() {
    let fixture = fixture().await;
    let router = &fixture.router;
    let reader = assumed_role(
        router,
        "relayeddenialreader",
        &reader_policy(&[&fixture.granted_key_arn]),
    )
    .await;

    // Each row: the case, the operation, its body, and the KMS action the withheld key
    // refused — the decrypt for every read, the encrypt for the write.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a single read of the value sealed under the withheld key",
            "GetParameter",
            json!({ "Name": WITHHELD, "WithDecryption": true }),
            DECRYPT_ACTION,
        ),
        (
            "a batch read naming the withheld member beside a granted one",
            "GetParameters",
            json!({ "Names": [GRANTED, WITHHELD], "WithDecryption": true }),
            DECRYPT_ACTION,
        ),
        (
            "a history whose older version is sealed under the withheld key",
            "GetParameterHistory",
            json!({ "Name": ROTATED, "WithDecryption": true }),
            DECRYPT_ACTION,
        ),
        (
            "a hierarchy read covering the withheld member",
            "GetParametersByPath",
            json!({ "Path": BASE, "Recursive": true, "WithDecryption": true }),
            DECRYPT_ACTION,
        ),
        (
            "a write sealing a new value under the withheld key",
            "PutParameter",
            json!({
                "Name": format!("{BASE}/written"),
                "Type": "SecureString",
                "Value": "seal-me",
                "KeyId": fixture.withheld_key_id.clone(),
            }),
            ENCRYPT_ACTION,
        ),
    ];

    let mut request_ids = Vec::with_capacity(rows.len());
    for (case, operation, body, action) in rows {
        let (status, response) = call_as(router, &reader.access_key_id, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must be refused, got {status} with {response}"
        );
        assert_eq!(
            error_code(&response),
            ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {response}"
        );
        // The sentence is KMS's own, for the document that withheld the action: the key
        // delegates to the account, so it is the reader's identity policy.
        let sentence = kms_state::authorization::no_identity_policy_message(
            &reader.arn,
            action,
            &fixture.withheld_key_arn,
        );
        request_ids.push(assert_relayed_denial(
            case,
            &error_message(&response),
            &sentence,
        ));
    }

    // The id belongs to the inner KMS call, so each refusal reports its own.
    for (at, request_id) in request_ids.iter().enumerate() {
        assert!(
            !request_ids[..at].contains(request_id),
            "case \"one id per relayed call\": expected each refusal its own request id, got \
             {request_id:?} twice in {request_ids:?}"
        );
    }
}

/// RULE, the other side of it: the refusal is TOTAL while the key withholds the decrypt — no
/// member or version is reported and none is listed among `InvalidParameters` — and the
/// identical calls report every value in plaintext once the reader is granted both keys.
#[tokio::test]
async fn the_same_calls_report_every_value_once_both_keys_are_granted() {
    let fixture = fixture().await;
    let router = &fixture.router;
    let withholding = assumed_role(
        router,
        "relayeddenialpartial",
        &reader_policy(&[&fixture.granted_key_arn]),
    )
    .await;
    let granted = assumed_role(
        router,
        "relayeddenialgranted",
        &reader_policy(&[&fixture.granted_key_arn, &fixture.withheld_key_arn]),
    )
    .await;

    let batch = json!({ "Names": [GRANTED, WITHHELD], "WithDecryption": true });
    let history = json!({ "Name": ROTATED, "WithDecryption": true });

    // While one key is withheld, the batch reports nothing at all — not even the member whose
    // key the reader may use, and nothing among `InvalidParameters`.
    let (status, refused) = call_as(
        router,
        &withholding.access_key_id,
        "GetParameters",
        &batch,
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"the batch with one withheld key\": expected a refusal, got {status} with {refused}"
    );
    assert!(
        refused.get("Parameters").is_none() && refused.get("InvalidParameters").is_none(),
        "case \"the batch with one withheld key\": expected no member to be reported, got \
         {refused}"
    );

    // Granted both keys, the identical calls report every value in plaintext.
    let (status, served) =
        call_as(router, &granted.access_key_id, "GetParameters", &batch).await;
    assert_eq!(
        status, 200,
        "case \"the batch with both keys granted\": expected the read to be served, got {status} \
         with {served}"
    );
    assert_eq!(
        served["InvalidParameters"],
        json!([]),
        "case \"the batch with both keys granted\": expected no invalid name, got {served}"
    );
    let values: Vec<&str> = served["Parameters"]
        .as_array()
        .map(|members| {
            members
                .iter()
                .filter_map(|member| member["Value"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        values,
        vec![
            format!("value-of-{GRANTED}").as_str(),
            format!("value-of-{WITHHELD}").as_str(),
        ],
        "case \"the batch with both keys granted\": expected both plaintexts, got {served}"
    );

    let (status, served) = call_as(
        router,
        &granted.access_key_id,
        "GetParameterHistory",
        &history,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the history with both keys granted\": expected the read to be served, got \
         {status} with {served}"
    );
    let versions = served["Parameters"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        versions, 2,
        "case \"the history with both keys granted\": expected both versions, got {served}"
    );
    for entry in served["Parameters"].as_array().into_iter().flatten() {
        assert_eq!(
            entry["Value"].as_str().unwrap_or_default(),
            format!("value-of-{ROTATED}"),
            "case \"the history with both keys granted\": expected the plaintext of each \
             version, got {entry}"
        );
    }
}

/// A reader the key does not permit learns nothing of the VALUE either: the undecrypted read
/// of the same member is served, and what it reports is not the plaintext.
#[tokio::test]
async fn the_undecrypted_read_of_a_withheld_member_still_reports_its_ciphertext() {
    let fixture = fixture().await;
    let router = &fixture.router;
    let reader: Principal = assumed_role(
        router,
        "relayeddenialciphertext",
        &reader_policy(&[&fixture.granted_key_arn]),
    )
    .await;
    let (status, served) = call_as(
        router,
        &reader.access_key_id,
        "GetParameter",
        &json!({ "Name": WITHHELD }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the undecrypted read\": expected the read to be served, got {status} with {served}"
    );
    let reported = served["Parameter"]["Value"].as_str().unwrap_or_default();
    assert_ne!(
        reported,
        format!("value-of-{WITHHELD}"),
        "case \"the undecrypted read\": expected the stored ciphertext, got {served}"
    );
}
