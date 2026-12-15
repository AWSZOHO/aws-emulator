// SPDX-License-Identifier: CC0-1.0

//! The JOB CONFIG SCHEMA slice of this service's state: the schema a model-customization
//! job's `JobConfigDocument` has to conform to, the one `DescribeJobSchemaVersion` reports
//! and `CreateJob` admits a document against, under the versions `ListJobSchemaVersions`
//! lists.
//!
//! `CreateJob`'s own doc: "Before creating a job, call `ListJobSchemaVersions` and
//! `DescribeJobSchemaVersion` to retrieve the configuration schema for your job category.
//! The `JobConfigDocument` must conform to the schema specified by
//! `JobConfigSchemaVersion`." So the schema is a resource of the service rather than of any
//! one operation: it is stated once here, the reader reports it and the create judges a
//! document against it, which is why neither of them can describe a different schema from
//! the other.
//!
//! # What the schema requires
//!
//! The service answers a non-conforming document with the schema layer's own diagnostic,
//! and that diagnostic is the evidence for what the schema declares: its required
//! properties, and that it allows no others
//! (`object instance has properties which are not allowed by the schema`). The recorded
//! refusal names [`REQUIRED_PROPERTIES`]; no recording covers a second shape, so the one
//! schema version the service publishes ([`SCHEMA_VERSION`]) is the schema of every
//! `JobCategory`. The INNER shape of each property is not evidenced by any recording and is
//! therefore not claimed: a document carrying the properties the schema names conforms.

/// The version the service publishes its job configuration schema under, in the
/// `JobSchemaVersion` form (`pattern ^\d+\.\d+\.\d+$`): the first, since this emulator has
/// published no revision of it.
pub const SCHEMA_VERSION: &str = "1.0.0";

/// The schema versions this service publishes, LATEST FIRST: the order
/// `ListJobSchemaVersions` walks them in, so the first entry is the version
/// `DescribeJobSchemaVersion` answers a request that names none with.
///
/// One entry, because this emulator has published no revision of the schema
/// ([`SCHEMA_VERSION`]), and the module doc above is why the catalogue is not keyed by job
/// category: the one version it holds is the schema of every one of them.
const PUBLISHED_VERSIONS: [&str; 1] = [SCHEMA_VERSION];

/// [`PUBLISHED_VERSIONS`], as the listing and the reader walk it — the one catalogue both
/// resolve a version against, so neither can publish a version the other does not.
#[must_use]
pub fn published_versions() -> &'static [&'static str] {
    &PUBLISHED_VERSIONS
}

/// Whether this service publishes `version`. A version it does not publish names a schema
/// it does not hold, which is `DescribeJobSchemaVersion`'s modelled `ResourceNotFound`.
#[must_use]
pub fn is_published(version: &str) -> bool {
    PUBLISHED_VERSIONS.contains(&version)
}

/// How this service states that it publishes no schema under the version a request named:
/// the version AS THE CALLER SENT IT, then the job category the version was looked up
/// under.
///
/// A schema is addressed by BOTH halves — a job category and a version within it — so the
/// refusal names both: a caller probing several categories for one version tells from the
/// sentence alone which pair the service holds no schema for. Both values come from the
/// request, and the sentence carries nothing else.
#[must_use]
pub fn version_not_found(version: &str, job_category: &str) -> String {
    format!("Schema version {version} not found for job category {job_category}")
}

/// How many schema versions one page of `ListJobSchemaVersions` carries when the request
/// names no `MaxResults`: that member's own doc ("The maximum number of schema versions to
/// return in the response. The default value is 5.").
pub const DEFAULT_PAGE_SIZE: i32 = 5;

