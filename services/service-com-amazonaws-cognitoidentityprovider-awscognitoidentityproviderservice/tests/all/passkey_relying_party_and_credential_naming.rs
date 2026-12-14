// SPDX-License-Identifier: CC0-1.0

//! What a pool's PASSKEY surface reports about the relying party, the credential
//! it registers and the passkey factor it is configured as, driven over the wire
//! exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<operation>`).
//!
//! Four rules, each table-driven over what it generalises over:
//!
//! * RULE A — the credential creation options name the RELYING PARTY IN FORCE for
//!   the pool, which `WebAuthnConfigurationType.RelyingPartyId` describes as "the
//!   authentication domain, typically your user pool domain, that passkey
//!   providers must use as a relying party (RP)"
//!   (`smithy_query(query="shape",shape="WebAuthnConfigurationType")`), as BOTH
//!   halves of `rp` — never the pool's name, which is no domain — and advertise
//!   the window the challenge is held for in `timeout`
//!   (`state::WEB_AUTHN_REGISTRATION_TIMEOUT`). The rows differ along WHERE the
//!   relying party in force comes from: a configured relying party id, the pool's
//!   prefix domain, its custom domain, and a configured id beside a domain.
//! * RULE B — `FriendlyCredentialName` is "an automatically-generated friendly
//!   name for the passkey credential"
//!   (`smithy_query(query="shape",shape="WebAuthnCredentialDescription")`): a
//!   label for the CLASS of authenticator the passkey lives in, generated from
//!   the attachment the registration response reported, which is "the general
//!   category of the passkey authenticator … a platform, or on-device
//!   authenticator … or a cross-platform device that's not attached to the
//!   device like a Bluetooth security key" (same shape). It is never the relying
//!   party, which the same structure reports in a member of its own. The rows
//!   span both `authenticatorAttachment` values and a response reporting none.
//! * RULE C — a pool that names no relying party at all refuses the registration
//!   with the fixed sentence of that error class, which carries no value the
//!   request or the pool supplied.
//! * RULE D — a pool's passkey configuration reports
//!   `WebAuthnConfigurationType.FactorConfiguration` at the value in FORCE, which
//!   is documented "when set to `SINGLE_FACTOR` or not set, passkeys are a single
//!   authentication factor" (same shape), so a configuration naming none reports
//!   `SINGLE_FACTOR` — through the write that stored it and the read that reports
//!   it afterwards. The rows span both `WebAuthnFactorConfigurationType` values
//!   and the configuration that names none.
//!
//! The pools, domains, app clients, users, passkey configurations, access tokens
//! and credentials are all real: they come from `CreateUserPool`,
//! `CreateUserPoolDomain`, `CreateUserPoolClient`, `SetUserPoolMfaConfig`,
//! `AdminCreateUser`, `AdminSetUserPassword`, `InitiateAuth`,
//! `StartWebAuthnRegistration`, `CompleteWebAuthnRegistration`,
//! `ListWebAuthnCredentials` and `GetUserPoolMfaConfig`. Each row names the case
//! it asserts and every assertion reports the actual value.

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what routes an administrative call to
/// this service, and its Region is the one a minted pool belongs to. The
/// signature is never checked here: the suite turns request authentication off.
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

/// `AllowedFirstAuthFactors` of a pool that offers passkey sign-in
/// (`smithy_query(query="shape",shape="SignInPolicyType")`, whose values are
/// `AuthFactorType`'s).
const PASSKEY_FACTORS: [&str; 2] = ["PASSWORD", "WEB_AUTHN"];

/// An ACM certificate ARN in the Region `CreateUserPoolDomain` requires one from,
/// so a custom domain can be created.
const CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// The attestation statement a registration response carries. This service asks
/// for none (`attestation: "none"` in the creation options) and reads none, so
/// the value is opaque here.
const ATTESTATION_OBJECT: &str = "o2NmbXRkbm9uZWdhdHRTdG10oGhhdXRoRGF0YUA";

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
/// address, which is how a signed-in user's client calls the self-service
/// operations the model marks `@optionalAuth`.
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

