// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListProjectProfiles`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router, with only the response body as evidence — and reuses the
//! `Emulator` harness from [`crate::harness`], so nothing here reaches into
//! `crate::state` for an assertion and a handler answering from a hardcoded value would
//! fail.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. The listing reports the project profiles the named domain HOLDS, each as the
//!    `ProjectProfileSummary` the model declares, agreeing member for member with what
//!    `GetProjectProfile` reports for that same profile — so a profile created, or
//!    created elsewhere, is reported exactly where it is stored.
//! 2. A page holds at most `maxResults` summaries in one total order (`sortBy=NAME` by
//!    name, otherwise the profile's id, reversed by `sortOrder=DESCENDING`), and
//!    following the `nextToken` visits every profile exactly once, in that order.
//! 3. `name` selects the profiles stored under exactly that name — not a prefix, not
//!    another case.
//! 4. A domain this emulator serves none of, a domain a delete has taken, and a
//!    `nextToken` this service never issued are each refused as the operation models it.
//! 5. Every summary the listing reports attributes its profile to NO user: the required
//!    `createdBy` member is serialized carrying the value the service reports for it, which
//!    is no principal at all — never the caller behind the request, whichever caller lists
//!    the profiles and under whichever page, order or filter the summary is reported.
//! 6. The listing reports the profiles the domain STILL HOLDS: each delete drops exactly
//!    the profile it addressed from every page, order and filter, and once the last of them
//!    is deleted the answer is an EMPTY `items` list rather than a listing that keeps
//!    serving profiles a delete has taken.

use crate::harness::{park_domain_unavailable, Emulator, DEFAULT_ACCESS_KEY_ID};
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails
// here.
use service_com_amazonaws_datazone_datazone::state::{
    caller_user_id, PROJECT_PROFILE_CREATED_BY, PROJECT_PROFILE_STATUS_DISABLED,
    PROJECT_PROFILE_STATUS_ENABLED,
};

/// One project profile to create: its `name` is what the `name` filter and the `NAME`
/// order are judged on, and `withdrawn` picks which `Status` member it carries — the
/// summary must report the stored one either way.
struct ProfileRow {
    name: String,
    withdrawn: bool,
}

/// The profiles every listing case is asserted over, created in an order that is NOT
/// their name order, so an ordering assertion cannot pass by accident.
///
/// They span what the rule generalises over: `ProjectProfileName`'s whole character class
/// and both its length bounds (`^[\w -]+$`, 1..64 — SOURCE:
/// `smithy_query(query="shape", shape="ProjectProfileName")`), namely a one-character
/// name, a 64-character name, digits, spaces, an underscore, a hyphen, upper and lower
/// case, and two names that differ only in case — a profile name is unique within its
/// domain, so no two rows share one.
fn profile_rows() -> Vec<ProfileRow> {
    [
        "z",
        "beta_profile",
        "duplicate name",
        "Alpha profile",
        "0123456789",
        "Duplicate name",
        "beta-profile",
        &"n".repeat(64),
        "Beta profile",
    ]
    .into_iter()
    .enumerate()
    .map(|(index, name)| ProfileRow {
        name: name.to_string(),
        withdrawn: index % 3 == 0,
    })
    .collect()
}

impl ProfileRow {
    /// The `CreateProjectProfile` body for this row.
    fn body(&self) -> Value {
        json!({
            "name": self.name,
            "description": format!("the {} profile", self.name),
            "status": if self.withdrawn {
                PROJECT_PROFILE_STATUS_DISABLED
            } else {
                PROJECT_PROFILE_STATUS_ENABLED
            },
        })
    }
}

/// One profile as it was stored: the name it was created with and the id the service
/// minted for it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct StoredProfile {
    name: String,
    id: String,
}

/// Create every row of [`profile_rows`] in `domain`, answering what was stored.
async fn create_profiles(dz: &Emulator, domain: &str) -> Vec<StoredProfile> {
    let mut stored = Vec::new();
    for row in profile_rows() {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/project-profiles"),
                Some(row.body()),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "creating profile {:?}: expected 201, got {} {:?}",
            row.name, created.status, created.body
        );
        stored.push(StoredProfile {
            name: row.name.clone(),
            id: created.s("id"),
        });
    }
    stored
}

