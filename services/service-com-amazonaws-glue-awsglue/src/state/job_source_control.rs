// SPDX-License-Identifier: CC0-1.0

//! The ARTIFACTS a remote repository holds for a job, and what reading them leaves on the
//! stored job definition.
//!
//! "This operation takes the job artifacts that are located in the remote repository and
//! updates the Glue internal stores with these artifacts" (`UpdateJobFromSourceControl`), so
//! a synchronization is not a report about a repository: it READS the definition the
//! repository holds for the job and writes it into the stored definition. The artifact is the
//! JSON document the repository keeps under the job's own name — `<job name>.json`, inside
//! the folder the configuration names when it names one — which is the document a push of the
//! same job writes there.
//!
//! The repository is another service's resource, so it is read THROUGH that service rather
//! than kept a second time here: a repository hosted by CodeCommit
//! ([`AWS_CODE_COMMIT_PROVIDER`]) is read over the in-process callback into this same
//! emulator, exactly as this crate reads the S3 objects, the DynamoDB items and the KMS keys
//! it is pointed at. A provider that hosts its repositories OUTSIDE this emulator is one
//! nothing in this process connects to, so a synchronization against one reports that it
//! reached no repository ([`ArtifactFault::NotHostedHere`]) rather than a synchronization
//! that read nothing, and asserts nothing about what that repository holds.

use super::*;

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

/// The `SourceControlProvider` whose repositories this emulator hosts itself, and therefore
/// the one a synchronization can read a job's artifacts out of.
pub const AWS_CODE_COMMIT_PROVIDER: &str = "AWS_CODE_COMMIT";

/// Whether a synchronization has to carry the authorization token it reaches the repository
/// with, decided on the provider the synchronization would run against: the one the request
/// names (`named`), over the one the job's own configuration already named (`configured`),
/// since "a coordinate the call leaves out keeps what the job's own configuration already
/// named".
///
/// A synchronization authenticates to the repository as the caller: for every provider that
/// authenticates with a token — one held in Secrets Manager or a personal access token, which is
/// what `SourceControlAuthStrategy` offers — the request has to carry that token, and the
/// service refuses a synchronization naming none
/// ([`super::messages::SYNCHRONIZATION_NAMES_NO_AUTH_TOKEN`]). The one exception is the provider
/// whose repositories are this cloud's own ([`AWS_CODE_COMMIT_PROVIDER`]): they are reached with
/// the caller's own credentials, which every request already carries, so no token is owed for
/// one.
///
/// The question is answered BEFORE the job the call addresses is resolved, and a job that does
/// not exist names no provider — so a request naming neither a provider nor a token is refused
/// for the TOKEN rather than for the job.
pub fn synchronization_needs_auth_token(named: Option<&str>, configured: Option<&str>) -> bool {
    named.or(configured) != Some(AWS_CODE_COMMIT_PROVIDER)
}

/// The document the repository holds one job's definition in, named after the job
/// (`<job name>.json`).
pub(super) fn artifact_file_name(job_name: &str) -> String {
    format!("{job_name}.json")
}

/// The member an artifact nests the job's own configuration under, when it nests it: the
/// document is a whole published artifact, of which the job's definition is one part.
const JOB_CONFIGURATION_MEMBER: &str = "jobConfig";

/// How deep under the folder it starts at the search for a job's artifact walks. The artifact
/// sits in the job's own place in the repository — directly in the folder, or in a folder of
/// the job's own — so a bounded walk reaches it, and a repository of any size is read in a
/// bounded number of calls.
const MAX_ARTIFACT_FOLDER_DEPTH: u32 = 4;

/// How many folders one search reads at most, so a repository with a wide tree cannot make a
/// single synchronization walk it all.
const MAX_ARTIFACT_FOLDERS_READ: usize = 64;

