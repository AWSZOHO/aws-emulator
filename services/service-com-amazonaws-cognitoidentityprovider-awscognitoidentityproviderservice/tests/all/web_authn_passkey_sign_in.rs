// SPDX-License-Identifier: CC0-1.0

//! Passkey SIGN-IN over the wire, driven exactly as an SDK drives it (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`): the choice-based
//! `USER_AUTH` flow asking for the `WEB_AUTHN` factor, and the assertion that
//! answers the challenge it serves.
//!
//! The rule under test: **a choice-based sign-in that offers the passkey factor
//! serves the `WEB_AUTHN` challenge with credential request options carrying a
//! single-use challenge of that sign-in, and the response answering it completes
//! the sign-in only when its assertion is signed by a passkey REGISTERED to that
//! user under the pool's relying party, over the challenge THAT session was
//! served, at an origin of that relying party; an assertion collected for any
//! other ceremony is refused `InvalidParameterException` `Challenge does not
//! match`, and any other assertion `NotAuthorizedException` `Invalid credential`
//! — both completing nothing.** The signature is what separates a registered
//! passkey from any other key, so every row of the refusal table presents a
//! well-formed assertion and differs only along what makes it prove nothing — the
//! key that signed it, the credential it names, the origin it was collected at,
//! the relying party its authenticator data names, the ceremony its client data
//! was collected for, and bytes changed after it was signed — while the
//! challenge-binding table differs only along WHERE the challenge it answers came
//! from.
//!
//! The passkey factor SELECTED at the choice between factors is served that same
//! challenge when the selection carries no assertion: a caller cannot collect one
//! before it holds the credential request options.
//!
//! Everything here is real: the pool, the app client and the user come from
//! `CreateUserPool`, `SetUserPoolMfaConfig`, `CreateUserPoolClient`,
//! `AdminCreateUser` and `AdminSetUserPassword`; the passkey is REGISTERED through
//! `StartWebAuthnRegistration` and `CompleteWebAuthnRegistration` with an
//! attestation the test's own authenticator produced, and every assertion is signed
//! with that authenticator's private key. Each table row names the case it asserts
//! and every assertion reports the actual value.

use std::sync::Arc;

use aws_lc_rs::signature::{EcdsaKeyPair, KeyPair as _, ECDSA_P256_SHA256_ASN1_SIGNING};
use bytes::Bytes;
use ciborium::value::{Integer, Value as Cbor};
use serde_json::{json, Value};
use sha2::Digest as _;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what routes an administrative call to
/// this service. The signature is never checked here: the suite turns request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The emulator's own endpoint: an address, so an unsigned request addressed to
/// it names no service in its `Host` header and `X-Amz-Target` is the only
/// routing signal left.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// `AllowedFirstAuthFactors` of a pool that offers passkey sign-in beside the
/// password (`smithy_query(query="shape",shape="SignInPolicyType")`, whose values
/// are `AuthFactorType`'s).
const PASSKEY_FACTORS: [&str; 2] = ["PASSWORD", "WEB_AUTHN"];

/// The relying party the pool of this suite registers passkeys under.
const RELYING_PARTY: &str = "passkeys.example.com";

/// The origin the test's own client collects its ceremonies at: the relying
/// party's own origin.
const ORIGIN: &str = "https://passkeys.example.com";

/// The `ChallengeParameters` entry a served `WEB_AUTHN` challenge carries its
/// credential request options in.
const CREDENTIAL_REQUEST_OPTIONS: &str = "CREDENTIAL_REQUEST_OPTIONS";

/// The sentence an assertion that proves no registered passkey is refused with.
const INVALID_CREDENTIAL: &str = "Invalid credential";

/// The sentence an assertion collected for another ceremony than the one the
/// answered session was served is refused with.
const CHALLENGE_DOES_NOT_MATCH: &str = "Challenge does not match";

/// One emulator with just this service mounted, and the engine its state lives
/// in, so a suite can read what a call persisted.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    Emulator { engine, router }
}

/// Dispatch `operation` with `body` and return its status and JSON response
/// body. A `signed` call carries a credential scope, as the SDK sends every
/// administrative operation; an unsigned one is addressed to the emulator's own
/// address, which is how a client drives the sign-in operations the model marks
/// `@optionalAuth`.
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

/// One passkey authenticator of this suite: the key pair it minted for one
/// credential, which is what signs every ceremony that credential takes part in.
struct Authenticator {
    /// `PublicKeyCredential.id`, base64url as the JSON form carries it.
    credential_id: String,
    pair: EcdsaKeyPair,
}

