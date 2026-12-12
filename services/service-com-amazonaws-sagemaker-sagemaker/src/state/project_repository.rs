// SPDX-License-Identifier: CC0-1.0

//! The SOURCE CODE REPOSITORY of a `STANDARD` project: the CodeCommit repository the
//! project's code lives in, and the clone URL a reader reports for it.
//!
//! `ProjectType`'s `STANDARD` member is "a project that SageMaker sets up with an Amazon Web
//! Services CodeCommit repository and a leaderboard", `ProjectConfig$RepositoryConfig` is
//! "the source code repository for the project. If you don't specify a repository, SageMaker
//! creates an Amazon Web Services CodeCommit repository named `sagemaker-` followed by the
//! project ID", `CodeCommitConfig$RepositoryName` is "the name of an EXISTING CodeCommit
//! repository in your account", and `ProjectConfigDetails$RepositoryUrl` is "the HTTPS clone
//! URL of the project's source code repository".
//!
//! So a `STANDARD` project HAS a repository, and that repository is CodeCommit's resource
//! rather than this service's: it is created with `codecommit:CreateRepository`, addressed by
//! its name and cloned from the URL that service announces for it. The repository is
//! therefore set up THERE, through that service's own API over the in-process callback (the
//! seam [`super::project_template`] reaches CloudFormation over), and the clone URL this
//! service reports is the one CodeCommit answered — an address a git client can really reach,
//! rather than a URL composed here.
//!
//! A repository this emulator could not set up is a project that did not get what it was
//! created for, so its creation FAILED and the reason travels in
//! `ProjectConfigDetails$StatusMessage` — "why creating the project failed. Set only when
//! creation fails."

/// The repository of the project `project_id` when its create named none: `sagemaker-`
/// followed by the project id, exactly as `ProjectConfig$RepositoryConfig` documents the
/// default.
///
/// `RepositoryName` is modelled `length 1..100` over `[\w\.-]+` in CodeCommit, and a project
/// id is `length 1..20` over alphanumerics and hyphens, so the composed name is one that
/// service admits for every id.
pub fn project_repository_name(project_id: &str) -> String {
    format!("sagemaker-{project_id}")
}

/// The repository a project's code lives in, as this record keeps it: the name it is
/// addressed by and the clone URL CodeCommit announced for it — never a URL composed here.
#[derive(Debug, Clone)]
pub struct ProjectRepository {
    pub name: String,
    pub clone_url: String,
}

/// Set the repository of the `STANDARD` project `project_id` up and answer it, or why this
/// emulator could not.
///
/// Two cases, as the model documents them: a configuration naming an EXISTING repository is
/// resolved to that repository — a name CodeCommit holds nothing under is a reference that
/// resolves to nothing, so the project's creation fails rather than reporting a clone URL for
/// a repository that is not there — and a project that names none has one CREATED for it,
/// under [`project_repository_name`].
///
/// Call it with NO state guard held — it awaits.
pub async fn set_up_project_repository(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    project_id: &str,
    config: Option<&crate::ops::types::RepositoryConfig>,
) -> Result<ProjectRepository, String> {
    let client = codecommit(ctx, region).ok_or_else(|| NO_CODE_COMMIT.to_string())?;
    let named = config
        .and_then(|config| config.code_commit_config.as_ref())
        .map(|code_commit| code_commit.repository_name.clone());
    let metadata = match &named {
        Some(name) => client
            .get_repository()
            .repository_name(name)
            .send()
            .await
            .map_err(repository_failure_text)?
            .repository_metadata,
        None => client
            .create_repository()
            .repository_name(project_repository_name(project_id))
            .repository_description(REPOSITORY_DESCRIPTION)
            .send()
            .await
            .map_err(repository_failure_text)?
            .repository_metadata,
    };
    let metadata = metadata.ok_or_else(|| NO_REPOSITORY_ANSWERED.to_string())?;
    let name = metadata
        .repository_name
        .or(named)
        .unwrap_or_else(|| project_repository_name(project_id));
    metadata
        .clone_url_http
        .map(|clone_url| ProjectRepository { name, clone_url })
        .ok_or_else(|| NO_CLONE_URL_ANSWERED.to_string())
}

/// What the repository SageMaker creates for a project is described as, which is what
/// `GetRepository` reports for it afterwards.
const REPOSITORY_DESCRIPTION: &str = "The source code repository of a SageMaker project.";

/// Why no repository was set up when this emulator has no CodeCommit to ask: carried for the
/// log and for the project's own status message, like every other reason a provisioning did
/// not happen.
const NO_CODE_COMMIT: &str =
    "no CodeCommit is mounted beside this service to set the project's repository up";

/// Why a call that was answered still left no repository: there is nothing to report a name
/// or a clone URL from.
const NO_REPOSITORY_ANSWERED: &str = "CodeCommit answered no repository for this project.";

/// The same for an answer that carries a repository but no HTTPS clone URL: the member a
/// project reports is exactly that URL, and there is none to report.
const NO_CLONE_URL_ANSWERED: &str = "CodeCommit announced no HTTPS clone URL for this project.";

/// One failed call about a repository as a sentence for the log and for the project's status
/// message: the exception CodeCommit answered, as the SDK layer that made the call renders
/// one.
fn repository_failure_text<E, R>(error: ::aws_sdk_codecommit::error::SdkError<E, R>) -> String
where
    ::aws_sdk_codecommit::error::SdkError<E, R>: std::error::Error,
{
    ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
}

/// An AWS SDK client for CodeCommit over the in-process callback into this same emulator,
/// built the way this crate builds the client for every other service it asks
/// ([`super::project_template`], [`super::home_efs`]).
///
/// `region` is the request's own signing region, so a project's repository is set up where
/// the project lives. The endpoint URL is only the address the callback's transport routes on
/// IN PROCESS: no socket is opened, no name is resolved and nothing leaves this process. The
/// credentials are the callback's, which sign this in-process hop and never appear in a
/// response; the Region is read as a Region LABEL first, so no caller-supplied text reaches
/// an endpoint authority.
fn codecommit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_codecommit::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_codecommit::Config::builder()
        .behavior_version(::aws_sdk_codecommit::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_codecommit::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://codecommit.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_codecommit::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_codecommit::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_codecommit::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_codecommit::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Some(::aws_sdk_codecommit::Client::from_conf(config))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// RULE: the repository SageMaker creates for a project that named none is `sagemaker-`
    /// followed by that project's id — stable per project, distinct between projects, and
    /// inside CodeCommit's `RepositoryName` (`length 1..100`, `[\w\.-]+`) for every id
    /// `ProjectId` admits.
    #[test]
    fn a_project_that_names_no_repository_gets_one_named_after_it() {
        let project_ids = [
            "p-0123456789ab",
            "p-a",
            "0123456789abcdef0123",
            &"a".repeat(20),
        ];
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for project_id in project_ids {
            let name = project_repository_name(project_id);
            assert!(
                name == project_repository_name(project_id),
                "case {project_id:?}: the name is not stable, got {name:?}"
            );
            assert!(
                name.contains(project_id),
                "case {project_id:?}: expected a name carrying the project id, got {name:?}"
            );
            assert!(
                !name.is_empty()
                    && name.len() <= 100
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-'),
                "case {project_id:?}: expected a name CodeCommit admits, got {name:?}"
            );
            assert!(
                seen.insert(name.clone()),
                "case {project_id:?}: expected a name no other project takes, got {name:?}"
            );
        }
    }
}