/// How large an artifact document this emulator reads into the process.
///
/// CHOSEN, not an AWS limit: the document is a file a caller committed, so what one
/// synchronization takes in is bounded here rather than by the file's own size. A definition
/// is a small JSON document; the bound is the same order as the one a job SCRIPT is read under
/// ([`super::MAX_JOB_SCRIPT_BYTES`]), which also bounds the code read beside the definition,
/// since a script past that bound is one no run of the job could execute anyway.
const MAX_ARTIFACT_BYTES: usize = 1024 * 1024;

/// Why a synchronization read no job definition out of the repository it was pointed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactFault {
    /// The repository is hosted OUTSIDE this emulator, so its artifacts are not something
    /// anything in this process reads: nothing was looked at, and nothing is asserted about
    /// what that repository holds.
    NotHostedHere,
    /// The repository holds no artifact for this job: no such repository, no such commit or
    /// branch, or no `<job name>.json` anywhere under the folder the configuration names.
    Missing,
    /// The repository holds the job's artifact, but the document is no job definition: it does
    /// not parse as a JSON object at all.
    NotADefinition,
}

/// The CODE one repository holds for a job, beside the document that defines it: "the job
/// artifacts" are both, so a synchronization that applies the definition applies the script
/// the definition runs as well.
#[derive(Debug, Clone)]
pub struct RepositoryScript {
    /// The path in the repository the script was read from, for the log.
    pub path: String,
    /// The script's own bytes, as the repository holds them — written to the job's script
    /// location exactly, so the code the job runs is the code the repository holds.
    pub source: Vec<u8>,
}

/// The job definition one repository holds for a job, read at one commit.
///
/// The members are held as the document spells them, keyed by lower-cased member name: a
/// published artifact spells the job's members in camel case (`description`, `glueVersion`)
/// where the API spells them in Pascal case (`Description`, `GlueVersion`), so a member is
/// looked up by the MEMBER it names rather than by one of the two spellings of it.
#[derive(Debug, Clone)]
pub struct JobArtifact {
    /// The commit the artifact was read at, which is the commit the synchronization brought
    /// the job up to date with.
    pub commit_id: Option<String>,
    /// The path in the repository the artifact was read from, for the log.
    pub path: String,
    /// The script the repository holds beside this definition, where it holds one.
    pub script: Option<RepositoryScript>,
    members: HashMap<String, ::serde_json::Value>,
}

impl JobArtifact {
    /// Read an artifact document, or say it is no job definition — which a document past the
    /// bound one synchronization reads ([`MAX_ARTIFACT_BYTES`]) is as well, since nothing past
    /// it is read at all.
    pub fn parse(path: &str, commit_id: Option<String>, document: &[u8]) -> Option<Self> {
        if document.len() > MAX_ARTIFACT_BYTES {
            return None;
        }
        let parsed: ::serde_json::Value = ::serde_json::from_slice(document).ok()?;
        let object = parsed.as_object()?;
        let mut members: HashMap<String, ::serde_json::Value> = HashMap::new();
        collect_members(&mut members, object);
        // The job's own configuration, where the document nests it, states the definition
        // itself — so it is laid over the document's outer members.
        for (key, value) in object {
            if key.eq_ignore_ascii_case(JOB_CONFIGURATION_MEMBER) {
                if let Some(nested) = value.as_object() {
                    collect_members(&mut members, nested);
                }
            }
        }
        Some(Self {
            commit_id,
            path: path.to_string(),
            // Filled by the read that found this document, from the code beside it.
            script: None,
            members,
        })
    }

    /// The Amazon S3 location the synchronized definition runs its script from: the one this
    /// artifact states, else the one the job already ran from — the location the script held
    /// in the repository belongs at.
    pub fn script_location_over(&self, stored: Option<&str>) -> Option<String> {
        self.command(&JobCommand {
            script_location: stored.map(str::to_string),
            ..JobCommand::default()
        })
        .script_location
        .map(|location| location.trim().to_string())
        .filter(|location| !location.is_empty())
    }

