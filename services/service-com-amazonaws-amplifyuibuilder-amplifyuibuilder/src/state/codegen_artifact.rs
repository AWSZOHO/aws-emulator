// SPDX-License-Identifier: CC0-1.0

//! What a code generation RUN publishes: the artifact the generated project is downloaded
//! from, the dependency packages that project needs, and the status the job settles to.
//!
//! A codegen job is started non-terminal, so the clock owes it a terminal status
//! ([`super::StoredCodegenJob::next_status_due`]). Materialising that transition is what
//! RUNS the generator: the app environment the job addresses is rendered into project
//! sources ([`super::codegen_sources`]), the sources are archived, the archive is held on
//! the job's own record and published at an address of this emulator, and the job reaches
//! the status its run earned — `succeeded` for a run that generated the project,
//! `failed` for one the generator reported errors from. The job's `statusMessage` carries
//! that outcome and those errors, so a caller that polls the job to completion learns
//! what the run did and, on a success, fetches exactly the bytes the run produced.
//!
//! The ADDRESS is published once, when the transition is materialised, rather than
//! recomputed per read: a reporting operation reports the record, so two reads of a
//! settled job answer the same URL.

use std::time::Duration;

use super::*;

/// The media type the published archive is served as.
pub const CODEGEN_ARTIFACT_MEDIA_TYPE: &str = "application/zip";

/// The fixed text the status message of a finished job carries.
pub const CODEGEN_JOB_FINISHED_MESSAGE: &str = "Finished job";

/// The fixed text the status message of a job whose run reported errors carries.
pub const CODEGEN_JOB_FAILED_MESSAGE: &str = "Failed job";

/// How many bytes of rendered source one run publishes before it is refused.
///
/// A published artifact is held for the life of the process — `GetCodegenJob` keeps
/// reporting the address it was published at — and [`super::CODEGEN_JOB_QUOTA`] bounds how
/// many jobs the store holds, so this is what bounds the bytes those jobs hold between
/// them. The emulator's OWN bound, like that quota: AWS publishes no size limit for a
/// generated project. A project over it is reported as a run that could not be generated
/// rather than silently truncated.
///
/// It bounds the WORK of a run as well as what the run retains: the generator stops as soon
/// as the project it has rendered passes this many bytes
/// ([`codegen_sources::render_project`]), so an over-size project is never materialised in
/// full. Together with [`MAX_CODEGEN_RUNS_PER_CALL`] that bounds the PRODUCT one request can
/// drive — at most that many runs of at most this many bytes each — rather than the two
/// factors separately.
pub const MAX_CODEGEN_ARTIFACT_SOURCE_BYTES: usize = 512 * 1024;

/// How many codegen runs one call materialises.
///
/// Materialising a job's owed transition RUNS the generator, and a caller can start every
/// job the store holds inside one transition delay, so without a bound here a single read
/// would drive one run per due job. A call therefore materialises at most this many, the
/// earliest due first, and leaves the rest due for the call after it: what one request can
/// drive is this many runs of at most [`MAX_CODEGEN_ARTIFACT_SOURCE_BYTES`] of source
/// each, whatever the store holds. The clock still owes every other due job its
/// transition, and the next call that reaches the store materialises the next few.
pub const MAX_CODEGEN_RUNS_PER_CALL: usize = 4;

/// How long the published address of an artifact stays valid.
///
/// The longest this emulator signs a URL for, because a job keeps REPORTING the one
/// address its run published: a shorter window would leave `GetCodegenJob` answering with
/// an address that no longer works, while the artifact it addresses is still held.
const CODEGEN_ARTIFACT_URL_VALIDITY: Duration = ::smithy_server_runtime::MAX_SIGNED_URL_EXPIRY;

