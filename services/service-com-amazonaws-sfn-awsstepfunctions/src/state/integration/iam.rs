// SPDX-License-Identifier: CC0-1.0

//! AWS Identity and Access Management's own wire facts, reached for the reason Amazon
//! RDS's and AWS Account Management's are: a caller names an operation of it through the
//! AWS SDK integration FAMILY, and nothing else.
//!
//! AWS publishes no OPTIMIZED integration for this service, so
//! `arn:aws:states:::iam:<action>` names no `Task` state's work — only the family's own
//! `aws-sdk:iam:<operation>` does, which is also how Amazon EventBridge Scheduler's
//! UNIVERSAL target names a call ([`super::aws_sdk_call`]). Its entry is therefore kept
//! out of [`super::APIS`], the table the optimized family is looked up in, and lives here,
//! so the one concern sits in one file.
//!
//! Its protocol is `awsQuery`: the operation is named in an `Action` form field beside the
//! service's API version and the input's members are further fields
//! ([`super::Wire::Query`]), so every operation it models is reachable without a
//! per-operation binding — which is what a `Task` state, and the `TestState` that runs one
//! state of a definition, performs for any `aws-sdk:iam:<operation>` a definition names.

use super::*;

/// This service's ARN namespace, its signing name and its endpoint prefix, which are the
/// same label.
pub(super) const IAM_NAMESPACE: &str = "iam";

/// AWS Identity and Access Management, for the calls this crate makes to it: a `Task`
/// state whose `Resource` names one of its operations through the AWS SDK integration
/// family, and an EventBridge Scheduler universal target that names one the same way.
///
/// `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/
/// com-amazonaws-iam-awsidentitymanagementv20100508.json`
/// (`smithy_query(query="service_info")`): awsQuery, sigv4Name `iam`, endpointPrefix
/// `iam`, arnNamespace `iam`, sdkId `IAM`, version `2010-05-08`, service shape
/// `AWSIdentityManagementV20100508`.
pub(super) static IAM_API: Api = Api {
    namespace: IAM_NAMESPACE,
    action_prefix: None,
    signing_name: IAM_NAMESPACE,
    endpoint_prefix: IAM_NAMESPACE,
    wire: Wire::Query {
        version: "2010-05-08",
        // No `(code, shape)` pair is stated for this service: every error of its model is
        // bound to the query code that is its own shape name without the `Exception`
        // suffix the shape carries (`NoSuchEntityException` -> `NoSuchEntity`,
        // `ServiceFailureException` -> `ServiceFailure`, `InvalidInputException` ->
        // `InvalidInput`, `smithy_query(query="operation",operation="GetRole,ListRoles,
        // ListAttachedRolePolicies")`), which the suffix rule already names a class for
        // ([`Api::exception_of`]).
        exceptions: &[],
    },
    sdk_id: "IAM",
    // No optimized `Resource` names this service, so only the AWS SDK family's name for it
    // is ever read; it is stated because an entry states the service's own names rather
    // than only the ones one caller reaches.
    error_prefix: "IAM",
    // The AWS SDK names the service `Iam`, which its own `Iam` client carries — the SDK id
    // with the capitalisation that SDK gives it, and the family's own token for it is that
    // id lower-cased.
    sdk_error_prefix: "Iam",
    // The client class `AmazonIdentityManagementClient`, whose base exception is
    // `AmazonIdentityManagementException`; the model's service shape carries the API's own
    // date (`AWSIdentityManagementV20100508`), which the SDK's names do not.
    sdk_client: "AmazonIdentityManagement",
    sdk_exception: "AmazonIdentityManagementException",
    // No operation of this service models an access error of its own — the reads and
    // writes of an entity declare only this service's own faults (`NoSuchEntityException`,
    // `ServiceFailureException`, `InvalidInputException`, `LimitExceededException`,
    // `smithy_query(query="operation")`) — so a call its caller may not make is answered by
    // AWS's authorization layer in the terms a QUERY-protocol service answers it in: the
    // Query code for an unauthorized call, under a Forbidden, which is also what this
    // emulator's own IAM service answers one with.
    access_denied_status: TARGET_FORBIDDEN_STATUS,
    access_denied_code: QUERY_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    // `GetRole`'s input: `RoleName`; its output: `Role`, whose own members are `Path`,
    // `RoleName`, `RoleId`, `Arn`, `CreateDate`, `AssumeRolePolicyDocument`,
    // `Description`, `MaxSessionDuration`, `PermissionsBoundary`, `Tags` and
    // `RoleLastUsed`. Every member of this model is plain PascalCase words, so folding the
    // first character is the whole difference between the two spellings of one.
    member_case: MemberCase::Pascal,
    // Its model declares the `awsQuery` protocol itself rather than the compatibility
    // modifier, so an error of it is named by its own query code and there is no second
    // name to ask for.
    query_compatible: false,
    models_errors: true,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The AWS SDK family's `Resource` names this service by its SDK id lower-cased, and
    /// every operation of it is reachable: its protocol names the operation in a form
    /// field rather than in a per-operation binding, so no operation needs an entry of its
    /// own.
    #[test]
    fn the_family_names_this_service_by_its_sdk_id() {
        assert_eq!(
            IAM_API.sdk_token(),
            IAM_NAMESPACE,
            "the family's token for this service is its SDK id lower-cased, got {:?}",
            IAM_API.sdk_token()
        );
        assert!(
            matches!(IAM_API.wire, Wire::Query { .. }),
            "this service's requests are form fields, so every operation it models is \
             reachable"
        );
    }
}