/// The `(name, id)` pairs one listing answer reports, in the order it reported them.
fn reported(answer: &crate::harness::Answer) -> Vec<StoredProfile> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| StoredProfile {
            name: item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string(),
            id: item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string(),
        })
        .collect()
}

/// `profiles` in the order a listing sorted by `NAME` must report them: by name, then by
/// id, so every profile has one stable position.
fn in_name_order(mut profiles: Vec<StoredProfile>) -> Vec<StoredProfile> {
    profiles.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
    profiles
}

/// `profiles` in the order a listing naming no `sortBy` must report them: by the
/// profile's own id, which is what the store keys them under.
fn in_id_order(mut profiles: Vec<StoredProfile>) -> Vec<StoredProfile> {
    profiles.sort_by(|left, right| left.id.cmp(&right.id));
    profiles
}

/// Percent-encode a query value, so a name carrying a space or any other byte outside the
/// unreserved set survives the URI.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// Walk every page of one listing query, asserting no page exceeds `page_size` and the
/// walk terminates, and answer the profiles it visited in order.
async fn page_walk(
    dz: &Emulator,
    domain: &str,
    query: &str,
    page_size: usize,
    expected_len: usize,
) -> Vec<StoredProfile> {
    let mut seen: Vec<StoredProfile> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri =
            format!("/v2/domains/{domain}/project-profiles?maxResults={page_size}{query}");
        if let Some(ref next) = token {
            uri.push_str(&format!("&nextToken={}", encode(next)));
        }
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {query:?}/{page_size}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        let page = reported(&answer);
        assert!(
            page.len() <= page_size,
            "case {query:?}/{page_size}: a page must not exceed maxResults, got {page:?}"
        );
        seen.extend(page);
        pages += 1;
        assert!(
            pages <= expected_len + 1,
            "case {query:?}/{page_size}: the page walk does not terminate, saw {seen:?}"
        );
        match answer.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

/// Every profile of one domain in one call: the modelled `maxResults` ceiling is 50,
/// which is more than any case here stores.
async fn list_all(dz: &Emulator, domain: &str, query: &str) -> crate::harness::Answer {
    let answer = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/project-profiles{query}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "listing {domain} {query:?}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.body.get("nextToken").is_none(),
        "listing {domain} {query:?}: every profile fits one page, so no token is owed, got {:?}",
        answer.body
    );
    answer
}

/// One listing query, as the query parameters alone, with which total order it reports a
/// set of profiles in.
///
/// The rows below span the two sort members the operation declares (`sortBy` is NAME only,
/// `sortOrder` is ASCENDING | DESCENDING — SOURCE: `smithy_query(query="shape",
/// shape="SortFieldProject,SortOrder")`), plus the request that names neither, which is
/// answered in the profiles' own id order.
struct ListingQuery {
    params: &'static str,
    by_name: bool,
    descending: bool,
}

fn listing_queries() -> Vec<ListingQuery> {
    [
        ("", false, false),
        ("sortOrder=ASCENDING", false, false),
        ("sortOrder=DESCENDING", false, true),
        ("sortBy=NAME", true, false),
        ("sortBy=NAME&sortOrder=ASCENDING", true, false),
        ("sortBy=NAME&sortOrder=DESCENDING", true, true),
    ]
    .into_iter()
    .map(|(params, by_name, descending)| ListingQuery {
        params,
        by_name,
        descending,
    })
    .collect()
}

impl ListingQuery {
    /// `profiles` in the order this query must report them.
    fn expected(&self, profiles: &[StoredProfile]) -> Vec<StoredProfile> {
        let mut ordered = if self.by_name {
            in_name_order(profiles.to_vec())
        } else {
            in_id_order(profiles.to_vec())
        };
        if self.descending {
            ordered.reverse();
        }
        ordered
    }

    /// This query as the whole query string of a listing URI.
    fn only(&self) -> String {
        if self.params.is_empty() {
            String::new()
        } else {
            format!("?{}", self.params)
        }
    }

    /// This query appended to a URI that already carries `maxResults`.
    fn appended(&self) -> String {
        if self.params.is_empty() {
            String::new()
        } else {
            format!("&{}", self.params)
        }
    }
}

