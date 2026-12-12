// SPDX-License-Identifier: CC0-1.0

//! WHAT a user has to hold for an administrative MFA enrolment to be served, over the wire,
//! driven exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.AdminSetUserMFAPreference`).
//!
//! The rule under test: **activating an MFA factor for a user needs only what that factor's
//! own enrolment asks for — an address of the medium the factor's code would be sent to for a
//! message-delivered factor, and the registered authenticator for the software token, which
//! "users must register … before they set this as their preferred MFA method"
//! (`smithy_query(query="doc",shape="SetUserMFAPreferenceRequest",member="SoftwareTokenMfaSettings")`)
//! — so an address the user merely HOLDS enrols the factor: neither the proof of that address
//! (`phone_number_verified`, `email_verified`) nor the user's own confirmation status gates
//! this write, both being read where a code is actually delivered or a sign-in is actually
//! attempted. The write answers HTTP 200 with an empty body
//! (`smithy_query(query="operation",operation="AdminSetUserMFAPreference")` models no output
//! member), after which `AdminGetUser` reports the factor under `UserMFASettingList` and,
//! where the request asked for it, under `PreferredMfaSetting`; a factor the user holds
//! NOTHING for is refused `InvalidParameterException` (400) naming the
//! `UserMFASettingList` value the request asked for, with nothing activated.**
//!
//! The rows span what the rule generalises over: which factor the request configures (the two
//! message-delivered ones and the software token, the three `UserMFASettingList` values —
//! "the possible values in this list are `SMS_MFA`, `EMAIL_OTP`, and `SOFTWARE_TOKEN_MFA`",
//! `smithy_query(query="shape",shape="UserMFASettingListType")`), what the user holds for it
//! (nothing, an address whose verification flag is off, an address that flag proves), whether
//! that user is CONFIRMED or still has to change its password, and whether the request also
//! asks for the factor to be the preferred one.
//!
//! The pools, users and statuses are real: they come from `CreateUserPool`, `AdminCreateUser`
//! and `AdminSetUserPassword`, and what each write left behind is read back through
//! `AdminGetUser`.
//!
//! Each table row names the case it asserts and every assertion reports the actual value.

use serde_json::{json, Map, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, pool, router};

/// The error code an activation the user holds nothing for carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The user every row enrols.
const USERNAME: &str = "mfa-enrolment-user";

/// A password satisfying a default pool's policy, which is what CONFIRMS a user.
const PERMANENT_PASSWORD: &str = "Passw0rd!2024";

/// The status `AdminCreateUser` leaves a user in until a password is set for it, and the one
/// a permanent password moves it to (`AdminSetUserPassword` in this service's model).
const UNCONFIRMED_STATUS: &str = "FORCE_CHANGE_PASSWORD";
const CONFIRMED_STATUS: &str = "CONFIRMED";

/// What the user holds for the factor the row configures.
#[derive(Clone, Copy, Debug)]
enum Held {
    /// Nothing at all: no address of the medium, no registered authenticator.
    Nothing,
    /// The address `(attribute, value)` the factor's code would be sent to, with the flag
    /// that proves it left off.
    Address(&'static str, &'static str),
    /// The same address, plus the `(flag)` that proves it.
    ProvenAddress(&'static str, &'static str, &'static str),
}

/// One row: the settings structure the request submits, what the user holds for that factor,
/// what status the user is in, and what the write earns.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    /// The input member the factor is submitted on.
    member: &'static str,
    /// The `UserMFASettingList` value the factor is reported under.
    setting: &'static str,
    held: Held,
    /// Whether a permanent password has confirmed the user.
    confirmed: bool,
    /// Whether the request also asks for the factor to be the preferred one.
    preferred: bool,
    /// Whether the enrolment is served and stored, or refused for what the factor needs.
    served: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "SMS MFA preferred for an unconfirmed user whose phone number is unproven",
        member: "SMSMfaSettings",
        setting: "SMS_MFA",
        held: Held::Address("phone_number", "+15550100001"),
        confirmed: false,
        preferred: true,
        served: true,
    },
    Row {
        case: "SMS MFA preferred for a confirmed user whose phone number is unproven",
        member: "SMSMfaSettings",
        setting: "SMS_MFA",
        held: Held::Address("phone_number", "+15550100002"),
        confirmed: true,
        preferred: true,
        served: true,
    },
    Row {
        case: "SMS MFA activated without a preference, the phone number proven",
        member: "SMSMfaSettings",
        setting: "SMS_MFA",
        held: Held::ProvenAddress("phone_number", "+15550100003", "phone_number_verified"),
        confirmed: true,
        preferred: false,
        served: true,
    },
    Row {
        case: "SMS MFA for an unconfirmed user holding no phone number at all is refused",
        member: "SMSMfaSettings",
        setting: "SMS_MFA",
        held: Held::Nothing,
        confirmed: false,
        preferred: true,
        served: false,
    },
    Row {
        case: "email message MFA activated for an unconfirmed user whose address is unproven",
        member: "EmailMfaSettings",
        setting: "EMAIL_OTP",
        held: Held::Address("email", "ada@example.test"),
        confirmed: false,
        preferred: false,
        served: true,
    },
    Row {
        case: "email message MFA preferred for a confirmed user whose address is unproven",
        member: "EmailMfaSettings",
        setting: "EMAIL_OTP",
        held: Held::Address("email", "grace@example.test"),
        confirmed: true,
        preferred: true,
        served: true,
    },
    Row {
        case: "email message MFA preferred for a confirmed user whose address is proven",
        member: "EmailMfaSettings",
        setting: "EMAIL_OTP",
        held: Held::ProvenAddress("email", "edsger@example.test", "email_verified"),
        confirmed: true,
        preferred: true,
        served: true,
    },
    Row {
        case: "email message MFA for a confirmed user holding no address at all is refused",
        member: "EmailMfaSettings",
        setting: "EMAIL_OTP",
        held: Held::Nothing,
        confirmed: true,
        preferred: false,
        served: false,
    },
    Row {
        case: "software token MFA for a user that registered no authenticator is refused, \
               whatever address it holds",
        member: "SoftwareTokenMfaSettings",
        setting: "SOFTWARE_TOKEN_MFA",
        held: Held::ProvenAddress("phone_number", "+15550100004", "phone_number_verified"),
        confirmed: true,
        preferred: true,
        served: false,
    },
];

