// SPDX-License-Identifier: CC0-1.0

//! The README a workflow — or one of its versions — was given the CONTENT of, and the
//! address a read's export reports it at.
//!
//! `CreateWorkflow`, `UpdateWorkflow`, `CreateWorkflowVersion` and `UpdateWorkflowVersion`
//! all carry `readmeMarkdown`, "The markdown content for the workflow's README file", so the
//! content is something a caller HANDS this service and the service holds it on the one
//! record it belongs to. `GetWorkflow` and `GetWorkflowVersion` report it as `readme`, whose
//! modelled shape (`ReadmeS3PresignedUrl`) is an ADDRESS and not the markdown itself: a read
//! that asks for the README export is answered with a presigned URL the caller then fetches
//! the content from.
//!
//! That URL has to be one a caller can reach, so it is presigned against THIS emulator's own
//! base URL ([`readme_url`]) — no production AWS host resolves to it — and the record it
//! names travels in the PATH, laid out the way a path-style URL into an object store carries
//! one: the store's own first segment ([`README_STORE`]), the account the workflow belongs
//! to, and the workflow (and version) the README is held on.
//!
//! [`parse_readme_target`] reads that path back, so the URL a read hands out and the request
//! `crate::service`'s readme plane claims cannot disagree about which record is addressed. A
//! presigned URL is followed with no `Authorization` header — it carries its SigV4 credential
//! in the QUERY instead — so the emulator's front door verifies that signature, its expiry
//! and the method and path it was minted for before any content is served.
//!
//! A workflow no README content was ever given has no such address: a read of one reports no
//! `readme` at all rather than a URL that would answer with nothing.

use std::time::Duration;

/// The first path segment every README address carries: the store this service keeps workflow
/// README content in.
///
/// It is NOT per-region, because the records it serves from are not: one workflow id names one
/// stored workflow in this emulator, whatever Region a later read is signed for.
pub const README_STORE: &str = "aws-healthomics-workflow-readme";

/// The path segment that opens the workflow part of a README address, mirroring the
/// `/workflow/{id}` the model binds its control-plane reads at.
const README_WORKFLOW_SEGMENT: &str = "workflow";

/// The segment between a workflow and the version a README belongs to, mirroring the
/// `/workflow/{workflowId}/version/{versionName}` the model binds a version's reads at.
const README_VERSION_SEGMENT: &str = "version";

/// The object name a README address ends with: a workflow README is a markdown file, and
/// `readmePath`'s own documentation calls the file in a repository's root `README.md`.
const README_OBJECT_NAME: &str = "README.md";

/// The media type a README's content is served under.
///
/// The modelled `ReadmeMarkdown` shape carries `@mediaType("text/markdown")`
/// (`smithy_query(query="shape",shape="ReadmeMarkdown")`), so that is what the content IS and
/// what a fetch of it is labelled with.
pub const README_MEDIA_TYPE: &str = "text/markdown";

/// How long a README address a read reports stays valid.
///
/// No published span states it, so this is the emulator's own choice, generous enough for a
/// caller to follow the URL it was just handed and short enough that the address is not a
/// standing grant.
pub const README_URL_EXPIRY: Duration = Duration::from_secs(15 * 60);

/// The value of the modelled `WorkflowExport` enum that asks for the README
/// (`smithy_query(query="shape",shape="WorkflowExport")` -> DEFINITION | README).
pub const WORKFLOW_EXPORT_README: &str = "README";

/// Whether `export` asks for the README export.
#[must_use]
pub fn names_readme_export(export: Option<&[String]>) -> bool {
    export.is_some_and(|export| {
        export
            .iter()
            .any(|value| value == WORKFLOW_EXPORT_README)
    })
}

/// The first export value this service serves nothing for, or `None` when every value the
/// request named is one it does serve.
///
/// Only the README's content is held here: the other modelled value, `DEFINITION`, asks for
/// the definition ARCHIVE as an object, and this emulator keeps a definition's documents
/// rather than the archive bytes a create carried, so there is no definition object to address
/// and a request for one is still refused rather than answered.
#[must_use]
pub fn unserved_export(export: Option<&[String]>) -> Option<&str> {
    export?
        .iter()
        .map(String::as_str)
        .find(|value| *value != WORKFLOW_EXPORT_README)
}

/// The most README content this service holds for one workflow or one version.
///
/// From the `readmeUri` member's own documentation on `CreateWorkflow` and
/// `CreateWorkflowVersion`, which states the requirements on a README this service takes:
/// "The max README content length is 500 KiB." The limit is the CONTENT's, so it holds however
/// the content arrived — the inline markdown a request carries included — and the content is
/// held in this process's memory, so this is where that growth stops.
pub const MAX_README_BYTES: usize = 500 * 1024;