/// Create a pool named `name` whose sign-in policy admits the passkey factor, and
/// return its minted `UserPoolId`.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": PASSKEY_FACTORS } },
        }),
    )
    .await;
    created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// Set the pool's passkey configuration through `SetUserPoolMfaConfig`, carrying
/// only the members the caller names, and return the configuration the write
/// answered.
async fn set_web_authn_configuration(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    relying_party_id: Option<&str>,
    factor_configuration: Option<&str>,
) -> Value {
    let mut configuration = Map::new();
    if let Some(relying_party_id) = relying_party_id {
        configuration.insert("RelyingPartyId".to_string(), json!(relying_party_id));
    }
    if let Some(factor_configuration) = factor_configuration {
        configuration.insert(
            "FactorConfiguration".to_string(),
            json!(factor_configuration),
        );
    }
    let answered = ok(
        router,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": user_pool_id,
            "WebAuthnConfiguration": Value::Object(configuration),
        }),
    )
    .await;
    answered["WebAuthnConfiguration"].clone()
}

/// Create a prefix or custom domain for the pool.
async fn domain(router: &MultiServiceRouter, user_pool_id: &str, domain: &str, custom: bool) {
    let mut request = Map::new();
    request.insert("UserPoolId".to_string(), json!(user_pool_id));
    request.insert("Domain".to_string(), json!(domain));
    if custom {
        request.insert(
            "CustomDomainConfig".to_string(),
            json!({ "CertificateArn": CERTIFICATE_ARN }),
        );
    }
    ok(router, "CreateUserPoolDomain", &Value::Object(request)).await;
}

/// Create an app client that allows the password sign-in this suite uses, and
/// return its minted `ClientId`.
async fn client(router: &MultiServiceRouter, user_pool_id: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "passkey-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string()
}

/// Create `username` with a PERMANENT password, so the user is `CONFIRMED` and
/// can sign in, then sign it in and return the access token of that sign-in.
async fn signed_in_user(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
) -> String {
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
        .expect("an access token")
        .to_string()
}

/// Call `StartWebAuthnRegistration` unsigned, as a signed-in user's client does.
async fn start(router: &MultiServiceRouter, token: &str) -> (u16, Value) {
    dispatch(
        router,
        "StartWebAuthnRegistration",
        &json!({ "AccessToken": token }),
        false,
    )
    .await
}

/// Call `StartWebAuthnRegistration` unsigned, requiring success, and return the
/// `CredentialCreationOptions` it answered.
async fn start_ok(router: &MultiServiceRouter, token: &str, case: &str) -> Value {
    let (status, payload) = start(router, token).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartWebAuthnRegistration must succeed, got {status} with {payload}"
    );
    payload["CredentialCreationOptions"].clone()
}

/// The `RegistrationResponseJSON` a passkey provider reports for `credential_id`
/// answering `challenge`, collected at `origin`, reporting `attachment` when it
/// reports one (W3C Web Authentication Level 2 §5.1 and §5.8.1).
fn credential_document(
    credential_id: &str,
    challenge: &str,
    origin: &str,
    attachment: Option<&str>,
) -> Value {
    let client_data = json!({
        "type": "webauthn.create",
        "challenge": challenge,
        "origin": origin,
        "crossOrigin": false,
    });
    let mut credential = Map::new();
    credential.insert("id".to_string(), json!(credential_id));
    credential.insert("rawId".to_string(), json!(credential_id));
    credential.insert("type".to_string(), json!("public-key"));
    credential.insert(
        "response".to_string(),
        json!({
            "clientDataJSON": state::base64_url(client_data.to_string().as_bytes()),
            "attestationObject": ATTESTATION_OBJECT,
            "transports": ["internal"],
        }),
    );
    if let Some(attachment) = attachment {
        credential.insert("authenticatorAttachment".to_string(), json!(attachment));
    }
    Value::Object(credential)
}

