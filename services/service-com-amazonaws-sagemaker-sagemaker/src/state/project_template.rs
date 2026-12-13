// SPDX-License-Identifier: CC0-1.0

//! The INFRASTRUCTURE one template provider of a project stands up: the CloudFormation
//! stack created from the template the provider names, and the status CloudFormation
//! reports for it.
//!
//! A `CfnCreateTemplateProvider` is "the CloudFormation template provider configuration for
//! creating infrastructure resources" and carries "the Amazon S3 URL of the CloudFormation
//! template" plus "the IAM role that CloudFormation assumes when creating the stack" — so
//! the resources behind a project's template provider ARE a CloudFormation stack, and
//! `CfnTemplateProviderDetail$StackDetail` is "information about the CloudFormation stack
//! created by the template provider".
//!
//! That stack is not SageMaker's resource: it is CloudFormation's, created with
//! `cloudformation:CreateStack` and addressed by the id that service mints. So a project's
//! stack is created THERE, through that service's own API, and the name, the id and the
//! status message a reader reports are the ones CloudFormation answers from its own read —
//! which is what makes `StackDetail` a handle a client can resolve: `DescribeStacks`
//! answers for it, its resources are listable and `DeleteStack` takes it away. A value
//! composed here would address nothing.
//!
//! CloudFormation is reached the way the rest of this crate reaches another service — the
//! AWS SDK driven over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), as [`super::home_efs`] reaches
//! Amazon EFS — so no socket is opened, no host name is resolved and nothing leaves this
//! process. The template URL is relayed as the caller sent it, because CloudFormation is
//! what reads the object it addresses.
//!
//! # A stack that did not come up is not a project that was created
//!
//! The project's own status follows its stacks ([`ProvisioningProgress`]): it reaches
//! `CreateCompleted` only once every stack has reached `CREATE_COMPLETE`, and `CreateFailed`
//! when one of them failed or could not be created at all. Nothing here reports a status for
//! infrastructure CloudFormation did not stand up.

use super::*;

/// The prefix SageMaker gives the stack a project's template provider stands up, ahead of
/// the account, the project and the template the stack belongs to ([`project_stack_name`]).
///
/// It is also what guarantees the leading LETTER `CfnStackDetail$Name`'s pattern
/// (`^[A-Za-z][A-Za-z0-9-]{0,127}$`) requires, since an account id, a project id or a
/// template name may begin with a digit.
pub const PROJECT_STACK_NAME_PREFIX: &str = "SP-";

/// The `StackName` the template provider `template_name` of the project `project_id`
/// stands its stack up under: [`PROJECT_STACK_NAME_PREFIX`], the account the project lives
/// in, the project's own ID and the template's name.
///
/// Those parts are what identify the stack: a project is identified by the id SageMaker
/// minted for it ([`mint_project_id`]), which no other project of the account holds and
/// which outlives any renaming, and `CfnTemplateProviderDetail$TemplateName` is "a unique
/// identifier for the template WITHIN the project" — so one provider of one project names
/// one stack and two providers never name the same one. `ProjectId` is modelled
/// `length 1..20` and `CfnTemplateName` `length 1..32` over alphanumerics and hyphens and
/// an account id is 12 digits, so the composed name stays inside `CfnStackDetail$Name`'s
/// pattern and well inside its 128 characters.
pub fn project_stack_name(project_id: &str, template_name: &str) -> String {
    format!(
        "{PROJECT_STACK_NAME_PREFIX}{}-{project_id}-{template_name}",
        ::emulator_server::EMULATOR_ACCOUNT_ID
    )
}

