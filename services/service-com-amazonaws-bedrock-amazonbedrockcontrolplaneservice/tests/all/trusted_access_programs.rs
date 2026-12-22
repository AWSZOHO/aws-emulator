// SPDX-License-Identifier: CC0-1.0

//! Trusted access programs end to end: `ListTrustedAccessPrograms` over HTTP, through the
//! same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **The listing reports EVERY trusted access program Amazon Bedrock publishes, ordered by
//! `programId`, each with the participation resolved over the enrollment preferences the
//! store holds for the context the request addresses — and it pages nothing.** Three parts,
//! each exercised below:
//!
//! * `maxResults` and `nextToken` are reserved on this API ("Currently ignored; the response
//!   includes all visible programs", "Reserved for future pagination support. Omit this
//!   field", `smithy_query(query="operation",operation="ListTrustedAccessPrograms")`), so a
//!   response carries every visible program and no `nextToken` whatever page size a request
//!   asks for, and a `nextToken` — one this listing can never have issued — is refused 400
//!   `ValidationException` with the sentence this API states for it.
//! * the participation of one program follows the enrollments stored for the resolved
//!   context: the resolved `optIn` and `updatedAt` are the most specific scope's that decided
//!   one (the named project, then the account, then its organization, a scope storing
//!   `inherit` deferring to the broader one), `eligibilityScope` is the scope supplying the
//!   applicable approval, and `status`/`source` follow from the two — `requestable` with a
//!   nonempty `statusReason` for a program no approval applies to, with the stored preference
//!   preserved beside it.
//! * a `projectIdentifier` resolves the context for that named project in either spelling the
//!   member admits, reporting its canonical ARN in `resolvedFor`; an ARN from another account,
//!   Region or partition is the 400 `ValidationException` the member documents, an identifier
//!   of this endpoint that names no project of this account is the 404
//!   `ResourceNotFoundException` it documents, and the account's default project is refused
//!   400 because the member documents that it cannot be specified.
//!
//! # What the tables below generalise over
//!
//! [`every_visible_program_is_reported_whatever_page_size_the_request_asks_for`] drives one
//! row per page size the member's `@range(1..1000)` spans — absent, each published bound, one
//! inside, the count of the published catalog and one either side of the bounds — so the
//! rows differ in whether the asked-for page is smaller than, equal to or larger than the
//! listing.
//!
//! [`a_pagination_token_this_listing_never_issued_is_refused`] drives the token FORMS a
//! client can send: a word a caller typed, a cursor shaped like the one this service's
//! paginated listings issue, one filling the member's own length, and a token another listing
//! of this service really issued.
//!
//! [`participation_follows_the_enrollment_the_store_holds`] drives one row per combination of
//! the scope holding the enrollment (none, the organization, the account, a named project,
//! and the account under a project that defers), the preference stored there (`enabled`,
//! `disabled`, `inherit`, and a value outside `TrustedAccessProgramOptIn`) and the program's
//! own approval (one open to every account, one granted by application) — over published rows
//! the issue cited none of.
//!
//! [`a_project_identifier_resolves_the_context_or_is_refused`] drives the spellings a
//! `ProjectIdentifier` admits for a project this account holds, the id of one it does not
//! hold, the ARNs of one in another Region, another account and another partition, and the
//! default project — the two refusal classes the member documents, and the one it serves.

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::state::{
    TrustedAccessEnrollment, TrustedAccessEnrollmentScope, TRUSTED_ACCESS_PROGRAMS,
};

use crate::support::{date_time_seconds, emulator, Emulator, Reply, REGION};

/// The URI `ListTrustedAccessPrograms` is bound to
/// (`smithy_query(query="operation",operation="ListTrustedAccessPrograms")`).
const PROGRAMS_URI: &str = "/trusted-access-programs";

/// The URI `CreateProject` is bound to, which this suite's project fixtures go through.
const PROJECTS_URI: &str = "/projects";

