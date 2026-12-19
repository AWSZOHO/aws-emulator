// SPDX-License-Identifier: CC0-1.0

//! Synchronizing a job's artifacts TO the remote repository configured on it
//! (`UpdateSourceControlFromJob`): the document a push commits, where it commits it, and what
//! this service then holds for that repository.
//!
//! "This operation takes the job artifacts from the Glue internal stores and makes a commit to
//! the remote repository that is configured on the job", so a push is the mirror of the pull
//! ([`super::job_source_control`]): it renders the STORED definition as the `<job name>.json`
//! document the repository keeps for the job, beside the code that definition runs, and leaves
//! the job carrying the commit it wrote.
//!
//! A repository this emulator HOSTS ([`AWS_CODE_COMMIT_PROVIDER`]) takes that commit through
//! its own service's API, so the artifacts a push wrote are the files that repository serves
//! and a later pull reads them straight back out of it. A repository hosted OUTSIDE this
//! emulator is reached by nothing in this process, so the artifacts a push was asked to commit
//! to one are kept HERE instead ([`PushedJobArtifact`]) — the only record of them this process
//! can have — and a synchronization from those same coordinates reads them back from it.
//! Nothing is invented either way: what a pull applies is what a push was given.

use super::*;

use std::sync::atomic::AtomicU64;

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata as _;

/// How many jobs' artifacts this store holds for repositories it cannot commit to.
///
/// This emulator's own capacity, NOT an AWS quota: the record is resident memory and a push is
/// reachable by any caller, so the number of artifact sets one process will hold is bounded
/// here. A push past the ceiling takes the room of the coordinates that sort first, so the
/// store cannot grow without end and a push is never refused for it.
pub const MAX_PUSHED_JOB_ARTIFACTS: usize = 1_000;

/// How wide a commit id is: the 40 hexadecimal digits a repository's own commit ids are
/// rendered in (`CommitIdString`, `@length 1..40`), so the id a push records for a repository
/// this emulator could not commit to reads exactly like the id one it could hands back.
const COMMIT_ID_HEX_DIGITS: usize = 40;

/// How many commit ids this process has minted, as the nonce the next one is drawn against
/// (see [`super::id_draw`]), so two pushes in the same nanosecond cannot mint the same id.
static MINTED_SOURCE_CONTROL_COMMITS: AtomicU64 = AtomicU64::new(0);

/// A fresh commit id for a commit this service recorded itself, for a repository it cannot
/// commit to: [`COMMIT_ID_HEX_DIGITS`] lowercase hexadecimal digits.
///
/// This names a COMMIT, not a credential: a credential would come from the credential store,
/// never from here.
fn minted_commit_id() -> String {
    let mut id = super::mint_hex_id(&MINTED_SOURCE_CONTROL_COMMITS, 3);
    id.truncate(COMMIT_ID_HEX_DIGITS);
    id
}

/// WHERE one job's artifacts sit, as the coordinates of a synchronization name it: the key the
/// artifacts a push placed for a repository this emulator does not host are held under.
///
/// Every coordinate that decides which repository, which branch of it and which folder in it
/// holds the job's document is part of the key, so artifacts pushed to one branch or folder are
/// not read back from another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct JobArtifactLocation {
    region: String,
    provider: String,
    repository: String,
    owner: String,
    branch: String,
    folder: String,
    job_name: String,
}

impl JobArtifactLocation {
    /// The place the coordinates `details` name for the job `job_name`, in the Region the
    /// synchronization ran through — a job lives in one Region, so its artifacts are keyed by
    /// that Region as the job itself is.
    pub fn of(region: &str, details: &SourceControlDetails, job_name: &str) -> Self {
        let coordinate = |value: &Option<String>| value.clone().unwrap_or_default();
        Self {
            region: region.to_string(),
            provider: coordinate(&details.provider),
            repository: coordinate(&details.repository),
            owner: coordinate(&details.owner),
            branch: coordinate(&details.branch),
            folder: coordinate(&details.folder),
            job_name: job_name.to_string(),
        }
    }
}

/// The artifacts one push was asked to commit for one job, held for the repositories this
/// emulator cannot commit to.
#[derive(Debug, Clone)]
pub struct PushedJobArtifact {
    /// The commit the push recorded for them, which the job is left carrying.
    pub commit_id: String,
    /// The path in the repository the document belongs at, as the coordinates place it.
    pub path: String,
    /// The document itself, exactly as the push rendered it.
    pub document: Vec<u8>,
    /// The code the definition runs, where the push could read it.
    pub script: Option<RepositoryScript>,
}