/// Register one passkey for the user `token` names, through
/// `CompleteWebAuthnRegistration`, requiring success.
async fn complete_ok(router: &MultiServiceRouter, token: &str, credential: &Value, case: &str) {
    let (status, payload) = dispatch(
        router,
        "CompleteWebAuthnRegistration",
        &json!({ "AccessToken": token, "Credential": credential }),
        false,
    )
    .await;
    assert_eq!(
        (status, &payload),
        (200, &json!({})),
        "case {case:?}: CompleteWebAuthnRegistration must succeed, got {status} with {payload}"
    );
}

/// The credentials `ListWebAuthnCredentials` reports for the user `token` names.
async fn listed_credentials(router: &MultiServiceRouter, token: &str, case: &str) -> Vec<Value> {
    let (status, payload) = dispatch(
        router,
        "ListWebAuthnCredentials",
        &json!({ "AccessToken": token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListWebAuthnCredentials must succeed, got {status} with {payload}"
    );
    payload["Credentials"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a listing carries credentials, got {payload}"))
        .clone()
}

/// One row of RULE A: where the relying party in force comes from.
struct RelyingPartyCase {
    case: &'static str,
    /// The `RelyingPartyId` the pool's passkey configuration sets, when it sets
    /// one.
    configured: Option<&'static str>,
    /// The pool's domains, each with whether it is a CUSTOM domain.
    domains: &'static [(&'static str, bool)],
    expected_relying_party: &'static str,
}

/// RULE A: both halves of `rp` are the relying party in force, and the window the
/// options advertise is the one the registration is held for.
#[tokio::test]
async fn the_creation_options_name_the_relying_party_in_force_and_its_window() {
    // The rows span every source of the relying party in force: the configured
    // id, the pool's prefix domain ("a prefix value of myprefix for a user pool
    // in the us-east-1 Region results in a domain of
    // myprefix.auth.us-east-1.amazoncognito.com",
    // `smithy_query(query="operation",operation="CreateUserPoolDomain")`), its
    // custom domain, and a configured id beside a domain.
    let cases = [
        RelyingPartyCase {
            case: "a configured relying party id",
            configured: Some("passkeys.example.com"),
            domains: &[],
            expected_relying_party: "passkeys.example.com",
        },
        RelyingPartyCase {
            case: "no passkey configuration and a prefix domain",
            configured: None,
            domains: &[("rp-name-prefix", false)],
            expected_relying_party: "rp-name-prefix.auth.us-east-1.amazoncognito.com",
        },
        RelyingPartyCase {
            case: "no passkey configuration and a custom domain",
            configured: None,
            domains: &[("auth.rp-name.example.org", true)],
            expected_relying_party: "auth.rp-name.example.org",
        },
        RelyingPartyCase {
            case: "a configured relying party id beside a prefix domain",
            configured: Some("chosen.example.net"),
            domains: &[("rp-name-ignored", false)],
            expected_relying_party: "chosen.example.net",
        },
    ];

    for case in cases {
        let Emulator { engine, router } = emulator();
        // The pool's NAME is not a domain, so it can be no relying party: every
        // row names its pool after the case to keep that visible.
        let pool_name = format!("passkey-rp-{}", case.expected_relying_party);
        let user_pool_id = pool(&router, &pool_name).await;
        if let Some(configured) = case.configured {
            set_web_authn_configuration(&router, &user_pool_id, Some(configured), None).await;
        }
        for (name, custom) in case.domains {
            domain(&router, &user_pool_id, name, *custom).await;
        }
        let client_id = client(&router, &user_pool_id).await;
        let token = signed_in_user(&router, &user_pool_id, &client_id, "ada").await;

        let options = start_ok(&router, &token, case.case).await;
        assert_eq!(
            (
                options["rp"]["id"].as_str(),
                options["rp"]["name"].as_str()
            ),
            (
                Some(case.expected_relying_party),
                Some(case.expected_relying_party)
            ),
            "case {:?}: both halves of rp are the relying party in force, got {}",
            case.case,
            options["rp"]
        );
        assert_ne!(
            options["rp"]["name"].as_str(),
            Some(pool_name.as_str()),
            "case {:?}: the pool's name is no relying party, got {}",
            case.case,
            options["rp"]["name"]
        );
        assert_eq!(
            options["timeout"].as_u64(),
            u64::try_from(state::WEB_AUTHN_REGISTRATION_TIMEOUT.as_millis()).ok(),
            "case {:?}: the advertised window, got {}",
            case.case,
            options["timeout"]
        );

        // The window the caller was told about is the window the registration is
        // held for, which the store carries as an instant rather than as a wait.
        let challenge = options["challenge"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: a challenge, got {options}", case.case))
            .to_string();
        let service_state = state::service_state(&*engine).expect("this service's state");
        let stored = service_state
            .lock()
            .web_authn_registrations
            .get(&challenge)
            .cloned()
            .unwrap_or_else(|| panic!("case {:?}: the challenge must be stored", case.case));
        assert_eq!(
            stored.expires_at,
            stored.created_at + state::WEB_AUTHN_REGISTRATION_TIMEOUT,
            "case {:?}: the registration is held for the advertised window, got {stored:?}",
            case.case
        );
    }
}

/// One row of RULE B: what the registration response reports about the
/// authenticator, and the label the credential is named with.
struct NamingCase {
    case: &'static str,
    credential_id: &'static str,
    /// `PublicKeyCredential.authenticatorAttachment`, when the response reports
    /// one.
    attachment: Option<&'static str>,
    expected_name: &'static str,
}

/// RULE B: the generated friendly name is a label for the class of authenticator
/// the passkey lives in, read back through the operation that reports it.
#[tokio::test]
async fn a_registered_passkey_is_named_for_the_authenticator_class_it_lives_in() {
    // The rows span both `authenticatorAttachment` values the Web Authentication
    // API defines and a response that reports none.
    let cases = [
        NamingCase {
            case: "a platform, on-device authenticator",
            credential_id: "cGxhdGZvcm0tY3JlZGVudGlhbA",
            attachment: Some("platform"),
            expected_name: "Device-bound Passkey",
        },
        NamingCase {
            case: "a cross-platform authenticator, not attached to the device",
            credential_id: "Y3Jvc3MtcGxhdGZvcm0tY3JlZGVudGlhbA",
            attachment: Some("cross-platform"),
            expected_name: "Security Key",
        },
        NamingCase {
            case: "an authenticator reporting no attachment at all",
            credential_id: "bm8tYXR0YWNobWVudC1jcmVkZW50aWFs",
            attachment: None,
            expected_name: "Passkey",
        },
    ];

    let relying_party = "passkeys.example.com";
    let origin = "https://passkeys.example.com";
    let Emulator { engine: _, router } = emulator();
    let user_pool_id = pool(&router, "passkey-naming-pool").await;    set_web_authn_configuration(&router, &user_pool_id, Some(relying_party), None).await;
    let client_id = client(&router, &user_pool_id).await;
    let token = signed_in_user(&router, &user_pool_id, &client_id, "ada").await;

    for (ordinal, case) in cases.iter().enumerate() {
        let options = start_ok(&router, &token, case.case).await;
        let challenge = options["challenge"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: a challenge, got {options}", case.case));
        complete_ok(
            &router,
            &token,
            &credential_document(case.credential_id, challenge, origin, case.attachment),
            case.case,
        )
        .await;

        let listed = listed_credentials(&router, &token, case.case).await;
        let registered = listed.get(ordinal).unwrap_or_else(|| {
            panic!(
                "case {:?}: the listing must report the credential just registered, got {listed:?}",
                case.case
            )
        });
        assert_eq!(
            registered["CredentialId"].as_str(),
            Some(case.credential_id),
            "case {:?}: the credential the listing reports, got {registered}",
            case.case
        );
        assert_eq!(
            registered["FriendlyCredentialName"].as_str(),
            Some(case.expected_name),
            "case {:?}: the generated friendly name, got {registered}",
            case.case
        );
        assert_eq!(
            registered["RelyingPartyId"].as_str(),
            Some(relying_party),
            "case {:?}: the relying party is reported in its own member, got {registered}",
            case.case
        );
        assert_ne!(
            registered["FriendlyCredentialName"].as_str(),
            Some(relying_party),
            "case {:?}: the friendly name is a label, not the relying party, got {registered}",
            case.case
        );
    }
}

/// The sentence a pool with no relying party at all is refused with: fixed text
/// for the error class, carrying no value the request or the pool supplied.
const CONFIGURATION_MISSING_MESSAGE: &str =
    "No relying party Id or domain configured for the user pool.";

/// RULE C: a pool naming no relying party refuses the registration with the one
/// sentence of that class, whichever way it came to name none.
#[tokio::test]
async fn a_pool_naming_no_relying_party_is_refused_with_the_one_sentence() {
    // The rows span a pool with no passkey configuration at all and one whose
    // configuration names no relying party id; neither has a domain to serve as
    // one.
    for (case, configure) in [
        ("no passkey configuration and no domain", false),
        ("a passkey configuration naming no relying party id", true),
    ] {
        let Emulator { engine: _, router } = emulator();
        let user_pool_id = pool(&router, "no-relying-party-pool").await;
        if configure {
            set_web_authn_configuration(&router, &user_pool_id, None, Some("SINGLE_FACTOR")).await;
        }
        let client_id = client(&router, &user_pool_id).await;
        let token = signed_in_user(&router, &user_pool_id, &client_id, "ada").await;

        let (status, payload) = start(&router, &token).await;
        assert_eq!(
            (
                status,
                error_code(&payload),
                error_message(&payload)
            ),
            (
                400,
                "WebAuthnConfigurationMissingException",
                CONFIGURATION_MISSING_MESSAGE
            ),
            "case {case:?}: the one sentence for a pool naming no relying party, got {status} \
             with {payload}"
        );
    }
}

/// One row of RULE D: the `FactorConfiguration` a request sets and the value in
/// force afterwards.
struct FactorCase {
    case: &'static str,
    /// The `FactorConfiguration` the request carries, when it carries one.
    requested: Option<&'static str>,
    expected: &'static str,
}

/// RULE D: the passkey configuration reports the factor configuration in force,
/// through the write that stored it and the read that reports it afterwards.
#[tokio::test]
async fn the_passkey_configuration_reports_the_factor_configuration_in_force() {
    // The rows span both values `WebAuthnFactorConfigurationType` admits
    // (`smithy_query(query="shape",shape="WebAuthnFactorConfigurationType")`) and
    // a configuration that names none.
    let cases = [
        FactorCase {
            case: "passkeys set as a single factor",
            requested: Some("SINGLE_FACTOR"),
            expected: "SINGLE_FACTOR",
        },
        FactorCase {
            case: "passkeys set as MFA with user verification",
            requested: Some("MULTI_FACTOR_WITH_USER_VERIFICATION"),
            expected: "MULTI_FACTOR_WITH_USER_VERIFICATION",
        },
        FactorCase {
            case: "a configuration naming no factor configuration at all",
            requested: None,
            expected: "SINGLE_FACTOR",
        },
    ];

    let Emulator { engine: _, router } = emulator();
    for case in cases {
        let user_pool_id = pool(&router, &format!("factor-{}", case.expected)).await;
        let written = set_web_authn_configuration(
            &router,
            &user_pool_id,
            Some("passkeys.example.com"),
            case.requested,
        )
        .await;
        assert_eq!(
            written["FactorConfiguration"].as_str(),
            Some(case.expected),
            "case {:?}: the write answers the configuration in force, got {written}",
            case.case
        );

        // And it SURVIVES: the read afterwards reports the same value, so a
        // client that set it does not read the setting back as unset.
        let read = ok(
            &router,
            "GetUserPoolMfaConfig",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        assert_eq!(
            read["WebAuthnConfiguration"], written,
            "case {:?}: the read reports the stored configuration, got {}",
            case.case, read["WebAuthnConfiguration"]
        );
    }

    // The boundary: a pool that stores NO passkey configuration has no setting to
    // report the default of, so the member is absent from its MFA configuration.
    let user_pool_id = pool(&router, "factor-unconfigured").await;
    let read = ok(
        &router,
        "GetUserPoolMfaConfig",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    assert_eq!(
        read.get("WebAuthnConfiguration"),
        None,
        "a pool with no passkey configuration reports none, got {read}"
    );
}
