// SPDX-License-Identifier: CC0-1.0

//! How an S3 Access Grants LISTING refuses the grant scope it is narrowed by, driven end to
//! end over HTTP.
//!
//! # The rule under test
//!
//! **A grant scope a listing is narrowed by is an S3 URI, so a value that does not carry the
//! `s3://` scheme is refused with the wire `<Code>` `InvalidRequest` at HTTP 400 and the
//! sentence that names THAT member class — `Invalid grant scope in the request` — which
//! interpolates no part of the request, and the listing's own answer is left exactly as it
//! was: the same listing narrowed by a scope that is an S3 URI still reports the grants it
//! covers.**
//!
//! The sentence belongs to the member class rather than to the surface: the OTHER S3 path
//! members of this surface — the location scope a registration names and the target a
//! data-access request asks about — are refused in the surface's general sentence
//! (`Invalid Request`), which [`crate::access_grants_input_refusals`] pins beside this one.
//!
//! Sources. `ListCallerAccessGrants` and `ListAccessGrants` both bind a `GrantScope` member
//! that is a grant's S3 path (`smithy_query(query="doc",
//! shape="ListCallerAccessGrantsRequest", member="GrantScope")` — "The S3 path of the data
//! that you would like to access. Must start with `s3://`. You can optionally pass only the
//! beginning characters of a path"; `smithy_query(query="doc",
//! shape="ListAccessGrantsRequest", member="GrantScope")` — "The S3 path of the data to
//! which you are granting access. It is the result of appending the `Subprefix` to the
//! location scope"). Both target `S3Prefix`, whose `@pattern` `^.+$` bounds the length
//! alone, so the scheme is not a constraint the request boundary can answer, and neither
//! operation declares a modelled error (`smithy_query(query="operation",
//! operation="ListCallerAccessGrants,ListAccessGrants")`: `errors` is empty on both), so the
//! code, status and sentence are recorded behaviour.
//!
//! # What this suite adds to its siblings
//!
//! [`crate::access_grants_input_refusals`] drives every S3 path member of this surface over
//! every form a path can be written in; what only this suite pins is that the grant scope is
//! refused in its OWN sentence, that the sentence echoes nothing the request carried, and
//! that a refused listing changes nothing a later listing reports. The rows differ along
//! which listing is narrowed, and along WHY the value is not an S3 URI: no scheme at all, a
//! bare name, another scheme, the scheme missing a slash, and the scheme present but not at
//! the start.

use crate::access_grants_data_plane::{create_instance, create_location, query_escape};
use crate::access_point_lifecycle::{call_in_region, xml_escape, Emulator, Reply, ACCOUNT, REGION, XMLNS};

/// The answer a listing gives a grant scope that is not an S3 URI. Spelled out here rather
/// than imported from the service, so a change to the recorded code, status or sentence has
/// to fail this suite.
const INVALID_STATUS: u16 = 400;
/// See [`INVALID_STATUS`].
const INVALID_CODE: &str = "InvalidRequest";
/// See [`INVALID_STATUS`]. No request value is interpolated into it.
const INVALID_GRANT_SCOPE_MESSAGE: &str = "Invalid grant scope in the request";

/// The location every grant below narrows, and the sub-prefix that narrows it: the grant
/// scope is "the result of appending the `Subprefix` to the location scope"
/// (`AccessGrantsLocationConfiguration$S3SubPrefix`).
const LOCATION_SCOPE: &str = "s3://reports/daily/";
const SUB_PREFIX: &str = "2026/*";
const GRANT_SCOPE: &str = "s3://reports/daily/2026/*";

/// The permission the grant carries, one of the modelled `Permission` values.
const PERMISSION: &str = "READ";

/// The `GranteeType` of an IAM user or role, the only kind of grantee a REQUEST's credential
/// can be (`ListAccessGrantsRequest$GranteeType`).
const IAM_GRANTEE_TYPE: &str = "IAM";

/// One listing narrowed by a grant scope: the case, and the request URI for a scope.
struct Listing {
    case: &'static str,
    uri: fn(&str) -> String,
}

/// Both listings the model binds a `GrantScope` member on.
const LISTINGS: [Listing; 2] = [
    Listing {
        case: "ListCallerAccessGrants",
        uri: |scope| {
            format!(
                "/v20180820/accessgrantsinstance/caller/grants?grantscope={}",
                query_escape(scope)
            )
        },
    },
    Listing {
        case: "ListAccessGrants",
        uri: |scope| {
            format!(
                "/v20180820/accessgrantsinstance/grants?grantscope={}",
                query_escape(scope)
            )
        },
    },
];

/// Every reason a value is not the S3 URI a grant scope is written as.
const NOT_AN_S3_URI: [(&str, &str); 5] = [
    ("a path with no scheme at all", "reports/daily"),
    ("a bare bucket name", "reports"),
    ("another scheme", "https://reports.example"),
    ("the scheme missing a slash", "s3:/reports"),
    ("the scheme somewhere other than the start", "/s3://reports"),
];