/// Why the README content a request carries is unacceptable, or `None` when it is within
/// [`MAX_README_BYTES`].
///
/// The model publishes no length on `ReadmeMarkdown`, so the centralized walk cannot refuse an
/// oversized one and this is where that bound lives. Every operation that stores README
/// content applies this one rule, each rendering the refusal as its own modelled
/// `ValidationException`.
#[must_use]
pub fn readme_bounds_rejection(readme_markdown: Option<&String>) -> Option<String> {
    let length = readme_markdown.map_or(0, String::len);
    (length > MAX_README_BYTES).then(|| {
        format!(
            "readmeMarkdown carries {length} bytes, more than the {MAX_README_BYTES} this \
             service accepts"
        )
    })
}

/// Apply the README content an update names to a workflow or to one of its versions: one
/// rule, stated once, because `UpdateWorkflow` and `UpdateWorkflowVersion` model the same
/// member over records that keep their own copy of it.
///
/// The content is written only when the request named it, so an update that says nothing about
/// the README leaves the content exactly as it stood and never clears it: the member is the
/// documentation a reader of the workflow fetches, and an update silent about it is not an
/// instruction to drop it.
pub fn apply_readme_markdown(held: &mut Option<String>, requested: Option<String>) {
    if let Some(content) = requested {
        *held = Some(content);
    }
}

/// The decoded path one workflow's README content is addressed at.
///
/// ONE place states the form, so the URL a read hands out and the request the readme plane
/// claims back cannot disagree about it (see [`parse_readme_target`]).
#[must_use]
pub fn readme_object_path(workflow_id: &str, version_name: Option<&str>) -> String {
    let account = ::engine::emulator_account_id();
    match version_name {
        Some(version) => format!(
            "/{README_STORE}/{account}/{README_WORKFLOW_SEGMENT}/{workflow_id}\
             /{README_VERSION_SEGMENT}/{version}/{README_OBJECT_NAME}"
        ),
        None => format!(
            "/{README_STORE}/{account}/{README_WORKFLOW_SEGMENT}/{workflow_id}\
             /{README_OBJECT_NAME}"
        ),
    }
}

/// The presigned URL a read reports for the README content of a workflow, or of one of its
/// versions.
///
/// Signed through the framework's own signer, which is what makes the address both a
/// presigned one and one this emulator answers: it signs for the emulator's current base URL,
/// so the host it names is the host the caller reached this service on rather than a host only
/// AWS serves.
///
/// `None` when the signer refuses the request, which nothing about a stored id or this
/// emulator's endpoint makes it do: the member is then simply not reported, rather than
/// reported as an address no caller could follow.
///
/// The address is reported in FULL. The modelled `ReadmeS3PresignedUrl` declares a maximum of
/// 256 characters, which a SigV4 query-presigned URL — the form the member's own shape name
/// says this value takes — does not fit inside; a shortened one addresses nothing, so the
/// length the model publishes describes the member rather than bounding what can usefully be
/// reported for it.
#[must_use]
pub fn readme_url(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    workflow_id: &str,
    version_name: Option<&str>,
) -> Option<String> {
    let path = readme_object_path(workflow_id, version_name);
    let request = smithy_server_runtime::SignedUrlRequest::new(
        ::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    ctx.url_signer()
        .sign(request, README_URL_EXPIRY)
        .ok()
        .map(|signed| signed.as_str().to_string())
}

/// What a README address names: the workflow, and the version inside it when the address
/// carries one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadmeTarget {
    /// The workflow's id, as the modelled `^[0-9]+$` renders it.
    pub workflow_id: String,
    /// The version's name, for an address naming one; `None` for the workflow's own README.
    pub version_name: Option<String>,
}

/// Whether `path` addresses this service's README store: its first segment names that store.
///
/// The STORE is what makes a request one of the readme plane's, rather than the record under
/// it: an address no held README answers is then answered by the plane as the content it does
/// not hold, rather than by the router as a request naming no operation.
#[must_use]
pub fn addresses_readme_store(path: &str) -> bool {
    path.strip_prefix('/')
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(store, _)| store == README_STORE)
}