impl Authenticator {
    /// Mint a credential named `credential_id` on a fresh ES256 key pair — the
    /// first algorithm the creation options ask for (`pubKeyCredParams` `-7`).
    fn mint(credential_id: &str) -> Self {
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(
            &ECDSA_P256_SHA256_ASN1_SIGNING,
            &aws_lc_rs::rand::SystemRandom::new(),
        )
        .expect("a P-256 key pair");
        Self {
            credential_id: credential_id.to_string(),
            pair: EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref())
                .expect("the generated key loads"),
        }
    }

    /// The COSE_Key (RFC 8152 §7, the `EC2` key type on `P-256`) of this
    /// credential's PUBLIC half, which the attested credential data carries.
    fn cose_key(&self) -> Vec<u8> {
        // An uncompressed point is `0x04 || x || y`, 32 bytes per coordinate
        // (SEC 1 §2.3.3).
        let point = self.pair.public_key().as_ref().to_vec();
        let (x, y) = point[1..].split_at(32);
        cbor(&Cbor::Map(vec![
            (integer(1), integer(2)),
            (integer(3), integer(-7)),
            (integer(-1), integer(1)),
            (integer(-2), Cbor::Bytes(x.to_vec())),
            (integer(-3), Cbor::Bytes(y.to_vec())),
        ]))
    }

    /// The `RegistrationResponseJSON` this authenticator produces for the
    /// registration challenge `challenge`: its attestation object carries the
    /// authenticator data with the ATTESTED credential data, which is where the
    /// public key travels.
    fn registration(&self, challenge: &str) -> Value {
        let mut authenticator_data = signed_authenticator_data(RELYING_PARTY, ATTESTED_FLAGS);
        // The AAGUID of the authenticator, then the credential id and the key it
        // minted for it (W3C Web Authentication Level 2 §6.5.1).
        authenticator_data.extend_from_slice(&[0_u8; 16]);
        let raw_id = state::base64_url_decode(&self.credential_id).expect("a base64url id");
        let length = u16::try_from(raw_id.len()).expect("a short credential id");
        authenticator_data.extend_from_slice(&length.to_be_bytes());
        authenticator_data.extend_from_slice(&raw_id);
        authenticator_data.extend_from_slice(&self.cose_key());
        let attestation = cbor(&Cbor::Map(vec![
            (Cbor::Text("fmt".to_string()), Cbor::Text("none".to_string())),
            (Cbor::Text("attStmt".to_string()), Cbor::Map(Vec::new())),
            (
                Cbor::Text("authData".to_string()),
                Cbor::Bytes(authenticator_data),
            ),
        ]));
        json!({
            "id": self.credential_id,
            "rawId": self.credential_id,
            "type": "public-key",
            "authenticatorAttachment": "platform",
            "clientExtensionResults": {},
            "response": {
                "clientDataJSON": client_data_json("webauthn.create", challenge, ORIGIN),
                "attestationObject": state::base64_url(&attestation),
                "transports": ["internal"],
            },
        })
    }

    /// The `AuthenticationResponseJSON` this authenticator produces for the
    /// sign-in challenge `assertion` describes, as the JSON TEXT the `CREDENTIAL`
    /// challenge response carries.
    fn assertion(&self, assertion: &Assertion<'_>) -> String {
        // The signature covers the collected client data's own BYTES, which the
        // JSON form carries base64url-encoded (W3C Web Authentication Level 2
        // §7.2, steps 19 and 20).
        let client_data =
            collected_client_data(assertion.ceremony, assertion.challenge, assertion.origin);
        let authenticator_data =
            signed_authenticator_data(assertion.reported_relying_party, PRESENT_FLAGS);
        let signed: Vec<u8> = authenticator_data
            .iter()
            .copied()
            .chain(sha2::Sha256::digest(client_data.as_bytes()))
            .collect();
        let signature = self
            .pair
            .sign(&aws_lc_rs::rand::SystemRandom::new(), &signed)
            .expect("the authenticator signs");
        // What the authenticator PUBLISHES may differ from what it signed over,
        // which is the row that tampers with the data after signing.
        let published = assertion
            .tampered_authenticator_data
            .unwrap_or(&authenticator_data)
            .to_vec();
        json!({
            "id": assertion.credential_id.unwrap_or(&self.credential_id),
            "rawId": assertion.credential_id.unwrap_or(&self.credential_id),
            "type": "public-key",
            "authenticatorAttachment": "platform",
            "clientExtensionResults": {},
            "response": {
                "clientDataJSON": state::base64_url(client_data.as_bytes()),
                "authenticatorData": state::base64_url(&published),
                "signature": state::base64_url(signature.as_ref()),
                "userHandle": state::base64_url(b"user-handle"),
            },
        })
        .to_string()
    }
}

/// What one presented assertion is collected for: the well-formed ceremony, which
/// each refusal row changes exactly one part of.
struct Assertion<'a> {
    /// The `CollectedClientData.type`, `webauthn.get` for an authentication.
    ceremony: &'a str,
    /// The challenge the client data carries.
    challenge: &'a str,
    /// The serialized origin the ceremony was collected at.
    origin: &'a str,
    /// The relying party the AUTHENTICATOR DATA names through its `rpIdHash`.
    reported_relying_party: &'a str,
    /// The credential id the response presents, when it is not the
    /// authenticator's own.
    credential_id: Option<&'a str>,
    /// Authenticator data PUBLISHED in place of the data the signature covers.
    tampered_authenticator_data: Option<&'a [u8]>,
}