impl PushedJobArtifact {
    /// These artifacts as a synchronization FROM the repository reads artifacts, so a pull
    /// applies what a push placed through exactly the path that applies what a hosted
    /// repository serves ([`super::job_source_control::JobArtifact`]).
    pub fn as_artifact(&self) -> Option<JobArtifact> {
        let mut artifact =
            JobArtifact::parse(&self.path, Some(self.commit_id.clone()), &self.document)?;
        artifact.script = self.script.clone();
        Some(artifact)
    }
}

impl ComAmazonawsGlueAwsglueState {
    /// Hold `artifact` as what the repository `details` names now holds for `job_name`.
    ///
    /// Bounded by [`MAX_PUSHED_JOB_ARTIFACTS`]: a push that would take the store past it drops
    /// the coordinates that sort first, so the record of the most recent pushes survives.
    pub fn record_pushed_job_artifact(
        &mut self,
        region: &str,
        details: &SourceControlDetails,
        job_name: &str,
        artifact: PushedJobArtifact,
    ) {
        let location = JobArtifactLocation::of(region, details, job_name);
        if !self.pushed_job_artifacts.contains_key(&location) {
            while self.pushed_job_artifacts.len() >= MAX_PUSHED_JOB_ARTIFACTS {
                self.pushed_job_artifacts.pop_first();
            }
        }
        self.pushed_job_artifacts.insert(location, artifact);
    }

    /// The artifacts a push placed for `job_name` at the coordinates `details` name, or `None`
    /// where no push placed any.
    pub fn pushed_job_artifact(
        &self,
        region: &str,
        details: &SourceControlDetails,
        job_name: &str,
    ) -> Option<&PushedJobArtifact> {
        self.pushed_job_artifacts
            .get(&JobArtifactLocation::of(region, details, job_name))
    }
}

/// The path in the repository one job's definition document belongs at: the job's own document
/// ([`super::job_source_control::artifact_file_name`]) inside the folder the coordinates name,
/// which is where a synchronization FROM the repository looks for it.
pub fn job_artifact_path(details: &SourceControlDetails, job_name: &str) -> String {
    let folder = super::job_source_control::folder_path(details);
    let file = super::job_source_control::artifact_file_name(job_name);
    if folder == "/" {
        format!("/{file}")
    } else {
        format!("{folder}/{file}")
    }
}

/// The path the code the definition runs belongs at, beside the document: the file name the
/// job's `ScriptLocation` ends in, which is the name a synchronization FROM the repository
/// reads the code back under ([`super::job_source_control`]).
fn job_script_path(details: &SourceControlDetails, job_name: &str, location: &str) -> String {
    let file = location
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|file| !file.is_empty())
        .map_or_else(|| format!("{job_name}.py"), str::to_string);
    let folder = super::job_source_control::folder_path(details);
    if folder == "/" {
        format!("/{file}")
    } else {
        format!("{folder}/{file}")
    }
}