/// The sentence `ListTrustedAccessPrograms` refuses a `nextToken` it never issued with.
/// Amazon Bedrock words this refusal per API, and this is the one its own API states.
/// Spelled out here rather than read off the crate, so a re-wording fails this suite instead
/// of following it; it carries nothing of the request — not the token, not the member that
/// carried it.
const INVALID_TOKEN_SENTENCE: &str = "Invalid nextToken.";

/// The sentence a `projectIdentifier` naming no project of this account is refused with,
/// pinned here for the same reason.
const PROJECT_NOT_FOUND_SENTENCE: &str = "The requested project was not found.";

/// The sentence a project ARN from another account, Region or partition is refused with —
/// what this service states for an ARN it read and could not resolve to a resource of this
/// endpoint — pinned here for the same reason.
const FOREIGN_ARN_SENTENCE: &str = "The provided ARN is invalid.";

/// A Region these suites do NOT sign for, so a project created in it is a project of another
/// account-region.
const OTHER_REGION: &str = "eu-central-1";

/// The sentence the account's DEFAULT project is refused with on a member that documents it
/// cannot be specified, pinned here for the same reason.
const DEFAULT_PROJECT_SENTENCE: &str = "You cannot specify the default project.";

/// The `ProjectResourceId` of the account's default project: `ProjectResourceId` documents
/// "the account's default project uses `default`".
const DEFAULT_PROJECT_ID: &str = "default";

/// `GET /trusted-access-programs` with `query` appended (`""` for none).
async fn list(emulator: &Emulator, query: &str) -> Reply {
    emulator
        .call("GET", &format!("{PROGRAMS_URI}{query}"), None)
        .await
}