impl<'a> Assertion<'a> {
    /// The assertion a passkey provider produces for `challenge` when nothing is
    /// wrong with it.
    fn well_formed(challenge: &'a str) -> Self {
        Self {
            ceremony: "webauthn.get",
            challenge,
            origin: ORIGIN,
            reported_relying_party: RELYING_PARTY,
            credential_id: None,
            tampered_authenticator_data: None,
        }
    }
}

/// The authenticator-data flags of a REGISTRATION: user present, user verified
/// and attested credential data included (W3C Web Authentication Level 2 §6.1,
/// bits 0, 2 and 6).
const ATTESTED_FLAGS: u8 = 0b0100_0101;

/// The authenticator-data flags of an ASSERTION: user present and user verified.
const PRESENT_FLAGS: u8 = 0b0000_0101;

/// The authenticator data of a ceremony at `relying_party`: the `rpIdHash`, the
/// flags and the signature counter (W3C Web Authentication Level 2 §6.1).
fn signed_authenticator_data(relying_party: &str, flags: u8) -> Vec<u8> {
    let mut data = sha2::Sha256::digest(relying_party.as_bytes()).to_vec();
    data.push(flags);
    data.extend_from_slice(&1_u32.to_be_bytes());
    data
}

/// The `CollectedClientData` of a ceremony of type `ceremony`, as the BYTES the
/// authenticator's signature covers the hash of (W3C Web Authentication Level 2
/// §5.8.1).
fn collected_client_data(ceremony: &str, challenge: &str, origin: &str) -> String {
    json!({
        "type": ceremony,
        "challenge": challenge,
        "origin": origin,
        "crossOrigin": false,
    })
    .to_string()
}

/// Those same bytes base64url-encoded, as `AuthenticatorResponseJSON.clientDataJSON`
/// carries them.
fn client_data_json(ceremony: &str, challenge: &str, origin: &str) -> String {
    state::base64_url(collected_client_data(ceremony, challenge, origin).as_bytes())
}

/// `value` as the RFC 8949 encoding every binary member of these ceremonies
/// travels in, written with the CBOR codec this crate already encodes that
/// format with.
fn cbor(value: &Cbor) -> Vec<u8> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(value, &mut bytes).expect("the value encodes");
    bytes
}

/// A CBOR integer label or value.
fn integer(value: i64) -> Cbor {
    Cbor::Integer(Integer::from(value))
}

/// A pool offering passkey sign-in under [`RELYING_PARTY`], one app client of it
/// that enables the choice-based flow, and one user with a REGISTERED passkey.
struct Enrolled {
    user_pool_id: String,
    client_id: String,
    username: String,
    authenticator: Authenticator,
}

/// Build the pool, the app client and the user, sign the user in with its
/// password and register one passkey for it through the registration ceremony.
async fn enrolled(router: &MultiServiceRouter, name: &str) -> Enrolled {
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
        .expect("a minted pool id")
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
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": [
                "ALLOW_USER_AUTH",
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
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

    let authenticator = Authenticator::mint("cGFzc2tleS1jcmVkZW50aWFsLWlk");
    register_passkey(router, &client_id, &username, &authenticator).await;
    Enrolled {
        user_pool_id,
        client_id,
        username,
        authenticator,
    }
}

/// Sign `username` in with its password and register `authenticator`'s credential
/// through `StartWebAuthnRegistration` and `CompleteWebAuthnRegistration`.
async fn register_passkey(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    authenticator: &Authenticator,
) {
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
        "signing {username} in with its password must succeed, got {status} with {payload}"
    );
    let token = payload["AuthenticationResult"]["AccessToken"]
        .as_str()
        .expect("an access token")
        .to_string();
    let (status, payload) = dispatch(
        router,
        "StartWebAuthnRegistration",
        &json!({ "AccessToken": token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "StartWebAuthnRegistration must succeed, got {status} with {payload}"
    );
    let challenge = payload["CredentialCreationOptions"]["challenge"]
        .as_str()
        .expect("a registration challenge")
        .to_string();
    let (status, payload) = dispatch(
        router,
        "CompleteWebAuthnRegistration",
        &json!({
            "AccessToken": token,
            "Credential": authenticator.registration(&challenge),
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "CompleteWebAuthnRegistration must succeed, got {status} with {payload}"
    );
}

/// Start a choice-based sign-in asking for the passkey factor and return the
/// served challenge: its `Session` and the credential request options it carries.
async fn start_passkey_sign_in(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    case: &str,
) -> (String, Value) {
    let (status, payload) = dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": username, "PREFERRED_CHALLENGE": "WEB_AUTHN" },
        }),
        false,
    )
    .await;
    assert_eq!(
        (status, payload["ChallengeName"].as_str()),
        (200, Some("WEB_AUTHN")),
        "case {case:?}: the sign-in must serve the passkey challenge, got {status} with {payload}"
    );
    let session = payload["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session, got {payload}"))
        .to_string();
    let options = payload["ChallengeParameters"][CREDENTIAL_REQUEST_OPTIONS]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the challenge carries credential request options, got {payload}")
        });
    let options: Value = serde_json::from_str(options)
        .unwrap_or_else(|error| panic!("case {case:?}: the options are JSON ({error})"));
    (session, options)
}

