// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHO an entity owner is: the DataZone user profile an
//! ownership grant resolves the principal it names to, and the IAM principal id that
//! profile reports.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response bodies as evidence, so a handler answering from
//! a hardcoded value would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. An ownership grant resolves the principal it names to the DataZone USER behind it and
//!    records that user's profile id: `AddEntityOwner` with a principal the domain holds no
//!    profile for registers one, so `GetUserProfile` answers for that principal from then
//!    on, and every owner reader (`ListEntityOwners`, `GetDomainUnit`) reports the profile's
//!    `UserProfileId` — never the identifier the request carried. A revoke resolves the same
//!    principal by the same rule, whichever of its spellings the request uses, so an
//!    ownership handover leaves the listing reporting only the new owner.
//! 2. An IAM user profile reports the unique id of the principal it is for
//!    (`IamUserProfileDetails$principalId`): a four-character type prefix — `AROA` for a
//!    role, `AIDA` for a user — plus 17 characters, the same value on every read and for
//!    every way the profile is addressed, and a different one for a different principal.

use crate::harness::{Answer, Emulator};
use crate::user_profiles::{is_aws_unique_id, taken_principal_id};
use serde_json::{json, Value};

/// The one `DataZoneEntityType` member (smithy_query shape="DataZoneEntityType":
/// DOMAIN_UNIT), so the entity an owner list belongs to is a domain unit.
const DOMAIN_UNIT: &str = "DOMAIN_UNIT";

/// One principal a grant may name, spanning what the rule generalises over: every
/// alternative of `UserIdentifier`'s pattern
/// `(^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-…$|^[a-zA-Z_0-9+=,.@-]+$|^arn:aws:iam::\d{12}:.+$)`
/// (smithy_query shape="UserIdentifier"), and both kinds of IAM principal an ARN names.
struct PrincipalCase {
    label: &'static str,
    /// The `userIdentifier` the grant names the principal by.
    identifier: String,
    /// The `UserProfileType` the registered profile must report (smithy_query
    /// shape="UserProfileType": IAM | SSO).
    profile_type: &'static str,
    /// The `UserProfileStatus` it must report (smithy_query shape="UserProfileStatus").
    status: &'static str,
    /// The `details.iam.arn` it must report, for a profile of an IAM principal.
    arn: Option<String>,
    /// The unique-id prefix the principal's own id must carry, from IAM's "unique
    /// identifier prefixes" table.
    principal_id_prefix: Option<&'static str>,
}

fn principal_cases() -> Vec<PrincipalCase> {
    let account = ::engine::emulator_account_id().to_string();
    vec![
        PrincipalCase {
            label: "an IAM role named by ARN",
            identifier: format!("arn:aws:iam::{account}:role/DataZoneOwner"),
            profile_type: "IAM",
            status: "ACTIVATED",
            arn: Some(format!("arn:aws:iam::{account}:role/DataZoneOwner")),
            principal_id_prefix: Some("AROA"),
        },
        PrincipalCase {
            label: "an IAM role under a path, named by ARN",
            identifier: format!("arn:aws:iam::{account}:role/service-role/Nested"),
            profile_type: "IAM",
            status: "ACTIVATED",
            arn: Some(format!("arn:aws:iam::{account}:role/service-role/Nested")),
            principal_id_prefix: Some("AROA"),
        },
        PrincipalCase {
            label: "an IAM user named by ARN, in another account",
            identifier: "arn:aws:iam::123456789012:user/dana".to_string(),
            profile_type: "IAM",
            status: "ACTIVATED",
            arn: Some("arn:aws:iam::123456789012:user/dana".to_string()),
            principal_id_prefix: Some("AIDA"),
        },
        PrincipalCase {
            label: "a principal named by NAME, which is a user",
            identifier: "data_steward+42".to_string(),
            profile_type: "IAM",
            status: "ACTIVATED",
            arn: Some(format!("arn:aws:iam::{account}:user/data_steward+42")),
            principal_id_prefix: Some("AIDA"),
        },
        PrincipalCase {
            label: "an identity-store user id, which is an identity centre user",
            identifier: "11111111-2222-3333-4444-555555555555".to_string(),
            profile_type: "SSO",
            status: "ASSIGNED",
            arn: None,
            principal_id_prefix: None,
        },
    ]
}