/// The `UserAttributes` `AdminCreateUser` gives the row's user.
fn attributes(held: Held) -> Value {
    match held {
        Held::Nothing => json!([]),
        Held::Address(attribute, value) => json!([{ "Name": attribute, "Value": value }]),
        Held::ProvenAddress(attribute, value, flag) => json!([
            { "Name": attribute, "Value": value },
            { "Name": flag, "Value": "true" },
        ]),
    }
}

/// The request this write takes: the settings structure `member`, activating the factor and
/// asking for it to be `preferred`.
fn preference(user_pool_id: &str, member: &str, preferred: bool) -> Value {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("Username".to_string(), json!(USERNAME));
    body.insert(
        member.to_string(),
        json!({ "Enabled": true, "PreferredMfa": preferred }),
    );
    Value::Object(body)
}

/// The sentence an activation the user holds nothing for is refused with.
fn no_delivery_config(setting: &str) -> String {
    format!("User does not have delivery config set to turn on {setting}")
}

#[tokio::test]
async fn what_a_user_has_to_hold_for_an_mfa_enrolment_to_be_served() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router();
        let user_pool_id = pool(&router, &format!("enrolment-pool-{index}"), None).await;
        ok(
            &router,
            "AdminCreateUser",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": USERNAME,
                "MessageAction": "SUPPRESS",
                "UserAttributes": attributes(row.held),
            }),
        )
        .await;
        if row.confirmed {
            ok(
                &router,
                "AdminSetUserPassword",
                &json!({
                    "UserPoolId": user_pool_id,
                    "Username": USERNAME,
                    "Password": PERMANENT_PASSWORD,
                    "Permanent": true,
                }),
            )
            .await;
        }
        // The status dimension of the table is real rather than asserted of itself: the row
        // that expects an unconfirmed user gets one.
        let expected_status = if row.confirmed {
            CONFIRMED_STATUS
        } else {
            UNCONFIRMED_STATUS
        };
        let before = ok(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
        )
        .await;
        let status = before["UserStatus"].as_str();
        assert_eq!(
            status,
            Some(expected_status),
            "case {case:?}: expected the user in {expected_status:?}, got {status:?}"
        );

        let body = preference(&user_pool_id, row.member, row.preferred);
        let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
        if row.served {
            // A success is HTTP 200 with an empty body: this operation models no output
            // member of its own.
            assert_eq!(
                (status, payload.clone()),
                (200, json!({})),
                "case {case:?}: expected a 200 with an empty body, got {status} with {payload}"
            );
        } else {
            assert_eq!(
                (status, error_code(&payload)),
                (400, INVALID_PARAMETER),
                "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
            );
            let message = error_message(&payload);
            let expected = no_delivery_config(row.setting);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }

        // What the write asserted is the preference a LATER read of the same user renders.
        let read = ok(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
        )
        .await;
        let activated: Vec<&str> = read["UserMFASettingList"]
            .as_array()
            .map(|settings| settings.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let preferred = read["PreferredMfaSetting"].as_str();
        let expected_activated: Vec<&str> = if row.served {
            vec![row.setting]
        } else {
            Vec::new()
        };
        let expected_preferred = if row.served && row.preferred {
            Some(row.setting)
        } else {
            None
        };
        assert_eq!(
            (activated, preferred),
            (expected_activated.clone(), expected_preferred),
            "case {case:?}: expected the stored MFA state to be \
             {expected_activated:?} preferring {expected_preferred:?}, got {read}"
        );
    }
}

/// RULE, end to end: proving the address afterwards adds nothing — the factor the unproven
/// address already enrolled stays exactly as it was, and the SAME call is served again.
#[tokio::test]
async fn proving_the_address_leaves_the_stored_enrolment_as_it_was() {
    let router = router();
    let user_pool_id = pool(&router, "an enrolment that is proven later", None).await;
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [{ "Name": "phone_number", "Value": "+15550100005" }],
        }),
    )
    .await;
    let body = preference(&user_pool_id, "SMSMfaSettings", true);
    let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
    assert_eq!(
        (status, payload.clone()),
        (200, json!({})),
        "an unproven address enrols the factor, got {status} with {payload}"
    );

    ok(
        &router,
        "AdminUpdateUserAttributes",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [{ "Name": "phone_number_verified", "Value": "true" }],
        }),
    )
    .await;
    let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
    assert_eq!(
        (status, payload.clone()),
        (200, json!({})),
        "the same call is served for a proven address, got {status} with {payload}"
    );
    let read = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    let activated: Vec<&str> = read["UserMFASettingList"]
        .as_array()
        .map(|settings| settings.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        (activated, read["PreferredMfaSetting"].as_str()),
        (vec!["SMS_MFA"], Some("SMS_MFA")),
        "the stored enrolment is unchanged by the proof, got {read}"
    );
}