/// Answer the `WEB_AUTHN` challenge of `session` with `credential`.
async fn respond(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    session: &str,
    credential: &str,
) -> (u16, Value) {
    dispatch(
        router,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": client_id,
            "ChallengeName": "WEB_AUTHN",
            "Session": session,
            "ChallengeResponses": { "USERNAME": username, "CREDENTIAL": credential },
        }),
        false,
    )
    .await
}

/// The served challenge carries the options a passkey provider needs, the
/// assertion signed over that challenge completes the sign-in, and the tokens it
/// hands back are real: the access token reads the user back through `GetUser`.
#[tokio::test]
async fn a_registered_passkey_signs_the_user_in_and_the_challenge_is_spent() {
    let Emulator { engine, router } = emulator();
    let enrolled = enrolled(&router, "passkey-sign-in").await;
    let case = "a registered passkey, signed over the served challenge";

    let (session, options) =
        start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
    let challenge = options["challenge"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the options carry a challenge, got {options}"))
        .to_string();
    assert_eq!(
        (
            options["rpId"].as_str(),
            options["allowCredentials"][0]["id"].as_str(),
            options["allowCredentials"][0]["type"].as_str(),
        ),
        (
            Some(RELYING_PARTY),
            Some(enrolled.authenticator.credential_id.as_str()),
            Some("public-key"),
        ),
        "case {case:?}: the options name the relying party and the user's registered \
         credential, got {options}"
    );
    // The challenge is held against the sign-in it was minted for, which is what
    // makes it answerable once.
    {
        let service_state = state::service_state(&*engine).expect("this service's state");
        let guard = service_state.lock();
        let held = guard
            .web_authn_authentications
            .get(&challenge)
            .unwrap_or_else(|| panic!("case {case:?}: the challenge is stored"));
        assert_eq!(
            (
                held.user_pool_id.as_str(),
                held.client_id.as_str(),
                held.username.as_str(),
                held.relying_party_id.as_str(),
            ),
            (
                enrolled.user_pool_id.as_str(),
                enrolled.client_id.as_str(),
                enrolled.username.as_str(),
                RELYING_PARTY,
            ),
            "case {case:?}: the stored challenge names this sign-in, got {held:?}"
        );
    }

    let assertion = enrolled
        .authenticator
        .assertion(&Assertion::well_formed(&challenge));
    let (status, payload) = respond(
        &router,
        &enrolled.client_id,
        &enrolled.username,
        &session,
        &assertion,
    )
    .await;
    assert_eq!(
        (status, payload["ChallengeName"].as_str()),
        (200, None),
        "case {case:?}: the assertion completes the sign-in, got {status} with {payload}"
    );
    let access_token = payload["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in issues tokens, got {payload}"))
        .to_string();
    assert!(
        payload["AuthenticationResult"]["IdToken"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "case {case:?}: the sign-in issues an identity token, got {payload}"
    );

    // READ BACK through an implemented reader: the token the passkey sign-in
    // issued names the user that presented it.
    let (status, read) = dispatch(
        &router,
        "GetUser",
        &json!({ "AccessToken": access_token }),
        false,
    )
    .await;
    assert_eq!(
        (status, read["Username"].as_str()),
        (200, Some(enrolled.username.as_str())),
        "case {case:?}: the issued token reads its own user back, got {status} with {read}"
    );

    // The challenge answered ONE ceremony: it is gone from the store, and a
    // second sign-in — which is served a ceremony of its own — is not answered by
    // an assertion collected for the first one.
    {
        let service_state = state::service_state(&*engine).expect("this service's state");
        let guard = service_state.lock();
        assert!(
            !guard.web_authn_authentications.contains_key(&challenge),
            "case {case:?}: the answered ceremony is retired, got {:?}",
            guard.web_authn_authentications.keys().collect::<Vec<_>>()
        );
    }
    let case = "the same assertion, replayed on a second sign-in";
    let (session, _) =
        start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
    let (status, payload) = respond(
        &router,
        &enrolled.client_id,
        &enrolled.username,
        &session,
        &assertion,
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, "InvalidParameterException", CHALLENGE_DOES_NOT_MATCH),
        "case {case:?}: a replayed assertion answers this session's ceremony for nobody, got \
         {status} with {payload}"
    );
    assert!(
        payload.get("AuthenticationResult").is_none(),
        "case {case:?}: a refused assertion issues no token, got {payload}"
    );
}

/// How one refusal row builds the credential it presents, from the challenge the
/// sign-in served, the user's own authenticator and one it never registered.
type ForgedCase = fn(&str, &Authenticator, &Authenticator) -> String;