    /// The value the artifact states for `member`, whichever casing it spells the member in.
    fn member(&self, member: &str) -> Option<&::serde_json::Value> {
        self.members
            .get(&member.to_ascii_lowercase())
            .filter(|value| !value.is_null())
    }

    /// The text the artifact states for `member`, for a member whose value is a string.
    fn text(&self, member: &str) -> Option<String> {
        self.member(member)
            .and_then(|value| value.as_str())
            .map(str::to_string)
    }

    /// The whole number the artifact states for `member`, read from a number or from a number
    /// written as text, which is how a published document carries one.
    fn whole_number(&self, member: &str) -> Option<i32> {
        let value = self.member(member)?;
        value
            .as_i64()
            .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
            .map(whole_number_in_range)
    }

    /// The fractional number the artifact states for `member` — the capacity members, which
    /// are DPUs and can carry a fraction.
    fn number(&self, member: &str) -> Option<f64> {
        let value = self.member(member)?;
        value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse::<f64>().ok())
    }

    /// The list of names the artifact states for `member`, read from a list of strings or from
    /// the structure the API wraps such a list in (`{"Connections": [..]}`).
    fn names(&self, member: &str, wrapped_in: &str) -> Option<Vec<String>> {
        let value = self.member(member)?;
        let list = match value {
            ::serde_json::Value::Array(list) => list,
            ::serde_json::Value::Object(object) => object
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(wrapped_in))
                .and_then(|(_, nested)| nested.as_array())?,
            _ => return None,
        };
        Some(
            list.iter()
                .filter_map(|name| name.as_str().map(str::to_string))
                .collect(),
        )
    }

    /// The name-to-value map the artifact states for `member` — the argument maps, whose
    /// values the API models as strings.
    fn arguments(&self, member: &str) -> Option<HashMap<String, String>> {
        let object = self.member(member)?.as_object()?;
        Some(
            object
                .iter()
                .map(|(key, value)| {
                    let rendered = match value {
                        ::serde_json::Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (key.clone(), rendered)
                })
                .collect(),
        )
    }

    /// The command the artifact states: a published artifact names it as the command's NAME
    /// alone ("glueetl"), with the script it runs beside it, while the API's own spelling of a
    /// job definition carries the whole `JobCommand` structure — both are read here.
    fn command(&self, stored: &JobCommand) -> JobCommand {
        let stated = self.member("Command").and_then(|value| value.as_object());
        let inside = |member: &str| -> Option<String> {
            stated?
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(member))
                .and_then(|(_, value)| value.as_str())
                .map(str::to_string)
        };
        JobCommand {
            name: inside("Name")
                .or_else(|| self.text("Command").filter(|_| stated.is_none()))
                .or_else(|| stored.name.clone()),
            script_location: inside("ScriptLocation")
                .or_else(|| self.text("ScriptLocation"))
                .or_else(|| stored.script_location.clone()),
            python_version: inside("PythonVersion")
                .or_else(|| self.text("PythonVersion"))
                .or_else(|| stored.python_version.clone()),
            runtime: inside("Runtime")
                .or_else(|| self.text("Runtime"))
                .or_else(|| stored.runtime.clone()),
        }
    }

    /// Write the definition this artifact states into the stored job.
    ///
    /// Every member of the `Job` shape a definition carries is taken from the artifact where
    /// the artifact states it, and left as the job held it where it does not: the artifact is
    /// the definition the repository holds, and a member it is silent about says nothing to
    /// change. The members no artifact can speak for are untouched — the job's name, the
    /// instant it was created, its tags, the runs already started of it and its bookmark —
    /// as are its `SourceControlDetails`, which the synchronization itself writes.
    pub fn apply_to(&self, entry: &mut JobEntry) {
        if let Some(description) = self.text("Description") {
            entry.description = Some(description);
        }
        if let Some(log_uri) = self.text("LogUri") {
            entry.log_uri = Some(log_uri);
        }
        if let Some(role) = self.text("Role") {
            entry.role = role;
        }
        if let Some(job_mode) = self.text("JobMode") {
            entry.job_mode = job_mode;
        }
        if let Some(queuing) = self.member("JobRunQueuingEnabled").and_then(|v| v.as_bool()) {
            entry.job_run_queuing_enabled = queuing;
        }
        entry.command = self.command(&entry.command);
        // The published artifact spells the runtime version `version`, the API spells it
        // `GlueVersion`; both name the same member of the definition.
        if let Some(glue_version) = self
            .text("GlueVersion")
            .or_else(|| self.text("Version"))
            .filter(|version| !version.is_empty())
        {
            entry.glue_version = glue_version;
        }
        // The concurrency the definition runs under: stated on its own by a published
        // artifact, and inside the `ExecutionProperty` structure by the API's own spelling.
        if let Some(max_concurrent_runs) = self.whole_number("MaxConcurrentRuns").or_else(|| {
            self.member("ExecutionProperty")?
                .as_object()?
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("MaxConcurrentRuns"))
                .and_then(|(_, value)| value.as_i64())
                .map(whole_number_in_range)
        }) {
            entry.execution_property = ExecutionProperty {
                max_concurrent_runs,
            };
        }
        if let Some(max_retries) = self.whole_number("MaxRetries") {
            entry.max_retries = max_retries;
        }
        if let Some(timeout) = self.whole_number("Timeout") {
            entry.timeout = timeout;
        }
        if let Some(max_capacity) = self.number("MaxCapacity") {
            entry.max_capacity = Some(max_capacity);
        }
        if let Some(worker_type) = self.text("WorkerType") {
            entry.worker_type = Some(worker_type);
        }
        if let Some(number_of_workers) = self.whole_number("NumberOfWorkers") {
            entry.number_of_workers = Some(number_of_workers);
        }
        if let Some(security_configuration) = self.text("SecurityConfiguration") {
            entry.security_configuration = Some(security_configuration);
        }
        if let Some(notify_delay_after) = self.whole_number("NotifyDelayAfter").or_else(|| {
            self.member("NotificationProperty")?
                .as_object()?
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("NotifyDelayAfter"))
                .and_then(|(_, value)| value.as_i64())
                .map(whole_number_in_range)
        }) {
            entry.notification_property = Some(NotificationProperty {
                notify_delay_after: Some(notify_delay_after),
            });
        }
        if let Some(execution_class) = self.text("ExecutionClass") {
            entry.execution_class = Some(execution_class);
        }
        if let Some(maintenance_window) = self.text("MaintenanceWindow") {
            entry.maintenance_window = Some(maintenance_window);
        }
        if let Some(connections) = self
            .names("Connections", "Connections")
            .or_else(|| self.names("ConnectionsList", "Connections"))
        {
            entry.connections = Some(ConnectionsList {
                connections: Some(connections),
            });
        }
        if let Some(arguments) = self.arguments("DefaultArguments") {
            entry.default_arguments = Some(arguments);
        }
        if let Some(arguments) = self.arguments("NonOverridableArguments") {
            entry.non_overridable_arguments = Some(arguments);
        }
    }
}

