// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateUserProfile`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router, with only the response body as evidence — and reuses the
//! `Emulator` harness from [`crate::harness`], so nothing here reaches into
//! `crate::state` and a handler answering from a hardcoded value would fail.
//!
//! The rule under test, asserted over a TABLE of profiles rather than one request: a
//! user profile's `UserProfileStatus` is a member of the pair its own `UserProfileType`
//! uses — an IAM principal's profile is ACTIVATED or DEACTIVATED, an identity centre
//! user's profile is ASSIGNED or NOT_ASSIGNED — so
//!
//! 1. an update naming a member of its own pair stores it, and every reader of that
//!    profile (`GetUserProfile`, `SearchUserProfiles`) reports the stored status, while
//!    the profile's `id`, `type` and `details` are untouched;
//! 2. an update naming a member of the OTHER pair is refused 400 `ValidationException`
//!    and the stored status stays as it was;
//! 3. the profile is addressed as its reader addresses one — by the identity it was
//!    created for (with the `sessionName` that tells two sessions of one role apart) or
//!    by the `UserProfileId` its create minted, narrowed by the `type` the request
//!    names — and an identity or domain this store holds none of is refused rather than
//!    updated.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// The two `UserProfileStatus` members a profile of each `UserProfileType` can hold, the
/// one a create reports first.
///
/// SOURCE: `smithy_query(query="shape", shape="UserProfileStatus,UserProfileType")` —
/// `UserProfileStatus` is ASSIGNED | NOT_ASSIGNED | ACTIVATED | DEACTIVATED over the two
/// `UserProfileType` members IAM | SSO. Written out here rather than imported, so the
/// service's own table is checked against this one rather than against itself.
const IAM_STATUSES: [&str; 2] = ["ACTIVATED", "DEACTIVATED"];
const SSO_STATUSES: [&str; 2] = ["ASSIGNED", "NOT_ASSIGNED"];

/// The account every ARN this emulator builds carries, so a case naming an IAM principal
/// by ARN names one of this emulator's own account rather than a literal from a recording.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// One stored user profile and the statuses the rule admits for it.
struct Case {
    label: &'static str,
    /// The `CreateUserProfile` body the profile is stored by.
    create: Value,
    /// The `UserProfileType` the profile is of.
    profile_type: &'static str,
    /// The pair its own type uses, and the pair of the other type.
    own: [&'static str; 2],
    foreign: [&'static str; 2],
}

/// The cases span what the rule generalises over: both `UserProfileType` members, each
/// reached through a different alternative of `UserIdentifier` (a principal name, an ARN,
/// an ARN with a session name, a username, an identity-store id) and with and without a
/// `userType` on the create.
fn cases() -> Vec<Case> {
    let account = account();
    vec![
        Case {
            label: "IAM user named by principal name",
            create: json!({ "userIdentifier": "data-analyst", "userType": "IAM_USER" }),
            profile_type: "IAM",
            own: IAM_STATUSES,
            foreign: SSO_STATUSES,
        },
        Case {
            label: "IAM role named by ARN",
            create: json!({
                "userIdentifier": format!("arn:aws:iam::{account}:role/DataZoneConsumer"),
                "userType": "IAM_ROLE",
            }),
            profile_type: "IAM",
            own: IAM_STATUSES,
            foreign: SSO_STATUSES,
        },
        Case {
            label: "IAM role session, which carries a session name",
            create: json!({
                "userIdentifier": format!("arn:aws:iam::{account}:role/Analyst"),
                "userType": "IAM_ROLE_SESSION",
                "sessionName": "nightly-load",
            }),
            profile_type: "IAM",
            own: IAM_STATUSES,
            foreign: SSO_STATUSES,
        },
        Case {
            label: "no userType, named by principal name",
            create: json!({ "userIdentifier": "untyped_principal" }),
            profile_type: "IAM",
            own: IAM_STATUSES,
            foreign: SSO_STATUSES,
        },
        Case {
            label: "SSO user named by username",
            create: json!({ "userIdentifier": "jane.doe@example.com", "userType": "SSO_USER" }),
            profile_type: "SSO",
            own: SSO_STATUSES,
            foreign: IAM_STATUSES,
        },
        Case {
            label: "no userType, named by an identity-store user id",
            create: json!({ "userIdentifier": "4a2e8f31-7c0d-4b19-9f52-6e1d3a8b4c77" }),
            profile_type: "SSO",
            own: SSO_STATUSES,
            foreign: IAM_STATUSES,
        },
    ]
}

/// The case's `userIdentifier` as a single URI path segment: a `/` inside an ARN is
/// percent-encoded so the whole identifier stays in the one `{userIdentifier}` label.
fn identifier_label(create: &Value) -> String {
    create
        .get("userIdentifier")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .replace('/', "%2F")
}

/// The `sessionName` the case's profile was created with, which is part of the identity it
/// is keyed under, so every call addressing that profile carries it.
fn session_name(create: &Value) -> Option<&str> {
    create.get("sessionName").and_then(Value::as_str)
}

/// The `UpdateUserProfile` body for one case: the status asked for, plus the session name
/// the addressed identity carries.
fn update_body(create: &Value, status: &str) -> Value {
    let mut body = json!({ "status": status });
    if let Some(session) = session_name(create) {
        body["sessionName"] = json!(session);
    }
    body
}

/// The `GetUserProfile` URI for one case: the identity in the path, plus the
/// `sessionName` query the profile was created with.
fn get_uri(domain: &str, create: &Value) -> String {
    let mut uri = format!(
        "/v2/domains/{domain}/user-profiles/{}",
        identifier_label(create)
    );
    if let Some(session) = session_name(create) {
        uri.push_str(&format!("?sessionName={session}"));
    }
    uri
}

/// Store the case's profile and answer the id its create minted.
async fn create_profile(dz: &Emulator, domain: &str, case: &Case) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(case.create.clone()),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {:?}: creating the profile, expected 201, got {} {:?}",
        case.label, created.status, created.body
    );
    assert_eq!(
        created.s("status"),
        case.own[0],
        "case {:?}: a created profile holds the first member of its type's pair, got {:?}",
        case.label,
        created.s("status")
    );
    created.s("id")
}