/// An assertion signed by a key the user never registered, presenting the
/// credential id of the passkey it did register — the forged assertion a client
/// relying on this API must see refused.
fn signed_by_an_unregistered_key(
    challenge: &str,
    registered: &Authenticator,
    other: &Authenticator,
) -> String {
    other.assertion(&Assertion {
        credential_id: Some(&registered.credential_id),
        ..Assertion::well_formed(challenge)
    })
}

/// An assertion for a credential id this user never registered, signed by the
/// key that minted it.
fn for_an_unregistered_credential(
    challenge: &str,
    _registered: &Authenticator,
    other: &Authenticator,
) -> String {
    other.assertion(&Assertion::well_formed(challenge))
}

/// An assertion collected at the origin of ANOTHER relying party.
fn at_another_origin(challenge: &str, registered: &Authenticator, _other: &Authenticator) -> String {
    registered.assertion(&Assertion {
        origin: "https://passkeys.example.net",
        ..Assertion::well_formed(challenge)
    })
}

/// An assertion whose authenticator data names another relying party, so the
/// credential it proves belongs to that one.
fn for_another_relying_party(
    challenge: &str,
    registered: &Authenticator,
    _other: &Authenticator,
) -> String {
    registered.assertion(&Assertion {
        reported_relying_party: "passkeys.example.net",
        ..Assertion::well_formed(challenge)
    })
}

/// Client data collected for a REGISTRATION ceremony, which asserts no existing
/// credential (W3C Web Authentication Level 2 §7.2, step 7).
fn a_registration_ceremony(
    challenge: &str,
    registered: &Authenticator,
    _other: &Authenticator,
) -> String {
    registered.assertion(&Assertion {
        ceremony: "webauthn.create",
        ..Assertion::well_formed(challenge)
    })
}

/// An assertion whose authenticator data was CHANGED after it was signed: the
/// signature no longer covers the bytes the response publishes.
fn tampered_after_signing(
    challenge: &str,
    registered: &Authenticator,
    _other: &Authenticator,
) -> String {
    let mut published = signed_authenticator_data(RELYING_PARTY, PRESENT_FLAGS);
    // A later signature counter than the one signed over.
    let last = published.len() - 1;
    published[last] = published[last].wrapping_add(1);
    registered.assertion(&Assertion {
        tampered_authenticator_data: Some(&published),
        ..Assertion::well_formed(challenge)
    })
}

/// A value that is no `AuthenticationResponseJSON` at all.
fn not_a_credential(
    _challenge: &str,
    _registered: &Authenticator,
    _other: &Authenticator,
) -> String {
    "not a credential".to_string()
}

/// Each row is one well-formed-looking assertion that proves no registered
/// passkey, differing along WHAT makes it prove nothing.
const FORGED: [(&str, ForgedCase); 7] = [
    (
        "an assertion signed by a key the user never registered",
        signed_by_an_unregistered_key,
    ),
    (
        "an assertion for a credential id the user never registered",
        for_an_unregistered_credential,
    ),
    (
        "an assertion collected at the origin of another relying party",
        at_another_origin,
    ),
    (
        "an assertion whose authenticator data names another relying party",
        for_another_relying_party,
    ),
    (
        "client data collected for a registration ceremony",
        a_registration_ceremony,
    ),
    (
        "authenticator data changed after the assertion was signed",
        tampered_after_signing,
    ),
    ("a credential that is no assertion at all", not_a_credential),
];

/// Every row of [`FORGED`] is refused with 400 `NotAuthorizedException`
/// `Invalid credential`, issues no token at all, and leaves the user's registered
/// passkeys untouched.
#[tokio::test]
async fn an_assertion_that_proves_no_registered_passkey_is_refused() {
    let Emulator { engine, router } = emulator();
    let enrolled = enrolled(&router, "forged").await;
    let other = Authenticator::mint("YW4tdW5yZWdpc3RlcmVkLWNyZWRlbnRpYWw");

    for (case, forge) in FORGED {
        let (session, options) =
            start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
        let challenge = options["challenge"].as_str().unwrap_or_default().to_string();
        let credential = forge(&challenge, &enrolled.authenticator, &other);

        let (status, payload) = respond(
            &router,
            &enrolled.client_id,
            &enrolled.username,
            &session,
            &credential,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "NotAuthorizedException", INVALID_CREDENTIAL),
            "case {case:?}: the assertion proves no registered passkey, got {status} with \
             {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: a refused assertion issues no token, got {payload}"
        );
        let held = registered_passkeys(&engine, &enrolled);
        assert_eq!(
            held,
            vec![enrolled.authenticator.credential_id.clone()],
            "case {case:?}: the user still holds exactly its registered passkey, got {held:?}"
        );
    }
}

/// The credential ids of the passkeys `enrolled`'s user holds, read from the
/// store this service persists them in, in registration order.
fn registered_passkeys(engine: &Arc<engine::InMemoryEngine>, enrolled: &Enrolled) -> Vec<String> {
    let service_state = state::service_state(&**engine).expect("this service's state");
    let held = service_state
        .lock()
        .pool(&enrolled.user_pool_id)
        .expect("the created pool")
        .user(&enrolled.username)
        .expect("the created user")
        .web_authn_credentials
        .iter()
        .map(|credential| credential.credential_id.clone())
        .collect();
    held
}