/// Where this service publishes the artifact of one job.
///
/// It binds no modelled operation — every route of this model sits under `/app`,
/// `/export/app`, `/tags` or `/tokens`
/// (`smithy_query(query="digest")`) — which is what lets the service serve it from its
/// routing-error seam, the way a presigned address of a plane outside the model is served.
const CODEGEN_ARTIFACT_PREFIX: &str = "/codegen-artifacts/";

/// The archive one job's run published: the bytes, read back by whoever follows the
/// address the job reports.
#[derive(Clone)]
pub struct CodegenArtifact {
    /// The archive itself.
    pub content: ::bytes::Bytes,
    /// What it is read as.
    pub media_type: &'static str,
}

/// Prints what the archive IS rather than the bytes it holds, so a record carrying one
/// stays readable in a log or a test failure.
impl ::std::fmt::Debug for CodegenArtifact {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("CodegenArtifact")
            .field("media_type", &self.media_type)
            .field("bytes", &self.content.len())
            .finish()
    }
}

/// What a settle needs to publish an address of this emulator: the emulator's own URL
/// signer, and the name this service signs under.
///
/// A handler builds one from its request context and hands it to the settle; the store
/// itself reaches no context. See [`super::ComAmazonawsAmplifyuibuilderAmplifyuibuilderState::settle_codegen_jobs`].
#[derive(Debug, Clone)]
pub struct ArtifactAddress {
    signer: ::smithy_server_runtime::UrlSigner,
    signing_name: String,
}

impl ArtifactAddress {
    /// The signer and signing name of the request being served.
    pub fn of(ctx: &::smithy_server_runtime::OperationContext<'_>) -> Self {
        Self {
            signer: ctx.url_signer(),
            signing_name: ctx.identity().signing_name().to_string(),
        }
    }

    /// The address one job's artifact is downloaded from: its own path, SigV4
    /// query-presigned against the base this emulator publishes.
    ///
    /// The artifact is FETCHED by whatever the caller hands the URL to, with no
    /// `Authorization` header of its own, so the address carries its authorisation in the
    /// query. `None` for a request this emulator cannot sign, which is what makes a run
    /// that cannot publish an address a run that did not publish an artifact.
    fn published(&self, app_id: &str, job_id: &str) -> Option<String> {
        let path = codegen_artifact_path(app_id, job_id);
        let request = ::smithy_server_runtime::SignedUrlRequest::new(
            ::smithy_server_runtime::http::Method::GET,
            &self.signing_name,
            &path,
        );
        self.signer
            .sign(request, CODEGEN_ARTIFACT_URL_VALIDITY)
            .ok()
            .map(|signed| signed.as_str().to_string())
    }
}

/// The path one job's published artifact is served on.
pub fn codegen_artifact_path(app_id: &str, job_id: &str) -> String {
    format!("{CODEGEN_ARTIFACT_PREFIX}{app_id}/{job_id}")
}

/// Which job's artifact a request path names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodegenArtifactTarget {
    /// The Amplify app the job belongs to.
    pub app_id: String,
    /// The job that published the artifact.
    pub job_id: String,
}

/// The artifact a request path names, or `None` for a path this service publishes nothing
/// at.
pub fn parse_codegen_artifact_path(path: &str) -> Option<CodegenArtifactTarget> {
    let rest = path.strip_prefix(CODEGEN_ARTIFACT_PREFIX)?;
    let mut segments = rest.split('/');
    let (Some(app_id), Some(job_id), None) = (segments.next(), segments.next(), segments.next())
    else {
        return None;
    };
    if app_id.is_empty() || job_id.is_empty() {
        return None;
    }
    Some(CodegenArtifactTarget {
        app_id: app_id.to_string(),
        job_id: job_id.to_string(),
    })
}

/// What a run publishes onto the job's record when the clock materialises its transition.
#[derive(Debug)]
pub(super) struct PublishedRun {
    /// The terminal status the run earned.
    pub status: &'static str,
    /// The document reporting the run's outcome and whatever errors it produced.
    pub status_message: String,
    /// Where the generated project is downloaded from, for a run that published one.
    pub asset: Option<CodegenJobAsset>,
    /// The packages the generated project needs, for a run that generated one.
    pub dependencies: Option<Vec<CodegenDependency>>,
    /// The archive itself, held so the address above leads to it.
    pub artifact: Option<CodegenArtifact>,
}