/// Every summary one listing query reports to the caller behind `access_key_id`, across
/// every page of it.
///
/// `expected_len` bounds the walk, so a listing that never stops owing a token fails here
/// rather than looping.
async fn summaries_as(
    dz: &Emulator,
    access_key_id: &str,
    domain: &str,
    query: &ListingQuery,
    page_size: usize,
    expected_len: usize,
) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut uri = format!(
            "/v2/domains/{domain}/project-profiles?maxResults={page_size}{}",
            query.appended()
        );
        if let Some(ref next) = token {
            uri.push_str(&format!("&nextToken={}", encode(next)));
        }
        let answer = dz.call_as(access_key_id, "GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "caller {access_key_id:?}, case {:?}/{page_size}: expected 200, got {} {:?}",
            query.params, answer.status, answer.body
        );
        items.extend(
            answer
                .body
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        assert!(
            items.len() <= expected_len,
            "caller {access_key_id:?}, case {:?}/{page_size}: the walk must report at most \
             {expected_len} summaries, got {items:?}",
            query.params
        );
        match answer.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    items
}

#[tokio::test]
async fn the_listing_reports_the_profiles_the_domain_holds_as_the_modelled_summary() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-listing-domain").await;
    let elsewhere = dz.available_v2_domain("profile-listing-elsewhere").await;

    // A domain that holds no project profile reports an empty listing, not a refusal.
    assert_eq!(
        reported(&list_all(&dz, &domain, "").await),
        Vec::new(),
        "a domain with no project profile must report an empty listing"
    );

    let stored = create_profiles(&dz, &domain).await;
    // The SAME names in another domain: a profile's namespace is its domain, so neither
    // listing may report the other's profiles.
    let stored_elsewhere = create_profiles(&dz, &elsewhere).await;

    for (label, where_domain, expected) in [
        ("the domain under test", &domain, &stored),
        ("another domain", &elsewhere, &stored_elsewhere),
    ] {
        let listed = reported(&list_all(&dz, where_domain, "").await);
        assert_eq!(
            listed,
            in_id_order(expected.clone()),
            "case {label:?}: the listing must report exactly the profiles that domain holds"
        );
    }

    // Each summary agrees member for member with what `GetProjectProfile` reports for
    // that profile, and carries only the members `ProjectProfileSummary` declares
    // (SOURCE: smithy_query(query="shape", shape="ProjectProfileSummary")).
    let listed = list_all(&dz, &domain, "").await;
    let items = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        items.len(),
        stored.len(),
        "the listing must report every stored profile, got {items:?}"
    );
    for item in &items {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("<absent>");
        let got = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/project-profiles/{id}"),
                None,
            )
            .await;
        assert_eq!(
            got.status, 200,
            "profile {id:?}: expected 200 from GetProjectProfile, got {} {:?}",
            got.status, got.body
        );
        for member in [
            "domainId",
            "id",
            "name",
            "description",
            "status",
            "createdBy",
            "createdAt",
            "lastUpdatedAt",
            "domainUnitId",
        ] {
            assert_eq!(
                item.get(member),
                got.body.get(member),
                "profile {id:?}: the summary's {member} must be the stored one \
                 GetProjectProfile reports, got {:?}",
                item.get(member)
            );
        }
        assert_eq!(
            item.get("domainId").and_then(Value::as_str),
            Some(domain.as_str()),
            "profile {id:?}: the summary must report its own domain, got {:?}",
            item.get("domainId")
        );
        assert_eq!(
            item.get("createdBy").and_then(Value::as_str),
            Some(PROJECT_PROFILE_CREATED_BY),
            "profile {id:?}: a project profile is attributed to no user, got {:?}",
            item.get("createdBy")
        );
        // Nothing has updated these profiles, so their last update IS their creation.
        assert_eq!(
            item.get("lastUpdatedAt"),
            item.get("createdAt"),
            "profile {id:?}: a profile nothing updated reports its creation as its last \
             update, got {item:?}"
        );
        // Members the summary shape does not declare are not invented for it.
        for absent in [
            "projectResourceTags",
            "projectResourceTagsDescription",
            "allowCustomProjectResourceTags",
            "environmentConfigurations",
        ] {
            assert!(
                item.get(absent).is_none(),
                "profile {id:?}: ProjectProfileSummary declares no {absent}, got {item:?}"
            );
        }
    }

    // The listing reads the store: a profile created after it appears in the next one.
    let extra = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/project-profiles"),
            Some(json!({ "name": "added after the listing" })),
        )
        .await;
    assert_eq!(
        extra.status, 201,
        "creating one more profile: expected 201, got {} {:?}",
        extra.status, extra.body
    );
    let mut with_extra = stored.clone();
    with_extra.push(StoredProfile {
        name: "added after the listing".to_string(),
        id: extra.s("id"),
    });
    assert_eq!(
        reported(&list_all(&dz, &domain, "").await),
        in_id_order(with_extra),
        "a profile created after a listing must be reported by the next one"
    );
}

