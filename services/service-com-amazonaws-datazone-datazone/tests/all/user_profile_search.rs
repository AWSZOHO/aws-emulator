// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `SearchUserProfiles`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router, with only the response body as evidence — and reuses the
//! `Emulator` harness from [`crate::harness`], so nothing here reaches into
//! `crate::state` and a handler answering from a hardcoded value would fail.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A search reports one row per PERSISTED user profile of the domain whose
//!    `UserProfileType` the requested `userType` names: a DataZone member naming one
//!    identity system selects that system's profiles, `DATAZONE_USER` every profile.
//! 2. `searchText` narrows that set by the identity behind each profile — a
//!    case-insensitive substring of the identifier, the username, the names, the IAM ARN
//!    or the session name — and a text of several terms is the conjunction of them.
//! 3. What a row reports is the stored profile, so every member matches what
//!    `GetUserProfile` answers for the same user.
//! 4. The result is paginated: `maxResults` cuts the page and `nextToken` resumes after
//!    the profile it ended on, reporting every match exactly once.
//! 5. A domain this emulator serves none of denies the search, and input outside the
//!    modelled constraints — a `userType` the enum does not have, a `nextToken` this
//!    service never issued, a `maxResults` or a `searchText` outside its bounds — is
//!    refused.

use crate::harness::Emulator;
use serde_json::{json, Value};
use std::collections::BTreeSet;
// The enum members as the service stores them, so a drift between these constants and the
// values on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    USER_PROFILE_TYPE_IAM, USER_PROFILE_TYPE_SSO,
};

/// The account every ARN this emulator builds carries, so a derived IAM ARN is checked
/// against the emulator's own account rather than a literal from a recording.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// A substring every fixture identity below carries and no other profile a domain holds
/// does — the caller's own profile, which every domain is born holding, included — so a
/// search naming it selects exactly the fixture and a case can assert on the WHOLE answer.
const MARKER: &str = "zzsearch";

/// The identity-store user id one fixture profile is created from: a `UserProfileId`-shaped
/// identifier (smithy_query shape="UserProfileId"), which is the identity centre
/// alternative of `UserIdentifier` and carries no marker, so only a search naming the id
/// itself finds that user.
const IDENTITY_STORE_ID: &str = "4a2e8f31-7c0d-4b19-9f52-6e1d3a8b4c77";

/// One profile the fixture creates: the label a failure names it by, the
/// `CreateUserProfile` body, and the `UserProfileType` it is stored with.
struct Fixture {
    label: &'static str,
    body: Value,
    profile_type: &'static str,
}

/// The fixture spans what the rules generalise over: both `UserProfileType` members, every
/// form of `UserIdentifier` (a principal name, an ARN, an identity-store id) and a role
/// session, which is the one identity whose session name is part of what it is called.
///
/// SOURCE for the forms and the members:
/// `smithy_query(query="shape", shape="UserType,UserProfileType,UserIdentifier,UserProfileDetails")`.
fn fixtures() -> Vec<Fixture> {
    let account = account();
    vec![
        Fixture {
            label: "IAM user named by principal name",
            body: json!({ "userIdentifier": "ada.zzsearch", "userType": "IAM_USER" }),
            profile_type: USER_PROFILE_TYPE_IAM,
        },
        Fixture {
            label: "IAM role named by role name",
            body: json!({ "userIdentifier": "Zzsearch-Producer", "userType": "IAM_ROLE" }),
            profile_type: USER_PROFILE_TYPE_IAM,
        },
        Fixture {
            label: "IAM role session of that role",
            body: json!({
                "userIdentifier": "Zzsearch-Producer",
                "userType": "IAM_ROLE_SESSION",
                "sessionName": "nightly-zzsearch",
            }),
            profile_type: USER_PROFILE_TYPE_IAM,
        },
        Fixture {
            label: "IAM user named by ARN",
            body: json!({
                "userIdentifier": format!("arn:aws:iam::{account}:user/finance.zzsearch"),
                "userType": "IAM_USER",
            }),
            profile_type: USER_PROFILE_TYPE_IAM,
        },
        Fixture {
            label: "identity centre user named by username",
            body: json!({
                "userIdentifier": "grace.zzsearch@example.com",
                "userType": "SSO_USER",
            }),
            profile_type: USER_PROFILE_TYPE_SSO,
        },
        Fixture {
            label: "identity centre user named by an identity-store id",
            body: json!({ "userIdentifier": IDENTITY_STORE_ID, "userType": "SSO_USER" }),
            profile_type: USER_PROFILE_TYPE_SSO,
        },
    ]
}