/// One page of `versions`, and the token that resumes after it — `None` for the last page,
/// so a paginating client stops.
///
/// The whole result is `None` where `next_token` names no boundary of `versions`: a token
/// this service never issued and one issued for a version the catalogue no longer holds are
/// the same unusable token, which every paginated listing of this service refuses alike
/// ([`super::STALE_PAGE_TOKEN`]).
///
/// The page carries `max_results` entries where the request names one, bounded by the
/// service's own page ceiling ([`super::MAX_PAGE_SIZE`]), and [`DEFAULT_PAGE_SIZE`] where it
/// does not. Walking the token from the first page therefore reports every published
/// version exactly once, whatever page size the caller asked for.
#[must_use]
pub fn version_page(
    versions: &[&str],
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Option<(Vec<String>, Option<String>)> {
    let start = match next_token {
        None => 0,
        Some(token) => {
            let resumed_after = super::decode_page_token(token)
                .and_then(|named| versions.iter().position(|held| *held == named))?;
            resumed_after + 1
        }
    };
    let page_size = max_results
        .map_or(DEFAULT_PAGE_SIZE, |max| {
            max.clamp(1, super::MAX_PAGE_SIZE)
        })
        .unsigned_abs() as usize;
    let end = start.saturating_add(page_size).min(versions.len());
    let page: Vec<String> = versions[start..end]
        .iter()
        .map(|version| (*version).to_string())
        .collect();
    let next_token = match page.last() {
        // A token only where a further page exists, so a paginating client stops.
        Some(last) if end < versions.len() => Some(super::encode_page_token(last)),
        _ => None,
    };
    Some((page, next_token))
}

/// The properties a job configuration document has to carry, in the order the schema
/// layer's diagnostic lists them (a total order on the names, so one document is refused
/// with one sentence however its own members happened to be ordered).
///
/// Read off the recorded schema diagnostic, which lists exactly these as the document's
/// required properties.
pub const REQUIRED_PROPERTIES: [&str; 5] = [
    "AgentConfig",
    "InputDataConfig",
    "ModelPackageConfig",
    "OutputDataConfig",
    "TrainingConfig",
];

/// The fixed text the refusal of a non-conforming document opens with, before the schema
/// layer's own findings.
const SCHEMA_VALIDATION_FAILED: &str = "Job config document failed schema validation: ";

/// How the schema layer separates the findings of one refusal.
const FINDING_SEPARATOR: &str = "; ";

/// How many properties the schema layer's unknown-property finding lists before it stops.
///
/// A configuration document is a caller-supplied value of up to `JobConfigDocument`'s
/// modelled 262144 bytes, so the properties it can carry are bounded only by its own size:
/// without this, one request could size the refusal it is answered with. The findings
/// themselves are read off the document's TOP LEVEL only — nothing here recurses into a
/// property's value, and the document is read by the maintained JSON parser, which bounds
/// its own nesting — so this is the only growth this check has.
const MAX_REPORTED_PROPERTIES: usize = 10;

/// The JSON Schema document `DescribeJobSchemaVersion` reports for a job category: the
/// object of [`REQUIRED_PROPERTIES`], every one of them required and no other property
/// allowed — which is what the refusal diagnostic says the schema declares.
#[must_use]
pub fn schema_document() -> String {
    let properties: Vec<String> = REQUIRED_PROPERTIES
        .iter()
        .map(|property| format!("\"{property}\":{{\"type\":\"object\"}}"))
        .collect();
    let required: Vec<String> = REQUIRED_PROPERTIES
        .iter()
        .map(|property| format!("\"{property}\""))
        .collect();
    format!(
        "{{\"$schema\":\"http://json-schema.org/draft-07/schema#\",\"type\":\"object\",\
         \"properties\":{{{}}},\"required\":[{}],\"additionalProperties\":false}}",
        properties.join(","),
        required.join(",")
    )
}

/// Why `document` does not conform to the job configuration schema, or `None` when it
/// does.
///
/// The sentence is the schema layer's: the fixed opening, then each finding in the order
/// that layer reports them — the properties the schema does not allow, then the required
/// properties the document is missing. A document that is not a JSON object carries none of
/// the schema's properties at all, so that is the one finding reported for it.
#[must_use]
pub fn document_refusal(document: &str) -> Option<String> {
    let findings = findings(document);
    (!findings.is_empty())
        .then(|| format!("{SCHEMA_VALIDATION_FAILED}{}", findings.join(FINDING_SEPARATOR)))
}

/// The schema layer's findings against `document`, in the order it reports them. Empty for
/// a document that conforms.
fn findings(document: &str) -> Vec<String> {
    let Ok(value) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return vec![type_finding("string")];
    };
    let Some(members) = value.as_object() else {
        return vec![type_finding(primitive_type(&value))];
    };
    let mut findings = Vec::new();
    let unknown: Vec<&String> = members
        .keys()
        .filter(|name| !REQUIRED_PROPERTIES.contains(&name.as_str()))
        .take(MAX_REPORTED_PROPERTIES)
        .collect();
    if !unknown.is_empty() {
        findings.push(format!(
            "object instance has properties which are not allowed by the schema: {}",
            quoted_list(unknown.into_iter().map(String::as_str))
        ));
    }
    let missing: Vec<&str> = REQUIRED_PROPERTIES
        .iter()
        .copied()
        .filter(|property| !members.contains_key(*property))
        .collect();
    if !missing.is_empty() {
        findings.push(format!(
            "object has missing required properties ({})",
            quoted_list(missing.into_iter())
        ));
    }
    findings
}