#[tokio::test]
async fn a_page_walk_visits_every_profile_exactly_once_in_the_requested_order() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("paged-profiles-domain").await;
    let stored = create_profiles(&dz, &domain).await;

    let by_name = in_name_order(stored.clone());
    let by_name_descending: Vec<StoredProfile> = by_name.iter().rev().cloned().collect();
    let by_id = in_id_order(stored.clone());
    let by_id_descending: Vec<StoredProfile> = by_id.iter().rev().cloned().collect();

    // The orders the two sort members span: `SortFieldProject` is NAME only and
    // `SortOrder` is ASCENDING | DESCENDING (SOURCE:
    // smithy_query(query="shape", shape="SortFieldProject,SortOrder")), and a request
    // naming neither is answered in the profiles' own id order.
    let orders: Vec<(&str, &Vec<StoredProfile>)> = vec![
        ("", &by_id),
        ("&sortOrder=ASCENDING", &by_id),
        ("&sortOrder=DESCENDING", &by_id_descending),
        ("&sortBy=NAME", &by_name),
        ("&sortBy=NAME&sortOrder=ASCENDING", &by_name),
        ("&sortBy=NAME&sortOrder=DESCENDING", &by_name_descending),
    ];

    // `MaxResults` is `@range` min 1, max 50 (SOURCE: smithy_query(query="shape",
    // shape="MaxResults")): every page size inside the range, both published bounds
    // included, walks the same sequence.
    for page_size in [1_usize, 2, 4, stored.len(), 50] {
        for (query, expected) in &orders {
            let seen = page_walk(&dz, &domain, query, page_size, expected.len()).await;
            assert_eq!(
                &seen, *expected,
                "case {query:?}/{page_size}: the page walk must visit every profile exactly \
                 once, in order"
            );
        }
    }

    // One past each published `maxResults` bound is refused by the modelled range.
    for out_of_range in ["0", "51"] {
        let answer = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/project-profiles?maxResults={out_of_range}"),
                None,
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case maxResults={out_of_range}: expected the modelled range to refuse it, got {} \
             {:?}",
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn the_name_filter_selects_the_profiles_stored_under_exactly_that_name() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-name-filter-domain").await;
    let stored = create_profiles(&dz, &domain).await;

    // Each distinct stored name: the filter answers every profile stored under it.
    let mut names: Vec<String> = stored.iter().map(|profile| profile.name.clone()).collect();
    names.sort();
    names.dedup();
    for name in &names {
        let expected: Vec<StoredProfile> = in_name_order(
            stored
                .iter()
                .filter(|profile| &profile.name == name)
                .cloned()
                .collect(),
        );
        let answer = list_all(&dz, &domain, &format!("?name={}&sortBy=NAME", encode(name))).await;
        assert_eq!(
            reported(&answer),
            expected,
            "case name={name:?}: the filter must report every profile stored under that name"
        );

        // The same filter, paged one profile at a time: filtering and paging compose.
        let seen = page_walk(
            &dz,
            &domain,
            &format!("&name={}&sortBy=NAME", encode(name)),
            1,
            expected.len(),
        )
        .await;
        assert_eq!(
            seen, expected,
            "case name={name:?}, one profile per page: the walk must visit the same profiles, \
             in order"
        );
    }

    // A name no profile is stored under selects nothing: the filter is exact, so neither
    // a prefix of a stored name, nor another case of one, nor a name nothing created
    // matches.
    for miss in ["beta", "BETA_PROFILE", "Duplicate Name", "nosuchprofile", "z z"] {
        let answer = list_all(&dz, &domain, &format!("?name={}", encode(miss))).await;
        assert_eq!(
            reported(&answer),
            Vec::new(),
            "case name={miss:?}: no profile is stored under that name, so nothing is reported"
        );
    }
}