/// The IAM identity every request of this suite speaks for: the user the emulator's own
/// long-term credential belongs to, which is who the service resolves the caller to — so a
/// grant to it is a grant the caller listing reports.
fn caller_arn() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// Create the grant the listings report: on `location_id`, narrowed by [`SUB_PREFIX`], to the
/// caller.
async fn create_caller_grant(emulator: &Emulator, location_id: &str) -> Reply {
    let body = format!(
        "<CreateAccessGrantRequest xmlns=\"{XMLNS}\">\
         <AccessGrantsLocationId>{}</AccessGrantsLocationId>\
         <AccessGrantsLocationConfiguration><S3SubPrefix>{}</S3SubPrefix>\
         </AccessGrantsLocationConfiguration>\
         <Grantee><GranteeType>{IAM_GRANTEE_TYPE}</GranteeType><GranteeIdentifier>{}\
         </GranteeIdentifier></Grantee><Permission>{PERMISSION}</Permission>\
         </CreateAccessGrantRequest>",
        xml_escape(location_id),
        xml_escape(SUB_PREFIX),
        xml_escape(&caller_arn())
    );
    call_in_region(
        &emulator.router,
        REGION,
        "POST",
        "/v20180820/accessgrantsinstance/grant",
        ACCOUNT,
        &body,
    )
    .await
}

/// The emulator with the chain the listings report: the account's instance, one registered
/// location, and one grant to the caller under it.
async fn with_one_granted_scope() -> Emulator {
    let emulator = Emulator::start();
    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: the account's Access Grants instance must be created first"
    );
    let registered = create_location(&emulator, ACCOUNT, REGION, LOCATION_SCOPE).await;
    assert_eq!(
        registered.status, 200,
        "setup: the location the grant narrows must be registered, got {} with body {}",
        registered.status, registered.body
    );
    let location_id = registered
        .text("AccessGrantsLocationId")
        .unwrap_or_else(|| panic!("setup: an AccessGrantsLocationId in {}", registered.body));
    let granted = create_caller_grant(&emulator, &location_id).await;
    assert_eq!(
        (granted.status, granted.text("GrantScope")),
        (200, Some(GRANT_SCOPE.to_string())),
        "setup: the grant must be created with the scope the listings report, got {} with \
         body {}",
        granted.status,
        granted.body
    );
    emulator
}

/// Assert the listing narrowed by the grant's own scope still reports exactly that one
/// grant: what a refused listing must leave untouched.
async fn assert_listing_unchanged(case: &str, emulator: &Emulator, listing: &Listing) {
    let served = call_in_region(
        &emulator.router,
        REGION,
        "GET",
        &(listing.uri)(GRANT_SCOPE),
        ACCOUNT,
        "",
    )
    .await;
    assert_eq!(
        (served.status, served.texts("GrantScope")),
        (200, vec![GRANT_SCOPE.to_string()]),
        "case {case:?}: expected the listing narrowed by {GRANT_SCOPE:?} to report that one \
         grant, got {} with body {}",
        served.status,
        served.body
    );
}

#[tokio::test]
async fn a_grant_scope_that_is_not_an_s3_uri_is_refused_in_the_sentence_that_names_it() {
    let emulator = with_one_granted_scope().await;

    for listing in &LISTINGS {
        // The control: before anything is refused, the listing reports the grant.
        assert_listing_unchanged(&format!("{}, before any refusal", listing.case), &emulator, listing)
            .await;

        for (reason, scope) in NOT_AN_S3_URI {
            let case = format!("{}, narrowed by {reason}", listing.case);
            let refused = call_in_region(
                &emulator.router,
                REGION,
                "GET",
                &(listing.uri)(scope),
                ACCOUNT,
                "",
            )
            .await;
            assert_eq!(
                (refused.status, refused.code(), refused.text("Message")),
                (
                    INVALID_STATUS,
                    INVALID_CODE.to_string(),
                    Some(INVALID_GRANT_SCOPE_MESSAGE.to_string())
                ),
                "case {case:?} with scope {scope:?}: expected {INVALID_STATUS} {INVALID_CODE} \
                 {INVALID_GRANT_SCOPE_MESSAGE:?}, got {} with body {}",
                refused.status,
                refused.body
            );
            // The sentence states the class alone: no part of the value the request
            // carried is read back out of it.
            assert!(
                !refused.body.contains(scope),
                "case {case:?}: the answer echoed the scope the request carried: {}",
                refused.body
            );
            // And the refusal changed nothing: the same listing, narrowed by a scope
            // that IS an S3 URI, still reports the grant it covers.
            assert_listing_unchanged(&case, &emulator, listing).await;
        }
    }
}

#[tokio::test]
async fn a_grant_scope_that_is_an_s3_uri_is_carried_out_in_every_letter_case_of_the_scheme() {
    let emulator = with_one_granted_scope().await;

    // A URI's scheme is case-insensitive, and this model's own documentation writes this
    // one both ways ("The default S3 location `s3://`" beside "A bucket -
    // `S3://<bucket>`", `CreateAccessGrantsLocation`), so neither spelling is refused —
    // which of the instance's grants such a scope then matches is the listing's own filter,
    // not this rule.
    for listing in &LISTINGS {
        for spelling in ["s3://", "S3://", "s3://reports/", "s3://reports/daily/2026/*"] {
            let case = format!("{}, narrowed by {spelling:?}", listing.case);
            let served = call_in_region(
                &emulator.router,
                REGION,
                "GET",
                &(listing.uri)(spelling),
                ACCOUNT,
                "",
            )
            .await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: expected the listing to be carried out, got {} with body {}",
                served.status, served.body
            );
            assert!(
                served.text("Code").is_none(),
                "case {case:?}: expected no refusal code, got body {}",
                served.body
            );
        }
    }
}