/// One search and the fixture labels it must report.
struct SearchCase {
    label: &'static str,
    user_type: &'static str,
    /// The `searchText` the request carries, or `None` for a request naming none.
    search_text: Option<&'static str>,
    /// The fixture labels the search must report.
    expected: &'static [&'static str],
    /// Whether the answer may report NOTHING but those: true for a search whose text no
    /// other profile of the domain carries, false for one that selects the caller's own
    /// profile too.
    exact: bool,
}

/// The `userIdentifier` of a fixture, as a single URI path segment: a `/` inside an ARN is
/// percent-encoded so the whole identifier stays in the one `{userIdentifier}` label.
fn identifier_label(body: &Value) -> String {
    body.get("userIdentifier")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .replace('/', "%2F")
}

/// The `GetUserProfile` URI for one fixture: the identity in the path, plus the
/// `sessionName` it was created with.
fn get_uri(domain: &str, body: &Value) -> String {
    let mut uri = format!(
        "/v2/domains/{domain}/user-profiles/{}",
        identifier_label(body)
    );
    if let Some(session) = body.get("sessionName").and_then(Value::as_str) {
        uri.push_str(&format!("?sessionName={session}"));
    }
    uri
}

/// The `SearchUserProfiles` body for one case.
fn search_body(user_type: &str, search_text: Option<&str>, max_results: Option<u32>) -> Value {
    let mut body = json!({ "userType": user_type });
    if let Some(text) = search_text {
        body["searchText"] = json!(text);
    }
    if let Some(max) = max_results {
        body["maxResults"] = json!(max);
    }
    body
}

