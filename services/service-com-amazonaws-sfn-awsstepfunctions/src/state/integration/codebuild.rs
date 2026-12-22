// SPDX-License-Identifier: CC0-1.0

//! AWS CodeBuild's own wire facts, for the call this emulator makes to it: the build start a
//! caller names through the AWS SDK integration FAMILY.
//!
//! `arn:aws:states:::aws-sdk:codebuild:startBuild` names that call, and so does Amazon
//! EventBridge Scheduler's target for the same build start — its UNIVERSAL target, written
//! the same way, and its TEMPLATED CodeBuild target, which names the project and resolves the
//! call here ([`super::aws_sdk_call`]). The entry is carried in [`super::AWS_SDK_APIS`]
//! rather than in [`super::APIS`], the table the OPTIMIZED family is looked up in: AWS
//! publishes an optimized `codebuild` integration, with the run-a-job pattern that reports
//! and stops the build it started, and this emulator makes no call for it — so
//! `arn:aws:states:::codebuild:<action>` still names work nothing was run for
//! ([`super::read`]), as a `Resource` of a service with no entry in that table does.
//!
//! Its protocol is `awsJson1_1`, so every operation it models takes the same request shape
//! and the action of a `Resource` names the operation: there are no per-operation bindings to
//! state.

use super::*;

/// This service's ARN namespace, its signing name and its endpoint prefix, which are the same
/// label.
pub(super) const CODEBUILD_NAMESPACE: &str = "codebuild";

/// The `<namespace>:<action>` an integration call on the build start is keyed by, which is the
/// key its [`super::TARGET_RESOURCES`] entry is carried under — the key the AWS SDK family's
/// `aws-sdk:codebuild:startBuild`, and a schedule's target naming the same call, resolve to
/// ([`super::read`]).
pub(super) const CODEBUILD_START_BUILD_INTEGRATION: &str = "codebuild:startBuild";

/// The member of the build start's request that names the project the call acts on, as that
/// model spells it — "the name of the CodeBuild build project to start running a build",
/// `StartBuildInput`'s one `@required` member
/// (`smithy_query(query="operation",operation="StartBuild",model_path="services/
/// service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/
/// com-amazonaws-codebuild-codebuild-20161006.json")`).
pub(super) const CODEBUILD_PROJECT_NAME_MEMBER: &str = "projectName";

/// A build PROJECT, named by the `projectName` the build start takes.
///
/// The member is the project's name rather than its ARN, and that ARN writes the name under
/// the `project` resource type, which is the form AWS CodeBuild mints and reports
/// (`service-com-amazonaws-codebuild-codebuild-20161006`'s `state::project_arn`), so the
/// resource an access request over one is taken on is minted from it.
pub(super) const CODEBUILD_PROJECT: TargetNaming = TargetNaming::Named {
    service: CODEBUILD_NAMESPACE,
    prefix: "project/",
};