#[tokio::test]
async fn an_unserved_domain_or_a_token_this_service_never_issued_is_refused() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_v2_domain("profile-listing-refusals").await;
    create_profiles(&dz, &domain).await;

    // A permission is held ON a domain, so a caller holds none on an identifier this
    // store serves no domain for: authorization decides the listing before any lookup
    // (403 `AccessDeniedException`). This operation models no `ResourceNotFoundException`
    // (SOURCE: smithy_query(query="operation", operation="ListProjectProfiles")).
    let denied = dz
        .call(
            "GET",
            "/v2/domains/dzd_nosuchdomain000/project-profiles",
            None,
        )
        .await;
    assert_eq!(
        (denied.status, denied.error_code.as_str(), denied.s("message")),
        (
            403,
            "AccessDeniedException",
            "User is not permitted to perform operation: ListProjectProfiles".to_string()
        ),
        "a listing scoped to a domain nothing created must be denied, got {} {:?}",
        denied.status,
        denied.body
    );

    // Inside a domain it may list, a token this service never issued is invalid input.
    let token_cases: Vec<(&str, String)> = vec![
        (
            "a token this service never issued",
            format!("/v2/domains/{domain}/project-profiles?nextToken=notatoken"),
        ),
        (
            "a token that is not even hex",
            format!("/v2/domains/{domain}/project-profiles?nextToken=zzzz"),
        ),
    ];
    for (label, uri) in token_cases {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // A domain a delete has taken holds no profiles a caller may list: the listing
    // refuses exactly where `GetProjectProfile` reports nothing, as invalid input rather
    // than as an empty domain.
    park_domain_unavailable(&engine, &domain);
    let gone = dz
        .call("GET", &format!("/v2/domains/{domain}/project-profiles"), None)
        .await;
    assert_eq!(
        (gone.status, gone.error_code.as_str()),
        (400, "ValidationException"),
        "a domain a delete has taken must refuse the listing, got {} {:?}",
        gone.status,
        gone.body
    );
}

