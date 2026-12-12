// SPDX-License-Identifier: CC0-1.0

//! WHICH MFA activation a user that holds nothing for any factor is refused, over the wire,
//! driven exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.AdminSetUserMFAPreference`).
//!
//! The rule under test: **activating an MFA factor needs what that factor's own enrolment
//! asks for — the registered TOTP authenticator a one-time password is read from, which
//! "users must register … before they set this as their preferred MFA method"
//! (`smithy_query(query="doc",shape="SetUserMFAPreferenceRequest",member="SoftwareTokenMfaSettings")`),
//! and, for a factor whose code is delivered to an address, an address of that medium the
//! user HOLDS — so an activation the user holds nothing for is refused
//! `InvalidParameterException` (400) with "User does not have delivery config set to turn on
//! <the MFA type the request named>", leaving the user's activated factors and preferred
//! factor exactly as they were.** Whether the address has been PROVEN
//! (`phone_number_verified`, `email_verified`) is read where a code is actually delivered,
//! not at this write, so a user whose address is still unproven is enrolled. Turning a factor
//! OFF needs nothing, so it is served.
//!
//! Each row's pool stores no `SoftwareTokenMfaConfiguration`, which is what makes the
//! refusal above the delivery-configuration sentence: a pool that DOES turn TOTP MFA on has
//! that configuration in place and reports the user's own missing verification instead, which
//! `mfa_preference_software_token_precondition.rs` is the table for.
//!
//! The rows span what the rule generalises over: every `UserMFASettingList` value — "the
//! possible values in this list are `SMS_MFA`, `EMAIL_OTP`, and `SOFTWARE_TOKEN_MFA`"
//! (`smithy_query(query="shape",shape="UserMFASettingListType")`) — the software token, whose
//! enrolment is a registered authenticator rather than an address, and the two message
//! factors, what the user holds for a message-delivered factor (nothing, an unproven address,
//! a proven one), and whether the request also marks the factor as the preferred one. The
//! self-service twin of this write is held to the same rule, over the same three settings, in
//! `set_user_mfa_preference.rs`.
//!
//! The pools and users are real: they come from `CreateUserPool` and `AdminCreateUser`, and
//! what a refused request left behind is read back through `AdminGetUser`.
//!
//! Each table row names the case it asserts and every assertion reports the actual value.

use serde_json::{json, Map, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, pool, router};

/// The error code a request asking for an activation the user cannot receive carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The user every row sets a preference for: created with no contact attribute at all and
/// no registered authenticator, so no factor has anything to be enrolled with.
const USERNAME: &str = "mfa-preference-user";

/// The sentence an activation the user holds nothing the factor could be enrolled with is
/// refused with.
fn no_delivery_config(setting: &str) -> String {
    format!("User does not have delivery config set to turn on {setting}")
}

/// The request this write takes: the settings structure `member`, asking for `enabled` and
/// for the factor to be `preferred`, submitted for the one fixture user.
fn preference(user_pool_id: &str, member: &str, enabled: bool, preferred: bool) -> Value {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("Username".to_string(), json!(USERNAME));
    body.insert(
        member.to_string(),
        json!({ "Enabled": enabled, "PreferredMfa": preferred }),
    );
    Value::Object(body)
}

/// One row: the settings structure the request submits, the `UserMFASettingList` value it
/// names, whether it also asks for that factor to be preferred, and what the activation
/// earns.
struct Row {
    case: &'static str,
    /// The input member the factor is submitted on.
    member: &'static str,
    /// The `UserMFASettingList` value the factor is reported under, which the refusal names
    /// and which a served activation activates.
    setting: &'static str,
    preferred: bool,
    /// Whether the activation is REFUSED for the authenticator the model requires, or served
    /// and recorded.
    refused: bool,
}