#[tokio::test]
async fn an_update_stores_a_status_of_the_profiles_own_pair() {
    let dz = Emulator::new();
    let domain = dz.available_domain("update-user-profile-domain").await;

    let mut stored: Vec<(Case, String)> = Vec::new();
    for case in cases() {
        let id = create_profile(&dz, &domain, &case).await;
        let created = dz.call("GET", &get_uri(&domain, &case.create), None).await;
        let details = created.body.get("details").cloned();

        // Both members of the pair, in turn: the one the create did not report, then the
        // one it did — so the profile is seen moving away from its created status and
        // back again.
        for status in [case.own[1], case.own[0]] {
            let updated = dz
                .call(
                    "PUT",
                    &format!(
                        "/v2/domains/{domain}/user-profiles/{}",
                        identifier_label(&case.create)
                    ),
                    Some(update_body(&case.create, status)),
                )
                .await;
            assert_eq!(
                updated.status, 200,
                "case {:?} to {status}: expected 200, got {} {:?}",
                case.label, updated.status, updated.body
            );
            assert_eq!(
                updated.s("status"),
                status,
                "case {:?} to {status}: the answer must report the new status, got {:?}",
                case.label,
                updated.s("status")
            );
            // What the update does NOT change is reported exactly as stored.
            assert_eq!(
                updated.s("id"),
                id,
                "case {:?} to {status}: expected the stored profile's id {id:?}, got {:?}",
                case.label,
                updated.s("id")
            );
            assert_eq!(
                updated.s("domainId"),
                domain,
                "case {:?} to {status}: expected the domain {domain:?}, got {:?}",
                case.label,
                updated.s("domainId")
            );
            assert_eq!(
                updated.s("type"),
                case.profile_type,
                "case {:?} to {status}: expected type {:?}, got {:?}",
                case.label,
                case.profile_type,
                updated.s("type")
            );
            assert_eq!(
                updated.body.get("details").cloned(),
                details,
                "case {:?} to {status}: the details belong to the create, got {:?}",
                case.label,
                updated.body.get("details")
            );

            // ROUND TRIP: the profile's own reader answers from the stored record.
            let read = dz.call("GET", &get_uri(&domain, &case.create), None).await;
            assert_eq!(
                read.status, 200,
                "case {:?} to {status}: expected 200 from GetUserProfile, got {} {:?}",
                case.label, read.status, read.body
            );
            assert_eq!(
                read.s("status"),
                status,
                "case {:?} to {status}: GetUserProfile must report the stored status, got {:?}",
                case.label,
                read.s("status")
            );
        }

        // Addressed by the id the create minted — the other way its reader addresses one
        // — the same profile is updated IN PLACE rather than copied to a second entry.
        let by_id = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/user-profiles/{id}"),
                Some(json!({ "status": case.own[1] })),
            )
            .await;
        assert_eq!(
            by_id.status, 200,
            "case {:?} addressed by id: expected 200, got {} {:?}",
            case.label, by_id.status, by_id.body
        );
        let read = dz.call("GET", &get_uri(&domain, &case.create), None).await;
        assert_eq!(
            read.s("status"),
            case.own[1],
            "case {:?}: an update by id must move the profile the identity resolves to, got {:?}",
            case.label,
            read.s("status")
        );
        stored.push((case, id));
    }

    // Every reader reports the stored status, and the store still holds exactly the
    // profiles that were created — one entry each, plus the one the domain's own creator
    // holds from the instant the domain exists.
    let searched = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/search-user-profiles"),
            Some(json!({ "userType": "DATAZONE_USER" })),
        )
        .await;
    assert_eq!(
        searched.status, 200,
        "searching the domain's users: expected 200, got {} {:?}",
        searched.status, searched.body
    );
    let items = searched
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        items.len(),
        stored.len() + 1,
        "expected one row per stored profile plus the domain's creator, got {items:?}"
    );
    for (case, id) in &stored {
        let row = items
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {:?}: the search must report profile {id}", case.label));
        assert_eq!(
            row.get("status").and_then(Value::as_str),
            Some(case.own[1]),
            "case {:?}: SearchUserProfiles must report the stored status, got {:?}",
            case.label,
            row.get("status")
        );
    }
}