/// The finding the schema layer reports for a document of the wrong type: the type it
/// found, against the one the schema allows.
fn type_finding(found: &str) -> String {
    format!(
        "instance type ({found}) does not match any allowed primitive type (allowed: {})",
        quoted_list(::std::iter::once("object"))
    )
}

/// The JSON primitive type `value` is, as the schema layer names one.
fn primitive_type(value: &::serde_json::Value) -> &'static str {
    match value {
        ::serde_json::Value::Null => "null",
        ::serde_json::Value::Bool(_) => "boolean",
        ::serde_json::Value::Number(number) if number.is_f64() => "number",
        ::serde_json::Value::Number(_) => "integer",
        ::serde_json::Value::String(_) => "string",
        ::serde_json::Value::Array(_) => "array",
        ::serde_json::Value::Object(_) => "object",
    }
}

/// A list of names as the schema layer renders one: each quoted, comma-separated, in
/// brackets.
fn quoted_list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let quoted: Vec<String> = names.map(|name| format!("\"{name}\"")).collect();
    format!("[{}]", quoted.join(","))
}

#[cfg(test)]
mod tests {
    use super::{
        document_refusal, is_published, published_versions, schema_document, version_page,
        DEFAULT_PAGE_SIZE, REQUIRED_PROPERTIES, SCHEMA_VERSION,
    };

    /// A catalogue of `count` distinct `JobSchemaVersion`s, latest first, as the published
    /// one is ordered.
    fn catalogue(count: usize) -> Vec<String> {
        (0..count).map(|minor| format!("1.{minor}.0")).rev().collect()
    }

    /// RULE: one page carries at most the page size the request asked for (the documented
    /// default where it named none, the service ceiling where it asked for more), and the
    /// token resumes after the page — so walking from the first page reports every
    /// published version exactly once, in the catalogue's order.
    #[test]
    fn walking_the_token_reports_every_version_once_whatever_the_page_size() {
        // Rows differ along the number of versions published and the page size asked for:
        // absent (the documented default), each bound of `MaxResults`' modelled 1..100
        // range, and sizes either side of a catalogue's length.
        for count in [0_usize, 1, 2, 5, 6, 13] {
            let owned = catalogue(count);
            let versions: Vec<&str> = owned.iter().map(String::as_str).collect();
            for max_results in [None, Some(1), Some(2), Some(5), Some(7), Some(100)] {
                let case = format!("count={count}/max_results={max_results:?}");
                let expected_page = usize::try_from(
                    max_results
                        .unwrap_or(DEFAULT_PAGE_SIZE)
                        .min(super::super::MAX_PAGE_SIZE),
                )
                .expect("a positive page size");

                let mut seen: Vec<String> = Vec::new();
                let mut token: Option<String> = None;
                let mut pages = 0_usize;
                loop {
                    let (page, next) =
                        version_page(&versions, max_results, token.as_deref()).unwrap_or_else(|| {
                            panic!("case {case:?}: expected page {pages} to resolve, got no page")
                        });
                    assert!(
                        page.len() <= expected_page,
                        "case {case:?}: expected at most {expected_page} per page, got \
                         {:?}",
                        page.len()
                    );
                    seen.extend(page.iter().cloned());
                    pages += 1;
                    assert!(
                        pages <= count + 1,
                        "case {case:?}: expected the walk to stop, got {pages} pages and \
                         {seen:?}"
                    );
                    match next {
                        None => break,
                        Some(next) => {
                            assert!(
                                seen.len() < count,
                                "case {case:?}: expected no token on the last page, got \
                                 {next:?} after {seen:?}"
                            );
                            token = Some(next);
                        }
                    }
                }
                assert_eq!(
                    seen, owned,
                    "case {case:?}: expected the catalogue in order, got {seen:?}"
                );
            }
        }
    }

