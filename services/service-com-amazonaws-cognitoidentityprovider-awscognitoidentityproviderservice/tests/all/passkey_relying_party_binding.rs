// SPDX-License-Identifier: CC0-1.0

//! What a passkey registration response BINDS a credential to, and how this endpoint words
//! the refusals of one, over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.CompleteWebAuthnRegistration`).
//!
//! The rules under test:
//!
//! * **the authenticator data of a registration response reports the relying party the
//!   credential was minted for — its leading 32 bytes are the SHA-256 of that relying party
//!   id — and a response reporting any relying party other than the pool's registers no
//!   passkey** ("Verify that the rpIdHash in authData is the SHA-256 hash of the RP ID
//!   expected by the Relying Party", W3C Web Authentication Level 2 §7.1 step 13). The hash
//!   travels in either member of the JSON form — `response.authenticatorData`, or the
//!   `authData` of the CBOR `response.attestationObject` — so both are read, and a response
//!   that reports no authenticator data at all names no relying party to contradict;
//! * **the refusals of a registration carry the FIXED text of their error class**: the
//!   message states no origin, no relying party and no app client, whatever the request
//!   carried and whatever the pool is configured with.
//!
//! The rows span what each rule generalises over: which member carries the authenticator
//! data, which relying party it hashes (the pool's own, a sibling domain, the parent domain,
//! an unrelated one), how long the data is, and — for the wording — which origin the response
//! was collected at and which app client's token presented it.
//!
//! The pools, app clients, users, passkey configurations and access tokens are all real:
//! they come from `CreateUserPool`, `CreateUserPoolClient`, `SetUserPoolMfaConfig`,
//! `AdminCreateUser`, `AdminSetUserPassword` and `InitiateAuth`, and every registration this
//! suite makes is read back through `ListWebAuthnCredentials`, the reader this API has for a
//! user's passkeys.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what routes an administrative call to this service.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The emulator's own endpoint, which an unsigned self-service call is addressed to.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// `AllowedFirstAuthFactors` of a pool that offers passkey sign-in.
const PASSKEY_FACTORS: [&str; 2] = ["PASSWORD", "WEB_AUTHN"];

/// The relying party the pool of this suite registers passkeys under.
const RELYING_PARTY: &str = "passkeys.example.com";

/// The origin the passkey provider of this suite collects its responses at: the relying
/// party's own.
const ORIGIN: &str = "https://passkeys.example.com";

/// The fixed text a registration collected at an origin the relying party does not expect is
/// refused with.
const ORIGIN_NOT_ALLOWED_MESSAGE: &str = "The origin is not allowed";

/// The fixed text a response presented with an access token of another app client is refused
/// with.
const CLIENT_MISMATCH_MESSAGE: &str =
    "Challenge is not issued by the same client as the presented access token";

