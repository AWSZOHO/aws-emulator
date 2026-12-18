// SPDX-License-Identifier: CC0-1.0

//! Whether AppConfig MAY invoke the AWS Lambda function a configuration profile's `LAMBDA`
//! validator names.
//!
//! A `LAMBDA` validator's verdict comes from a function AppConfig invokes for the account
//! ([`super::validators`]), and AppConfig makes that invocation as its OWN service principal
//! ([`super::alarm_monitors::SERVICE_PRINCIPAL`]) rather than as the caller: nothing of the
//! caller's own permissions reaches it. So the permission has to come from the FUNCTION's
//! resource-based policy — the document `lambda:AddPermission` writes — and a function whose
//! policy grants that principal no [`INVOKE_FUNCTION_ACTION`] is a function AppConfig cannot
//! invoke. The call such a validator gates is then refused rather than reported validated,
//! because no check was ever performed on the configuration.
//!
//! Both readings are taken from AWS Lambda ITSELF over the in-process callback, through the
//! one client this crate reaches Lambda with
//! ([`super::extension_actions::lambda_api`]): which function the validator's `Content`
//! names, and what that function's policy allows. The decision the policy gives is the
//! workspace's ONE evaluation of an IAM policy document
//! (`service_common::iam_authorization`) rather than a second reading of that grammar here,
//! exactly as a monitor role's trust policy is read ([`super::alarm_monitors`]).
//!
//! A read that establishes nothing grounds no refusal ([`InvocationGrant::Unanswered`]): an
//! emulator with no AWS Lambda mounted beside AppConfig answers nothing about the function,
//! so the invocation is attempted and whatever it answers is the verdict — a refusal for a
//! grant nothing could be read would be a permission decision this service never took.
//!
//! The condition context is the one every call AppConfig makes as its service principal
//! carries: the account the configuration profile belongs to and the ARN of the profile the
//! invocation is made for — the two confused-deputy keys a grant to a service principal is
//! scoped by.

use ::service_common::iam_authorization::{resource_decision, Decision, Request};

use super::alarm_monitors::SERVICE_PRINCIPAL;
use super::extension_actions::lambda_api;

/// The IAM action invoking a validator's function is performed under, which is what the
/// function's resource-based policy has to allow the AppConfig service principal.
///
/// The IAM Service Authorization Reference publishes `lambda:InvokeFunction` for the
/// synchronous invocation a validator is run with ("Actions defined by AWS Lambda"), and it
/// is the action the AppConfig User Guide's validator step grants with
/// `lambda:AddPermission`.
const INVOKE_FUNCTION_ACTION: &str = "lambda:InvokeFunction";

/// The code AWS Lambda answers for a function this account does not hold, and for a function
/// that carries no resource-based policy at all — the two readings that each leave AppConfig
/// with nothing it may invoke.
const LAMBDA_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The condition key naming the account whose AppConfig invokes, and the one naming the
/// resource of AppConfig's the invocation is made for. IAM compares a condition key's NAME
/// case-insensitively, so one spelling serves a policy written in any of them.
const SOURCE_ACCOUNT_KEY: &str = "AWS:SourceAccount";
/// See [`SOURCE_ACCOUNT_KEY`].
const SOURCE_ARN_KEY: &str = "AWS:SourceArn";

/// What the function behind a `LAMBDA` validator says about AppConfig invoking it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvocationGrant {
    /// The `Content` names a function of this account and that function's own policy allows
    /// the AppConfig service principal to invoke it.
    Permitted,
    /// AppConfig may not invoke it: the `Content` names no function of this account, or the
    /// function carries no policy admitting AppConfig.
    Denied,
    /// AWS Lambda established nothing — it answered neither about the function nor that it
    /// holds none — so there is nothing for this decision to read.
    Unanswered,
}

/// What the function `function` says about AppConfig invoking it as a validator, read from
/// AWS Lambda over the in-process callback.
///
/// `function` is the validator's `Content`, "the Amazon Resource Name (ARN) of an Lambda
/// function", and `source_arn` is the ARN of the configuration profile the invocation is
/// made for, for a policy that scopes its grant to it.
pub async fn invocation_grant(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    function: &str,
    source_arn: &str,
) -> InvocationGrant {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let client = lambda_api(callback, region);
    // Which function the `Content` names is AWS Lambda's own answer about it, and the ARN
    // Lambda reports for it is the resource the function's policy grants on.
    let function_arn = match client
        .get_function_configuration()
        .function_name(function)
        .send()
        .await
    {
        Ok(answer) => match answer.function_arn {
            Some(arn) => arn,
            // Lambda answered without naming the function it answered about, so nothing
            // about the grant has been established.
            None => return InvocationGrant::Unanswered,
        },
        Err(error) => {
            return match error.code() {
                Some(LAMBDA_RESOURCE_NOT_FOUND) => InvocationGrant::Denied,
                _ => InvocationGrant::Unanswered,
            }
        }
    };
    // AppConfig invokes as its own service principal, so the grant has to come from the
    // function's own resource-based policy.
    let document = match client.get_policy().function_name(function).send().await {
        Ok(answer) => answer.policy.unwrap_or_default(),
        Err(error) => {
            return match error.code() {
                // A function carrying no policy at all allows AppConfig nothing.
                Some(LAMBDA_RESOURCE_NOT_FOUND) => InvocationGrant::Denied,
                _ => InvocationGrant::Unanswered,
            }
        }
    };
    if policy_admits_appconfig(&document, &function_arn, source_arn) {
        InvocationGrant::Permitted
    } else {
        InvocationGrant::Denied
    }
}