    /// RULE: a token that names no boundary of the result set is unusable — one this
    /// service never minted and one minted for a version the catalogue no longer holds
    /// alike.
    #[test]
    fn a_token_naming_no_boundary_resolves_to_no_page() {
        let owned = catalogue(3);
        let versions: Vec<&str> = owned.iter().map(String::as_str).collect();
        // (case, the token offered)
        let rows = [
            ("not hex at all", "not-a-token".to_string()),
            ("empty", String::new()),
            (
                "a version the catalogue does not hold",
                super::super::encode_page_token("9.9.9"),
            ),
            (
                "hex of something that is no version",
                super::super::encode_page_token("AgentRFT"),
            ),
        ];
        for (case, token) in rows {
            let resolved = version_page(&versions, None, Some(&token));
            assert!(
                resolved.is_none(),
                "case {case:?}: expected an unusable token, got {resolved:?}"
            );
        }
        // The token the listing itself mints for a boundary the set holds resumes after it.
        let (page, next) = version_page(&versions, Some(1), None).expect("the first page resolves");
        let next = next.expect("a further page exists");
        let (second, _) =
            version_page(&versions, Some(1), Some(&next)).expect("the minted token resolves");
        assert_eq!(
            (page.as_slice(), second.as_slice()),
            (&owned[..1], &owned[1..2]),
            "case minted-token: expected the second page to follow the first, got \
             {page:?} then {second:?}"
        );
    }

    /// RULE: the catalogue the listing walks is the one the reader resolves a version
    /// against, latest first.
    #[test]
    fn the_published_catalogue_leads_with_the_latest_version() {
        let published = published_versions();
        assert_eq!(
            published.first().copied(),
            Some(SCHEMA_VERSION),
            "expected the latest version first, got {published:?}"
        );
        for version in published {
            assert!(
                is_published(version),
                "expected {version:?} to be published, got {published:?}"
            );
        }
        assert!(
            !is_published("9.9.9"),
            "expected an unpublished version to be rejected, got {published:?}"
        );
    }

    /// The schema the reader reports is the one the create judges against: every property
    /// the refusal names is in it, and it parses as JSON.
    #[test]
    fn the_published_schema_names_the_properties_the_refusal_does() {
        let document = schema_document();
        let parsed: ::serde_json::Value =
            ::serde_json::from_str(&document).expect("the published schema is a JSON document");
        for property in REQUIRED_PROPERTIES {
            assert!(
                parsed["properties"].get(property).is_some(),
                "expected the published schema to declare {property:?}, got {document}"
            );
        }
        // A document carrying every property the schema requires conforms, so the schema
        // and the admission check cannot disagree about what a valid document is.
        let conforming = format!(
            "{{{}}}",
            REQUIRED_PROPERTIES
                .iter()
                .map(|property| format!("\"{property}\":{{}}"))
                .collect::<Vec<String>>()
                .join(",")
        );
        let refusal = document_refusal(&conforming);
        assert!(
            refusal.is_none(),
            "expected a document of every required property to conform, got {refusal:?}"
        );
    }
}