/// The ONE place CloudFormation's `StackStatus` vocabulary is spelled in this crate: the
/// phase each status belongs to and the outcome it reports. Every predicate below and the
/// project wording [`project_status_wording`] read the tokens from here, so the mapping is
/// changed in one file.
///
/// The `StackStatus` prefix of a stack created with a change set that has not been executed,
/// which holds no resources yet.
const STACK_REVIEW_PREFIX: &str = "REVIEW";
/// The `StackStatus` prefix of every operation that REMOVES a stack.
const STACK_DELETE_PREFIX: &str = "DELETE";
/// The `StackStatus` prefix of every operation that CHANGES a standing stack.
const STACK_UPDATE_PREFIX: &str = "UPDATE";
/// The `StackStatus` prefix of an operation that brings existing resources UNDER a standing
/// stack, which is a change to what that stack holds.
const STACK_IMPORT_PREFIX: &str = "IMPORT";
/// What every `StackStatus` of an operation CloudFormation took back carries.
const STACK_ROLLBACK: &str = "ROLLBACK";
/// What every `StackStatus` of an operation that did not succeed carries.
const STACK_FAILED: &str = "FAILED";
/// The suffix `StackStatus` ends every COMPLETED stack operation with
/// (`CREATE_COMPLETE`, `UPDATE_COMPLETE`, `IMPORT_COMPLETE`, and the ROLLBACK and DELETE
/// ones [`stack_failed`] separates out).
const STACK_COMPLETE_SUFFIX: &str = "_COMPLETE";

/// The `StackStatus` of one of a project's stacks as the PROJECT lifecycle words it, i.e.
/// the `ProjectStatus` member it reads as: the phase the stack's last operation is (its
/// creation, a change to it, its removal) and whether that operation is under way,
/// completed or did not succeed. A stack whose change set is still under review holds
/// nothing yet, which is the project's own "accepted and not started".
///
/// `CfnStackDetail$StatusMessage` is reported through this ([`StackReport::status_message`]),
/// so a client branching on it matches the same vocabulary `DescribeProject` reports the
/// project in rather than CloudFormation's own status token. A rollback is the FAILURE of
/// the phase it took back, and an import changes the resources of a standing stack, so it is
/// a change to the project's infrastructure.
pub fn project_status_wording(stack_status: &str) -> &'static str {
    if stack_status.starts_with(STACK_REVIEW_PREFIX) {
        return PROJECT_STATUS_PENDING;
    }
    let failed = stack_status.contains(STACK_ROLLBACK) || stack_status.contains(STACK_FAILED);
    let completed = !failed && stack_status.ends_with(STACK_COMPLETE_SUFFIX);
    if stack_status.starts_with(STACK_DELETE_PREFIX) {
        match (failed, completed) {
            (true, _) => PROJECT_STATUS_DELETE_FAILED,
            (_, true) => PROJECT_STATUS_DELETE_COMPLETED,
            _ => PROJECT_STATUS_DELETE_IN_PROGRESS,
        }
    } else if stack_status.starts_with(STACK_UPDATE_PREFIX)
        || stack_status.starts_with(STACK_IMPORT_PREFIX)
    {
        match (failed, completed) {
            (true, _) => PROJECT_STATUS_UPDATE_FAILED,
            (_, true) => PROJECT_STATUS_UPDATE_COMPLETED,
            _ => PROJECT_STATUS_UPDATE_IN_PROGRESS,
        }
    } else {
        // A stack's creation, and the rollback that takes an unsuccessful creation back.
        match (failed, completed) {
            (true, _) => PROJECT_STATUS_CREATE_FAILED,
            (_, true) => PROJECT_STATUS_CREATE_COMPLETED,
            _ => PROJECT_STATUS_CREATE_IN_PROGRESS,
        }
    }
}

/// Whether a stack in `status` is UP, i.e. its last operation completed and left the stack
/// standing.
///
/// CloudFormation's `StackStatus` ends every completed operation at a
/// [`STACK_COMPLETE_SUFFIX`] status, while the completed statuses of a ROLLBACK and of a
/// DELETE are the end of an operation that did NOT leave what was asked for
/// ([`stack_failed`]).
fn stack_came_up(status: &str) -> bool {
    status.ends_with(STACK_COMPLETE_SUFFIX) && !stack_failed(status)
}

/// Whether a stack in `status` will not come up.
///
/// CloudFormation's `StackStatus` names that three ways — a `*_FAILED` status, the ROLLBACK
/// statuses an operation that did not succeed is taken back through, and the DELETE statuses
/// of a stack being removed — and none of them leaves the stack the project asked for, so a
/// project waiting on such a stack is waiting for something that will not happen.
fn stack_failed(status: &str) -> bool {
    status.contains(STACK_FAILED)
        || status.contains(STACK_ROLLBACK)
        || status.starts_with(STACK_DELETE_PREFIX)
}