/// The document the repository keeps one job's definition in, rendered from the definition this
/// service holds.
///
/// The members are the `Job` shape's own, spelled as the API spells them — one of the two
/// spellings a synchronization FROM a repository reads an artifact in
/// ([`super::job_source_control::JobArtifact`]) — so a push followed by a pull of the same job
/// leaves that job on the definition the push took. Only the members an artifact can speak for
/// are written: the job's name, the instant it was created, its tags, its runs, its bookmark
/// and its own `SourceControlDetails` are records of the job in this service and not of the
/// definition a repository holds.
pub fn job_artifact_document(entry: &JobEntry) -> Vec<u8> {
    let mut document = ::serde_json::Map::new();
    let mut text = |member: &str, value: Option<&str>| {
        if let Some(value) = value {
            document.insert(member.to_string(), ::serde_json::Value::from(value));
        }
    };
    text("Name", Some(entry.name.as_str()));
    text("Description", entry.description.as_deref());
    text("LogUri", entry.log_uri.as_deref());
    text("Role", Some(entry.role.as_str()));
    text("JobMode", Some(entry.job_mode.as_str()));
    text("GlueVersion", Some(entry.glue_version.as_str()));
    text("WorkerType", entry.worker_type.as_deref());
    text("SecurityConfiguration", entry.security_configuration.as_deref());
    text("ExecutionClass", entry.execution_class.as_deref());
    text("MaintenanceWindow", entry.maintenance_window.as_deref());
    document.insert(
        "JobRunQueuingEnabled".to_string(),
        ::serde_json::Value::from(entry.job_run_queuing_enabled),
    );
    document.insert(
        "MaxRetries".to_string(),
        ::serde_json::Value::from(entry.max_retries),
    );
    document.insert(
        "Timeout".to_string(),
        ::serde_json::Value::from(entry.timeout),
    );
    document.insert(
        "ExecutionProperty".to_string(),
        ::serde_json::json!({ "MaxConcurrentRuns": entry.execution_property.max_concurrent_runs }),
    );
    document.insert("Command".to_string(), command_document(&entry.command));
    if let Some(max_capacity) = entry.max_capacity {
        document.insert(
            "MaxCapacity".to_string(),
            ::serde_json::Value::from(max_capacity),
        );
    }
    if let Some(number_of_workers) = entry.number_of_workers {
        document.insert(
            "NumberOfWorkers".to_string(),
            ::serde_json::Value::from(number_of_workers),
        );
    }
    if let Some(notify_delay_after) = entry
        .notification_property
        .as_ref()
        .and_then(|property| property.notify_delay_after)
    {
        document.insert(
            "NotificationProperty".to_string(),
            ::serde_json::json!({ "NotifyDelayAfter": notify_delay_after }),
        );
    }
    if let Some(connections) = entry
        .connections
        .as_ref()
        .and_then(|connections| connections.connections.clone())
    {
        document.insert(
            "Connections".to_string(),
            ::serde_json::json!({ "Connections": connections }),
        );
    }
    for (member, arguments) in [
        ("DefaultArguments", entry.default_arguments.as_ref()),
        (
            "NonOverridableArguments",
            entry.non_overridable_arguments.as_ref(),
        ),
    ] {
        if let Some(arguments) = arguments {
            let rendered: ::serde_json::Map<String, ::serde_json::Value> = arguments
                .iter()
                .map(|(name, value)| (name.clone(), ::serde_json::Value::from(value.as_str())))
                .collect();
            document.insert(member.to_string(), ::serde_json::Value::Object(rendered));
        }
    }
    ::serde_json::Value::Object(document)
        .to_string()
        .into_bytes()
}

/// The `JobCommand` of a definition as an artifact states it: the whole structure, which is the
/// API's own spelling of it.
fn command_document(command: &JobCommand) -> ::serde_json::Value {
    let mut rendered = ::serde_json::Map::new();
    for (member, value) in [
        ("Name", command.name.as_deref()),
        ("ScriptLocation", command.script_location.as_deref()),
        ("PythonVersion", command.python_version.as_deref()),
        ("Runtime", command.runtime.as_deref()),
    ] {
        if let Some(value) = value {
            rendered.insert(member.to_string(), ::serde_json::Value::from(value));
        }
    }
    ::serde_json::Value::Object(rendered)
}

/// The code the job runs, read from the Amazon S3 object its `ScriptLocation` names, so a push
/// commits both the artifacts a job's definition is made of.
///
/// The object store owns that object, so it is read THROUGH that service over the in-process
/// callback into this same emulator — the same seam a pull WRITES it back over
/// ([`super::job_source_control::write_job_script`]). A location that names no object, or an
/// object that store does not serve, is no code to commit: the definition is committed on its
/// own, exactly as a repository holding no code beside a definition leaves a pull applying the
/// definition alone.
///
/// Call it with NO state guard held — it awaits.
pub async fn read_job_script_artifact(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    details: &SourceControlDetails,
    job_name: &str,
    location: Option<&str>,
) -> Option<RepositoryScript> {
    let location = location.map(str::trim).filter(|location| !location.is_empty())?;
    let (bucket, key) = split_s3_location(location)?;
    if key.is_empty() || key.ends_with('/') {
        return None;
    }
    let object = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_object()
        .bucket(bucket)
        .key(key)
        // Ranged, so at most the bytes one job script may hold are ever buffered here.
        .range(format!("bytes=0-{MAX_JOB_SCRIPT_BYTES}"))
        .send()
        .await
        .ok()?;
    let source = object.body.collect().await.ok()?.into_bytes();
    if source.len() > MAX_JOB_SCRIPT_BYTES {
        return None;
    }
    Some(RepositoryScript {
        path: job_script_path(details, job_name, location),
        source: source.to_vec(),
    })
}

/// Why a push committed nothing INTO the repository the coordinates name.
#[derive(Debug, Clone)]
pub enum ArtifactsNotCommitted {
    /// The repository is hosted OUTSIDE this emulator, so nothing in this process commits to
    /// it: the artifacts are held here instead.
    NotHostedHere,
    /// The repository IS one this emulator hosts and it would not take the commit — there is no
    /// such repository, or it refused the write — with what it answered.
    Refused(String),
}