#[tokio::test]
async fn which_activation_a_user_holding_nothing_for_any_factor_is_refused_for() {
    let router = router();
    let user_pool_id = pool(&router, "a pool whose user receives no factor", None).await;
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;

    let rows = [
        Row {
            case: "SMS message MFA for a user with no phone number",
            member: "SMSMfaSettings",
            setting: "SMS_MFA",
            preferred: false,
            refused: true,
        },
        Row {
            case: "email message MFA for a user with no email address",
            member: "EmailMfaSettings",
            setting: "EMAIL_OTP",
            preferred: false,
            refused: true,
        },
        Row {
            case: "software token MFA for a user with no registered authenticator",
            member: "SoftwareTokenMfaSettings",
            setting: "SOFTWARE_TOKEN_MFA",
            preferred: false,
            refused: true,
        },
        Row {
            case: "software token MFA asked for as the preferred factor as well",
            member: "SoftwareTokenMfaSettings",
            setting: "SOFTWARE_TOKEN_MFA",
            preferred: true,
            refused: true,
        },
        Row {
            case: "SMS message MFA asked for as the preferred factor as well",
            member: "SMSMfaSettings",
            setting: "SMS_MFA",
            preferred: true,
            refused: true,
        },
        Row {
            case: "email message MFA asked for as the preferred factor as well",
            member: "EmailMfaSettings",
            setting: "EMAIL_OTP",
            preferred: true,
            refused: true,
        },
    ];

    for row in rows {
        let body = preference(&user_pool_id, row.member, true, row.preferred);
        let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
        if row.refused {
            assert_eq!(
                (status, error_code(&payload)),
                (400, INVALID_PARAMETER),
                "case {:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}",
                row.case
            );
            let message = error_message(&payload);
            let expected = no_delivery_config(row.setting);
            assert_eq!(
                message, expected,
                "case {:?}: expected {expected:?}, got {message:?}",
                row.case
            );
        } else {
            assert_eq!(
                status, 200,
                "case {:?}: expected the activation to be served, got {status} with {payload}",
                row.case
            );
        }
        // What the write left behind, read back through the administrative read: a refused
        // request activates nothing, and a served one activates exactly the factor it named.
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
        if row.refused {
            assert!(
                !activated.contains(&row.setting),
                "case {:?}: a refused request activates nothing, got {read}",
                row.case
            );
        } else {
            assert!(
                activated.contains(&row.setting),
                "case {:?}: expected {:?} activated, got {read}",
                row.case,
                row.setting
            );
        }
        // Whatever this row asked for, the next row starts from a user holding nothing for
        // the factor it is about: the served rows above are turned back off.
        if !row.refused {
            let (status, payload) = call(
                &router,
                "AdminSetUserMFAPreference",
                &preference(&user_pool_id, row.member, false, false),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: turning the factor back off is served, got {status} with {payload}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn turning_a_factor_off_needs_no_delivery_configuration() {
    let router = router();
    let user_pool_id = pool(&router, "a pool whose user turns a factor off", None).await;
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;

    // The refusal above answers an ACTIVATION the user holds no delivery configuration for,
    // and not every write: the same user, asked to turn each factor off, is served, because a
    // factor that is off reaches nobody.
    for member in [
        "SMSMfaSettings",
        "EmailMfaSettings",
        "SoftwareTokenMfaSettings",
    ] {
        let body = preference(&user_pool_id, member, false, false);
        let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
        assert_eq!(
            status, 200,
            "case {member:?}: turning a factor off is served, got {status} with {payload}"
        );
    }
    let read: Value = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    assert!(
        read["UserMFASettingList"]
            .as_array()
            .is_none_or(|activated| activated.is_empty()),
        "a user that turned every factor off has none activated, got {read}"
    );
}

/// RULE, end to end: the ADDRESS the factor's code would be delivered to is the only thing
/// that changes between the refused call and the served one — the IDENTICAL activation is
/// refused while the user holds no address of that medium at all, and served once the address
/// is held, after which the factor is activated and preferred. The verification flag of that
/// address is never set by this test: proving the address is not what this write asks for.
///
/// One row per message-delivered factor, each naming the attribute the code is delivered to
/// ("the attribute name of the MFA option type. The only valid value is `phone_number`",
/// `MFAOptionType.AttributeName`, beside the email address the `EMAIL_OTP` code is sent to).
#[tokio::test]
async fn holding_the_address_turns_the_refused_activation_into_a_stored_preference() {
    // (case, settings member, UserMFASettingList value, attribute, verification flag, value)
    let rows = [
        (
            "SMS message MFA, delivered to the phone number the user holds",
            "SMSMfaSettings",
            "SMS_MFA",
            "phone_number",
            "phone_number_verified",
            "+15550100001",
        ),
        (
            "email message MFA, delivered to the email address the user holds",
            "EmailMfaSettings",
            "EMAIL_OTP",
            "email",
            "email_verified",
            "ada@example.test",
        ),
    ];
    for (case, member, setting, attribute, flag, value) in rows {
        let router = router();
        let user_pool_id = pool(&router, "a pool whose user gains an address", None).await;
        ok(
            &router,
            "AdminCreateUser",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": USERNAME,
                "MessageAction": "SUPPRESS",
            }),
        )
        .await;

        let body = preference(&user_pool_id, member, true, true);
        let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: no address of the medium activates nothing, got {status} with \
             {payload}"
        );
        let message = error_message(&payload);
        let expected = no_delivery_config(setting);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // The address alone, left UNPROVEN: the verification flag below stays off.
        ok(
            &router,
            "AdminUpdateUserAttributes",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": USERNAME,
                "UserAttributes": [{ "Name": attribute, "Value": value }],
            }),
        )
        .await;
        let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the identical call is served once the address is held, got \
             {status} with {payload}"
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
            (activated.clone(), read["PreferredMfaSetting"].as_str()),
            (vec![setting], Some(setting)),
            "case {case:?}: expected {setting:?} activated and preferred, got {read}"
        );
        let proven = read["UserAttributes"]
            .as_array()
            .map(|attributes| {
                attributes.iter().any(|attribute| {
                    attribute["Name"].as_str() == Some(flag)
                        && attribute["Value"].as_str() == Some("true")
                })
            })
            .unwrap_or_default();
        assert!(
            !proven,
            "case {case:?}: the address was never proven, got {read}"
        );
        // Proving the address afterwards changes nothing about the stored preference: the
        // enrolment was complete without it.
        ok(
            &router,
            "AdminUpdateUserAttributes",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": USERNAME,
                "UserAttributes": [{ "Name": flag, "Value": "true" }],
            }),
        )
        .await;
        let (status, payload) = call(&router, "AdminSetUserMFAPreference", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same call is served for a proven address too, got {status} \
             with {payload}"
        );
    }
}