/// The ids a search answer reports, in the order it reported them.
fn reported_ids(body: &Value) -> Vec<String> {
    body.get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create the whole fixture in `domain` and answer each profile's label, create body and
/// the id its create minted.
async fn create_fixtures(dz: &Emulator, domain: &str) -> Vec<(Fixture, String)> {
    let uri = format!("/v2/domains/{domain}/user-profiles");
    let mut created = Vec::new();
    for fixture in fixtures() {
        let answer = dz.call("POST", &uri, Some(fixture.body.clone())).await;
        assert_eq!(
            answer.status, 201,
            "fixture {:?}: expected 201 from CreateUserProfile, got {} {:?}",
            fixture.label, answer.status, answer.body
        );
        assert_eq!(
            answer.s("type"),
            fixture.profile_type,
            "fixture {:?}: expected type {:?}, got {:?}",
            fixture.label,
            fixture.profile_type,
            answer.s("type")
        );
        let id = answer.s("id");
        created.push((fixture, id));
    }
    created
}

#[tokio::test]
async fn a_search_reports_the_stored_profiles_its_type_and_text_select() {
    let dz = Emulator::new();
    let domain = dz.available_domain("user-profile-search").await;
    let created = create_fixtures(&dz, &domain).await;
    let search_uri = format!("/v2/domains/{domain}/search-user-profiles");

    // Each row differs along what the rules generalise over: the identity system asked
    // for, the form of the text, its case, the member of the identity it is found in, and
    // the number of terms it carries.
    let cases: &[SearchCase] = &[
        SearchCase {
            label: "every IAM profile carrying the marker",
            user_type: "DATAZONE_IAM_USER",
            search_text: Some(MARKER),
            expected: &[
                "IAM user named by principal name",
                "IAM role named by role name",
                "IAM role session of that role",
                "IAM user named by ARN",
            ],
            exact: true,
        },
        SearchCase {
            label: "every DataZone identity centre profile carrying the marker",
            user_type: "DATAZONE_SSO_USER",
            search_text: Some(MARKER),
            expected: &["identity centre user named by username"],
            exact: true,
        },
        SearchCase {
            label: "the identity centre's own users carrying the marker",
            user_type: "SSO_USER",
            search_text: Some(MARKER),
            expected: &["identity centre user named by username"],
            exact: true,
        },
        SearchCase {
            label: "every profile of either system carrying the marker",
            user_type: "DATAZONE_USER",
            search_text: Some(MARKER),
            expected: &[
                "IAM user named by principal name",
                "IAM role named by role name",
                "IAM role session of that role",
                "IAM user named by ARN",
                "identity centre user named by username",
            ],
            exact: true,
        },
        SearchCase {
            label: "the marker in upper case finds the same users",
            user_type: "DATAZONE_USER",
            search_text: Some("ZZSEARCH"),
            expected: &[
                "IAM user named by principal name",
                "IAM role named by role name",
                "IAM role session of that role",
                "IAM user named by ARN",
                "identity centre user named by username",
            ],
            exact: true,
        },
        SearchCase {
            label: "a principal name",
            user_type: "DATAZONE_USER",
            search_text: Some("ada.zzsearch"),
            expected: &["IAM user named by principal name"],
            exact: true,
        },
        SearchCase {
            label: "a session name",
            user_type: "DATAZONE_USER",
            search_text: Some("nightly-zzsearch"),
            expected: &["IAM role session of that role"],
            exact: true,
        },
        SearchCase {
            label: "two terms, both carried by the role and its session",
            user_type: "DATAZONE_USER",
            search_text: Some("zzsearch producer"),
            expected: &[
                "IAM role named by role name",
                "IAM role session of that role",
            ],
            exact: true,
        },
        SearchCase {
            label: "a username",
            user_type: "DATAZONE_USER",
            search_text: Some("grace.zzsearch@example.com"),
            expected: &["identity centre user named by username"],
            exact: true,
        },
        SearchCase {
            label: "an identity-store id",
            user_type: "DATAZONE_USER",
            search_text: Some(IDENTITY_STORE_ID),
            expected: &["identity centre user named by an identity-store id"],
            exact: true,
        },
        SearchCase {
            label: "a term no identity carries excludes every match of the others",
            user_type: "DATAZONE_USER",
            search_text: Some("zzsearch nosuchterm"),
            expected: &[],
            exact: true,
        },
        SearchCase {
            label: "the type narrows even where the text matches",
            user_type: "DATAZONE_IAM_USER",
            search_text: Some("grace.zzsearch@example.com"),
            expected: &[],
            exact: true,
        },
        SearchCase {
            label: "an empty text narrows nothing, so every identity centre profile",
            user_type: "DATAZONE_SSO_USER",
            search_text: Some(""),
            expected: &[
                "identity centre user named by username",
                "identity centre user named by an identity-store id",
            ],
            exact: true,
        },
        SearchCase {
            label: "no text at all, so every profile of either system",
            user_type: "DATAZONE_USER",
            search_text: None,
            expected: &[
                "IAM user named by principal name",
                "IAM role named by role name",
                "IAM role session of that role",
                "IAM user named by ARN",
                "identity centre user named by username",
                "identity centre user named by an identity-store id",
            ],
            // The domain also holds the caller's own profile, which carries no marker.
            exact: false,
        },
    ];

    for case in cases {
        let answer = dz
            .call(
                "POST",
                &search_uri,
                Some(search_body(case.user_type, case.search_text, None)),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200, got {} {:?}",
            case.label, answer.status, answer.body
        );
        let reported: Vec<String> = reported_ids(&answer.body);
        let unique: BTreeSet<&String> = reported.iter().collect();
        assert_eq!(
            unique.len(),
            reported.len(),
            "case {:?}: no profile may be reported twice, got {reported:?}",
            case.label
        );
        for label in case.expected {
            let id = created
                .iter()
                .find(|(fixture, _)| fixture.label == *label)
                .map(|(_, id)| id.clone())
                .unwrap_or_else(|| panic!("case {:?}: {label:?} is a fixture", case.label));
            assert!(
                reported.contains(&id),
                "case {:?}: expected the profile of {label:?} ({id}), got {:?}",
                case.label,
                answer.body
            );
        }
        if case.exact {
            assert_eq!(
                reported.len(),
                case.expected.len(),
                "case {:?}: expected exactly {} profile(s), got {:?}",
                case.label,
                case.expected.len(),
                answer.body
            );
        }
        // Whatever the text selected, every row is of a profile the asked-for identity
        // system has.
        let searched: &[&str] = match case.user_type {
            "DATAZONE_IAM_USER" => &[USER_PROFILE_TYPE_IAM],
            "DATAZONE_USER" => &[USER_PROFILE_TYPE_IAM, USER_PROFILE_TYPE_SSO],
            _ => &[USER_PROFILE_TYPE_SSO],
        };
        for item in answer
            .body
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let reported_type = item.get("type").and_then(Value::as_str).unwrap_or("<absent>");
            assert!(
                searched.contains(&reported_type),
                "case {:?}: a search for {:?} must report only {searched:?}, got {item:?}",
                case.label,
                case.user_type
            );
        }
    }
}