#[tokio::test]
async fn every_listed_summary_attributes_its_profile_to_no_user() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-attribution-domain").await;
    let stored = create_profiles(&dz, &domain).await;

    // The callers the rule generalises over: the key id these suites present by default
    // and two other well-formed key ids, so the value a summary carries under `createdBy`
    // is shown not to be derived from the principal behind the request. Every caller this
    // emulator authenticates is the one DataZone user it publishes, whose id is what a
    // handler that projected a caller identity would report.
    let principal = caller_user_id();
    for access_key_id in [DEFAULT_ACCESS_KEY_ID, "AKIASECONDTESTKEY", "AKIATHIRDTESTKEY"] {
        // ... under every order the listing answers, and both the smallest page the
        // modelled range admits and a page that holds every profile, so the projection is
        // asserted on every page rather than only on the first summary of the first page.
        for query in listing_queries() {
            for page_size in [1_usize, 50] {
                let items =
                    summaries_as(&dz, access_key_id, &domain, &query, page_size, stored.len())
                        .await;
                assert_eq!(
                    items.len(),
                    stored.len(),
                    "caller {access_key_id:?}, case {:?}/{page_size}: expected every stored \
                     profile to be reported, got {items:?}",
                    query.params
                );
                for item in &items {
                    let id = item.get("id").and_then(Value::as_str).unwrap_or("<absent>");
                    // `createdBy` is a REQUIRED member of `ProjectProfileSummary` (SOURCE:
                    // smithy_query(query="shape", shape="ProjectProfileSummary")), so it is
                    // serialized — carrying the value the service reports for it, which
                    // names no user.
                    assert_eq!(
                        item.get("createdBy"),
                        Some(&json!(PROJECT_PROFILE_CREATED_BY)),
                        "caller {access_key_id:?}, case {:?}/{page_size}, profile {id:?}: the \
                         summary must serialize createdBy as the service reports it, got {:?}",
                        query.params,
                        item.get("createdBy")
                    );
                    let created_by = item
                        .get("createdBy")
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>");
                    assert_ne!(
                        created_by,
                        principal.as_str(),
                        "caller {access_key_id:?}, case {:?}/{page_size}, profile {id:?}: no \
                         caller principal may be projected into createdBy, got {created_by:?}",
                        query.params
                    );
                    assert_ne!(
                        created_by, access_key_id,
                        "caller {access_key_id:?}, case {:?}/{page_size}, profile {id:?}: the \
                         credential behind the request may not appear in createdBy, got \
                         {created_by:?}",
                        query.params
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn deleting_the_profiles_drains_the_listing_to_an_empty_items_list() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-drain-domain").await;
    let elsewhere = dz.available_v2_domain("profile-drain-elsewhere").await;
    let stored = create_profiles(&dz, &domain).await;
    // The same names in another domain, which nothing here deletes: a delete is scoped to
    // the domain that holds the profile.
    let untouched = create_profiles(&dz, &elsewhere).await;

    // Deleted in NAME order, which is neither the order they were created in nor the id
    // order the listing reports them in by default, so no case can pass by dropping
    // profiles from one end of the reported sequence.
    let mut remaining = stored.clone();
    for doomed in in_name_order(stored.clone()) {
        let deleted = dz
            .call(
                "DELETE",
                &format!("/v2/domains/{domain}/project-profiles/{}", doomed.id),
                None,
            )
            .await;
        assert_eq!(
            deleted.status, 204,
            "deleting profile {:?}: expected 204, got {} {:?}",
            doomed.name, deleted.status, deleted.body
        );
        remaining.retain(|profile| profile.id != doomed.id);

        for query in listing_queries() {
            let expected = query.expected(&remaining);
            // The whole listing in one call, ...
            let listed = reported(&list_all(&dz, &domain, &query.only()).await);
            assert_eq!(
                listed, expected,
                "case {:?} after deleting {:?}: the listing must report exactly the profiles \
                 the domain still holds",
                query.params, doomed.name
            );
            // ... and the same sequence walked one profile per page, so a deleted profile
            // cannot survive in a later page either.
            let walked = page_walk(&dz, &domain, &query.appended(), 1, expected.len()).await;
            assert_eq!(
                walked, expected,
                "case {:?} after deleting {:?}, one profile per page: the walk must visit \
                 exactly the profiles the domain still holds",
                query.params, doomed.name
            );
        }
        // The name the deleted profile held selects nothing: the filter reads the same
        // store the listing does.
        assert_eq!(
            reported(&list_all(&dz, &domain, &format!("?name={}", encode(&doomed.name))).await),
            Vec::new(),
            "case name={:?}: a deleted profile must not be selectable by its name",
            doomed.name
        );
        // And the profile itself is gone, under the miss the read models.
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/project-profiles/{}", doomed.id),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "profile {:?}: expected the deleted profile to be gone, got {} {:?}",
            doomed.name,
            read.status,
            read.body
        );
    }

    // Every profile the domain held is deleted, so the listing answers an EMPTY `items`
    // list — the member is serialized, carrying nothing — and owes no pagination token,
    // under every order and both page sizes.
    for query in listing_queries() {
        let emptied = list_all(&dz, &domain, &query.only()).await;
        assert_eq!(
            emptied.body.get("items"),
            Some(&json!([])),
            "case {:?}: a domain whose project profiles were all deleted must report an \
             empty listing, got {:?}",
            query.params,
            emptied.body
        );
        for page_size in [1_usize, 50] {
            let paged = dz
                .call(
                    "GET",
                    &format!(
                        "/v2/domains/{domain}/project-profiles?maxResults={page_size}{}",
                        query.appended()
                    ),
                    None,
                )
                .await;
            assert_eq!(
                (paged.status, paged.body.get("items")),
                (200, Some(&json!([]))),
                "case {:?}/{page_size}: expected 200 with an empty items list, got {} {:?}",
                query.params,
                paged.status,
                paged.body
            );
            assert!(
                paged.body.get("nextToken").is_none(),
                "case {:?}/{page_size}: an empty listing owes no pagination token, got {:?}",
                query.params,
                paged.body
            );
        }
    }

    // Nothing of the other domain went with them.
    assert_eq!(
        reported(&list_all(&dz, &elsewhere, "").await),
        in_id_order(untouched),
        "a delete is scoped to the domain that holds the profile, so another domain's \
         profiles must still be reported"
    );
}