/// One whole number the artifact states, held inside the range the API's own whole-number
/// members are modelled over, so a document stating a number no member could carry is read as
/// the nearest one that fits rather than wrapping around.
fn whole_number_in_range(number: i64) -> i32 {
    i32::try_from(number).unwrap_or(if number.is_negative() {
        i32::MIN
    } else {
        i32::MAX
    })
}

/// Take every member one object of an artifact document states, keyed by lower-cased name.
fn collect_members(
    members: &mut HashMap<String, ::serde_json::Value>,
    object: &::serde_json::Map<String, ::serde_json::Value>,
) {
    for (key, value) in object {
        members.insert(key.to_ascii_lowercase(), value.clone());
    }
}

/// Read the artifact the repository `details` names holds for the job `job_name`, at the
/// commit `commit_id` where the CALL named one.
///
/// The commit it is read at is the one the CALL names, else the branch the configuration
/// names, else whatever the repository's own HEAD is. The `LastCommitId` the job's stored
/// configuration carries is deliberately NOT one of those: it is the record of where the job
/// was brought up to date to, so reading at it would pin every later synchronization to the
/// commit the first one read and leave the branch's own movement unread.
///
/// Call it with NO state guard held — it awaits.
pub async fn read_job_artifact(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    details: &SourceControlDetails,
    commit_id: Option<&str>,
    job_name: &str,
    stored_script_location: Option<&str>,
) -> Result<JobArtifact, ArtifactFault> {
    // Only a repository this emulator HOSTS can be read from inside it; a repository hosted
    // elsewhere is one nothing in this process reaches at all.
    if details.provider.as_deref() != Some(AWS_CODE_COMMIT_PROVIDER) {
        return Err(ArtifactFault::NotHostedHere);
    }
    let repository = details
        .repository
        .as_deref()
        .filter(|repository| !repository.is_empty())
        .ok_or(ArtifactFault::Missing)?;
    let client = code_commit(ctx, region).ok_or(ArtifactFault::NotHostedHere)?;
    let commit_specifier = commit_id
        .map(str::to_string)
        .or_else(|| details.branch.clone())
        .filter(|specifier| !specifier.is_empty());
    let file_name = artifact_file_name(job_name);

    // Breadth-first from the folder the configuration names, so the artifact is found whether
    // the repository keeps it directly in that folder or in a folder of the job's own.
    let mut pending: VecDeque<(String, u32)> = VecDeque::from([(folder_path(details), 0)]);
    let mut folders_read = 0usize;
    while let Some((folder_path, depth)) = pending.pop_front() {
        if folders_read >= MAX_ARTIFACT_FOLDERS_READ {
            break;
        }
        folders_read += 1;
        let Ok(folder) = client
            .get_folder()
            .repository_name(repository)
            .set_commit_specifier(commit_specifier.clone())
            .folder_path(&folder_path)
            .send()
            .await
        else {
            // A folder the repository does not hold holds nothing to read; the search goes on
            // with the folders it does.
            continue;
        };
        let paths: Vec<String> = folder
            .files()
            .iter()
            .filter_map(|file| file.absolute_path.clone())
            .collect();
        let Some(artifact_path) = paths
            .iter()
            .find(|path| path.rsplit('/').next() == Some(file_name.as_str()))
        else {
            if depth < MAX_ARTIFACT_FOLDER_DEPTH {
                for sub_folder in folder.sub_folders() {
                    if let Some(path) = sub_folder.absolute_path.as_deref() {
                        pending.push_back((path.to_string(), depth + 1));
                    }
                }
            }
            continue;
        };
        let mut artifact =
            read_artifact_file(&client, repository, commit_specifier.clone(), artifact_path)
                .await?;
        // The code the definition runs sits beside it among the same artifacts
        // ([`script_path_beside`]), and is read at the same commit.
        if let Some(script_path) = script_path_beside(
            &paths,
            artifact_path,
            artifact
                .script_location_over(stored_script_location)
                .as_deref(),
            job_name,
        ) {
            artifact.script =
                read_script_file(&client, repository, commit_specifier.clone(), &script_path).await;
        }
        return Ok(artifact);
    }
    Err(ArtifactFault::Missing)
}