/// A response carrying no `CREDENTIAL` at all presents nothing to check, so it is
/// the missing parameter it is rather than a credential that proves nothing.
#[tokio::test]
async fn a_response_carrying_no_credential_is_the_missing_parameter_it_is() {
    let Emulator { router, .. } = emulator();
    let enrolled = enrolled(&router, "no-credential").await;

    for (case, credential) in [
        ("no `CREDENTIAL` entry at all", None),
        ("a `CREDENTIAL` entry carrying no text", Some("")),
    ] {
        let (session, _) =
            start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
        let mut responses = serde_json::Map::new();
        responses.insert("USERNAME".to_string(), json!(enrolled.username));
        if let Some(credential) = credential {
            responses.insert("CREDENTIAL".to_string(), json!(credential));
        }
        let (status, payload) = dispatch(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": enrolled.client_id,
                "ChallengeName": "WEB_AUTHN",
                "Session": session,
                "ChallengeResponses": Value::Object(responses),
            }),
            false,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "InvalidParameterException"),
            "case {case:?}: the response is refused as the parameter it is missing, got {status} \
             with {payload}"
        );
        assert!(
            error_message(&payload).contains("CREDENTIAL"),
            "case {case:?}: the refusal names the missing entry, got {:?}",
            error_message(&payload)
        );
    }
}

/// A choice-based sign-in that names NO preference offers the passkey factor
/// among its available challenges and carries the credential request options the
/// response naming that factor is answered with: "complete authentication in the
/// `SELECT_CHALLENGE` response for `PASSWORD`, `PASSWORD_SRP`, and `WEB_AUTHN`"
/// (`smithy_query(query="doc",shape="RespondToAuthChallengeRequest",member="ChallengeResponses")`).
#[tokio::test]
async fn the_choice_between_factors_carries_the_passkey_options_it_offers() {
    let Emulator { router, .. } = emulator();
    let enrolled = enrolled(&router, "select-challenge").await;
    let case = "a sign-in that names no preferred challenge";

    let (status, payload) = dispatch(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": enrolled.client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": enrolled.username },
        }),
        false,
    )
    .await;
    assert_eq!(
        (status, payload["ChallengeName"].as_str()),
        (200, Some("SELECT_CHALLENGE")),
        "case {case:?}: the sign-in asks the caller to choose, got {status} with {payload}"
    );
    assert_eq!(
        payload["AvailableChallenges"],
        json!(["PASSWORD_SRP", "PASSWORD", "WEB_AUTHN"]),
        "case {case:?}: the factors this user can present, got {}",
        payload["AvailableChallenges"]
    );
    let (session, options) = choice_session(&payload, case);
    let challenge = options["challenge"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the options carry a challenge, got {options}"))
        .to_string();

    // The choice is answered by NAMING the factor and presenting its credential in
    // the same response.
    let assertion = enrolled
        .authenticator
        .assertion(&Assertion::well_formed(&challenge));
    let (status, payload) = dispatch(
        &router,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": enrolled.client_id,
            "ChallengeName": "SELECT_CHALLENGE",
            "Session": session,
            "ChallengeResponses": {
                "USERNAME": enrolled.username,
                "ANSWER": "WEB_AUTHN",
                "CREDENTIAL": assertion,
            },
        }),
        false,
    )
    .await;
    assert_eq!(
        (
            status,
            payload["ChallengeName"].as_str(),
            payload["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
        ),
        (200, None, true),
        "case {case:?}: the chosen passkey completes the sign-in, got {status} with {payload}"
    );
}

/// The `Session` and the parsed credential request options a served challenge's
/// `payload` carries.
fn choice_session(payload: &Value, case: &str) -> (String, Value) {
    let options = payload["ChallengeParameters"][CREDENTIAL_REQUEST_OPTIONS]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the challenge carries credential request options, got {payload}")
        });
    let options: Value = serde_json::from_str(options)
        .unwrap_or_else(|error| panic!("case {case:?}: the options are JSON ({error})"));
    let session = payload["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session, got {payload}"))
        .to_string();
    (session, options)
}

/// Start a choice-based sign-in that names NO preference, so the caller is asked
/// to choose, and return its `Session` and the credential request options the
/// choice carries.
async fn start_choice_sign_in(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    case: &str,
) -> (String, Value) {
    let (status, payload) = dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": username },
        }),
        false,
    )
    .await;
    assert_eq!(
        (status, payload["ChallengeName"].as_str()),
        (200, Some("SELECT_CHALLENGE")),
        "case {case:?}: the sign-in asks the caller to choose, got {status} with {payload}"
    );
    let offered: Vec<&str> = payload["AvailableChallenges"]
        .as_array()
        .map(|challenges| challenges.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert!(
        offered.contains(&"WEB_AUTHN"),
        "case {case:?}: the choice offers the passkey factor, got {offered:?}"
    );
    choice_session(&payload, case)
}