/// Commit the artifacts of one job into the repository the coordinates `details` name, and
/// answer the commit the repository recorded.
///
/// The repository is another service's resource, so the commit is made THROUGH that service
/// over the in-process callback into this same emulator, exactly as a pull reads it
/// ([`super::job_source_control`]): the document goes onto the branch the coordinates name —
/// else the repository's own default branch — as a commit following that branch's tip, and the
/// code the definition runs follows it in a commit of its own, so the two files sit beside each
/// other where a pull looks for them.
///
/// Call it with NO state guard held — it awaits.
pub async fn commit_job_artifacts(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    details: &SourceControlDetails,
    job_name: &str,
    document: &[u8],
    script: Option<&RepositoryScript>,
) -> Result<String, ArtifactsNotCommitted> {
    if details.provider.as_deref() != Some(AWS_CODE_COMMIT_PROVIDER) {
        return Err(ArtifactsNotCommitted::NotHostedHere);
    }
    let repository = details
        .repository
        .as_deref()
        .filter(|repository| !repository.is_empty())
        .ok_or(ArtifactsNotCommitted::NotHostedHere)?;
    let client = super::job_source_control::code_commit(ctx, region)
        .ok_or(ArtifactsNotCommitted::NotHostedHere)?;
    let branch = commit_branch(&client, repository, details.branch.as_deref()).await;
    // The tip the commit follows, which the repository requires once the branch has one.
    let parent = client
        .get_branch()
        .repository_name(repository)
        .branch_name(&branch)
        .send()
        .await
        .ok()
        .and_then(|answered| answered.branch.and_then(|branch| branch.commit_id));
    let mut commit = put_artifact_file(
        &client,
        repository,
        &branch,
        &job_artifact_path(details, job_name),
        document,
        parent,
    )
    .await?;
    if let Some(script) = script {
        // The code follows the definition, and a repository that would not take it leaves the
        // push with only half the artifacts in place — so the push reports that refusal rather
        // than answering for a commit the code never reached, exactly as a synchronization in
        // the other direction refuses when it cannot place the code it read.
        commit = put_artifact_file(
            &client,
            repository,
            &branch,
            &script.path,
            &script.source,
            Some(commit),
        )
        .await?;
    }
    Ok(commit)
}

/// The branch a push commits on: the one the coordinates name, else the repository's own
/// default branch, else [`DEFAULT_PUSH_BRANCH`] for a repository that has no branch at all —
/// which is the branch such a repository's first commit creates.
async fn commit_branch(
    client: &::aws_sdk_codecommit::Client,
    repository: &str,
    named: Option<&str>,
) -> String {
    if let Some(branch) = named.map(str::trim).filter(|branch| !branch.is_empty()) {
        return branch.to_string();
    }
    client
        .get_repository()
        .repository_name(repository)
        .send()
        .await
        .ok()
        .and_then(|answered| {
            answered
                .repository_metadata
                .and_then(|metadata| metadata.default_branch)
        })
        .unwrap_or_else(|| DEFAULT_PUSH_BRANCH.to_string())
}

/// The branch a push creates in a repository that holds none, which is git's own name for a
/// repository's first branch.
const DEFAULT_PUSH_BRANCH: &str = "main";

/// Put one artifact file into the repository and answer the commit it was committed in.
async fn put_artifact_file(
    client: &::aws_sdk_codecommit::Client,
    repository: &str,
    branch: &str,
    path: &str,
    content: &[u8],
    parent: Option<String>,
) -> Result<String, ArtifactsNotCommitted> {
    client
        .put_file()
        .repository_name(repository)
        .branch_name(branch)
        .file_path(path)
        .file_content(::aws_sdk_codecommit::primitives::Blob::new(content.to_vec()))
        .set_parent_commit_id(parent)
        .send()
        .await
        .map(|answered| answered.commit_id)
        .map_err(|error| {
            ArtifactsNotCommitted::Refused(format!(
                "the repository answered {:?}: {}",
                error.code(),
                ::aws_smithy_types::error::display::DisplayErrorContext(&error)
            ))
        })
}