#[tokio::test]
async fn a_search_row_is_the_stored_profile_a_read_reports() {
    let dz = Emulator::new();
    let domain = dz.available_domain("user-profile-search-rows").await;
    let created = create_fixtures(&dz, &domain).await;
    let search_uri = format!("/v2/domains/{domain}/search-user-profiles");

    let answer = dz
        .call(
            "POST",
            &search_uri,
            Some(search_body("DATAZONE_USER", None, None)),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "expected 200, got {} {:?}",
        answer.status, answer.body
    );
    let items = answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    for (fixture, id) in &created {
        let row = items
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "fixture {:?}: expected a row for {id}, got {:?}",
                    fixture.label, answer.body
                )
            });
        let read = dz.call("GET", &get_uri(&domain, &fixture.body), None).await;
        assert_eq!(
            read.status, 200,
            "fixture {:?}: expected 200 from GetUserProfile, got {} {:?}",
            fixture.label, read.status, read.body
        );
        for member in ["domainId", "id", "type", "status", "details"] {
            assert_eq!(
                row.get(member),
                read.body.get(member),
                "fixture {:?}: the search row must report {member:?} as GetUserProfile does ({:?}), got {:?}",
                fixture.label,
                read.body.get(member),
                row.get(member)
            );
        }
        assert_eq!(
            row.get("domainId").and_then(Value::as_str),
            Some(domain.as_str()),
            "fixture {:?}: expected the domain the profile is in, got {:?}",
            fixture.label,
            row.get("domainId")
        );
    }
}