impl ComAmazonawsAmplifyuibuilderAmplifyuibuilderState {
    /// Run the code generator for one job and report what the run publishes.
    ///
    /// The run reads the app environment the job addresses — its components, its forms and
    /// its themes — renders the project the job's configuration asks for, and publishes it
    /// as the job's artifact. A run the generator reported errors from publishes no
    /// artifact and no dependency list: there is no project code to download, and none to
    /// name the packages of.
    pub(super) fn published_codegen_run(
        &self,
        job: &StoredCodegenJob,
        address: &ArtifactAddress,
    ) -> PublishedRun {
        let project = codegen_sources::react_project(&job.render_config);
        let rendered = codegen_sources::render_project(
            self.components_in(&job.app_id, &job.environment_name),
            self.forms_in(&job.app_id, &job.environment_name),
            self.themes_in(&job.app_id, &job.environment_name),
            &project,
        );
        let mut errors = rendered.errors;
        let published = errors.is_empty().then(|| {
            // The archive, and the address it is served at: a run publishes both or
            // neither, so a job never reports an address that leads to nothing.
            let content = archived(&rendered.files)?;
            let download_url = address.published(&job.app_id, &job.id)?;
            Some((content, download_url))
        });
        match published.flatten() {
            Some((content, download_url)) => PublishedRun {
                status: CODEGEN_JOB_SUCCEEDED,
                status_message: codegen_status_message(CODEGEN_JOB_FINISHED_MESSAGE, &[]),
                asset: Some(CodegenJobAsset {
                    download_url: Some(download_url),
                }),
                dependencies: Some(published_dependencies(&job.render_config)),
                artifact: Some(CodegenArtifact {
                    content,
                    media_type: CODEGEN_ARTIFACT_MEDIA_TYPE,
                }),
            },
            None => {
                if errors.is_empty() {
                    errors.push(
                        "the generated project could not be archived and published"
                            .to_string(),
                    );
                }
                PublishedRun {
                    status: CODEGEN_JOB_FAILED,
                    status_message: codegen_status_message(CODEGEN_JOB_FAILED_MESSAGE, &errors),
                    asset: None,
                    dependencies: None,
                    artifact: None,
                }
            }
        }
    }

    /// The artifact one request to a published address names, or `None` when this store
    /// holds none there.
    ///
    /// A job id is minted unused within its app environment, so the app and the job
    /// address one record; the environment is not part of the address because the pair
    /// already names it.
    pub fn codegen_artifact(&self, target: &CodegenArtifactTarget) -> Option<CodegenArtifact> {
        self.codegen_jobs
            .iter()
            .filter(|((app_id, _), _)| app_id == &target.app_id)
            .flat_map(|(_, jobs)| jobs.iter())
            .find(|job| job.id == target.job_id)
            .and_then(|job| job.artifact.clone())
    }
}

/// The document a settled job reports as its `statusMessage`: what the run did, and the
/// errors it produced.
///
/// `CodegenJob$statusMessage` is "the customized status message for the code generation
/// job" (`smithy_query(query="shape", shape="CodegenJob")`) — free text on the wire, and
/// the text AmplifyUIBuilder puts there is this JSON document, the outcome first and the
/// job's codegen errors after it. It is written out rather than serialized from a map so
/// that the two members keep that order whatever a map's own ordering is.
fn codegen_status_message(message: &str, errors: &[String]) -> String {
    let reported: Vec<::serde_json::Value> = errors
        .iter()
        .map(|error| ::serde_json::json!({"message": error}))
        .collect();
    format!(
        "{{\"message\":{},\"codegenErrors\":{}}}",
        ::serde_json::Value::String(message.to_string()),
        ::serde_json::Value::Array(reported)
    )
}