/// The artifacts a push places for a repository this emulator cannot commit to, with the commit
/// id it records for them.
pub fn pushed_job_artifact(
    details: &SourceControlDetails,
    job_name: &str,
    document: Vec<u8>,
    script: Option<RepositoryScript>,
) -> PushedJobArtifact {
    PushedJobArtifact {
        commit_id: minted_commit_id(),
        path: job_artifact_path(details, job_name),
        document,
        script,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pushed definition is a document the PULL reads as that same definition: the round trip
    /// goes through one spelling of a job's members, so what a push takes out of the store is
    /// what a pull puts back into it.
    #[test]
    fn a_pushed_definition_reads_back_as_the_definition_it_was_taken_from() {
        let mut entry = JobEntry::from_create_input(
            &CreateJobInput {
                name: "round-trip".to_string(),
                role: "arn:aws:iam::123456789012:role/r".to_string(),
                command: JobCommand {
                    name: Some("glueetl".to_string()),
                    script_location: Some("s3://bucket/round-trip.py".to_string()),
                    python_version: Some("3".to_string()),
                    runtime: None,
                },
                description: Some("the definition the push took".to_string()),
                glue_version: Some("4.0".to_string()),
                worker_type: Some("G.2X".to_string()),
                number_of_workers: Some(7),
                max_retries: 2,
                timeout: Some(11),
                ..CreateJobInput::default()
            },
            ::std::time::SystemTime::UNIX_EPOCH,
        );
        let document = job_artifact_document(&entry);
        let artifact = JobArtifact::parse("/round-trip.json", None, &document)
            .expect("the pushed document is a job definition");

        // The definition is changed in the store, and the artifact the push took puts the
        // definition it took back.
        entry.description = Some("what the store held later".to_string());
        entry.glue_version = "3.0".to_string();
        entry.timeout = 60;
        artifact.apply_to(&mut entry);
        let cases: Vec<(&str, String, String)> = vec![
            (
                "Description",
                "the definition the push took".to_string(),
                entry.description.clone().unwrap_or_default(),
            ),
            ("GlueVersion", "4.0".to_string(), entry.glue_version.clone()),
            ("Timeout", "11".to_string(), entry.timeout.to_string()),
            (
                "WorkerType",
                "G.2X".to_string(),
                entry.worker_type.clone().unwrap_or_default(),
            ),
            (
                "NumberOfWorkers",
                "7".to_string(),
                entry.number_of_workers.unwrap_or_default().to_string(),
            ),
            (
                "ScriptLocation",
                "s3://bucket/round-trip.py".to_string(),
                entry.command.script_location.clone().unwrap_or_default(),
            ),
        ];
        for (member, expected, actual) in cases {
            assert!(
                actual == expected,
                "case {member}: expected {expected:?} back from the pushed artifact, got \
                 {actual:?}"
            );
        }
    }

    /// Where a push places the artifacts: the job's own document in the folder the coordinates
    /// name, with the code beside it under the name the definition runs it from — which is where
    /// a pull looks for both.
    #[test]
    fn the_artifacts_are_placed_where_a_pull_looks_for_them() {
        let cases = [
            (None, "/a-job.json", "/main.py"),
            (Some("etl"), "/etl/a-job.json", "/etl/main.py"),
            (Some("/etl/jobs/"), "/etl/jobs/a-job.json", "/etl/jobs/main.py"),
        ];
        for (folder, expected_document, expected_script) in cases {
            let details = SourceControlDetails {
                folder: folder.map(str::to_string),
                ..SourceControlDetails::default()
            };
            let document = job_artifact_path(&details, "a-job");
            let script = job_script_path(&details, "a-job", "s3://bucket/scripts/main.py");
            assert!(
                document == expected_document && script == expected_script,
                "case {folder:?}: expected {expected_document:?} and {expected_script:?}, got \
                 {document:?} and {script:?}"
            );
        }
    }

    /// A commit id a push records for a repository it cannot commit to reads like a repository's
    /// own: 40 lowercase hexadecimal digits, and no two pushes share one.
    #[test]
    fn a_recorded_commit_id_reads_like_a_repository_s_own() {
        let mut minted: Vec<String> = Vec::new();
        for _ in 0..8 {
            let id = minted_commit_id();
            assert!(
                id.len() == COMMIT_ID_HEX_DIGITS
                    && id.chars().all(|digit| digit.is_ascii_hexdigit()
                        && !digit.is_ascii_uppercase()),
                "expected {COMMIT_ID_HEX_DIGITS} lowercase hexadecimal digits, got {id:?}"
            );
            assert!(
                !minted.contains(&id),
                "expected a commit id no earlier push minted, got {id:?} again"
            );
            minted.push(id);
        }
    }
}