/// The path of the SCRIPT the repository holds beside the artifact document at
/// `artifact_path`, out of the paths `siblings` the same folder holds.
///
/// The script is the one the definition itself points at — the file the `ScriptLocation` it
/// states names — so a repository that keeps the code under the name the job runs it from is
/// read by that name. A repository that names it after the JOB instead is read by that name,
/// and a job folder holding the definition and ONE other file of code ([`SCRIPT_EXTENSIONS`])
/// holds that file as the definition's code. Anything else beside the definition is not the
/// job's code, and no script is applied for it.
fn script_path_beside(
    siblings: &[String],
    artifact_path: &str,
    script_location: Option<&str>,
    job_name: &str,
) -> Option<String> {
    let beside: Vec<&String> = siblings
        .iter()
        .filter(|path| path.as_str() != artifact_path)
        .collect();
    let file_name =
        |path: &str| -> String { path.rsplit('/').next().unwrap_or(path).to_string() };
    let named = script_location.map(|location| file_name(location.trim_end_matches('/')));
    let candidates: Vec<String> = named
        .into_iter()
        .chain(
            SCRIPT_EXTENSIONS
                .iter()
                .map(|extension| format!("{job_name}{extension}")),
        )
        .collect();
    for candidate in candidates {
        if let Some(path) = beside
            .iter()
            .find(|path| file_name(path) == candidate)
            .map(|path| (*path).clone())
        {
            return Some(path);
        }
    }
    match beside.as_slice() {
        [only] if SCRIPT_EXTENSIONS
            .iter()
            .any(|extension| only.ends_with(extension)) =>
        {
            Some((*only).clone())
        }
        _ => None,
    }
}