/// `userIdentifier` as a single URI path segment: a `/` inside an ARN is percent-encoded so
/// the whole identifier stays in the one `{userIdentifier}` label.
fn label_of(identifier: &str) -> String {
    identifier.replace('/', "%2F")
}

/// One `GetUserProfile` call, addressed by whatever identifier the caller holds.
async fn profile(dz: &Emulator, domain: &str, identifier: &str) -> Answer {
    dz.call(
        "GET",
        &format!(
            "/v2/domains/{domain}/user-profiles/{}",
            label_of(identifier)
        ),
        None,
    )
    .await
}

/// One `AddEntityOwner` call naming a user principal.
async fn add_owner(dz: &Emulator, domain: &str, entity: &str, identifier: &str) -> Answer {
    dz.call(
        "POST",
        &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{entity}/addOwner"),
        Some(json!({ "owner": { "user": { "userIdentifier": identifier } } })),
    )
    .await
}

/// One `RemoveEntityOwner` call naming a user principal.
async fn remove_owner(dz: &Emulator, domain: &str, entity: &str, identifier: &str) -> Answer {
    dz.call(
        "POST",
        &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{entity}/removeOwner"),
        Some(json!({ "owner": { "user": { "userIdentifier": identifier } } })),
    )
    .await
}

/// The `userId` of every `user` owner `ListEntityOwners` reports, in the order reported.
async fn listed_owner_ids(dz: &Emulator, domain: &str, entity: &str) -> Vec<String> {
    let answer = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{entity}/owners"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "listing the owners of {entity}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("owners")
        .and_then(Value::as_array)
        .map(|owners| {
            owners
                .iter()
                .filter_map(|owner| {
                    owner
                        .pointer("/user/userId")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `userId` of every `user` owner `GetDomainUnit` reports for the same entity, so the
/// listing is shown to read the stored entity rather than a second copy of it.
async fn unit_owner_ids(dz: &Emulator, domain: &str, unit: &str) -> Vec<String> {
    let answer = dz
        .call("GET", &format!("/v2/domains/{domain}/domain-units/{unit}"), None)
        .await;
    answer
        .body
        .get("owners")
        .and_then(Value::as_array)
        .map(|owners| {
            owners
                .iter()
                .filter_map(|owner| {
                    owner
                        .pointer("/user/userId")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create a domain unit under `parent` and answer its id.
async fn create_unit(dz: &Emulator, domain: &str, parent: &str, name: &str) -> String {
    let answer = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/domain-units"),
            Some(json!({ "name": name, "parentDomainUnitIdentifier": parent })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "creating domain unit {name:?}: expected 201, got {} {:?}",
        answer.status, answer.body
    );
    answer.s("id")
}

#[tokio::test]
async fn a_grant_registers_the_principal_and_owners_are_reported_by_profile_id() {
    let dz = Emulator::new();
    let domain = dz.available_domain("owner-profile-domain").await;
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");

    let mut principal_ids: Vec<String> = Vec::new();
    for (index, case) in principal_cases().into_iter().enumerate() {
        let unit = create_unit(&dz, &domain, &root, &format!("owner profile unit {index}")).await;
        let creator = unit_owner_ids(&dz, &domain, &unit).await;
        assert_eq!(
            creator.len(),
            1,
            "case {:?}: a created unit is owned by the principal that created it, got {creator:?}",
            case.label
        );

        // Before the grant, the domain holds no profile for the principal.
        let before = profile(&dz, &domain, &case.identifier).await;
        assert_eq!(
            before.status, 404,
            "case {:?}: the domain holds no profile for this principal yet, got {} {:?}",
            case.label, before.status, before.body
        );

        let granted = add_owner(&dz, &domain, &unit, &case.identifier).await;
        assert_eq!(
            granted.status, 201,
            "case {:?}: expected 201 granting ownership, got {} {:?}",
            case.label, granted.status, granted.body
        );

        // RULE 1: the grant registered the principal as a user of the domain.
        let registered = profile(&dz, &domain, &case.identifier).await;
        assert_eq!(
            registered.status, 200,
            "case {:?}: the grant must leave GetUserProfile answering for the principal, got {} {:?}",
            case.label, registered.status, registered.body
        );
        let profile_id = registered.s("id");
        assert_eq!(
            (
                registered.s("domainId").as_str(),
                registered.s("type").as_str(),
                registered.s("status").as_str()
            ),
            (domain.as_str(), case.profile_type, case.status),
            "case {:?}: expected the profile of that identity, got {:?}",
            case.label,
            registered.body
        );
        assert_eq!(
            registered
                .body
                .pointer("/details/iam/arn")
                .and_then(Value::as_str),
            case.arn.as_deref(),
            "case {:?}: expected the principal's ARN in the details, got {:?}",
            case.label,
            registered.body.get("details")
        );

        // RULE 2: an IAM profile carries the principal's own unique id, and an identity
        // centre user's profile carries no IAM details at all.
        let mut details = registered.body.get("details").cloned().unwrap_or(Value::Null);
        let principal_id = taken_principal_id(&mut details);
        match case.principal_id_prefix {
            Some(prefix) => {
                let id = principal_id.clone().unwrap_or_default();
                assert!(
                    id.starts_with(prefix) && is_aws_unique_id(&id),
                    "case {:?}: expected an IAM unique id starting {prefix}, got {id:?}",
                    case.label
                );
                principal_ids.push(id);
            }
            None => assert!(
                principal_id.is_none(),
                "case {:?}: a profile that is not of an IAM principal reports no principal id, got {principal_id:?}",
                case.label
            ),
        }

        // RULE 1: every owner reader reports the PROFILE's id, never the identifier the
        // request carried, and in the order the entity records its owners.
        let mut expected = creator.clone();
        expected.push(profile_id.clone());
        let listed = listed_owner_ids(&dz, &domain, &unit).await;
        assert_eq!(
            listed, expected,
            "case {:?}: expected the creator then the granted profile id, got {listed:?}",
            case.label
        );
        assert_eq!(
            unit_owner_ids(&dz, &domain, &unit).await,
            expected,
            "case {:?}: GetDomainUnit must report the same owners as the listing",
            case.label
        );
        assert!(
            !listed.contains(&case.identifier),
            "case {:?}: the identifier the request carried is not an owner id, got {listed:?}",
            case.label
        );

        // The profile is addressable by its own id as well, and reports the same record
        // through both forms — including the principal id.
        let by_id = profile(&dz, &domain, &profile_id).await;
        assert_eq!(
            (by_id.status, &by_id.body),
            (200, &registered.body),
            "case {:?}: a profile read by id must report what the identity read reports, got {} {:?}",
            case.label,
            by_id.status,
            by_id.body
        );

        // A grant for a principal the entity already owns is refused, whichever of the
        // principal's spellings it names, and the owner list is untouched.
        for spelling in [case.identifier.clone(), profile_id.clone()] {
            let again = add_owner(&dz, &domain, &unit, &spelling).await;
            assert_eq!(
                (
                    again.status,
                    again.error_code.as_str(),
                    again.s("message").as_str()
                ),
                (400, "ValidationException", "Owner already exists"),
                "case {:?}: expected the modelled refusal re-granting {spelling:?}, got {} {:?}",
                case.label,
                again.status,
                again.body
            );
        }
        assert_eq!(
            listed_owner_ids(&dz, &domain, &unit).await,
            expected,
            "case {:?}: a refused grant must leave the owner set alone",
            case.label
        );

        // RULE 1: the handover. The revoke resolves the principal by the same rule, so
        // naming the ORIGINAL owner by its profile id takes it off and the listing then
        // reports only the principal this case granted.
        let revoked = remove_owner(&dz, &domain, &unit, &creator[0]).await;
        assert_eq!(
            revoked.status, 204,
            "case {:?}: expected 204 revoking the original owner, got {} {:?}",
            case.label, revoked.status, revoked.body
        );
        assert_eq!(
            listed_owner_ids(&dz, &domain, &unit).await,
            vec![profile_id.clone()],
            "case {:?}: after the handover only the new owner is reported",
            case.label
        );
        // Revoking it a second time is refused: it is no longer in the list.
        let twice = remove_owner(&dz, &domain, &unit, &creator[0]).await;
        assert_eq!(
            (
                twice.status,
                twice.error_code.as_str(),
                twice.s("message").as_str()
            ),
            (
                400,
                "ValidationException",
                "The owner is not present in the list of owners associated with the domain unit."
            ),
            "case {:?}: expected the modelled refusal revoking a non-owner, got {} {:?}",
            case.label,
            twice.status,
            twice.body
        );
    }

    // RULE 2: two different principals never share a unique id.
    let distinct = principal_ids.len();
    principal_ids.sort();
    principal_ids.dedup();
    assert_eq!(
        principal_ids.len(),
        distinct,
        "each principal must have its own unique id, got {principal_ids:?}"
    );
}

#[tokio::test]
async fn a_registered_principal_is_granted_ownership_without_a_second_profile() {
    let dz = Emulator::new();
    let domain = dz.available_domain("owner-profile-registered-domain").await;
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");
    let unit = create_unit(&dz, &domain, &root, "registered owner unit").await;
    let identifier = format!(
        "arn:aws:iam::{}:role/AlreadyRegistered",
        ::engine::emulator_account_id()
    );

    // The principal is a user of the domain BEFORE the grant, so the grant must resolve it
    // to that very profile rather than registering a second one.
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({ "userIdentifier": identifier, "userType": "IAM_ROLE" })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "expected 201 creating the profile, got {} {:?}",
        created.status, created.body
    );
    let profile_id = created.s("id");

    let granted = add_owner(&dz, &domain, &unit, &identifier).await;
    assert_eq!(
        granted.status, 201,
        "expected 201 granting ownership, got {} {:?}",
        granted.status, granted.body
    );
    let listed = listed_owner_ids(&dz, &domain, &unit).await;
    assert!(
        listed.contains(&profile_id),
        "expected the owner to be the profile the identity already had, got {listed:?}"
    );

    // The profile is unchanged by the grant: one record, reported exactly as its create
    // reported it.
    let read = profile(&dz, &domain, &identifier).await;
    assert_eq!(
        (read.status, &read.body),
        (200, &created.body),
        "the grant must not rewrite the profile the identity already had, got {} {:?}",
        read.status,
        read.body
    );

    // A principal that owns nothing is searchable as a user of the domain all the same, so
    // the grant is what added the OWNERSHIP and not the user.
    let other = add_owner(&dz, &domain, &unit, "arn:aws:iam::123456789012:role/Second").await;
    assert_eq!(
        other.status, 201,
        "expected 201 granting ownership to a second principal, got {} {:?}",
        other.status, other.body
    );
    let second_id = profile(&dz, &domain, "arn:aws:iam::123456789012:role/Second")
        .await
        .s("id");
    assert_ne!(
        second_id, profile_id,
        "two principals must get two profiles, got {second_id:?}"
    );
    assert_eq!(
        listed_owner_ids(&dz, &domain, &unit).await,
        {
            let mut expected = listed.clone();
            expected.push(second_id);
            expected
        },
        "the second grant is recorded after the first, got the listing above"
    );
}