/// What CloudFormation answered about one stack of a project.
#[derive(Debug, Clone)]
pub struct StackReport {
    /// The `StackStatus` CloudFormation reports for it.
    pub status: String,
}

impl StackReport {
    /// `CfnStackDetail$StatusMessage` — "a human-readable message about the stack's current
    /// status" — as SageMaker words it: the stack's own status read into the project
    /// lifecycle vocabulary ([`project_status_wording`]), so a client branching on this
    /// member matches it against the same `ProjectStatus` members `DescribeProject` reports
    /// for the project itself. Never empty, so the member's modelled `length 1..4096`
    /// holds.
    pub fn status_message(&self) -> String {
        project_status_wording(&self.status).to_string()
    }
}

/// How far along the stacks of a project's template providers are, read in the order the
/// project's providers are stored: `None` for a provider CloudFormation answered nothing
/// about.
///
/// One stack that will not come up decides the whole project, because the project was
/// created to provision all of them.
pub fn stacks_progress(reports: &[Option<StackReport>]) -> ProvisioningProgress {
    if reports
        .iter()
        .any(|report| report.as_ref().is_some_and(|report| stack_failed(&report.status)))
    {
        return ProvisioningProgress::Failed;
    }
    if reports
        .iter()
        .all(|report| report.as_ref().is_some_and(|report| stack_came_up(&report.status)))
    {
        return ProvisioningProgress::Ready;
    }
    ProvisioningProgress::InFlight
}

/// Whether a stack in `status` is GONE, i.e. its own removal completed.
fn stack_removed(status: &str) -> bool {
    status.starts_with(STACK_DELETE_PREFIX) && status.ends_with(STACK_COMPLETE_SUFFIX)
}

/// Whether a stack in `status` is one whose REMOVAL CloudFormation could not carry out, so
/// what the stack holds is still there.
fn stack_removal_failed(status: &str) -> bool {
    status.starts_with(STACK_DELETE_PREFIX) && status.contains(STACK_FAILED)
}

/// How far along the REMOVAL of the stacks of a project's template providers is, read in
/// the order the project's providers are stored.
///
/// A stack CloudFormation answers nothing about is gone — nothing holds it, so there is
/// nothing left to take away — and so is a provider that never had a stack; one whose
/// removal CloudFormation could not carry out decides the whole teardown, because what that
/// stack holds is still standing.
pub fn stacks_teardown_progress(reports: &[Option<StackReport>]) -> ProvisioningProgress {
    if reports
        .iter()
        .any(|report| report.as_ref().is_some_and(|report| stack_removal_failed(&report.status)))
    {
        return ProvisioningProgress::Failed;
    }
    if reports
        .iter()
        .all(|report| report.as_ref().is_none_or(|report| stack_removed(&report.status)))
    {
        return ProvisioningProgress::Ready;
    }
    ProvisioningProgress::InFlight
}

/// Stand the stack of the template provider `provider` of the project `project_id` up,
/// and answer the handle CloudFormation minted for it — or why it did not.
///
/// The template is submitted BY REFERENCE: `TemplateURL` is relayed as the request sent it,
/// because reading the object it addresses is CloudFormation's own step. The three
/// capabilities a template may need are acknowledged here rather than asked of the caller,
/// which never sees this call: SageMaker submits the project's template on the caller's
/// behalf, the way Service Catalog submits a product's
/// (`service-com-amazonaws-servicecatalog-aws242servicecatalogservice`).
///
/// Call it with NO state guard held — it awaits.
pub async fn create_template_provider_stack(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    project_id: &str,
    provider: &ProjectTemplateProvider,
) -> Result<ProvisionedStack, String> {
    let client = cloudformation(ctx, region).ok_or_else(|| NO_CLOUDFORMATION.to_string())?;
    let stack_name = project_stack_name(project_id, &provider.template_name);
    let mut request = client
        .create_stack()
        .stack_name(&stack_name)
        .template_url(&provider.template_url)
        .capabilities(::aws_sdk_cloudformation::types::Capability::CapabilityIam)
        .capabilities(::aws_sdk_cloudformation::types::Capability::CapabilityNamedIam)
        .capabilities(::aws_sdk_cloudformation::types::Capability::CapabilityAutoExpand);
    // "The IAM role that CloudFormation assumes when creating the stack": passed on when the
    // provider named one, and left to CloudFormation's own default when it did not.
    if let Some(role_arn) = &provider.role_arn {
        request = request.role_arn(role_arn);
    }
    for parameter in &provider.parameters {
        request = request.parameters(
            ::aws_sdk_cloudformation::types::Parameter::builder()
                .parameter_key(&parameter.key)
                .set_parameter_value(parameter.value.clone())
                .build(),
        );
    }
    let created = request.send().await.map_err(failure_text)?;
    created
        .stack_id
        .map(|id| ProvisionedStack {
            name: stack_name.clone(),
            id,
        })
        .ok_or_else(|| format!("CloudFormation created no stack for the template {stack_name}."))
}

