// SPDX-License-Identifier: CC0-1.0

//! The device-SRP round over the credentials a confirmation registered, driven
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.InitiateAuth` /
//! `.AdminInitiateAuth` / `.RespondToAuthChallenge` /
//! `.AdminRespondToAuthChallenge`) across a rewrite of the pool's own
//! configuration.
//!
//! The rule under test: **a `DEVICE_PASSWORD_VERIFIER` claim derived from the
//! device password whose verifier `ConfirmDevice` registered — "a Secure Remote
//! Password (SRP) value that your application generates when you register a
//! user's device"
//! (`smithy_query(query="doc",shape="ConfirmDeviceRequest",member="DeviceSecretVerifierConfig")`)
//! — completes the sign-in on EVERY round it is answered on, because what the
//! claim is checked against is the device's own registered material and the
//! pool's device group key rather than anything a pool write carries;
//! `NotAuthorizedException` is the answer for a claim derived from ANOTHER device
//! password and for nothing that verifies.** Two consequences of that one rule
//! are asserted here:
//!
//! * a pool write that clears `DeviceConfiguration` and a later one that supplies
//!   it again change only the pool's own configuration — "when you provide a value
//!   for any property of `DeviceConfiguration`, you activate the device
//!   remembering for the user pool"
//!   (`smithy_query(query="doc",shape="UserPoolType",member="DeviceConfiguration")`)
//!   — so the confirmed device's registered verifier, its remembered status and
//!   the device group key its claim is signed over all survive the round trip and
//!   the IDENTICAL claim verifies again, while the round answered in between, with
//!   no device remembering activated at all, is refused for the pool's
//!   configuration;
//! * the `SALT` a challenge serves is the salt the device REGISTERED, in the bytes
//!   it registered it in, since the device folds its password into those bytes
//!   when it derives its verifier and again when it answers the claim.
//!
//! Each table row names the case it asserts and every assertion reports the actual
//! value. The first table's rows differ along which pair of operations drives the
//! round (the client-side pair and the administrative pair), along the device
//! password, along the `DeviceConfiguration` the pool is left with and along
//! whether the clearing write also rewrites another pool member; the second
//! table's rows differ along the SPELLING of the salt the device registers — the
//! leading zero bytes it carries and the first byte's top bit — which is what the
//! service serves back and the device hashes.
//!
//! The device half of every exchange is computed from the protocol itself, through
//! the one device half this crate holds ([`super::device_authentication`]), and
//! everything else is real: the pools, app clients, users and devices all come
//! from this service's own operations.

use serde_json::{json, Map, Value};

use super::device_authentication::{
    challenge_session, claim_signature, continued_challenge, DeviceCredentials, Driver, Fixture,
    CLAIM_TIMESTAMP, DEVICE_PASSWORD_VERIFIER, DEVICE_SRP_AUTH, INCORRECT_CREDENTIALS_MESSAGE,
    NOT_AUTHORIZED, REFUSED, USERNAME,
};
use super::software_token_setup::{
    app_client, dispatch, emulator, error_code, error_message, ok, ok_self_service, pool, Emulator,
    GOOD_PASSWORD,
};

/// The refusal every device operation of this service owes on a pool that
/// activated no device remembering at all, which is what the round answered
/// between the two pool writes earns.
const TRACKING_OFF: (&str, &str) = (
    "InvalidUserPoolConfigurationException",
    "Device tracking not currently enabled for this pool.",
);

/// A pool that remembers every device as soon as it is confirmed and asks for no
/// device challenge of its own: both properties of `DeviceConfiguration` are
/// supplied, which is what activates device remembering.
fn remembers_every_device() -> Value {
    json!({ "ChallengeRequiredOnNewDevice": false, "DeviceOnlyRememberedOnUserPrompt": false })
}

/// A pool that additionally lets a remembered device stand in for the user's
/// second factor: `ChallengeRequiredOnNewDevice` is "when true, a remembered
/// device can sign in with device authentication instead of SMS and time-based
/// one-time password (TOTP) factors for multi-factor authentication (MFA)"
/// (`smithy_query(query="doc",shape="DeviceConfigurationType",member="ChallengeRequiredOnNewDevice")`).
fn asks_for_device_authentication() -> Value {
    json!({ "ChallengeRequiredOnNewDevice": true, "DeviceOnlyRememberedOnUserPrompt": false })
}

/// One row of the rewrite table: which pair of operations drives the round, the
/// device password its verifier is derived from, a DIFFERENT device password
/// whose claim proves nothing, the configuration the pool is created with and the
/// one the second write supplies again, and whether the clearing write also
/// rewrites the pool's name.
struct RewriteCase {
    case: &'static str,
    driver: Driver,
    device_password: &'static str,
    other_password: &'static str,
    configured: fn() -> Value,
    restored: fn() -> Value,
    renames_the_pool: bool,
}

/// The rows differ along the pair that drives the round — the device's proof is
/// the same proof whichever pair carries it — along the device password, along
/// the device configuration the pool is left with, and along whether the write
/// that clears device remembering rewrites another member of the pool too.
const REWRITE_CASES: &[RewriteCase] = &[
    RewriteCase {
        case: "the client-side pair with the same configuration supplied again",
        driver: Driver::Client,
        device_password: "pw",
        other_password: "qw",
        configured: remembers_every_device,
        restored: remembers_every_device,
        renames_the_pool: false,
    },
    RewriteCase {
        case: "the client-side pair with a long device password and device authentication asked \
               for on the way back",
        driver: Driver::Client,
        device_password: "ΠΡΩΤΟΣ-device-password-0123456789-αβγ-!@#$%^&*()_+-=[]{}|;:,.<>?",
        other_password: "ΠΡΩΤΟΣ-device-password-0123456789-αβγ-!@#$%^&*()_+-=[]{}|;:,.<>",
        configured: remembers_every_device,
        restored: asks_for_device_authentication,
        renames_the_pool: false,
    },
    RewriteCase {
        case: "the administrative pair, with the pool renamed by the same write",
        driver: Driver::Admin,
        device_password: "another-device-password",
        other_password: "a-third-device-password",
        configured: asks_for_device_authentication,
        restored: asks_for_device_authentication,
        renames_the_pool: true,
    },
];

#[tokio::test]
async fn the_device_claim_verifies_again_once_device_remembering_is_supplied_again() {
    for (index, row) in REWRITE_CASES.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let fixture = device_fixture(
            &emulator,
            &format!("device-rewrite-pool-{index}"),
            (row.configured)(),
            row.device_password,
            registered_salt(case),
            case,
        )
        .await;
        let device_key = fixture.credentials.device_key.clone();

        // The control round: the device authenticates itself and the sign-in
        // completes.
        let token = completed_round(&emulator, row, &fixture, "control", case).await;
        let read = ok_self_service(&emulator, "GetUser", &json!({ "AccessToken": token })).await;
        assert_eq!(
            read["Username"].as_str(),
            Some(USERNAME),
            "case {case:?}: the token the device round issued names the user that signed in, got \
             {read}"
        );

        // A round STARTED while the pool still remembers devices, left waiting on
        // its first leg while the pool is rewritten.
        let pending = start_round(&emulator, row.driver, &fixture, case).await;
        let pending_session = challenge_session(case, DEVICE_SRP_AUTH, &pending);

        // The pool is rewritten with NO device configuration, which clears the
        // device remembering it had activated.
        let mut cleared = Map::new();
        cleared.insert("UserPoolId".to_string(), json!(fixture.user_pool_id));
        if row.renames_the_pool {
            cleared.insert(
                "PoolName".to_string(),
                json!(format!("device-rewrite-pool-{index}-renamed")),
            );
        }
        ok(&emulator, "UpdateUserPool", &Value::Object(cleared)).await;
        let described = describe(&emulator, &fixture).await;
        assert_eq!(
            described.get("DeviceConfiguration"),
            None,
            "case {case:?}: the rewritten pool reports no device configuration, got {described}"
        );

        // With no device remembering activated, the waiting round cannot be
        // answered at all: the refusal is the pool's configuration rather than
        // anything about the device or its claim.
        let exchange = fixture.credentials.exchange("while the pool tracks nothing");
        let refused = answer(
            &emulator,
            row.driver,
            &fixture,
            DEVICE_SRP_AUTH,
            Some(&pending_session),
            json!({ "DEVICE_KEY": device_key, "SRP_A": exchange.public_hex() }),
        )
        .await;
        assert_eq!(
            (refused.0, error_code(&refused.1), error_message(&refused.1)),
            (REFUSED, TRACKING_OFF.0, TRACKING_OFF.1),
            "case {case:?}: a pool that remembers no device runs no device round, got {} with {}",
            refused.0,
            refused.1
        );

        // And a sign-in that presents the same key completes on the user's own
        // credentials, since there is no device for the pool to challenge.
        let signed_in = start_round(&emulator, row.driver, &fixture, case).await;
        assert!(
            signed_in.get("ChallengeName").is_none()
                && signed_in["AuthenticationResult"]["AccessToken"]
                    .as_str()
                    .is_some_and(|token| !token.is_empty()),
            "case {case:?}: a pool that remembers no device challenges no sign-in for one, got \
             {signed_in}"
        );

        // Device remembering is supplied again, and nothing of the device's own
        // registration was ever part of the pool's configuration.
        ok(
            &emulator,
            "UpdateUserPool",
            &json!({
                "UserPoolId": fixture.user_pool_id,
                "DeviceConfiguration": (row.restored)(),
            }),
        )
        .await;
        let described = describe(&emulator, &fixture).await;
        assert_eq!(
            described["DeviceConfiguration"],
            (row.restored)(),
            "case {case:?}: the pool reports the device configuration supplied again, got \
             {described}"
        );

        // The IDENTICAL round, over the same registered device password, completes
        // again.
        let token = completed_round(&emulator, row, &fixture, "restored", case).await;
        let read = ok_self_service(&emulator, "GetUser", &json!({ "AccessToken": token })).await;
        assert_eq!(
            read["Username"].as_str(),
            Some(USERNAME),
            "case {case:?}: the round after the rewrite signs the same user in, got {read}"
        );
    }
}

/// One row of the salt table: the bytes the device's registration carries as its
/// salt, and what that spelling stands for.
struct SaltCase {
    case: &'static str,
    salt: &'static [u8],
}

/// The rows differ along the SPELLING of the registered salt: how many leading
/// zero bytes it carries and whether its first significant byte has the top bit
/// set, which is what a client library's own padding writes. Each is a salt the
/// device derived its verifier over, so each has to be served back as registered.
const SALT_CASES: &[SaltCase] = &[
    SaltCase {
        case: "a salt with no leading zero byte at all",
        salt: &[
            0x3f, 0x11, 0x92, 0x0a, 0x55, 0x6c, 0x77, 0xd1, 0x02, 0x9e, 0x43, 0x18, 0x64, 0xb5,
            0x7a, 0x20,
        ],
    },
    SaltCase {
        case: "a salt whose first byte is the highest with the top bit clear",
        salt: &[
            0x7f, 0xff, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98,
            0x76, 0x54,
        ],
    },
    SaltCase {
        case: "a salt a client's padding led with a zero byte, the next byte's top bit set",
        salt: &[
            0x00, 0x9c, 0x5a, 0x33, 0x18, 0x77, 0xe2, 0x41, 0x6b, 0x0d, 0x92, 0xa4, 0x35, 0xc8,
            0x1f, 0x60, 0x2b,
        ],
    },
    SaltCase {
        case: "a salt that simply begins with a zero byte, the next byte's top bit clear",
        salt: &[
            0x00, 0x3f, 0x5a, 0x33, 0x18, 0x77, 0xe2, 0x41, 0x6b, 0x0d, 0x12, 0xa4, 0x35, 0xc8,
            0x1f, 0x60,
        ],
    },
    SaltCase {
        case: "a salt that begins with two zero bytes",
        salt: &[
            0x00, 0x00, 0x12, 0x33, 0x18, 0x77, 0xe2, 0x41, 0x6b, 0x0d, 0x12, 0xa4, 0x35, 0xc8,
            0x1f, 0x60,
        ],
    },
];

#[tokio::test]
async fn the_claim_verifies_over_the_salt_bytes_the_device_registered() {
    for (index, row) in SALT_CASES.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let fixture = device_fixture(
            &emulator,
            &format!("device-salt-pool-{index}"),
            remembers_every_device(),
            "the-device-password",
            row.salt.to_vec(),
            case,
        )
        .await;
        let served = served_claim_challenge(&emulator, Driver::Client, &fixture, "salt", case).await;

        // The challenge serves the salt the device registered, in the bytes it
        // registered it in, which is what the device folds its password into.
        assert_eq!(
            served["SALT"].as_str(),
            Some(fixture.credentials.salt_hex().as_str()),
            "case {case:?}: the challenge serves the registered salt, got {served}"
        );

        // A claim derived from another device password proves nothing, and leaves
        // the exchange outstanding.
        let refused = answer_claim(
            &emulator,
            Driver::Client,
            &fixture,
            &served,
            "another-device-password",
            "salt",
            case,
        )
        .await;
        assert_eq!(
            (refused.0, error_code(&refused.1), error_message(&refused.1)),
            (REFUSED, NOT_AUTHORIZED, INCORRECT_CREDENTIALS_MESSAGE),
            "case {case:?}: a claim from another device password is refused, got {} with {}",
            refused.0,
            refused.1
        );

        // The claim derived from the REGISTERED device password, over the salt the
        // challenge served, completes the sign-in.
        let (status, payload) = answer_claim(
            &emulator,
            Driver::Client,
            &fixture,
            &served,
            "the-device-password",
            "salt",
            case,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the claim derived from the registered password completes the round, \
             got {status} with {payload}"
        );
        assert!(
            payload.get("ChallengeName").is_none(),
            "case {case:?}: a completed sign-in owes no further challenge, got {payload}"
        );
        let token = payload["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the completed round issues tokens, got {payload}")
            })
            .to_string();
        let read = ok_self_service(&emulator, "GetUser", &json!({ "AccessToken": token })).await;
        assert_eq!(
            read["Username"].as_str(),
            Some(USERNAME),
            "case {case:?}: the token the round issued names the user that signed in, got {read}"
        );
    }
}

/// The salt the rewrite table's devices register: sixteen bytes derived from the
/// row's own label, led with a zero byte, which is the spelling a client library's
/// padding writes for half the salts it draws.
fn registered_salt(case: &str) -> Vec<u8> {
    let mut salt = vec![0_u8];
    salt.extend_from_slice(&super::device_authentication::pseudo_random(case, 16));
    salt
}

/// Build the pool, its app client, its user and the one device of that user: the
/// pool carries `device_configuration`, the user holds a permanent password and no
/// second factor at all, and the device is confirmed with the credentials derived
/// from `device_password` and `salt`.
async fn device_fixture(
    emulator: &Emulator,
    name: &str,
    device_configuration: Value,
    device_password: &str,
    salt: Vec<u8>,
    case: &str,
) -> Fixture {
    let user_pool_id = pool(
        emulator,
        name,
        json!({ "DeviceConfiguration": device_configuration }),
    )
    .await;
    let client_id = app_client(emulator, &user_pool_id, "device-client", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    // The first sign-in presents no device key, so it is the one the pool mints a
    // device for.
    let bare = Fixture {
        user_pool_id: user_pool_id.clone(),
        client_id: client_id.clone(),
        credentials: DeviceCredentials::with_salt(
            String::new(),
            String::new(),
            String::new(),
            salt.clone(),
        ),
    };
    let signed_in = ok_self_service(
        emulator,
        "InitiateAuth",
        &Driver::Client.sign_in_body(&bare, json!({})),
    )
    .await;
    let result = &signed_in["AuthenticationResult"];
    let device_key = result["NewDeviceMetadata"]["DeviceKey"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a pool that remembers devices mints one, got {signed_in}")
        })
        .to_string();
    let device_group_key = result["NewDeviceMetadata"]["DeviceGroupKey"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the sign-in reports the device group, got {signed_in}")
        })
        .to_string();
    let access_token = result["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the first sign-in issues tokens, got {signed_in}"))
        .to_string();

    // The confirmation REGISTERS the credentials every later round of this device
    // is checked against.
    let credentials = DeviceCredentials::with_salt(
        device_group_key,
        device_key.clone(),
        device_password.to_string(),
        salt,
    );
    let confirmed = ok_self_service(
        emulator,
        "ConfirmDevice",
        &json!({
            "AccessToken": access_token,
            "DeviceKey": device_key,
            "DeviceName": "ada's phone",
            "DeviceSecretVerifierConfig": credentials.verifier_config(),
        }),
    )
    .await;
    assert_eq!(
        confirmed["UserConfirmationNecessary"].as_bool(),
        Some(false),
        "case {case:?}: a pool that remembers a device as soon as it is confirmed asks for no \
         prompt, got {confirmed}"
    );
    Fixture {
        user_pool_id,
        client_id,
        credentials,
    }
}

/// The pool as `DescribeUserPool` reports it.
async fn describe(emulator: &Emulator, fixture: &Fixture) -> Value {
    ok(
        emulator,
        "DescribeUserPool",
        &json!({ "UserPoolId": fixture.user_pool_id }),
    )
    .await["UserPool"]
        .clone()
}

/// Run one whole device round of `row` and return the access token it issued: the
/// claim derived from ANOTHER device password is refused first, and the one
/// derived from the registered password completes the sign-in.
async fn completed_round(
    emulator: &Emulator,
    row: &RewriteCase,
    fixture: &Fixture,
    label: &str,
    case: &str,
) -> String {
    let served = served_claim_challenge(emulator, row.driver, fixture, label, case).await;
    assert_eq!(
        served["SALT"].as_str(),
        Some(fixture.credentials.salt_hex().as_str()),
        "case {case:?}: the {label} round serves the registered salt, got {served}"
    );
    let refused = answer_claim(
        emulator,
        row.driver,
        fixture,
        &served,
        row.other_password,
        label,
        case,
    )
    .await;
    assert_eq!(
        (refused.0, error_code(&refused.1), error_message(&refused.1)),
        (REFUSED, NOT_AUTHORIZED, INCORRECT_CREDENTIALS_MESSAGE),
        "case {case:?}: the {label} round refuses a claim from another device password, got {} \
         with {}",
        refused.0,
        refused.1
    );
    let (status, payload) = answer_claim(
        emulator,
        row.driver,
        fixture,
        &served,
        row.device_password,
        label,
        case,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the {label} round completes on the registered device password, got \
         {status} with {payload}"
    );
    assert!(
        payload.get("ChallengeName").is_none(),
        "case {case:?}: the {label} round owes no further challenge, got {payload}"
    );
    payload["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the {label} round issues tokens, got {payload}"))
        .to_string()
}

/// Start a password sign-in that presents the device key, requiring that it is
/// served, and return its body.
async fn start_round(emulator: &Emulator, driver: Driver, fixture: &Fixture, case: &str) -> Value {
    let (status, payload) = dispatch(
        emulator,
        driver.initiate(),
        &driver.sign_in_body(
            fixture,
            json!({ "DEVICE_KEY": fixture.credentials.device_key }),
        ),
        driver.signed(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: {} must be served, got {status} with {payload}",
        driver.initiate()
    );
    payload
}

/// Start a round and answer its `DEVICE_SRP_AUTH` leg, returning the
/// `ChallengeParameters` of the `DEVICE_PASSWORD_VERIFIER` challenge it serves.
async fn served_claim_challenge(
    emulator: &Emulator,
    driver: Driver,
    fixture: &Fixture,
    label: &str,
    case: &str,
) -> Value {
    let routed = start_round(emulator, driver, fixture, case).await;
    let session = challenge_session(case, DEVICE_SRP_AUTH, &routed);
    let exchange = fixture.credentials.exchange(label);
    let (status, served) = answer(
        emulator,
        driver,
        fixture,
        DEVICE_SRP_AUTH,
        Some(&session),
        json!({
            "DEVICE_KEY": fixture.credentials.device_key,
            "SRP_A": exchange.public_hex(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the device's public value is answered with the claim challenge, got \
         {status} with {served}"
    );
    continued_challenge(case, DEVICE_PASSWORD_VERIFIER, &served);
    served["ChallengeParameters"].clone()
}

/// Answer the `DEVICE_PASSWORD_VERIFIER` challenge `served`, with the claim
/// `password` signs and no `Session` member — the challenge carries its
/// continuation in the block it served.
async fn answer_claim(
    emulator: &Emulator,
    driver: Driver,
    fixture: &Fixture,
    served: &Value,
    password: &str,
    label: &str,
    case: &str,
) -> (u16, Value) {
    let credentials = &fixture.credentials;
    let exchange = credentials.exchange(label);
    let server_public = parameter(case, served, "SRP_B");
    let salt = parameter(case, served, "SALT");
    let secret_block = parameter(case, served, "SECRET_BLOCK");
    let session_key = exchange.session_key(credentials, password, &server_public, &salt);
    let signature = claim_signature(&session_key, credentials, &secret_block, CLAIM_TIMESTAMP);
    answer(
        emulator,
        driver,
        fixture,
        DEVICE_PASSWORD_VERIFIER,
        None,
        json!({
            "DEVICE_KEY": credentials.device_key,
            "TIMESTAMP": CLAIM_TIMESTAMP,
            "PASSWORD_CLAIM_SECRET_BLOCK": secret_block,
            "PASSWORD_CLAIM_SIGNATURE": signature,
        }),
    )
    .await
}

/// Answer `challenge_name` with `responses` through `driver`, carrying `session`
/// only where one is given.
async fn answer(
    emulator: &Emulator,
    driver: Driver,
    fixture: &Fixture,
    challenge_name: &str,
    session: Option<&str>,
    responses: Value,
) -> (u16, Value) {
    let mut body = driver.respond_body(
        fixture,
        challenge_name,
        session.unwrap_or_default(),
        responses,
    );
    if session.is_none() {
        if let Some(members) = body.as_object_mut() {
            members.remove("Session");
        }
    }
    dispatch(emulator, driver.respond(), &body, driver.signed()).await
}

/// One `ChallengeParameters` entry the served challenge carried.
fn parameter(case: &str, served: &Value, name: &str) -> String {
    served[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge serves {name}, got {served}"))
        .to_string()
}