#[tokio::test]
async fn a_status_of_the_other_types_pair_is_refused_and_changes_nothing() {
    let dz = Emulator::new();
    let domain = dz.available_domain("update-user-profile-refusals").await;

    for case in cases() {
        let id = create_profile(&dz, &domain, &case).await;
        let created_details = dz
            .call("GET", &get_uri(&domain, &case.create), None)
            .await
            .body
            .get("details")
            .cloned();
        for status in case.foreign {
            let refused = dz
                .call(
                    "PUT",
                    &format!(
                        "/v2/domains/{domain}/user-profiles/{}",
                        identifier_label(&case.create)
                    ),
                    Some(update_body(&case.create, status)),
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {:?} to {status}: expected 400, got {} {:?}",
                case.label, refused.status, refused.body
            );
            assert_eq!(
                refused.error_code, "ValidationException",
                "case {:?} to {status}: expected ValidationException, got {:?}",
                case.label, refused.error_code
            );
            // The asked-for status IS a member of the modelled `UserProfileStatus` enum
            // (smithy_query(query="shape", shape="UserProfileStatus"): ASSIGNED |
            // NOT_ASSIGNED | ACTIVATED | DEACTIVATED), so the shape is satisfied and what
            // is refused is the TRANSITION: the message states the user profile it was
            // asked of and that the status update is invalid, and never a value set.
            let expected =
                format!("Error while updating user profile '{id}' due to invalid status update");
            assert_eq!(
                refused.s("message"),
                expected,
                "case {:?} to {status}: expected {expected:?}, got {:?}",
                case.label,
                refused.s("message")
            );
            // Nothing was stored: the profile still holds the status it was created with,
            // with the details its create settled.
            let read = dz.call("GET", &get_uri(&domain, &case.create), None).await;
            assert_eq!(
                read.s("status"),
                case.own[0],
                "case {:?} to {status}: a refused update must change nothing, got {:?}",
                case.label,
                read.s("status")
            );
            assert_eq!(
                read.body.get("details").cloned(),
                created_details,
                "case {:?} to {status}: a refused update must leave the details alone, got {:?}",
                case.label,
                read.body.get("details")
            );
        }

        // A value outside the modelled enums is bad input too, whichever member carries
        // it (smithy_query operation="UpdateUserProfile": `status` targets
        // `UserProfileStatus`, `type` targets `UserProfileType`).
        let outside: Vec<(&str, Value)> = vec![
            ("a status the enum does not have", json!({ "status": "ENABLED" })),
            (
                "a type the enum does not have",
                json!({ "status": case.own[0], "type": "IAM_USER" }),
            ),
        ];
        for (label, mut body) in outside {
            if let Some(session) = session_name(&case.create) {
                body["sessionName"] = json!(session);
            }
            let refused = dz
                .call(
                    "PUT",
                    &format!(
                        "/v2/domains/{domain}/user-profiles/{}",
                        identifier_label(&case.create)
                    ),
                    Some(body),
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {:?} with {label}: expected 400, got {} {:?}",
                case.label, refused.status, refused.body
            );
            assert_eq!(
                refused.error_code, "ValidationException",
                "case {:?} with {label}: expected ValidationException, got {:?}",
                case.label, refused.error_code
            );
            // A value the enum does not have fails the SHAPE, so it is not worded as a
            // refused transition: the two layers stay distinguishable to a caller.
            assert!(
                !refused.s("message").contains("due to invalid status update"),
                "case {:?} with {label}: a value outside the enum must not be reported as a \
                 refused status update, got {:?}",
                case.label,
                refused.s("message")
            );
        }

        // The NEIGHBOURING legal transition is still accepted after the refusals: the
        // refusal was about the status asked for, not about the profile.
        let accepted = dz
            .call(
                "PUT",
                &format!(
                    "/v2/domains/{domain}/user-profiles/{}",
                    identifier_label(&case.create)
                ),
                Some(update_body(&case.create, case.own[1])),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {:?} to {}: expected 200, got {} {:?}",
            case.label, case.own[1], accepted.status, accepted.body
        );
        assert_eq!(
            accepted.s("status"),
            case.own[1],
            "case {:?}: the legal transition must be stored, got {:?}",
            case.label,
            accepted.s("status")
        );

        // Narrowing by the OTHER `UserProfileType` addresses no profile of this domain,
        // exactly as it addresses none for the profile's reader.
        let other_type = if case.profile_type == "IAM" { "SSO" } else { "IAM" };
        let mut narrowed_body = update_body(&case.create, case.own[1]);
        narrowed_body["type"] = json!(other_type);
        let narrowed = dz
            .call(
                "PUT",
                &format!(
                    "/v2/domains/{domain}/user-profiles/{}",
                    identifier_label(&case.create)
                ),
                Some(narrowed_body),
            )
            .await;
        assert_eq!(
            narrowed.status, 404,
            "case {:?} narrowed to {other_type}: expected 404, got {} {:?}",
            case.label, narrowed.status, narrowed.body
        );
        assert_eq!(
            narrowed.error_code, "ResourceNotFoundException",
            "case {:?} narrowed to {other_type}: expected ResourceNotFoundException, got {:?}",
            case.label, narrowed.error_code
        );
    }
}