/// Take the stack `stack` of one of a project's template providers AWAY, through the
/// service that owns it: the project's infrastructure is that stack, so deleting the
/// project deletes it and the resources it stood up.
///
/// The stack is addressed by the ID CloudFormation minted for it, which addresses that
/// stack on its own however it was named. Answers why no removal was submitted when it was
/// not. Call it with NO state guard held — it awaits.
pub async fn delete_template_provider_stack(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stack: &ProvisionedStack,
) -> Result<(), String> {
    let client = cloudformation(ctx, region).ok_or_else(|| NO_CLOUDFORMATION_TEARDOWN.to_string())?;
    client
        .delete_stack()
        .stack_name(&stack.id)
        .send()
        .await
        .map_err(failure_text)?;
    Ok(())
}

/// What CloudFormation answers about each stack in `stacks`, in the same order:
/// `None` for a provider that has no stack, and for one CloudFormation would not answer
/// about — nothing is known about such a stack, which is not the same as a stack that
/// failed.
///
/// A pure read of the service that OWNS the stacks: it is what makes the `StackDetail` a
/// project reports, and the status it settles into, the stacks' own rather than this
/// service's. Call it with NO state guard held — it awaits.
pub async fn stack_reports(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stacks: &[Option<ProvisionedStack>],
) -> Vec<Option<StackReport>> {
    let Some(client) = cloudformation(ctx, region) else {
        return stacks.iter().map(|_| None).collect();
    };
    let mut reports = Vec::with_capacity(stacks.len());
    for stack in stacks {
        let report = match stack {
            None => None,
            // The stack is addressed by the ID CloudFormation minted for it, which
            // addresses that stack on its own however it was named.
            Some(stack) => stack_report(&client, &stack.id).await,
        };
        reports.push(report);
    }
    reports
}

/// What CloudFormation answers about the one stack `stack_id` addresses, or `None` where it
/// answered nothing about it.
async fn stack_report(
    client: &::aws_sdk_cloudformation::Client,
    stack_id: &str,
) -> Option<StackReport> {
    let described = match client.describe_stacks().stack_name(stack_id).send().await {
        Ok(described) => described,
        Err(error) => {
            // At `debug`: a stack CloudFormation will not answer about is reported as the
            // absence of a detail rather than as a failure of the read that asked.
            ::tracing::debug!(
                stack = stack_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the stack of this project's template provider could not be read"
            );
            return None;
        }
    };
    let held = described.stacks.unwrap_or_default().into_iter().next()?;
    Some(StackReport {
        status: held.stack_status?.as_str().to_string(),
    })
}

/// Why no stack was created when this emulator has no CloudFormation to submit to: carried
/// for the log, like every other reason a provisioning did not happen.
const NO_CLOUDFORMATION: &str =
    "no CloudFormation is mounted beside this service to create the project's stack";

/// Why no stack was removed when this emulator has no CloudFormation to submit to: carried
/// for the log and for the deletion that could not be carried out, like every other reason
/// a project's infrastructure was not acted on.
const NO_CLOUDFORMATION_TEARDOWN: &str =
    "no CloudFormation is mounted beside this service to delete the project's stack";