/// One emulator with just this service mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response body.
async fn dispatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
) -> (u16, Value) {
    let host = if signed { ENDPOINT_HOST } else { EMULATOR_HOST };
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        );
    if signed {
        request = request.header("authorization", AUTHORIZATION);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call the signed `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = dispatch(router, operation, body, true).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool offering passkeys under [`RELYING_PARTY`], one app client and one signed-in user.
struct SignedIn {
    user_pool_id: String,
    username: String,
    access_token: String,
}

/// Build the pool, the client and the user named after `name`, and sign the user in.
async fn signed_in(router: &MultiServiceRouter, name: &str) -> SignedIn {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": format!("{name}-pool"),
            "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": PASSKEY_FACTORS } },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    ok(
        router,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": user_pool_id,
            "WebAuthnConfiguration": { "RelyingPartyId": RELYING_PARTY },
        }),
    )
    .await;
    let client_id = app_client(router, &user_pool_id, &format!("{name}-client")).await;
    let username = format!("{name}-user");
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let access_token = access_token(router, &client_id, &username).await;
    SignedIn {
        user_pool_id,
        username,
        access_token,
    }
}

/// Create an app client of `user_pool_id` that allows password sign-in, and return its id.
async fn app_client(router: &MultiServiceRouter, user_pool_id: &str, name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": name,
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string()
}

/// Sign `username` in through an unsigned `InitiateAuth` and return its access token.
async fn access_token(router: &MultiServiceRouter, client_id: &str, username: &str) -> String {
    let (status, payload) = dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "signing {username} in must succeed, got {status} with {payload}"
    );
    payload["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("an access token: {payload}"))
        .to_string()
}

/// Start a passkey registration for `token` and return the challenge its creation options
/// carry.
async fn start_challenge(router: &MultiServiceRouter, token: &str, case: &str) -> String {
    let (status, payload) = dispatch(
        router,
        "StartWebAuthnRegistration",
        &json!({ "AccessToken": token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: starting the registration must succeed, got {status} with {payload}"
    );
    payload["CredentialCreationOptions"]["challenge"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the options carry a challenge, got {payload}"))
        .to_string()
}

/// Complete a registration with `credential` on `token`.
async fn complete(router: &MultiServiceRouter, token: &str, credential: &Value) -> (u16, Value) {
    dispatch(
        router,
        "CompleteWebAuthnRegistration",
        &json!({ "AccessToken": token, "Credential": credential }),
        false,
    )
    .await
}

/// The credential ids `ListWebAuthnCredentials` reports for `token`.
async fn listed_credential_ids(router: &MultiServiceRouter, token: &str) -> Vec<String> {
    let (status, payload) = dispatch(
        router,
        "ListWebAuthnCredentials",
        &json!({ "AccessToken": token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "listing the user's passkeys must succeed, got {status} with {payload}"
    );
    payload["Credentials"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry["CredentialId"].as_str().map(str::to_string))
        .collect()
}

/// The collected client data of a registration ceremony answering `challenge` at `origin`.
fn client_data(challenge: &str, origin: &str) -> String {
    state::base64_url(
        json!({ "type": "webauthn.create", "challenge": challenge, "origin": origin })
            .to_string()
            .as_bytes(),
    )
}

/// A `RegistrationResponseJSON` for `credential_id`, answering `challenge` at `origin`, whose
/// authenticator response carries `response_members` on top of its client data.
fn credential_document(
    credential_id: &str,
    challenge: &str,
    origin: &str,
    response_members: Vec<(&str, Value)>,
) -> Value {
    let mut response = serde_json::Map::new();
    response.insert(
        "clientDataJSON".to_string(),
        json!(client_data(challenge, origin)),
    );
    for (member, value) in response_members {
        response.insert(member.to_string(), value);
    }
    json!({
        "type": "public-key",
        "id": credential_id,
        "rawId": credential_id,
        "authenticatorAttachment": "platform",
        "response": Value::Object(response),
    })
}

/// The SHA-256 of `relying_party_id`, which is the `rpIdHash` an authenticator reports for a
/// credential it minted for that relying party (W3C Web Authentication Level 2 §6.1).
fn relying_party_id_hash(relying_party_id: &str) -> [u8; 32] {
    use sha2::Digest as _;
    sha2::Sha256::digest(relying_party_id.as_bytes()).into()
}

/// Authenticator data reporting `relying_party_id`: its SHA-256, the flags byte and the
/// four-byte signature counter — the 37 bytes every authenticator reports before whatever it
/// appends (W3C Web Authentication Level 2 §6.1).
fn authenticator_data(relying_party_id: &str) -> Vec<u8> {
    let mut data = relying_party_id_hash(relying_party_id).to_vec();
    // The flags: UP (bit 0, the user was present) and UV (bit 2, the user was verified).
    data.push(0b0000_0101);
    data.extend_from_slice(&0u32.to_be_bytes());
    data
}

/// An `attestationObject` of attestation format `none` carrying `authenticator_data`, CBOR
/// as W3C Web Authentication Level 2 §6.5 defines it: a map of `fmt`, `attStmt` and
/// `authData`.
///
/// Written out as CBOR bytes here (RFC 8949: major type 5 for a map, 3 for text, 2 for a byte
/// string) rather than with the encoder the service decodes with, so a wrong decoding in the
/// service cannot be the reason a row passes.
fn attestation_object(authenticator_data: &[u8]) -> String {
    let mut object = vec![0xa3]; // map of 3 entries
    object.push(0x63); // text of 3 characters
    object.extend_from_slice(b"fmt");
    object.push(0x64); // text of 4 characters
    object.extend_from_slice(b"none");
    object.push(0x67); // text of 7 characters
    object.extend_from_slice(b"attStmt");
    object.push(0xa0); // the empty map
    object.push(0x68); // text of 8 characters
    object.extend_from_slice(b"authData");
    object.push(0x58); // byte string, one-byte length
    object.push(u8::try_from(authenticator_data.len()).expect("the test data is under 256 bytes"));
    object.extend_from_slice(authenticator_data);
    state::base64_url(&object)
}

/// How a row reports the relying party its credential was minted for.
#[derive(Clone, Copy, Debug)]
enum Reported {
    /// In the CBOR attestation object, as a registration response has carried it since the
    /// first level of the API.
    AttestationObject,
    /// In `response.authenticatorData`, the member the JSON form reports it in directly.
    AuthenticatorData,
}

/// The authenticator response members a row presents for `relying_party_id`.
fn reporting(form: Reported, relying_party_id: &str) -> Vec<(&'static str, Value)> {
    let data = authenticator_data(relying_party_id);
    match form {
        Reported::AttestationObject => {
            vec![("attestationObject", json!(attestation_object(&data)))]
        }
        Reported::AuthenticatorData => vec![("authenticatorData", json!(state::base64_url(&data)))],
    }
}

/// RULE: a registration response reporting any relying party other than the pool's registers
/// no passkey, whichever member reports it; one reporting the pool's own is registered.
#[tokio::test]
async fn a_credential_minted_for_another_relying_party_registers_no_passkey() {
    let router = emulator();
    let signed_in = signed_in(&router, "rp-binding").await;

    // The rows span the relying party the credential reports — a sibling of the pool's, its
    // parent domain, an unrelated domain and the empty id — and the member reporting it.
    let foreign: Vec<(&str, &str, Reported)> = vec![
        (
            "a sibling of the pool's relying party, in the attestation object",
            "passkeys.example.net",
            Reported::AttestationObject,
        ),
        (
            "the parent domain of the pool's relying party",
            "example.com",
            Reported::AttestationObject,
        ),
        (
            "an unrelated relying party reported as authenticator data",
            "attacker.example.org",
            Reported::AuthenticatorData,
        ),
        (
            "no relying party id at all",
            "",
            Reported::AuthenticatorData,
        ),
    ];

    for (case, relying_party, form) in foreign {
        let challenge = start_challenge(&router, &signed_in.access_token, case).await;
        let credential = credential_document(
            "Zm9yZWlnbi1ycC1jcmVkZW50aWFs",
            &challenge,
            ORIGIN,
            reporting(form, relying_party),
        );
        let (status, payload) = complete(&router, &signed_in.access_token, &credential).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "WebAuthnRelyingPartyMismatchException"),
            "case {case:?}: expected a 400 WebAuthnRelyingPartyMismatchException, got {status} \
             with {payload}"
        );
        // The refusal reports neither the relying party the pool is configured with nor the
        // one the credential reported.
        let message = error_message(&payload);
        assert!(
            !message.contains(RELYING_PARTY) && !message.contains(ORIGIN),
            "case {case:?}: the refusal states no relying party and no origin, got {message:?}"
        );
        let listed = listed_credential_ids(&router, &signed_in.access_token).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused response registers no passkey, got {listed:?}"
        );
    }

    // The boundary in the other direction: a credential reporting the pool's OWN relying
    // party is registered, in either member, and the user's own read reports it.
    for (case, form, credential_id) in [
        (
            "the pool's relying party in the attestation object",
            Reported::AttestationObject,
            "YXR0ZXN0ZWQtY3JlZGVudGlhbA",
        ),
        (
            "the pool's relying party as authenticator data",
            Reported::AuthenticatorData,
            "YXV0aGRhdGEtY3JlZGVudGlhbA",
        ),
    ] {
        let challenge = start_challenge(&router, &signed_in.access_token, case).await;
        let credential = credential_document(
            credential_id,
            &challenge,
            ORIGIN,
            reporting(form, RELYING_PARTY),
        );
        let (status, payload) = complete(&router, &signed_in.access_token, &credential).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a credential of the pool's own relying party registers, got {status} \
             with {payload}"
        );
        let listed = listed_credential_ids(&router, &signed_in.access_token).await;
        assert!(
            listed.iter().any(|id| id == credential_id),
            "case {case:?}: the registered passkey is read back, got {listed:?}"
        );
    }

    // A response that reports no authenticator data at all names no relying party, so there
    // is nothing of the kind to contradict: it is registered as before.
    let case = "a response reporting no authenticator data";
    let challenge = start_challenge(&router, &signed_in.access_token, case).await;
    let credential = credential_document("c2lsZW50LWNyZWRlbnRpYWw", &challenge, ORIGIN, Vec::new());
    let (status, payload) = complete(&router, &signed_in.access_token, &credential).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a response naming no relying party is registered, got {status} with \
         {payload}"
    );
}

/// RULE: every refusal of a registration carries the FIXED text of its error class — the
/// message states no origin, no relying party and no app client.
#[tokio::test]
async fn a_refused_registration_carries_the_fixed_text_of_its_class() {
    let router = emulator();
    let signed_in = signed_in(&router, "fixed-wording").await;

    // The rows span the origins a response can be collected at: another relying party's, a
    // host merely ending in the relying party id, the relying party as an address literal,
    // and the parent domain of the relying party.
    for (case, origin) in [
        ("another relying party's origin", "https://signin.example.net"),
        (
            "a host merely ending in the relying party id",
            "https://notpasskeys.example.com",
        ),
        ("the parent domain of the relying party", "https://example.com"),
        ("an origin with a port", "https://signin.example.net:8443"),
    ] {
        let challenge = start_challenge(&router, &signed_in.access_token, case).await;
        let credential = credential_document(
            "b3JpZ2luLWNyZWRlbnRpYWw",
            &challenge,
            origin,
            reporting(Reported::AttestationObject, RELYING_PARTY),
        );
        let (status, payload) = complete(&router, &signed_in.access_token, &credential).await;
        assert_eq!(
            (
                status,
                error_code(&payload),
                error_message(&payload)
            ),
            (
                400,
                "WebAuthnOriginNotAllowedException",
                ORIGIN_NOT_ALLOWED_MESSAGE
            ),
            "case {case:?}: expected a 400 WebAuthnOriginNotAllowedException stating \
             {ORIGIN_NOT_ALLOWED_MESSAGE:?}, got {status} with {payload}"
        );
    }

    // A response presented with the access token of ANOTHER app client of the same pool: the
    // message names neither client.
    let case = "a token of another app client of the same pool";
    let other_client = app_client(&router, &signed_in.user_pool_id, "other-client").await;
    let other_token = access_token(&router, &other_client, &signed_in.username).await;
    let challenge = start_challenge(&router, &signed_in.access_token, case).await;
    let credential = credential_document(
        "Y2xpZW50LWNyZWRlbnRpYWw",
        &challenge,
        ORIGIN,
        reporting(Reported::AttestationObject, RELYING_PARTY),
    );
    let (status, payload) = complete(&router, &other_token, &credential).await;
    assert_eq!(
        (
            status,
            error_code(&payload),
            error_message(&payload)
        ),
        (
            400,
            "WebAuthnClientMismatchException",
            CLIENT_MISMATCH_MESSAGE
        ),
        "case {case:?}: expected a 400 WebAuthnClientMismatchException stating \
         {CLIENT_MISMATCH_MESSAGE:?}, got {status} with {payload}"
    );
    assert!(
        !other_client.is_empty() && !error_message(&payload).contains(&other_client),
        "case {case:?}: the refusal names no app client, got {:?}",
        error_message(&payload)
    );
}
