// SPDX-License-Identifier: CC0-1.0

//! A key-policy statement scoped to the TRANSPORT the request arrived over, over the
//! awsJson1_1 wire.
//!
//! The rule under test: every request this service judges answers for the global condition
//! key that says whether it was sent over TLS ("aws:SecureTransport — whether the request
//! was sent using SSL", IAM's global condition keys) with the value `true`, because this
//! API — and this emulator's own endpoint — is reached over TLS. So a statement carrying a
//! clause over that key is DECIDED for the request at hand, whichever effect it states and
//! whichever gate asks:
//!
//! * the policy-lockout safety check a request attaching a key policy is held to — "the key
//!   policy must allow the calling principal to make a subsequent PutKeyPolicy request on
//!   the KMS key"
//!   (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`, which
//!   `CreateKeyRequest` repeats) — so a `Deny` whose clause the request does not satisfy
//!   closes no path and the document is attached, while one whose clause it DOES satisfy
//!   leaves no path and earns `MalformedPolicyDocumentException` (HTTP 400) with the safety
//!   check's own sentence;
//! * and the authorization of every later request against the attached document, so a key
//!   carrying the "deny every call that is not over TLS" statement still serves `Encrypt`
//!   and `Decrypt`.
//!
//! The rows differ along what the rule generalises over: the operator family the clause is
//! written with (`Bool`, its `IfExists` spelling, `StringNotEquals`), the form the clause's
//! value takes (a JSON string and a JSON boolean), the value the clause compares against
//! (the one the request carries and the one it does not), the action the `Deny` names
//! (every KMS action and the policy action alone) and whether the statement carries a
//! condition at all.

use serde_json::{json, Value};

use super::harness::{
    b64, call, create_key, error_code, error_message, ok, refused, reported_policy, router, text,
    unb64, REGION,
};

/// The sentence KMS refuses a locking-out key policy with: the safety check's own, entirely
/// FIXED text naming neither the principal nor the key.
const LOCKOUT_MESSAGE: &str =
    "The new key policy will not allow you to update the key policy in the future.";

/// The plaintext the served rows seal and open again.
const PAYLOAD: &[u8] = b"a payload sealed under a transport-scoped key policy";

/// The ARN of the account's root user, the principal the default key policy names.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// A key policy document carrying the account's own administration statement and the
/// `Deny` under test: `action` denied to every principal, under `condition` where a row
/// gives one.
fn policy(action: &str, condition: &Value) -> String {
    let mut deny = json!({
        "Sid": "UnderTest",
        "Effect": "Deny",
        "Principal": "*",
        "Action": action,
        "Resource": "*",
    });
    if !condition.is_null() {
        deny["Condition"] = condition.clone();
    }
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "EnableIamUserPermissions",
                "Effect": "Allow",
                "Principal": {"AWS": account_root()},
                "Action": "kms:*",
                "Resource": "*",
            },
            deny,
        ],
    })
    .to_string()
}

/// One row: the case, the action the `Deny` names, the condition it carries (`Null` for a
/// statement that carries none), and whether that `Deny` applies to the requests this suite
/// makes — which is what decides both gates at once.
type Row = (&'static str, &'static str, Value, bool);

/// The statements under test, each paired with whether its `Deny` applies here.
fn rows() -> Vec<Row> {
    vec![
        (
            // The recommended boilerplate: deny everything that did not arrive over TLS.
            "every KMS action denied where the request is not over TLS",
            "kms:*",
            json!({"Bool": {"aws:SecureTransport": "false"}}),
            false,
        ),
        (
            "the same clause with its value written as a JSON boolean",
            "kms:*",
            json!({"Bool": {"aws:SecureTransport": false}}),
            false,
        ),
        (
            "the same clause under the IfExists spelling, the key being carried",
            "kms:*",
            json!({"BoolIfExists": {"aws:SecureTransport": "false"}}),
            false,
        ),
        (
            "the policy action alone denied where the request is not over TLS",
            "kms:PutKeyPolicy",
            json!({"Bool": {"aws:SecureTransport": "false"}}),
            false,
        ),
        (
            "a clause of the string family that the carried value does not satisfy",
            "kms:*",
            json!({"StringNotEquals": {"aws:SecureTransport": "true"}}),
            false,
        ),
        (
            // The contrast row: the same shape, the clause the request DOES satisfy — so
            // the `Deny` applies and the document leaves nothing open.
            "every KMS action denied where the request IS over TLS",
            "kms:*",
            json!({"Bool": {"aws:SecureTransport": "true"}}),
            true,
        ),
        (
            "the policy action denied under no condition at all",
            "kms:PutKeyPolicy",
            Value::Null,
            true,
        ),
    ]
}

/// Whether the `Deny` of `action` covers a CRYPTOGRAPHIC request on the key, which is what
/// a key created by a bypassing request is probed with: a statement denying every KMS action
/// covers it, while one naming the policy action alone does not — so the probe reports what
/// that statement's own `Action` covers.
fn encrypt_is_denied(action: &str) -> bool {
    action == "kms:*"
}