#[tokio::test]
async fn a_search_pages_through_every_match_exactly_once() {
    let dz = Emulator::new();
    let domain = dz.available_domain("user-profile-search-pages").await;
    let created = create_fixtures(&dz, &domain).await;
    let search_uri = format!("/v2/domains/{domain}/search-user-profiles");
    // Every fixture identity carries the marker except the one named by an identity-store
    // id, so the paged set is known without the caller's own profile in it.
    let expected: BTreeSet<String> = created
        .iter()
        .filter(|(fixture, _)| fixture.label != "identity centre user named by an identity-store id")
        .map(|(_, id)| id.clone())
        .collect();

    // `maxResults` spans the range: one row at a time, a page smaller than the result set,
    // and the modelled maximum, which takes the whole of it.
    for page_size in [1u32, 2, 50] {
        let rows_per_page = usize::try_from(page_size).expect("a page size fits a usize");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut body = search_body("DATAZONE_USER", Some(MARKER), Some(page_size));
            if let Some(next) = &token {
                body["nextToken"] = json!(next);
            }
            let answer = dz.call("POST", &search_uri, Some(body)).await;
            assert_eq!(
                answer.status, 200,
                "page size {page_size}, page {pages}: expected 200, got {} {:?}",
                answer.status, answer.body
            );
            let page = reported_ids(&answer.body);
            assert!(
                page.len() <= rows_per_page,
                "page size {page_size}, page {pages}: expected at most {page_size} row(s), got {:?}",
                answer.body
            );
            seen.extend(page);
            pages += 1;
            token = answer
                .body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                pages <= expected.len() + 1,
                "page size {page_size}: paging must end, got {pages} pages for {} match(es)",
                expected.len()
            );
        }
        let unique: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            unique.len(),
            seen.len(),
            "page size {page_size}: every match is reported once, got {seen:?}"
        );
        assert_eq!(
            unique, expected,
            "page size {page_size}: expected every matching profile, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_search_needs_a_domain_and_input_the_model_admits() {
    let dz = Emulator::new();
    let domain = dz.available_domain("user-profile-search-refusals").await;
    let search_uri = format!("/v2/domains/{domain}/search-user-profiles");

    // A domain-scoped permission is held ON a domain, so a pattern-valid identifier this
    // emulator serves no domain for is denied rather than answered with an empty page.
    let denied = dz
        .call(
            "POST",
            "/v2/domains/dzd_nosuchdomain000/search-user-profiles",
            Some(search_body("DATAZONE_USER", None, None)),
        )
        .await;
    assert_eq!(
        denied.status, 403,
        "an unknown domain: expected 403, got {} {:?}",
        denied.status, denied.body
    );
    assert_eq!(
        denied.error_code, "AccessDeniedException",
        "an unknown domain: expected AccessDeniedException, got {:?}",
        denied.error_code
    );

    // Outside the modelled constraints the request is refused: `maxResults` is 1..50 and
    // `searchText` is 0..1024 (smithy_query operation="SearchUserProfiles"), `userType` is
    // a member of `UserSearchType`, and a `nextToken` this service never issued cannot be
    // resumed from. Each bound is tested on its published value and one past it.
    let refused: Vec<(&str, Value)> = vec![
        (
            "a userType the enum does not have",
            search_body("DATAZONE_GROUP", None, None),
        ),
        (
            "maxResults one below the modelled minimum",
            search_body("DATAZONE_USER", None, Some(0)),
        ),
        (
            "maxResults one past the modelled maximum",
            search_body("DATAZONE_USER", None, Some(51)),
        ),
        ("a nextToken this service never issued", {
            let mut body = search_body("DATAZONE_USER", None, None);
            body["nextToken"] = json!("not-a-token");
            body
        }),
        ("a searchText one past the modelled maximum", {
            let mut body = search_body("DATAZONE_USER", None, None);
            body["searchText"] = json!("x".repeat(1025));
            body
        }),
    ];
    for (label, body) in refused {
        let answer = dz.call("POST", &search_uri, Some(body)).await;
        assert_eq!(
            answer.status, 400,
            "case {label:?}: expected 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {label:?}: expected ValidationException, got {:?}",
            answer.error_code
        );
    }

    // The published bounds themselves are accepted.
    for (label, body) in [
        (
            "maxResults at the modelled minimum",
            search_body("DATAZONE_USER", None, Some(1)),
        ),
        (
            "maxResults at the modelled maximum",
            search_body("DATAZONE_USER", None, Some(50)),
        ),
        ("a searchText at the modelled maximum", {
            let mut body = search_body("DATAZONE_USER", None, None);
            body["searchText"] = json!("x".repeat(1024));
            body
        }),
    ] {
        let answer = dz.call("POST", &search_uri, Some(body)).await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }
}