/// One failed call about a stack as a sentence for the log: the exception CloudFormation
/// answered, as the SDK layer that made the call renders one.
fn failure_text<E, R>(error: ::aws_sdk_cloudformation::error::SdkError<E, R>) -> String
where
    ::aws_sdk_cloudformation::error::SdkError<E, R>: std::error::Error,
{
    ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
}

/// An AWS SDK client for CloudFormation over the in-process callback into this same
/// emulator, built the way this crate builds the client for every other service it asks
/// ([`super::home_efs`]).
///
/// `region` is the request's own signing region, so a project's stack is created where the
/// project lives. The endpoint URL is only the address the callback's transport routes on
/// IN PROCESS: no socket is opened, no name is resolved and nothing leaves this process.
/// The credentials are the callback's, which sign this in-process hop and never appear in a
/// response.
///
/// The Region a request is signed for is CALLER-SUPPLIED text and here it would end up in
/// an endpoint URL's authority, so it is read as a Region LABEL
/// (`service_common::arn::region_label`): `None` for a value that would name an authority
/// the caller chose rather than the peer service this emulator asks.
///
/// There is nothing to retry, time out or watch for a stalled stream on an in-process
/// transport, and each of those would need a sleep implementation this client is not given;
/// the identity is likewise used directly rather than cached.
fn cloudformation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_cloudformation::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_cloudformation::Config::builder()
        .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_cloudformation::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://cloudformation.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Some(::aws_sdk_cloudformation::Client::from_conf(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report in `status`, for driving [`stacks_progress`] over the statuses
    /// CloudFormation's `StackStatus` enum names.
    fn report(status: &str) -> Option<StackReport> {
        Some(StackReport {
            status: status.to_string(),
        })
    }

    /// RULE: a project's stacks are ready only when every one of them has come up, failed
    /// as soon as one of them cannot, and in flight while anything is unsettled or unknown.
    ///
    /// The statuses are `StackStatus`'s own members
    /// (`services/service-com-amazonaws-cloudformation-cloudformation/src/state.rs`,
    /// `mod status`), including one this emulator's CloudFormation does not produce
    /// (`UPDATE_ROLLBACK_COMPLETE`) so the classification is tested past the cases the
    /// issue cited.
    #[test]
    fn the_stacks_of_a_project_are_ready_only_when_every_one_is_up() {
        let cases: [(&str, Vec<Option<StackReport>>, ProvisioningProgress); 12] = [
            ("no provider", Vec::new(), ProvisioningProgress::Ready),
            (
                "one up",
                vec![report("CREATE_COMPLETE")],
                ProvisioningProgress::Ready,
            ),
            (
                "two up",
                vec![report("CREATE_COMPLETE"), report("CREATE_COMPLETE")],
                ProvisioningProgress::Ready,
            ),
            (
                "up after an update",
                vec![report("UPDATE_COMPLETE")],
                ProvisioningProgress::Ready,
            ),
            (
                "coming up",
                vec![report("CREATE_IN_PROGRESS")],
                ProvisioningProgress::InFlight,
            ),
            ("unknown", vec![None], ProvisioningProgress::InFlight),
            (
                "one up, one coming up",
                vec![report("CREATE_COMPLETE"), report("CREATE_IN_PROGRESS")],
                ProvisioningProgress::InFlight,
            ),
            (
                "failed",
                vec![report("CREATE_FAILED")],
                ProvisioningProgress::Failed,
            ),
            (
                "rolling back",
                vec![report("ROLLBACK_IN_PROGRESS")],
                ProvisioningProgress::Failed,
            ),
            (
                "rolled back",
                vec![report("CREATE_COMPLETE"), report("ROLLBACK_COMPLETE")],
                ProvisioningProgress::Failed,
            ),
            (
                "rolled back after an update",
                vec![report("UPDATE_ROLLBACK_COMPLETE")],
                ProvisioningProgress::Failed,
            ),
            (
                "being removed",
                vec![report("DELETE_IN_PROGRESS")],
                ProvisioningProgress::Failed,
            ),
        ];
        for (case, reports, expected) in cases {
            let answered = stacks_progress(&reports);
            assert!(
                answered == expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a stack's `StackStatus` reads as the `ProjectStatus` member of the lifecycle
    /// phase that stack's last operation is, and of whether that operation is under way,
    /// completed or did not succeed.
    ///
    /// The statuses are CloudFormation's `StackStatus` members
    /// (`services/service-com-amazonaws-cloudformation-cloudformation/src/ops/types/shared_types.rs`,
    /// `STACK_STATUS_VALUES`), which is the vocabulary being mapped FROM, and the
    /// expectations are `ProjectStatus`'s own members
    /// (`smithy_query(query="shape",shape="ProjectStatus")`). The rows cover statuses the
    /// issue did not cite: an update, an import, a review and every rollback.
    #[test]
    fn a_stacks_status_reads_as_the_project_status_of_its_phase() {
        let cases = [
            ("CREATE_IN_PROGRESS", PROJECT_STATUS_CREATE_IN_PROGRESS),
            ("CREATE_COMPLETE", PROJECT_STATUS_CREATE_COMPLETED),
            ("CREATE_FAILED", PROJECT_STATUS_CREATE_FAILED),
            ("ROLLBACK_IN_PROGRESS", PROJECT_STATUS_CREATE_FAILED),
            ("ROLLBACK_COMPLETE", PROJECT_STATUS_CREATE_FAILED),
            ("ROLLBACK_FAILED", PROJECT_STATUS_CREATE_FAILED),
            ("DELETE_IN_PROGRESS", PROJECT_STATUS_DELETE_IN_PROGRESS),
            ("DELETE_COMPLETE", PROJECT_STATUS_DELETE_COMPLETED),
            ("DELETE_FAILED", PROJECT_STATUS_DELETE_FAILED),
            ("UPDATE_IN_PROGRESS", PROJECT_STATUS_UPDATE_IN_PROGRESS),
            (
                "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS",
                PROJECT_STATUS_UPDATE_IN_PROGRESS,
            ),
            ("UPDATE_COMPLETE", PROJECT_STATUS_UPDATE_COMPLETED),
            ("UPDATE_FAILED", PROJECT_STATUS_UPDATE_FAILED),
            ("UPDATE_ROLLBACK_IN_PROGRESS", PROJECT_STATUS_UPDATE_FAILED),
            ("UPDATE_ROLLBACK_COMPLETE", PROJECT_STATUS_UPDATE_FAILED),
            (
                "UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS",
                PROJECT_STATUS_UPDATE_FAILED,
            ),
            ("UPDATE_ROLLBACK_FAILED", PROJECT_STATUS_UPDATE_FAILED),
            ("IMPORT_IN_PROGRESS", PROJECT_STATUS_UPDATE_IN_PROGRESS),
            ("IMPORT_COMPLETE", PROJECT_STATUS_UPDATE_COMPLETED),
            ("IMPORT_ROLLBACK_IN_PROGRESS", PROJECT_STATUS_UPDATE_FAILED),
            ("IMPORT_ROLLBACK_COMPLETE", PROJECT_STATUS_UPDATE_FAILED),
            ("IMPORT_ROLLBACK_FAILED", PROJECT_STATUS_UPDATE_FAILED),
            ("REVIEW_IN_PROGRESS", PROJECT_STATUS_PENDING),
        ];
        let modelled = [
            PROJECT_STATUS_PENDING,
            PROJECT_STATUS_CREATE_IN_PROGRESS,
            PROJECT_STATUS_CREATE_COMPLETED,
            PROJECT_STATUS_CREATE_FAILED,
            PROJECT_STATUS_DELETE_IN_PROGRESS,
            PROJECT_STATUS_DELETE_COMPLETED,
            PROJECT_STATUS_DELETE_FAILED,
            PROJECT_STATUS_UPDATE_IN_PROGRESS,
            PROJECT_STATUS_UPDATE_COMPLETED,
            PROJECT_STATUS_UPDATE_FAILED,
        ];
        for (status, expected) in cases {
            let answered = project_status_wording(status);
            assert!(
                answered == expected,
                "case {status:?}: expected {expected}, got {answered}"
            );
            assert!(
                modelled.contains(&answered),
                "case {status:?}: expected a ProjectStatus member, got {answered}"
            );
            // The message the detail carries is that same wording, so the two cannot drift.
            let carried = StackReport {
                status: status.to_string(),
            }
            .status_message();
            assert!(
                carried == expected,
                "case {status:?}: expected the status message {expected}, got {carried}"
            );
        }
    }

    /// RULE: the stacks of a project are torn down only once every one of them is gone — a
    /// stack nothing answers about included — failed as soon as one removal could not be
    /// carried out, and in flight while any stack is still standing.
    ///
    /// The statuses are `StackStatus`'s own members, including ones the issue did not cite
    /// (a stack still up, a removal in flight).
    #[test]
    fn the_stacks_of_a_project_are_torn_down_only_when_every_one_is_gone() {
        let cases: [(&str, Vec<Option<StackReport>>, ProvisioningProgress); 8] = [
            ("no provider", Vec::new(), ProvisioningProgress::Ready),
            (
                "one gone",
                vec![report("DELETE_COMPLETE")],
                ProvisioningProgress::Ready,
            ),
            (
                "two gone",
                vec![report("DELETE_COMPLETE"), report("DELETE_COMPLETE")],
                ProvisioningProgress::Ready,
            ),
            ("nothing answered", vec![None], ProvisioningProgress::Ready),
            (
                "one gone, one unknown",
                vec![report("DELETE_COMPLETE"), None],
                ProvisioningProgress::Ready,
            ),
            (
                "being removed",
                vec![report("DELETE_IN_PROGRESS")],
                ProvisioningProgress::InFlight,
            ),
            (
                "still up",
                vec![report("CREATE_COMPLETE"), report("DELETE_COMPLETE")],
                ProvisioningProgress::InFlight,
            ),
            (
                "a removal that failed",
                vec![report("DELETE_COMPLETE"), report("DELETE_FAILED")],
                ProvisioningProgress::Failed,
            ),
        ];
        for (case, reports, expected) in cases {
            let answered = stacks_teardown_progress(&reports);
            assert!(
                answered == expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the stack name of one provider of one project carries the account, that
    /// project's id and that provider's template name under the service's `SP-` prefix, is
    /// stable, is distinct between providers and projects, and is inside
    /// `CfnStackDetail$Name`'s modelled pattern (`^[A-Za-z][A-Za-z0-9-]{0,127}$`) for every
    /// id and name the two members admit — including a template name starting with a digit
    /// and one at its modelled 32-character ceiling.
    #[test]
    fn one_provider_of_one_project_names_one_stack() {
        let cases = [
            ("short", "p-0123456789ab", "infra"),
            ("digit-led template", "p-0123456789ab", "9t"),
            ("hyphens", "p-abcdef012345", "my-template"),
            (
                "at the ceiling",
                "p-fedcba987654",
                "b23456789012345678901234567890cd",
            ),
        ];
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (case, project_id, template) in cases {
            let name = project_stack_name(project_id, template);
            assert!(
                name == project_stack_name(project_id, template),
                "case {case:?}: the stack name is not stable, got {name:?}"
            );
            assert!(
                name == format!(
                    "SP-{}-{project_id}-{template}",
                    ::emulator_server::EMULATOR_ACCOUNT_ID
                ),
                "case {case:?}: expected the SP-<account>-<project>-<template> form, got \
                 {name:?}"
            );
            assert!(
                name.contains(project_id) && name.contains(template),
                "case {case:?}: expected a name carrying {project_id:?} and {template:?}, \
                 got {name:?}"
            );
            let mut characters = name.chars();
            assert!(
                characters
                    .next()
                    .is_some_and(|first| first.is_ascii_alphabetic()),
                "case {case:?}: expected a letter to start the stack name, got {name:?}"
            );
            assert!(
                name.len() <= 128
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "case {case:?}: expected a name the modelled pattern admits, got {name:?}"
            );
            assert!(
                seen.insert(name.clone()),
                "case {case:?}: expected a name no other provider takes, got {name:?}"
            );
        }
    }
}