#[tokio::test]
async fn an_update_needs_a_domain_and_a_profile_the_store_holds() {
    let dz = Emulator::new();
    let domain = dz.available_domain("update-user-profile-prerequisites").await;

    // A domain-scoped permission is held ON a domain, so a pattern-valid identifier this
    // emulator serves no domain for is denied rather than reported as a miss.
    let denied = dz
        .call(
            "PUT",
            "/v2/domains/dzd_nosuchdomain000/user-profiles/data-analyst",
            Some(json!({ "status": "ACTIVATED" })),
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

    // An identity the domain holds no profile for is as absent as one nothing created —
    // one of each `UserIdentifier` form, none of them created, and a status of either
    // pair, so the miss is reported rather than a validation of the status.
    for identifier in [
        "never-created",
        "arn:aws:iam::000000000000:role%2Fnever-created",
        "4a2e8f31-7c0d-4b19-9f52-000000000000",
    ] {
        for status in ["ACTIVATED", "ASSIGNED"] {
            let missing = dz
                .call(
                    "PUT",
                    &format!("/v2/domains/{domain}/user-profiles/{identifier}"),
                    Some(json!({ "status": status })),
                )
                .await;
            assert_eq!(
                missing.status, 404,
                "updating {identifier:?} to {status}: expected 404, got {} {:?}",
                missing.status, missing.body
            );
            assert_eq!(
                missing.error_code, "ResourceNotFoundException",
                "updating {identifier:?} to {status}: expected ResourceNotFoundException, \
                 got {:?}",
                missing.error_code
            );
        }
    }

    // A session is part of the identity: the profile of one session is not addressed by
    // the role alone, nor by another session of that role.
    let role = format!("arn:aws:iam::{}:role/Shared", account());
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({
                "userIdentifier": role,
                "userType": "IAM_ROLE_SESSION",
                "sessionName": "morning-load",
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the session's profile: expected 201, got {} {:?}",
        created.status, created.body
    );
    let role_label = role.replace('/', "%2F");
    for session in [None, Some("evening-load")] {
        let mut body = json!({ "status": "DEACTIVATED" });
        if let Some(session) = session {
            body["sessionName"] = json!(session);
        }
        let answer = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/user-profiles/{role_label}"),
                Some(body),
            )
            .await;
        assert_eq!(
            answer.status, 404,
            "updating the role with session {session:?}: expected 404, got {} {:?}",
            answer.status, answer.body
        );
    }
    // The session's own profile IS addressed by its session name.
    let answer = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/user-profiles/{role_label}"),
            Some(json!({ "status": "DEACTIVATED", "sessionName": "morning-load" })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "updating the session's own profile: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.s("status"),
        "DEACTIVATED",
        "updating the session's own profile: expected DEACTIVATED, got {:?}",
        answer.s("status")
    );

    // A profile goes with its domain: once the domain is gone, the caller is no longer
    // permitted on the identifier at all.
    let deleted = dz
        .call("DELETE", &format!("/v2/domains/{domain}"), None)
        .await;
    assert_eq!(
        deleted.status, 202,
        "deleting the domain: expected 202, got {} {:?}",
        deleted.status, deleted.body
    );
    dz.await_domain_gone(&domain).await;
    let gone = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/user-profiles/{role_label}"),
            Some(json!({ "status": "ACTIVATED", "sessionName": "morning-load" })),
        )
        .await;
    assert_eq!(
        gone.status, 403,
        "updating in a deleted domain: expected 403, got {} {:?}",
        gone.status, gone.body
    );
}