/// The `programSummaries` of a served listing, which the member is `@required` to carry.
fn summaries(reply: &Reply) -> Vec<Value> {
    reply
        .get("programSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("the response must carry programSummaries: {:?}", reply.body))
}

/// The summary of `program_id` in a served listing.
fn summary_of(reply: &Reply, program_id: &str) -> Value {
    summaries(reply)
        .into_iter()
        .find(|summary| summary.get("programId").and_then(Value::as_str) == Some(program_id))
        .unwrap_or_else(|| panic!("the listing must report {program_id}: {:?}", reply.body))
}

/// The body member `name` of `summary` as text, or `None` when the summary omits it.
fn member(summary: &Value, name: &str) -> Option<String> {
    summary
        .get(name)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Store the enrollment preference `opt_in` at `scope` for `program_id`, through the very
/// store the handlers read.
///
/// Written here rather than through an enrollment write because the operations that write
/// one are scaffolded under their own stub issues
/// (`issues/…-bedrock-puttrustedaccessprogramprojectenrollment-stub.md` and its siblings);
/// what this suite is about is that the LISTING resolves the participation out of whatever
/// those writes store, which the store answers whether or not a writer for it exists yet.
fn store_enrollment(
    emulator: &Emulator,
    scope: TrustedAccessEnrollmentScope,
    program_id: &str,
    opt_in: &str,
    updated_at: ::std::time::SystemTime,
) {
    let state = bedrock::state::service_state(&*emulator.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    store.trusted_access_enrollments.insert(
        (scope, program_id.to_string()),
        TrustedAccessEnrollment {
            opt_in: opt_in.to_string(),
            updated_at,
        },
    );
}

/// A published program open to every account, and one granted by application: the two
/// approval forms the catalog spans, read off the catalog itself so the rows are not pinned
/// to one program's id.
fn program_by_approval(automatic: bool) -> &'static bedrock::state::TrustedAccessProgram {
    TRUSTED_ACCESS_PROGRAMS
        .iter()
        .find(|program| program.automatic_eligibility == automatic)
        .unwrap_or_else(|| {
            panic!("the published catalog must publish a program with automatic={automatic}")
        })
}

/// `POST /projects` with `name`, answering the created project's `(id, arn)`.
async fn create_project(emulator: &Emulator, name: &str) -> (String, String) {
    let created = emulator
        .call(
            "POST",
            PROJECTS_URI,
            Some(json!({ "name": name })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the fixture create must answer 200, got {} {:?}",
        created.status, created.body
    );
    (created.text("id"), created.text("arn"))
}

/// RULE: every visible program is reported, ordered by `programId`, with no `nextToken`,
/// whatever `maxResults` the request asks for — the member is reserved and ignored.
#[tokio::test]
async fn every_visible_program_is_reported_whatever_page_size_the_request_asks_for() {
    let emulator = emulator();
    let published: Vec<&str> = TRUSTED_ACCESS_PROGRAMS
        .iter()
        .map(|program| program.program_id)
        .collect();
    let mut expected_order = published.clone();
    expected_order.sort_unstable();

    // `MaxResults` is @range(1..1000), so each published bound and every value between is a
    // page size the request may ask for — and none of them narrows the response.
    let catalog_size = published.len();
    let page_sizes = [
        String::new(),
        "?maxResults=1".to_string(),
        "?maxResults=2".to_string(),
        format!("?maxResults={catalog_size}"),
        format!("?maxResults={}", catalog_size + 1),
        "?maxResults=999".to_string(),
        "?maxResults=1000".to_string(),
    ];
    for query in page_sizes {
        let reply = list(&emulator, &query).await;
        assert_eq!(
            reply.status, 200,
            "case {query:?}: the listing must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        let reported: Vec<String> = summaries(&reply)
            .iter()
            .map(|summary| {
                member(summary, "programId")
                    .unwrap_or_else(|| panic!("case {query:?}: a summary must carry programId"))
            })
            .collect();
        assert_eq!(
            reported, expected_order,
            "case {query:?}: expected every published program in programId order \
             {expected_order:?}, got {reported:?}"
        );
        assert_eq!(
            reply.get("nextToken"),
            Value::Null,
            "case {query:?}: the response carries the complete list, so it omits nextToken, \
             got {:?}",
            reply.get("nextToken")
        );
    }

    // A page size outside the member's own @range(1..1000) is refused ahead of the handler.
    for query in ["?maxResults=0", "?maxResults=1001"] {
        let reply = list(&emulator, query).await;
        assert_eq!(
            reply.status, 400,
            "case {query:?}: a page size outside @range(1..1000) is refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {query:?}: a constraint violation is a ValidationException, got {:?}",
            reply.error
        );
    }
}

/// RULE: this listing issues no `nextToken`, so every token a request can carry is one it
/// never issued and is refused 400 `ValidationException` with this service's own sentence —
/// and the refusal changes nothing, so the listing still serves afterwards.
#[tokio::test]
async fn a_pagination_token_this_listing_never_issued_is_refused() {
    let emulator = emulator();

    // A token another listing of this service really ISSUED: the projects listing pages at
    // the documented default of 20, so 21 projects make it hand one back.
    for index in 0..21 {
        create_project(&emulator, &format!("project {index}")).await;
    }
    let paged = emulator.call("GET", PROJECTS_URI, None).await;
    assert_eq!(
        paged.status, 200,
        "the fixture listing must answer 200, got {} {:?}",
        paged.status, paged.body
    );
    let issued_elsewhere = paged.text("nextToken");

    // (case, the token the request carries) — every value is inside `PaginationToken`'s own
    // form (`@length(1..2048)`, `^\S*$`), so each one reaches the handler.
    let tokens: Vec<(&str, String)> = vec![
        ("a word a caller typed", "next".to_string()),
        ("a forged cursor", "0000000000000000#forged".to_string()),
        (
            "a token filling the member's own length",
            "t".repeat(2048),
        ),
        (
            "a token another listing of this service issued",
            issued_elsewhere,
        ),
    ];
    for (case, token) in tokens {
        let reply = list(&emulator, &format!("?nextToken={token}")).await;
        assert_eq!(
            reply.status, 400,
            "case {case}: an unissued token is refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {case}: the refusal is a ValidationException, got {:?}",
            reply.error
        );
        assert_eq!(
            member(&reply.body, "message").as_deref(),
            Some(INVALID_TOKEN_SENTENCE),
            "case {case}: expected {INVALID_TOKEN_SENTENCE:?}, got {:?}",
            reply.body
        );
    }

    // The refusal read the request alone: the listing is served as before.
    let served = list(&emulator, "").await;
    assert_eq!(
        served.status, 200,
        "after the refusals the listing must still answer 200, got {} {:?}",
        served.status, served.body
    );
    assert_eq!(
        summaries(&served).len(),
        TRUSTED_ACCESS_PROGRAMS.len(),
        "after the refusals every published program is still reported"
    );
}

/// RULE: the participation of a program is resolved over the enrollments the store holds for
/// the resolved context — the most specific scope that decided a preference supplies `optIn`
/// and `updatedAt`, the program's own approval supplies `eligibilityScope`, and `status` and
/// `source` follow from the two.
#[tokio::test]
async fn participation_follows_the_enrollment_the_store_holds() {
    let open_to_every_account = program_by_approval(true);
    let by_application = program_by_approval(false);

    /// One stored enrollment: the scope it sits at and the preference it holds.
    struct Stored {
        scope: fn(&str) -> TrustedAccessEnrollmentScope,
        opt_in: &'static str,
    }
    /// One row: what the store holds for a program, and what the listing must then report.
    struct Case {
        case: &'static str,
        program: &'static bedrock::state::TrustedAccessProgram,
        /// Whether the listing names the project fixture as its context.
        in_project: bool,
        stored: Vec<Stored>,
        status: &'static str,
        source: &'static str,
        eligibility_scope: Option<&'static str>,
        opt_in: &'static str,
        /// Whether `updatedAt` is reported: it is "present for enabled or disabled …;
        /// omitted for inherit".
        updated_at: bool,
        /// Whether `statusReason` is reported: "Nonempty explanation for requestable or
        /// revoked status. Omitted for other statuses."
        status_reason: bool,
    }
    let account = |_: &str| TrustedAccessEnrollmentScope::Account;
    let organization = |_: &str| TrustedAccessEnrollmentScope::Organization;
    let project = |arn: &str| TrustedAccessEnrollmentScope::Project(arn.to_string());

    let cases = vec![
        Case {
            case: "a program open to every account with no enrollment stored",
            program: open_to_every_account,
            in_project: false,
            stored: vec![],
            status: "eligible",
            source: "program_default",
            eligibility_scope: Some("program_default"),
            opt_in: "inherit",
            updated_at: false,
            status_reason: false,
        },
        Case {
            case: "the account opted in to a program open to every account",
            program: open_to_every_account,
            in_project: false,
            stored: vec![Stored {
                scope: account,
                opt_in: "enabled",
            }],
            status: "enabled",
            source: "account",
            eligibility_scope: Some("program_default"),
            opt_in: "enabled",
            updated_at: true,
            status_reason: false,
        },
        Case {
            case: "the account opted out",
            program: open_to_every_account,
            in_project: false,
            stored: vec![Stored {
                scope: account,
                opt_in: "disabled",
            }],
            status: "disabled",
            source: "account",
            eligibility_scope: Some("program_default"),
            opt_in: "disabled",
            updated_at: true,
            status_reason: false,
        },
        Case {
            case: "the organization opted in while the account defers",
            program: open_to_every_account,
            in_project: false,
            stored: vec![
                Stored {
                    scope: organization,
                    opt_in: "enabled",
                },
                Stored {
                    scope: account,
                    opt_in: "inherit",
                },
            ],
            status: "enabled",
            source: "organization",
            eligibility_scope: Some("program_default"),
            opt_in: "enabled",
            updated_at: true,
            status_reason: false,
        },
        Case {
            case: "a project opted in over an account that opted out",
            program: open_to_every_account,
            in_project: true,
            stored: vec![
                Stored {
                    scope: account,
                    opt_in: "disabled",
                },
                Stored {
                    scope: project,
                    opt_in: "enabled",
                },
            ],
            status: "enabled",
            source: "project",
            eligibility_scope: Some("program_default"),
            opt_in: "enabled",
            updated_at: true,
            status_reason: false,
        },
        Case {
            case: "the account's own preference decides outside a project context",
            program: open_to_every_account,
            in_project: false,
            stored: vec![
                Stored {
                    scope: account,
                    opt_in: "disabled",
                },
                Stored {
                    scope: project,
                    opt_in: "enabled",
                },
            ],
            status: "disabled",
            source: "account",
            eligibility_scope: Some("program_default"),
            opt_in: "disabled",
            updated_at: true,
            status_reason: false,
        },
        Case {
            case: "a preference outside the enum defers to the broader scope",
            program: open_to_every_account,
            in_project: false,
            stored: vec![
                Stored {
                    scope: organization,
                    opt_in: "enabled",
                },
                // Not a `TrustedAccessProgramOptIn` value: no preference this service can
                // resolve, so it decides nothing and the organization's preference stands.
                Stored {
                    scope: account,
                    opt_in: "ENABLED",
                },
            ],
            status: "enabled",
            source: "organization",
            eligibility_scope: Some("program_default"),
            opt_in: "enabled",
            updated_at: true,
            status_reason: false,
        },
        Case {
            case: "a program granted by application with no enrollment stored",
            program: by_application,
            in_project: false,
            stored: vec![],
            status: "requestable",
            source: "program_default",
            eligibility_scope: None,
            opt_in: "inherit",
            updated_at: false,
            status_reason: true,
        },
        Case {
            case: "a program granted by application with the account opted in",
            program: by_application,
            in_project: false,
            stored: vec![Stored {
                scope: account,
                opt_in: "enabled",
            }],
            // No approval applies, so the status is still requestable while the stored
            // preference is preserved beside it.
            status: "requestable",
            source: "program_default",
            eligibility_scope: None,
            opt_in: "enabled",
            updated_at: true,
            status_reason: true,
        },
    ];

    for case in cases {
        let emulator = emulator();
        let (_, project_arn) = create_project(&emulator, "the suite's project").await;
        // A fixed instant, so the reported `updatedAt` is the stored one rather than
        // whatever the clock said: the enrollment's instant is state, not a per-call value.
        let stored_at = ::std::time::UNIX_EPOCH + ::std::time::Duration::from_millis(1_700_000_123_456);
        for stored in &case.stored {
            store_enrollment(
                &emulator,
                (stored.scope)(&project_arn),
                case.program.program_id,
                stored.opt_in,
                stored_at,
            );
        }

        let query = if case.in_project {
            format!("?projectIdentifier={project_arn}")
        } else {
            String::new()
        };
        let reply = list(&emulator, &query).await;
        assert_eq!(
            reply.status, 200,
            "case {}: the listing must answer 200, got {} {:?}",
            case.case, reply.status, reply.body
        );
        let summary = summary_of(&reply, case.program.program_id);

        assert_eq!(
            member(&summary, "status").as_deref(),
            Some(case.status),
            "case {}: expected status {:?}, got {summary:?}",
            case.case,
            case.status
        );
        assert_eq!(
            member(&summary, "source").as_deref(),
            Some(case.source),
            "case {}: expected source {:?}, got {summary:?}",
            case.case,
            case.source
        );
        assert_eq!(
            member(&summary, "eligibilityScope").as_deref(),
            case.eligibility_scope,
            "case {}: expected eligibilityScope {:?}, got {summary:?}",
            case.case,
            case.eligibility_scope
        );
        assert_eq!(
            member(&summary, "optIn").as_deref(),
            Some(case.opt_in),
            "case {}: expected optIn {:?}, got {summary:?}",
            case.case,
            case.opt_in
        );
        match (case.updated_at, member(&summary, "updatedAt")) {
            (true, Some(reported)) => {
                // `updatedAt` is `@timestampFormat("date-time")`, so the wire form is RFC
                // 3339 text, and the instant it states is the one the store holds.
                let seconds = date_time_seconds(case.case, &reported);
                let held = stored_at
                    .duration_since(::std::time::UNIX_EPOCH)
                    .expect("the fixture instant is after the epoch")
                    .as_secs_f64();
                assert!(
                    (seconds - held).abs() < 0.001,
                    "case {}: expected the stored instant {held}, got {reported:?} ({seconds})",
                    case.case
                );
            }
            (true, None) => panic!(
                "case {}: expected updatedAt to be reported, got {summary:?}",
                case.case
            ),
            (false, reported) => assert_eq!(
                reported, None,
                "case {}: expected no updatedAt, got {reported:?}",
                case.case
            ),
        }
        let reason = member(&summary, "statusReason");
        assert_eq!(
            reason.is_some(),
            case.status_reason,
            "case {}: expected statusReason reported {}, got {reason:?}",
            case.case,
            case.status_reason
        );
        if let Some(reason) = reason {
            assert!(
                !reason.is_empty(),
                "case {}: a reported statusReason is nonempty",
                case.case
            );
        }

        // The published fields a program carries are reported as published, whichever
        // participation was resolved.
        assert_eq!(
            member(&summary, "name").as_deref(),
            Some(case.program.name),
            "case {}: expected the published name, got {summary:?}",
            case.case
        );
        assert_eq!(
            member(&summary, "providerName").as_deref(),
            Some(case.program.provider_name),
            "case {}: expected the published providerName, got {summary:?}",
            case.case
        );
        assert_eq!(
            member(&summary, "detailsUrl").as_deref(),
            Some(case.program.details_url),
            "case {}: expected the published detailsUrl, got {summary:?}",
            case.case
        );
        assert_eq!(
            member(&summary, "enrollmentUrl").as_deref(),
            case.program.enrollment_url,
            "case {}: expected the published enrollmentUrl, got {summary:?}",
            case.case
        );
        assert_eq!(
            member(&summary, "description").as_deref(),
            Some(case.program.description),
            "case {}: expected the published description, got {summary:?}",
            case.case
        );

        // `resolvedFor` reports the context the participation was resolved for: this
        // account, and the project only where the request named one.
        let resolved_for = summary
            .get("resolvedFor")
            .cloned()
            .unwrap_or_else(|| panic!("case {}: resolvedFor is required", case.case));
        assert_eq!(
            member(&resolved_for, "accountId").as_deref(),
            Some(::engine::emulator_account_id()),
            "case {}: expected this account, got {resolved_for:?}",
            case.case
        );
        assert_eq!(
            member(&resolved_for, "projectArn"),
            case.in_project.then(|| project_arn.clone()),
            "case {}: expected the project context to be reported only where it was named, \
             got {resolved_for:?}",
            case.case
        );
    }
}

/// RULE: a `projectIdentifier` resolves the context in either spelling the member admits; one
/// naming no project of this account is a 404, and the default project is refused 400.
#[tokio::test]
async fn a_project_identifier_resolves_the_context_or_is_refused() {
    let emulator = emulator();
    let (project_id, project_arn) = create_project(&emulator, "the addressed project").await;

    // Both spellings `ProjectIdentifier` admits name the same project, and each reports that
    // project's CANONICAL ARN back.
    for (case, identifier) in [
        ("the bare project id", project_id.clone()),
        ("the project ARN", project_arn.clone()),
    ] {
        let reply = list(&emulator, &format!("?projectIdentifier={identifier}")).await;
        assert_eq!(
            reply.status, 200,
            "case {case}: a project of this account resolves, got {} {:?}",
            reply.status, reply.body
        );
        for summary in summaries(&reply) {
            let resolved_for = summary
                .get("resolvedFor")
                .cloned()
                .unwrap_or_else(|| panic!("case {case}: resolvedFor is required"));
            assert_eq!(
                member(&resolved_for, "projectArn").as_deref(),
                Some(project_arn.as_str()),
                "case {case}: expected the canonical project ARN, got {resolved_for:?}"
            );
        }
    }

    // An identifier this service can read that names no project of this account in the
    // region the request addresses: the operation models `ResourceNotFoundException` for it.
    for (case, identifier) in [(
        "an id no project of this account carries",
        "proj_notaprojectatallxyz".to_string(),
    )] {
        let reply = list(&emulator, &format!("?projectIdentifier={identifier}")).await;
        assert_eq!(
            reply.status, 404,
            "case {case}: a project that does not exist is a 404, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case}: expected ResourceNotFoundException, got {:?}",
            reply.error
        );
        assert_eq!(
            member(&reply.body, "message").as_deref(),
            Some(PROJECT_NOT_FOUND_SENTENCE),
            "case {case}: expected {PROJECT_NOT_FOUND_SENTENCE:?}, got {:?}",
            reply.body
        );
    }

    // An ARN from another account, Region or partition names a project no request to this
    // endpoint can address, which the member documents as a `ValidationException` — the other
    // half of the refusal the member states, and a different answer from the 404 above.
    let other_region_project = emulator
        .call_in_region(
            OTHER_REGION,
            "POST",
            PROJECTS_URI,
            Some(json!({ "name": "a project of another region" })),
        )
        .await;
    assert_eq!(
        other_region_project.status, 200,
        "the fixture create in another region must answer 200, got {} {:?}",
        other_region_project.status, other_region_project.body
    );
    for (case, identifier) in [
        (
            "the ARN of a project this account really holds in another Region",
            other_region_project.text("arn"),
        ),
        (
            "an ARN of another account",
            format!("arn:aws:bedrock:{REGION}:999999999999:project/{project_id}"),
        ),
        (
            "an ARN of another partition",
            format!(
                "arn:aws-us-gov:bedrock:{REGION}:{}:project/{project_id}",
                ::engine::emulator_account_id()
            ),
        ),
    ] {
        let reply = list(&emulator, &format!("?projectIdentifier={identifier}")).await;
        assert_eq!(
            reply.status, 400,
            "case {case}: an ARN this endpoint does not serve is refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {case}: expected ValidationException, got {:?}",
            reply.error
        );
        assert_eq!(
            member(&reply.body, "message").as_deref(),
            Some(FOREIGN_ARN_SENTENCE),
            "case {case}: expected {FOREIGN_ARN_SENTENCE:?}, got {:?}",
            reply.body
        );
    }

    // The account's DEFAULT project, in both spellings: the member documents that it cannot
    // be specified, so naming it is a request to fix rather than a resource to resolve.
    for (case, identifier) in [
        ("the default project's id", DEFAULT_PROJECT_ID.to_string()),
        (
            "the default project's ARN",
            format!("arn:aws:bedrock:{REGION}:{}:project/{DEFAULT_PROJECT_ID}", ::engine::emulator_account_id()),
        ),
    ] {
        let reply = list(&emulator, &format!("?projectIdentifier={identifier}")).await;
        assert_eq!(
            reply.status, 400,
            "case {case}: the default project is refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {case}: expected ValidationException, got {:?}",
            reply.error
        );
        assert_eq!(
            member(&reply.body, "message").as_deref(),
            Some(DEFAULT_PROJECT_SENTENCE),
            "case {case}: expected {DEFAULT_PROJECT_SENTENCE:?}, got {:?}",
            reply.body
        );
    }
}