/// The extensions a job's code is published under, one per language a job's command runs
/// (`JobCommand$Name`: a Python shell or Spark job runs Python, a Spark job may run Scala).
const SCRIPT_EXTENSIONS: &[&str] = &[".py", ".scala"];

/// The folder in the repository a synchronization starts looking in: the one the
/// configuration names ("an optional folder in the remote repository"), else the repository's
/// root.
pub(super) fn folder_path(details: &SourceControlDetails) -> String {
    let folder = details
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|folder| !folder.is_empty() && *folder != "/");
    match folder {
        Some(folder) => format!("/{}", folder.trim_matches('/')),
        None => "/".to_string(),
    }
}

/// Read one artifact document out of the repository and parse it.
async fn read_artifact_file(
    client: &::aws_sdk_codecommit::Client,
    repository: &str,
    commit_specifier: Option<String>,
    path: &str,
) -> Result<JobArtifact, ArtifactFault> {
    let file = client
        .get_file()
        .repository_name(repository)
        .set_commit_specifier(commit_specifier)
        .file_path(path)
        .send()
        .await
        .map_err(|_| ArtifactFault::Missing)?;
    let commit_id = Some(file.commit_id.clone());
    let document = file.file_content.as_ref();
    JobArtifact::parse(path, commit_id, document).ok_or(ArtifactFault::NotADefinition)
}

/// Read the code beside one artifact document, or nothing when the repository does not answer
/// it: the definition is what the synchronization is of, and a script the repository will not
/// hand over is no code to write over the job's own.
async fn read_script_file(
    client: &::aws_sdk_codecommit::Client,
    repository: &str,
    commit_specifier: Option<String>,
    path: &str,
) -> Option<RepositoryScript> {
    let file = client
        .get_file()
        .repository_name(repository)
        .set_commit_specifier(commit_specifier)
        .file_path(path)
        .send()
        .await
        .ok()?;
    let source = file.file_content.as_ref();
    // The code is written over the job's own script, which a run of that job reads back under
    // the same bound ([`super::MAX_JOB_SCRIPT_BYTES`]) — so a file past it is no script this
    // emulator places.
    if source.len() > super::MAX_JOB_SCRIPT_BYTES {
        return None;
    }
    Some(RepositoryScript {
        path: path.to_string(),
        source: source.to_vec(),
    })
}

/// Why the code a synchronization read out of a repository was not written to the location the
/// job runs it from.
#[derive(Debug, Clone)]
pub enum ScriptNotWritten {
    /// The object store refused the write to the caller.
    Denied,
    /// The location names no object, or the store would not take the write, with what it
    /// answered.
    Unwritable(String),
}