/// The document `GetKeyPolicy` serves for `key_id`.
async fn stored_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    key_id: &str,
) -> String {
    let answer = ok(router, "GetKeyPolicy", &json!({"KeyId": key_id})).await;
    text(case, &answer, "Policy")
}

/// `CreateKey` attaches a document whose `Deny` does not apply to this request, and the key
/// it mints goes on serving cryptographic operations under it; a document whose `Deny` DOES
/// apply leaves no path to a later `PutKeyPolicy` and is refused.
#[tokio::test]
async fn create_key_decides_a_transport_scoped_deny_by_the_value_the_request_carries() {
    let router = router();

    for (case, action, condition, denies) in rows() {
        let document = policy(action, &condition);
        let request = json!({"Description": case, "Policy": &document});
        if denies {
            let (status, code, message) = refused(&router, REGION, "CreateKey", &request).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "MalformedPolicyDocumentException"),
                "case {case:?}: expected 400 MalformedPolicyDocumentException, got {status} \
                 ({code})"
            );
            assert_eq!(
                message, LOCKOUT_MESSAGE,
                "case {case:?}: expected the safety check's own sentence, got {message:?}"
            );

            // The same document creates a key when the request bypasses the check, and the
            // `Deny` it carries then refuses the very requests it names — which is the same
            // reading of the clause, now applied to a request rather than to a candidate.
            let mut bypassing = request.clone();
            bypassing["BypassPolicyLockoutSafetyCheck"] = json!(true);
            let metadata = create_key(&router, &bypassing).await;
            let key_id = text(case, &metadata, "KeyId");
            let (status, payload) = call(
                &router,
                REGION,
                "Encrypt",
                &json!({"KeyId": &key_id, "Plaintext": b64(PAYLOAD)}),
            )
            .await;
            if !encrypt_is_denied(action) {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a statement naming only {action} must leave Encrypt \
                     served, got {status} with {payload}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: a statement denying this request must refuse Encrypt, got \
                 {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                "AccessDeniedException",
                "case {case:?}: expected AccessDeniedException, got {payload}"
            );
            assert!(
                error_message(&payload).contains("explicit deny"),
                "case {case:?}: the refusal must name the explicit deny, got {:?}",
                error_message(&payload)
            );
            continue;
        }

        let metadata = create_key(&router, &request).await;
        let key_id = text(case, &metadata, "KeyId");
        assert_eq!(
            stored_policy(&router, case, &key_id).await,
            reported_policy(&document),
            "case {case:?}: the created key must serve the document it was given"
        );

        // The clause is read the same way when the key is USED: a `Deny` whose condition
        // this request does not satisfy takes nothing away from it.
        let sealed = ok(
            &router,
            "Encrypt",
            &json!({"KeyId": &key_id, "Plaintext": b64(PAYLOAD)}),
        )
        .await;
        let ciphertext = text(case, &sealed, "CiphertextBlob");
        let opened = ok(
            &router,
            "Decrypt",
            &json!({"KeyId": &key_id, "CiphertextBlob": ciphertext}),
        )
        .await;
        assert_eq!(
            unb64(case, &opened, "Plaintext"),
            PAYLOAD,
            "case {case:?}: the key must open what it sealed under this document"
        );
    }
}

/// The same reading on the OTHER operation that attaches a key policy: one judge, so a
/// document `CreateKey` accepts is a document `PutKeyPolicy` accepts, and the key keeps
/// serving the caller under it.
#[tokio::test]
async fn put_key_policy_attaches_a_document_denying_every_call_that_is_not_over_tls() {
    let router = router();
    let metadata = create_key(&router, &json!({"Description": "transport-scoped policy"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    let document = policy(
        "kms:*",
        &json!({"Bool": {"aws:SecureTransport": "false"}}),
    );
    let (status, payload) = call(
        &router,
        REGION,
        "PutKeyPolicy",
        &json!({"KeyId": &key_id, "Policy": &document}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the boilerplate deny of non-TLS access must attach, got {status} with {payload}"
    );
    assert_eq!(
        stored_policy(&router, "attached", &key_id).await,
        reported_policy(&document),
        "the attached document must be the one served back"
    );

    let sealed = ok(
        &router,
        "Encrypt",
        &json!({"KeyId": &key_id, "Plaintext": b64(PAYLOAD)}),
    )
    .await;
    let ciphertext = text("attached", &sealed, "CiphertextBlob");
    let opened = ok(
        &router,
        "Decrypt",
        &json!({"KeyId": &key_id, "CiphertextBlob": ciphertext}),
    )
    .await;
    assert_eq!(
        unb64("attached", &opened, "Plaintext"),
        PAYLOAD,
        "the key must open what it sealed under the attached document"
    );
}