/// What a response selecting the passkey factor carries as its `CREDENTIAL`
/// entry, for a row of [`SELECTIONS_WITHOUT_AN_ASSERTION`]: none at all, or one
/// with no text in it, which presents no assertion either.
const SELECTIONS_WITHOUT_AN_ASSERTION: [(&str, Option<&str>); 2] = [
    ("no `CREDENTIAL` entry at all", None),
    ("a `CREDENTIAL` entry carrying no text", Some("")),
];

/// Selecting the passkey factor at `SELECT_CHALLENGE` WITHOUT presenting an
/// assertion advances the sign-in to the `WEB_AUTHN` challenge, which carries the
/// credential request options of a ceremony of its own; the assertion collected
/// for THAT ceremony then completes the sign-in.
///
/// The model declares `SELECT_CHALLENGE` as `{"USERNAME", "ANSWER"}` and
/// `WEB_AUTHN` as a challenge of its own answered with `{"USERNAME",
/// "CREDENTIAL"}`, listing the inline credential as one way to "complete
/// authentication in the `SELECT_CHALLENGE` response"
/// (`smithy_query(query="doc",shape="RespondToAuthChallengeRequest",member="ChallengeResponses")`),
/// so the assertion is OPTIONAL there — a caller holds none until this challenge
/// serves it the options.
#[tokio::test]
async fn selecting_the_passkey_factor_without_an_assertion_serves_the_passkey_challenge() {
    let Emulator { router, .. } = emulator();
    let enrolled = enrolled(&router, "select-web-authn").await;

    for (case, credential) in SELECTIONS_WITHOUT_AN_ASSERTION {
        let (session, offered) =
            start_choice_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
        let offered_challenge = offered["challenge"].as_str().unwrap_or_default().to_string();

        let mut responses = serde_json::Map::new();
        responses.insert("USERNAME".to_string(), json!(enrolled.username));
        responses.insert("ANSWER".to_string(), json!("WEB_AUTHN"));
        if let Some(credential) = credential {
            responses.insert("CREDENTIAL".to_string(), json!(credential));
        }
        let (status, payload) = dispatch(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": enrolled.client_id,
                "ChallengeName": "SELECT_CHALLENGE",
                "Session": session,
                "ChallengeResponses": Value::Object(responses),
            }),
            false,
        )
        .await;
        assert_eq!(
            (status, payload["ChallengeName"].as_str()),
            (200, Some("WEB_AUTHN")),
            "case {case:?}: the selection is served the passkey challenge, got {status} with \
             {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: a challenge is outstanding, so no token is issued yet, got {payload}"
        );
        let (next_session, options) = choice_session(&payload, case);
        assert_ne!(
            next_session, session,
            "case {case:?}: the served challenge carries a session of its own, got \
             {next_session:?}"
        );
        let challenge = options["challenge"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the options carry a challenge, got {options}")
            })
            .to_string();
        assert_ne!(
            challenge, offered_challenge,
            "case {case:?}: the served challenge is a ceremony of its own, got {challenge:?}"
        );
        assert_eq!(
            options["rpId"].as_str(),
            Some(RELYING_PARTY),
            "case {case:?}: the options name the pool's relying party, got {options}"
        );
        let allowed: Vec<&str> = options["allowCredentials"]
            .as_array()
            .map(|credentials| {
                credentials
                    .iter()
                    .filter_map(|credential| credential["id"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            allowed,
            vec![enrolled.authenticator.credential_id.as_str()],
            "case {case:?}: the options list the user's registered passkey, got {allowed:?}"
        );

        // The assertion collected for the SERVED ceremony answers the challenge
        // it was served with, and the sign-in completes there.
        let assertion = enrolled
            .authenticator
            .assertion(&Assertion::well_formed(&challenge));
        let (status, payload) = respond(
            &router,
            &enrolled.client_id,
            &enrolled.username,
            &next_session,
            &assertion,
        )
        .await;
        let access_token = payload["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            (status, payload["ChallengeName"].as_str(), access_token.is_empty()),
            (200, None, false),
            "case {case:?}: the served challenge is answered by its own assertion, got {status} \
             with {payload}"
        );
        // READ BACK through an implemented reader: the token names the user that
        // presented the passkey.
        let (status, read) = dispatch(
            &router,
            "GetUser",
            &json!({ "AccessToken": access_token }),
            false,
        )
        .await;
        assert_eq!(
            (status, read["Username"].as_str()),
            (200, Some(enrolled.username.as_str())),
            "case {case:?}: the issued token reads its own user back, got {status} with {read}"
        );
    }
}

/// Where the challenge an assertion of [`a_stale_challenge_answers_nothing`] was
/// collected for comes from. None of them is the ceremony the answered session
/// was served, which is the only thing each row varies.
#[derive(Debug, Clone, Copy)]
enum ForeignChallenge {
    /// The ceremony of an earlier sign-in of the same user, left outstanding.
    AnEarlierSignIn,
    /// The ceremony of a sign-in that already completed on its own assertion.
    ASignInThatCompleted,
    /// The ceremony served beside the choice between factors of another sign-in.
    TheChoiceOfAnotherSignIn,
    /// A value no ceremony of this emulator was ever minted for.
    NothingHandedOut,
}

/// A challenge value this emulator hands out for no ceremony at all: base64url
/// text of the shape the options publish, minted by nothing.
const NEVER_HANDED_OUT: &str = "bm90LWEtY2hhbGxlbmdlLXRoaXMtZW11bGF0b3ItaGFuZGVkLW91dA";

/// Each row is a ceremony the presented assertion was collected for instead of
/// the one the answered session was served.
const FOREIGN_CHALLENGES: [(&str, ForeignChallenge); 4] = [
    (
        "the ceremony of an earlier sign-in of the same user",
        ForeignChallenge::AnEarlierSignIn,
    ),
    (
        "the ceremony of a sign-in that already completed",
        ForeignChallenge::ASignInThatCompleted,
    ),
    (
        "the ceremony served beside another sign-in's choice between factors",
        ForeignChallenge::TheChoiceOfAnotherSignIn,
    ),
    (
        "a challenge this emulator handed out for no ceremony",
        ForeignChallenge::NothingHandedOut,
    ),
];

/// An assertion is collected FOR one ceremony and names it in its collected
/// client data, so an assertion correctly signed by the registered passkey over
/// ANY ceremony other than the one the answered session was served is refused
/// `InvalidParameterException` `Challenge does not match`, issues no token and
/// leaves the user's registered passkeys untouched — while the assertion
/// collected for that session's OWN ceremony signs the user in.
#[tokio::test]
async fn a_stale_challenge_answers_nothing() {
    let Emulator { engine, router } = emulator();
    let enrolled = enrolled(&router, "challenge-binding").await;

    for (case, source) in FOREIGN_CHALLENGES {
        let foreign = match source {
            ForeignChallenge::AnEarlierSignIn => {
                let (_, options) =
                    start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case)
                        .await;
                options["challenge"].as_str().unwrap_or_default().to_string()
            }
            ForeignChallenge::ASignInThatCompleted => {
                let (session, options) =
                    start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case)
                        .await;
                let challenge = options["challenge"].as_str().unwrap_or_default().to_string();
                let assertion = enrolled
                    .authenticator
                    .assertion(&Assertion::well_formed(&challenge));
                let (status, payload) = respond(
                    &router,
                    &enrolled.client_id,
                    &enrolled.username,
                    &session,
                    &assertion,
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the earlier sign-in completes on its own assertion, got \
                     {status} with {payload}"
                );
                challenge
            }
            ForeignChallenge::TheChoiceOfAnotherSignIn => {
                let (_, options) =
                    start_choice_sign_in(&router, &enrolled.client_id, &enrolled.username, case)
                        .await;
                options["challenge"].as_str().unwrap_or_default().to_string()
            }
            ForeignChallenge::NothingHandedOut => NEVER_HANDED_OUT.to_string(),
        };

        // The session that is answered is served a ceremony of its own, which is
        // the one its response has to carry.
        let (session, options) =
            start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
        let own = options["challenge"].as_str().unwrap_or_default().to_string();
        assert_ne!(
            own, foreign,
            "case {case:?}: the sign-in is served a ceremony of its own, got {own:?}"
        );

        let credential = enrolled
            .authenticator
            .assertion(&Assertion::well_formed(&foreign));
        let (status, payload) = respond(
            &router,
            &enrolled.client_id,
            &enrolled.username,
            &session,
            &credential,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "InvalidParameterException", CHALLENGE_DOES_NOT_MATCH),
            "case {case:?}: the assertion answers another ceremony, got {status} with {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: a refused assertion issues no token, got {payload}"
        );
        let held = registered_passkeys(&engine, &enrolled);
        assert_eq!(
            held,
            vec![enrolled.authenticator.credential_id.clone()],
            "case {case:?}: the user still holds exactly its registered passkey, got {held:?}"
        );
    }

    // The refusal is about the CEREMONY and nothing else: the same authenticator,
    // signing over the challenge the answered session was served, signs in.
    let case = "an assertion collected for the answered session's own ceremony";
    let (session, options) =
        start_passkey_sign_in(&router, &enrolled.client_id, &enrolled.username, case).await;
    let own = options["challenge"].as_str().unwrap_or_default().to_string();
    let credential = enrolled
        .authenticator
        .assertion(&Assertion::well_formed(&own));
    let (status, payload) = respond(
        &router,
        &enrolled.client_id,
        &enrolled.username,
        &session,
        &credential,
    )
    .await;
    assert_eq!(
        (
            status,
            payload["ChallengeName"].as_str(),
            payload["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
        ),
        (200, None, true),
        "case {case:?}: the session's own ceremony signs the user in, got {status} with {payload}"
    );
}