/// One package of the dependency catalog: what it is called, the version the generated
/// code is written against, and why the project needs it.
struct CatalogEntry {
    name: &'static str,
    supported_version: &'static str,
    reason: &'static str,
}

/// The packages the generated project code may require.
///
/// `CodegenJob$dependencies` "lists the dependency packages that may be required for the
/// project code to run" (`smithy_query(query="shape", shape="CodegenJob")`), and the model
/// names none of them: this is the catalog AmplifyUIBuilder publishes for a React codegen
/// job — the UI library the generated components are built from, the Amplify library their
/// data access runs on, and the storage components a file field renders with — each with
/// the version the generated code is written against and the reason the project needs it.
const DEPENDENCY_CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        name: "@aws-amplify/ui-react",
        supported_version: "^6.0.0",
        reason: "Required to leverage Amplify UI primitives, and Amplify Studio component \
                 helper functions.",
    },
    CatalogEntry {
        name: "aws-amplify",
        supported_version: "^6.0.0",
        reason: "Required to leverage DataStore.",
    },
    CatalogEntry {
        name: "@aws-amplify/ui-react-storage",
        supported_version: "^3.0.0",
        reason: "Required to leverage StorageManager.",
    },
];

/// The dependency packages one job's generated project needs.
///
/// Every package of the catalog, at the version the project is built against: the version
/// the job's render configuration PINNED for it where it pinned one — that is what
/// `ReactStartCodegenJobData$dependencies` carries, "the dependency version of the project
/// code to be generated" (`smithy_query(query="shape",
/// shape="ReactStartCodegenJobData")`) — and the catalog's own otherwise. Whether an entry
/// reports semantic versioning is read off the version itself rather than assumed, so a
/// job that pinned something that is not a version requirement is reported as having done
/// so.
pub(super) fn published_dependencies(config: &CodegenJobRenderConfig) -> Vec<CodegenDependency> {
    let pinned = match config {
        CodegenJobRenderConfig::React(react) => react.dependencies.as_ref(),
    };
    DEPENDENCY_CATALOG
        .iter()
        .map(|entry| {
            let version = pinned
                .and_then(|pinned| pinned.get(entry.name))
                .map_or(entry.supported_version, String::as_str);
            CodegenDependency {
                name: Some(entry.name.to_string()),
                supported_version: Some(version.to_string()),
                is_sem_ver: Some(is_semantic_version(version)),
                reason: Some(entry.reason.to_string()),
            }
        })
        .collect()
}

/// Whether `version` is a semantic-versioning requirement, which is what
/// `CodegenDependency$isSemVer` reports ("determines if the dependency package is using
/// Semantic versioning").
///
/// Decided by the `semver` crate's own parser rather than by a pattern of this crate's:
/// the question is exactly whether the text is a version requirement under that
/// specification.
fn is_semantic_version(version: &str) -> bool {
    ::semver::VersionReq::parse(version).is_ok()
}

/// The rendered project as one archive, or `None` when it could not be written.
///
/// Every entry carries a fixed timestamp rather than the clock's, so one app environment
/// archives to the same bytes however often it is generated, and the artifact of a job is
/// the same bytes however often it is downloaded.
fn archived(files: &[codegen_sources::GeneratedFile]) -> Option<::bytes::Bytes> {
    use ::std::io::Write as _;

    let mut archive = ::zip::ZipWriter::new(::std::io::Cursor::new(Vec::new()));
    let options =
        ::zip::write::SimpleFileOptions::default().last_modified_time(::zip::DateTime::default());
    for file in files {
        archive.start_file(&file.path, options).ok()?;
        archive.write_all(file.source.as_bytes()).ok()?;
    }
    archive
        .finish()
        .ok()
        .map(|written| ::bytes::Bytes::from(written.into_inner()))
}