/// The record a README address names, or `None` when it names none this service could hold
/// one for.
///
/// Read from the SAME parts [`readme_object_path`] builds the address out of, so an address a
/// read minted resolves here and nothing else does. Any signature the URL carries is not part
/// of WHICH record it names, so it plays no part here.
#[must_use]
pub fn parse_readme_target(path: &str) -> Option<ReadmeTarget> {
    let rest = path.strip_prefix(&format!("/{README_STORE}/"))?;
    let segments: Vec<&str> = rest.split('/').collect();
    let (account, workflow_id, version_name) = match segments.as_slice() {
        [account, workflow, id, object]
            if *workflow == README_WORKFLOW_SEGMENT && *object == README_OBJECT_NAME =>
        {
            (*account, *id, None)
        }
        [account, workflow, id, version, name, object]
            if *workflow == README_WORKFLOW_SEGMENT
                && *version == README_VERSION_SEGMENT
                && *object == README_OBJECT_NAME =>
        {
            (*account, *id, Some(*name))
        }
        _ => return None,
    };
    if !super::is_emulator_account(account) {
        return None;
    }
    if workflow_id.is_empty() || !workflow_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(ReadmeTarget {
        workflow_id: workflow_id.to_string(),
        version_name: version_name.map(smithy_server_runtime::percent_decode),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an address this service mints for a README resolves back to the very record it
    /// was minted for, and nothing else resolves at all. The rows span a workflow's own
    /// README and a version's, over ids and version names of different widths.
    #[test]
    fn a_readme_address_resolves_to_the_record_it_names() {
        let rows: &[(&str, Option<&str>)] = &[
            ("1234567", None),
            ("1234567", Some("v1")),
            ("9", Some("A-release_2.0")),
            ("999999999999999999", None),
        ];
        for (workflow_id, version_name) in rows {
            let path = readme_object_path(workflow_id, *version_name);
            let case = format!("{workflow_id}/{version_name:?}");
            assert!(
                addresses_readme_store(&path),
                "case {case}: expected {path} to address the readme store"
            );
            assert_eq!(
                parse_readme_target(&path),
                Some(ReadmeTarget {
                    workflow_id: workflow_id.to_string(),
                    version_name: version_name.map(str::to_string),
                }),
                "case {case}: expected {path} to resolve to that record"
            );
        }
    }

    /// RULE: a path that is not one of this store's addresses resolves to no record, so the
    /// plane serves nothing for it. The rows span a foreign account, a non-numeric id, a
    /// missing object name, another store's first segment and a modelled control-plane path.
    #[test]
    fn only_this_stores_own_addresses_resolve() {
        let account = ::engine::emulator_account_id();
        let rows: &[&str] = &[
            &format!("/{README_STORE}/000000000001/workflow/1234567/README.md"),
            &format!("/{README_STORE}/{account}/workflow/not-a-number/README.md"),
            &format!("/{README_STORE}/{account}/workflow/1234567"),
            &format!("/{README_STORE}/{account}/workflow/1234567/README.txt"),
            &format!("/{README_STORE}/{account}/run/1234567/README.md"),
            "/other-store/1234567/README.md",
            "/workflow/1234567",
        ];
        for path in rows {
            assert_eq!(
                parse_readme_target(path),
                None,
                "case {path:?}: expected no record to resolve"
            );
        }
    }

    /// RULE: a read's `export` asks for the README when it names that value, and the values
    /// this service serves nothing for are reported as such. The rows span each modelled
    /// value, both orders of the pair, an empty list and no list at all.
    #[test]
    fn an_export_names_what_it_asks_for() {
        /// One row: the export list, whether it asks for the README, and the first value it
        /// names that this service serves nothing for.
        struct Row {
            export: Option<&'static [&'static str]>,
            names_readme: bool,
            unserved: Option<&'static str>,
        }
        let rows: &[Row] = &[
            Row {
                export: None,
                names_readme: false,
                unserved: None,
            },
            Row {
                export: Some(&[]),
                names_readme: false,
                unserved: None,
            },
            Row {
                export: Some(&["README"]),
                names_readme: true,
                unserved: None,
            },
            Row {
                export: Some(&["DEFINITION"]),
                names_readme: false,
                unserved: Some("DEFINITION"),
            },
            Row {
                export: Some(&["README", "DEFINITION"]),
                names_readme: true,
                unserved: Some("DEFINITION"),
            },
            Row {
                export: Some(&["DEFINITION", "README"]),
                names_readme: true,
                unserved: Some("DEFINITION"),
            },
        ];
        for row in rows {
            let owned: Option<Vec<String>> = row
                .export
                .map(|values| values.iter().map(|value| (*value).to_string()).collect());
            let export = owned.as_deref();
            let case = row.export;
            assert_eq!(
                names_readme_export(export),
                row.names_readme,
                "case {case:?}: expected names_readme_export = {}",
                row.names_readme
            );
            assert_eq!(
                unserved_export(export),
                row.unserved,
                "case {case:?}: expected the unserved value {:?}",
                row.unserved
            );
        }
    }
}