/// Write the code a synchronization read out of the repository to the Amazon S3 location the
/// job runs its script from, so the job runs the code the repository holds.
///
/// The object store owns that object, so it is written THROUGH that service over the
/// in-process callback into this same emulator — the same seam a job run READS the script
/// back over ([`super::job_script`]).
///
/// Call it with NO state guard held — it awaits.
pub async fn write_job_script(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &str,
    source: &[u8],
) -> Result<(), ScriptNotWritten> {
    let Some((bucket, key)) = split_s3_location(location) else {
        return Err(ScriptNotWritten::Unwritable(
            "the location does not name an Amazon S3 object".to_string(),
        ));
    };
    if key.is_empty() || key.ends_with('/') {
        return Err(ScriptNotWritten::Unwritable(
            "the location does not name an Amazon S3 object".to_string(),
        ));
    }
    ::service_common::s3_client::s3_client(ctx.callback(), region)
        .put_object()
        .bucket(bucket)
        .key(key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(source.to_vec()))
        .send()
        .await
        .map(|_| ())
        .map_err(|error| {
            let code = error.code().unwrap_or_default().to_string();
            if ::service_common::s3_object_read::OBJECT_DENIED_CODES.contains(&code.as_str()) {
                return ScriptNotWritten::Denied;
            }
            ScriptNotWritten::Unwritable(format!(
                "the object store answered {:?}: {}",
                error.code(),
                ::aws_smithy_types::error::display::DisplayErrorContext(&error)
            ))
        })
}