/// Whether the resource-based policy `document` in force on the function `function_arn`
/// allows the AppConfig service principal to invoke it for the configuration profile
/// `source_arn`.
///
/// Decided by the shared IAM evaluation, in the condition context a call AppConfig makes as
/// its service principal carries.
pub fn policy_admits_appconfig(document: &str, function_arn: &str, source_arn: &str) -> bool {
    let principals = [SERVICE_PRINCIPAL.to_string()];
    let context = [
        (
            SOURCE_ACCOUNT_KEY.to_string(),
            ::engine::emulator_account_id().to_string(),
        ),
        (SOURCE_ARN_KEY.to_string(), source_arn.to_string()),
    ];
    let request =
        Request::new(INVOKE_FUNCTION_ACTION, function_arn, &principals).with_context(&context);
    resource_decision(document, &request) == Decision::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The function every case below is about, and the configuration profile the invocation
    /// would be made for.
    const FUNCTION_ARN: &str = "arn:aws:lambda:us-east-1:000000000000:function:validator";
    /// See [`FUNCTION_ARN`].
    const PROFILE_ARN: &str =
        "arn:aws:appconfig:us-east-1:000000000000:application/abc1234/configurationprofile/def5678";

    /// One statement of a function's resource-based policy, as `AddPermission` writes one:
    /// the principal it grants to, the action, the resource and any condition.
    fn policy(
        principal: &str,
        action: &str,
        resource: &str,
        condition: ::serde_json::Value,
    ) -> String {
        let mut statement = ::serde_json::json!({
            "Sid": "AllowExecutionFromAppConfig",
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": action,
            "Resource": resource,
        });
        if !condition.is_null() {
            statement["Condition"] = condition;
        }
        ::serde_json::json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
    }

    /// A function's policy admits AppConfig's invocation exactly when a statement grants the
    /// AppConfig service principal `lambda:InvokeFunction` on that function: the rows differ
    /// along the principal granted to, the action granted, the resource granted on and the
    /// condition the grant is scoped by (none, the account, the profile's own ARN, another
    /// account's).
    #[test]
    fn a_functions_policy_decides_whether_appconfig_may_invoke_it() {
        let account = ::engine::emulator_account_id();
        let cases: [(&str, String, bool); 9] = [
            (
                "the documented grant, unconditioned",
                policy(
                    SERVICE_PRINCIPAL,
                    INVOKE_FUNCTION_ACTION,
                    FUNCTION_ARN,
                    ::serde_json::Value::Null,
                ),
                true,
            ),
            (
                "the documented grant, scoped to this account",
                policy(
                    SERVICE_PRINCIPAL,
                    INVOKE_FUNCTION_ACTION,
                    FUNCTION_ARN,
                    ::serde_json::json!({ "StringEquals": { "AWS:SourceAccount": account } }),
                ),
                true,
            ),
            (
                "the documented grant, scoped to the profile it is made for",
                policy(
                    SERVICE_PRINCIPAL,
                    INVOKE_FUNCTION_ACTION,
                    FUNCTION_ARN,
                    ::serde_json::json!({ "ArnLike": { "AWS:SourceArn": PROFILE_ARN } }),
                ),
                true,
            ),
            (
                "a grant of every Lambda action",
                policy(
                    SERVICE_PRINCIPAL,
                    "lambda:*",
                    FUNCTION_ARN,
                    ::serde_json::Value::Null,
                ),
                true,
            ),
            (
                "a grant to another service principal",
                policy(
                    "config.amazonaws.com",
                    INVOKE_FUNCTION_ACTION,
                    FUNCTION_ARN,
                    ::serde_json::Value::Null,
                ),
                false,
            ),
            (
                "a grant of another action",
                policy(
                    SERVICE_PRINCIPAL,
                    "lambda:GetFunction",
                    FUNCTION_ARN,
                    ::serde_json::Value::Null,
                ),
                false,
            ),
            (
                "a grant on another function",
                policy(
                    SERVICE_PRINCIPAL,
                    INVOKE_FUNCTION_ACTION,
                    "arn:aws:lambda:us-east-1:000000000000:function:other",
                    ::serde_json::Value::Null,
                ),
                false,
            ),
            (
                "a grant scoped to another account",
                policy(
                    SERVICE_PRINCIPAL,
                    INVOKE_FUNCTION_ACTION,
                    FUNCTION_ARN,
                    ::serde_json::json!({
                        "StringEquals": { "AWS:SourceAccount": "210987654321" }
                    }),
                ),
                false,
            ),
            (
                "a grant scoped to another profile",
                policy(
                    SERVICE_PRINCIPAL,
                    INVOKE_FUNCTION_ACTION,
                    FUNCTION_ARN,
                    ::serde_json::json!({
                        "ArnLike": {
                            "AWS:SourceArn":
                                "arn:aws:appconfig:us-east-1:000000000000:application/zzz9999/configurationprofile/yyy8888"
                        }
                    }),
                ),
                false,
            ),
        ];
        for (case, document, expected) in cases {
            let allowed = policy_admits_appconfig(&document, FUNCTION_ARN, PROFILE_ARN);
            assert_eq!(
                allowed, expected,
                "case {case:?}: expected the invocation to be allowed={expected}, got \
                 {allowed} for {document}"
            );
        }
    }

    /// A function carrying no policy at all, and a document that is not a policy, allow
    /// AppConfig nothing — the default deny, rather than a grant read out of text that
    /// states none.
    #[test]
    fn a_function_with_no_readable_policy_allows_appconfig_nothing() {
        for (case, document) in [
            ("no policy at all", ""),
            ("not a policy", "{}"),
            ("a policy holding no statement", r#"{"Statement":[]}"#),
        ] {
            let allowed = policy_admits_appconfig(document, FUNCTION_ARN, PROFILE_ARN);
            assert!(
                !allowed,
                "case {case:?}: expected the invocation to be denied, got allowed={allowed}"
            );
        }
    }
}