/// AWS CodeBuild, for the calls this crate makes to it: a `Task` state whose `Resource` names
/// one of its operations through the AWS SDK integration family, and an EventBridge Scheduler
/// target that names the build start.
///
/// `services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/
/// com-amazonaws-codebuild-codebuild-20161006.json`
/// (`smithy_query(query="service_info")`): awsJson1_1, sigv4Name `codebuild`, endpointPrefix
/// `codebuild`, arnNamespace `codebuild`, sdkId `CodeBuild`, service shape
/// `CodeBuild_20161006`.
pub(super) static CODEBUILD_API: Api = Api {
    namespace: CODEBUILD_NAMESPACE,
    action_prefix: None,
    signing_name: CODEBUILD_NAMESPACE,
    endpoint_prefix: CODEBUILD_NAMESPACE,
    wire: Wire::Json {
        target_prefix: "CodeBuild_20161006",
        version: "1.1",
    },
    sdk_id: "CodeBuild",
    error_prefix: "CodeBuild",
    // The AWS SDK names the service `CodeBuild`, which its own `CodeBuild` client carries.
    sdk_error_prefix: "CodeBuild",
    // The client class `AWSCodeBuildClient`, whose base exception is `AWSCodeBuildException`;
    // the model's service shape carries the API's date (`CodeBuild_20161006`), which the SDK's
    // own names do not.
    sdk_client: "AWSCodeBuild",
    sdk_exception: "AWSCodeBuildException",
    // `StartBuild` models only this service's own account-limit, input and not-found faults
    // and no access error at all (`smithy_query(query="operation",operation="StartBuild")` on
    // that model), so a call its caller may not make is answered by AWS's authorization layer
    // in the terms this service's own front door words it in: the AWS-common code, under a
    // Forbidden.
    access_denied_status: TARGET_FORBIDDEN_STATUS,
    access_denied_code: COMMON_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    // `StartBuild`'s input: `projectName`, `environmentVariablesOverride`,
    // `buildspecOverride`. No member of it carries a `jsonName`, and none is spelled in a way
    // case-folding its first character does not produce, so no [`super::MODEL_MEMBERS`] entry
    // is needed.
    member_case: MemberCase::LowerCamel,
    query_compatible: false,
    models_errors: true,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region a row's call is made in, which an access request's resource ARN carries.
    const REGION: &str = "eu-west-2";

    /// RULE: the AWS SDK family's `Resource` names this service by its SDK id lower-cased, and
    /// the build start it names is the call this emulator makes — while the OPTIMIZED family's
    /// own `Resource` for the same service names work nothing is run for, since this emulator
    /// makes no call for that integration.
    #[test]
    fn the_family_names_this_service_by_its_sdk_id() {
        assert_eq!(
            CODEBUILD_API.sdk_token(),
            CODEBUILD_NAMESPACE,
            "the family's token for this service is its SDK id lower-cased, got {:?}",
            CODEBUILD_API.sdk_token()
        );
        let call = read("arn:aws:states:::aws-sdk:codebuild:startBuild")
            .expect("the AWS SDK family names the build start");
        assert_eq!(
            (
                call.api.namespace,
                call.operation.as_str(),
                call.action().as_str()
            ),
            (CODEBUILD_NAMESPACE, "StartBuild", "codebuild:StartBuild"),
            "expected the build start of AWS CodeBuild, got {:?}",
            call.described()
        );
        assert!(
            read("arn:aws:states:::codebuild:startBuild").is_err(),
            "the optimized integration is not one this emulator makes a call for"
        );
    }

    /// RULE: the access request a build start is subject to is `codebuild:StartBuild` over the
    /// project its `projectName` names — minted under the `project` resource type in the
    /// Region the call is made in for a request naming the project by NAME, and the ARN itself
    /// for one naming it that way.
    #[test]
    fn the_access_request_is_the_project_the_request_names() {
        let account = ::engine::emulator_account_id();
        // (case, the request, the resource the access request is over)
        let rows: [(&str, Value, Option<String>); 4] = [
            (
                "a project named by name, in the model's own spelling",
                ::serde_json::json!({ "projectName": "nightly" }),
                Some(format!(
                    "arn:aws:codebuild:{REGION}:{account}:project/nightly"
                )),
            ),
            (
                "the same member keyed as an AWS SDK request document keys it",
                ::serde_json::json!({ "ProjectName": "nightly" }),
                Some(format!(
                    "arn:aws:codebuild:{REGION}:{account}:project/nightly"
                )),
            ),
            (
                "a project named by its own ARN, of another Region and account",
                ::serde_json::json!({
                    "projectName": "arn:aws:codebuild:us-east-1:000000000000:project/other",
                }),
                Some("arn:aws:codebuild:us-east-1:000000000000:project/other".to_string()),
            ),
            (
                "a request naming no project at all",
                ::serde_json::json!({ "sourceVersion": "main" }),
                None,
            ),
        ];
        let call = read("arn:aws:states:::aws-sdk:codebuild:startBuild")
            .expect("the build start names a call");
        for (case, request, expected) in rows {
            let asked = access_request(&call, &request, REGION);
            let expected = expected.map(|resource| ("codebuild:StartBuild".to_string(), resource));
            assert_eq!(
                asked, expected,
                "case {case:?}: expected the access request {expected:?}, got {asked:?}"
            );
        }
    }

    /// RULE: a build start's request document carries the invoked model's own members at EVERY
    /// level, because every shape in that operation's input closure is a structure, a list, an
    /// enum or a scalar — so the overrides a caller writes the way an AWS SDK request document
    /// keys them reach the members the model declares.
    #[test]
    fn the_build_starts_request_is_spelled_as_the_model_spells_it() {
        let call = read("arn:aws:states:::aws-sdk:codebuild:startBuild")
            .expect("the build start names a call");
        // (case, the request as written, the document the call carries)
        let rows: [(&str, Value, Value); 3] = [
            (
                "the request keyed as an AWS SDK request document keys it",
                ::serde_json::json!({
                    "ProjectName": "nightly",
                    "EnvironmentVariablesOverride": [
                        { "Name": "STAGE", "Value": "beta", "Type": "PLAINTEXT" }
                    ],
                }),
                ::serde_json::json!({
                    "projectName": "nightly",
                    "environmentVariablesOverride": [
                        { "name": "STAGE", "value": "beta", "type": "PLAINTEXT" }
                    ],
                }),
            ),
            (
                "the same request already written as the model spells it",
                ::serde_json::json!({
                    "projectName": "nightly",
                    "environmentVariablesOverride": [
                        { "name": "STAGE", "value": "beta" }
                    ],
                }),
                ::serde_json::json!({
                    "projectName": "nightly",
                    "environmentVariablesOverride": [
                        { "name": "STAGE", "value": "beta" }
                    ],
                }),
            ),
            (
                "an override nested two levels down",
                ::serde_json::json!({
                    "ProjectName": "nightly",
                    "ArtifactsOverride": { "Type": "NO_ARTIFACTS" },
                    "LogsConfigOverride": {
                        "CloudWatchLogs": { "Status": "ENABLED", "GroupName": "builds" }
                    },
                }),
                ::serde_json::json!({
                    "projectName": "nightly",
                    "artifactsOverride": { "type": "NO_ARTIFACTS" },
                    "logsConfigOverride": {
                        "cloudWatchLogs": { "status": "ENABLED", "groupName": "builds" }
                    },
                }),
            ),
        ];
        for (case, written, expected) in rows {
            let sent = wire_request(&call, &written);
            assert_eq!(
                sent, expected,
                "case {case:?}: expected the request {expected}, got {sent}"
            );
        }
    }
}