/// An AWS SDK client for CodeCommit over the in-process callback into this same emulator,
/// built the way this crate builds the client for every other service it reads
/// ([`super::catalog_encryption`], [`super::column_statistics_source`]).
///
/// `region` is the request's own signing region, so a job's artifacts are read from the
/// repository of the Region the job lives in. The endpoint URL is only the address the
/// callback's transport routes on IN PROCESS: no socket is opened, no name is resolved and
/// nothing leaves this process. The Region is read as a Region LABEL first, so no
/// caller-supplied text reaches an endpoint authority.
pub(super) fn code_commit(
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
    use super::*;

    /// The folder a search starts in is the repository root when the configuration names no
    /// folder, and the named folder as one absolute path however the configuration spells it.
    #[test]
    fn the_search_starts_at_the_folder_the_configuration_names() {
        let cases = [
            (None, "/"),
            (Some(""), "/"),
            (Some("/"), "/"),
            (Some("jobs"), "/jobs"),
            (Some("/jobs"), "/jobs"),
            (Some("/jobs/"), "/jobs"),
            (Some("etl/jobs"), "/etl/jobs"),
        ];
        for (folder, expected) in cases {
            let details = SourceControlDetails {
                folder: folder.map(str::to_string),
                ..SourceControlDetails::default()
            };
            let actual = folder_path(&details);
            assert!(
                actual == expected,
                "case {folder:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// An artifact states a job's members whichever casing it spells them in, and whether it
    /// nests the job's configuration or states it at the top level.
    #[test]
    fn an_artifact_states_its_members_in_either_spelling() {
        let documents = [
            (
                "camel case, nested",
                br#"{"jobConfig":{"description":"from the repository","role":"arn:aws:iam::123456789012:role/r","command":"glueetl","version":"4.0","maxRetries":2,"timeout":11,"workerType":"G.2X","numberOfWorkers":7,"scriptLocation":"s3://bucket/a.py"}}"#.to_vec(),
            ),
            (
                "pascal case, flat",
                br#"{"Description":"from the repository","Role":"arn:aws:iam::123456789012:role/r","Command":{"Name":"glueetl","ScriptLocation":"s3://bucket/a.py"},"GlueVersion":"4.0","MaxRetries":2,"Timeout":11,"WorkerType":"G.2X","NumberOfWorkers":7}"#.to_vec(),
            ),
        ];
        for (case, document) in documents {
            let artifact = JobArtifact::parse("/j.json", None, &document)
                .unwrap_or_else(|| panic!("case {case}: the document did not parse"));
            assert!(
                artifact.text("Description").as_deref() == Some("from the repository"),
                "case {case}: expected the committed description, got {:?}",
                artifact.text("Description")
            );
            assert!(
                artifact.whole_number("Timeout") == Some(11),
                "case {case}: expected the committed timeout, got {:?}",
                artifact.whole_number("Timeout")
            );
            let command = artifact.command(&JobCommand::default());
            assert!(
                command.name.as_deref() == Some("glueetl")
                    && command.script_location.as_deref() == Some("s3://bucket/a.py"),
                "case {case}: expected the committed command, got {command:?}"
            );
        }
    }

    /// A document that is no JSON object at all is no job definition, and neither is one past
    #[test]
    fn a_document_that_is_no_object_is_no_definition() {
        for document in [&b"not json at all"[..], b"[1,2,3]", b"\"a string\""] {
            let parsed = JobArtifact::parse("/j.json", None, document);
            assert!(
                parsed.is_none(),
                "case {:?}: expected no definition, got one",
                String::from_utf8_lossy(document)
            );
        }
        // A well-formed document one byte past the bound, and the largest one inside it: the
        // bound is what decides, not the document's shape.
        let padding = |bytes: usize| format!(r#"{{"description":"{}"}}"#, "d".repeat(bytes));
        let inside = padding(MAX_ARTIFACT_BYTES - 20);
        let outside = padding(MAX_ARTIFACT_BYTES);
        assert!(
            inside.len() <= MAX_ARTIFACT_BYTES
                && JobArtifact::parse("/j.json", None, inside.as_bytes()).is_some(),
            "case inside the bound: expected a definition, got none for {} bytes",
            inside.len()
        );
        assert!(
            outside.len() > MAX_ARTIFACT_BYTES
                && JobArtifact::parse("/j.json", None, outside.as_bytes()).is_none(),
            "case past the bound: expected no definition, got one for {} bytes",
            outside.len()
        );
    }

    /// One row of the code-beside-a-definition table: the case, the paths the folder holds
    /// beside the artifact, the location the definition states, and the path expected.
    type ScriptCase<'a> = (&'a str, Vec<&'a str>, Option<&'a str>, Option<&'a str>);

    /// The code beside a definition is the file the definition's own `ScriptLocation` names,
    /// else the one named after the job, else the one other file of code in the job's folder —
    /// and nothing else a folder happens to hold.
    #[test]
    fn the_code_beside_a_definition_is_the_definition_s_own() {
        let artifact = "/etl/a-job/a-job.json";
        let cases: Vec<ScriptCase> = vec![
            (
                "named by the script location",
                vec!["/etl/a-job/main.py", "/etl/a-job/a-job.py"],
                Some("s3://bucket/scripts/main.py"),
                Some("/etl/a-job/main.py"),
            ),
            (
                "named after the job",
                vec!["/etl/a-job/a-job.py", "/etl/a-job/README.md"],
                None,
                Some("/etl/a-job/a-job.py"),
            ),
            (
                "the one other file of code",
                vec!["/etl/a-job/transform.scala"],
                None,
                Some("/etl/a-job/transform.scala"),
            ),
            (
                "the only sibling is not code",
                vec!["/etl/a-job/README.md"],
                Some("s3://bucket/scripts/main.py"),
                None,
            ),
            (
                "several siblings, none of them the definition's",
                vec!["/etl/a-job/README.md", "/etl/a-job/one.py", "/etl/a-job/two.py"],
                Some("s3://bucket/scripts/main.py"),
                None,
            ),
            ("nothing beside it", vec![], None, None),
        ];
        for (case, beside, script_location, expected) in cases {
            let mut siblings: Vec<String> = beside.iter().map(|path| (*path).to_string()).collect();
            siblings.push(artifact.to_string());
            let actual = script_path_beside(&siblings, artifact, script_location, "a-job");
            assert!(
                actual.as_deref() == expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
