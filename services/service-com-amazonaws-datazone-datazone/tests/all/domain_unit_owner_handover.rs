// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a domain unit's mutable bookkeeping: WHO owns it and WHO
//! last changed it.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router — and asserts on the response body alone, so a handler that
//! answered from a field captured at create time instead of from the unit's current
//! state fails here.
//!
//! The rules under test, each over a TABLE of inputs rather than one request:
//!
//! 1. Every reader of a domain unit reports the owners the unit holds AT THAT MOMENT:
//!    after an ownership handover (`AddEntityOwner` for a new principal, then
//!    `RemoveEntityOwner` for the one that held it), `GetDomainUnit` and
//!    `ListEntityOwners` both report exactly the surviving owner, by the id of the
//!    DataZone user profile behind it — the id `GetUserProfile` resolves for that
//!    principal — whichever of `UserIdentifier`'s forms each call spelled the principal
//!    with.
//! 2. A call that CHANGES a domain unit stamps the calling principal onto the unit's
//!    update bookkeeping, so `lastUpdatedBy` names that principal on the mutation's own
//!    response and on every later read, while a unit nothing has changed carries none.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};

/// The one member `DataZoneEntityType` declares (smithy_query shape="DataZoneEntityType").
const DOMAIN_UNIT: &str = "DOMAIN_UNIT";

/// `GetDomainUnit`.
async fn get_unit(dz: &Emulator, domain: &str, unit: &str) -> Answer {
    dz.call("GET", &format!("/v2/domains/{domain}/domain-units/{unit}"), None)
        .await
}

/// `ListEntityOwners` for one domain unit.
async fn list_owners(dz: &Emulator, domain: &str, unit: &str) -> Answer {
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{unit}/owners"),
        None,
    )
    .await
}

/// `AddEntityOwner` for the user `identifier` names.
async fn add_user_owner(dz: &Emulator, domain: &str, unit: &str, identifier: &str) -> Answer {
    dz.call(
        "POST",
        &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{unit}/addOwner"),
        Some(json!({ "owner": { "user": { "userIdentifier": identifier } } })),
    )
    .await
}

/// `RemoveEntityOwner` for the user `identifier` names.
async fn remove_user_owner(dz: &Emulator, domain: &str, unit: &str, identifier: &str) -> Answer {
    dz.call(
        "POST",
        &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{unit}/removeOwner"),
        Some(json!({ "owner": { "user": { "userIdentifier": identifier } } })),
    )
    .await
}

/// The `userId` of every `user` owner in an `owners` list, in the order reported. Reads
/// both unions a reader renders an owner with: `DomainUnitOwnerProperties` (GetDomainUnit)
/// and `OwnerPropertiesOutput` (ListEntityOwners) spell a user owner the same way.
fn owner_user_ids(body: &Value) -> Vec<String> {
    body.get("owners")
        .and_then(Value::as_array)
        .map(|owners| {
            owners
                .iter()
                .map(|owner| {
                    owner
                        .get("user")
                        .and_then(|user| user.get("userId"))
                        .and_then(Value::as_str)
                        .unwrap_or("<not a user owner>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The id of the DataZone user profile this domain holds for `identifier`, read through
/// `GetUserProfile` — the handle every reader reports an owner by.
async fn profile_id(dz: &Emulator, domain: &str, identifier: &str) -> String {
    let encoded = identifier.replace('/', "%2F").replace(':', "%3A");
    let answer = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/user-profiles/{encoded}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "GetUserProfile for {identifier:?}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    answer.s("id")
}

/// One handover case: how the principal taking ownership is spelled on the grant, how the
/// domain came to hold a profile for it, and how the principal losing it is spelled on the
/// revoke.
#[derive(Debug)]
struct HandoverCase {
    label: &'static str,
    /// The `userIdentifier` the grant names the new owner with — the forms
    /// `UserIdentifier` admits (an IAM role ARN, an IAM user ARN, a principal name,
    /// smithy_query shape="UserIdentifier").
    new_owner: String,
    /// The `userIdentifier` and `userType` a `CreateUserProfile` registers that SAME
    /// principal with before the grant, when the case registers it beforehand. A different
    /// spelling of one principal is the same DataZone user, so the grant must resolve to
    /// the profile this created rather than registering a second one.
    registered_as: Option<(String, &'static str)>,
    /// Whether the revoke names the outgoing owner by its user-profile id (as a reader
    /// reported it) or by the IAM ARN behind it.
    revoke_by_profile_id: bool,
}

fn handover_cases() -> Vec<HandoverCase> {
    let account = ::engine::emulator_account_id();
    vec![
        HandoverCase {
            label: "an IAM role takes over, the outgoing owner is revoked by its profile id",
            new_owner: format!("arn:aws:iam::{account}:role/DataZoneHandoverRole"),
            registered_as: None,
            revoke_by_profile_id: true,
        },
        HandoverCase {
            label: "an IAM user takes over, the outgoing owner is revoked by its ARN",
            new_owner: format!("arn:aws:iam::{account}:user/datazone-handover-user"),
            registered_as: None,
            revoke_by_profile_id: false,
        },
        HandoverCase {
            label: "a principal named without an ARN takes over",
            new_owner: "datazone_handover_principal".to_string(),
            registered_as: None,
            revoke_by_profile_id: true,
        },
        HandoverCase {
            label: "a role registered by NAME takes over, granted by its ARN",
            new_owner: format!("arn:aws:iam::{account}:role/DataZoneRegisteredRole"),
            registered_as: Some(("DataZoneRegisteredRole".to_string(), "IAM_ROLE")),
            revoke_by_profile_id: true,
        },
        HandoverCase {
            label: "a user registered by ARN takes over, granted by its NAME",
            new_owner: "datazone-registered-user".to_string(),
            registered_as: Some((
                format!("arn:aws:iam::{account}:user/datazone-registered-user"),
                "IAM_USER",
            )),
            revoke_by_profile_id: false,
        },
        HandoverCase {
            label: "a role registered by ARN takes over, granted by its NAME",
            new_owner: "DataZoneArnRegisteredRole".to_string(),
            registered_as: Some((
                format!("arn:aws:iam::{account}:role/DataZoneArnRegisteredRole"),
                "IAM_ROLE",
            )),
            revoke_by_profile_id: true,
        },
    ]
}

#[tokio::test]
async fn an_owner_handover_is_what_every_reader_of_the_unit_reports() {
    let dz = Emulator::new();
    let domain = dz.available_domain("domain-unit-handover").await;
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");

    for (index, case) in handover_cases().into_iter().enumerate() {
        // Each case hands over its OWN unit, so one case's handover cannot be read as
        // another's. The domain's ROOT unit is handed over by the first case, a child unit
        // by every other.
        let unit = if index == 0 {
            root.clone()
        } else {
            let created = dz
                .call(
                    "POST",
                    &format!("/v2/domains/{domain}/domain-units"),
                    Some(json!({
                        "name": format!("handover unit {index}"),
                        "parentDomainUnitIdentifier": root,
                    })),
                )
                .await;
            assert_eq!(
                created.status, 201,
                "case {:?}: expected 201 creating the unit, got {} {:?}",
                case.label, created.status, created.body
            );
            created.s("id")
        };

        // WHO owns it before the handover: the principal that created it, which the unit's
        // own reader names — read from the service, never assumed.
        let before = get_unit(&dz, &domain, &unit).await;
        assert_eq!(
            before.status, 200,
            "case {:?}: expected 200 reading the unit, got {} {:?}",
            case.label, before.status, before.body
        );
        let outgoing = before.s("createdBy");
        assert_eq!(
            owner_user_ids(&before.body),
            vec![outgoing.clone()],
            "case {:?}: the unit starts owned by the principal that created it, got {:?}",
            case.label,
            before.body
        );

        // Where the case registers the principal beforehand, that is the profile the
        // domain holds for it — and the grant below must resolve to THAT user, whichever
        // way it spells the principal, rather than registering a second one.
        let registered = match &case.registered_as {
            Some((identifier, user_type)) => {
                let answer = dz
                    .call(
                        "POST",
                        &format!("/v2/domains/{domain}/user-profiles"),
                        Some(json!({ "userIdentifier": identifier, "userType": user_type })),
                    )
                    .await;
                assert_eq!(
                    answer.status, 201,
                    "case {:?}: expected 201 registering {identifier:?}, got {} {:?}",
                    case.label, answer.status, answer.body
                );
                Some(answer.s("id"))
            }
            None => None,
        };

        let added = add_user_owner(&dz, &domain, &unit, &case.new_owner).await;
        assert_eq!(
            added.status, 201,
            "case {:?}: expected 201 granting ownership to {:?}, got {} {:?}",
            case.label, case.new_owner, added.status, added.body
        );
        // The grant makes the principal a user of the domain, so the id every reader
        // reports it by is the one its profile carries.
        let incoming = profile_id(&dz, &domain, &case.new_owner).await;
        assert_ne!(
            incoming, outgoing,
            "case {:?}: the incoming owner is a different user from the outgoing one",
            case.label
        );
        if let Some(registered) = registered {
            assert_eq!(
                incoming, registered,
                "case {:?}: one principal is one DataZone user, so the grant must name the \
                 profile the domain already held for it, got {incoming:?}",
                case.label
            );
        }

        let revoked_name = if case.revoke_by_profile_id {
            outgoing.clone()
        } else {
            // The IAM principal behind the outgoing owner: the identity its own profile
            // reports, read back through the service rather than composed here.
            let profile = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{domain}/user-profiles/{outgoing}"),
                    None,
                )
                .await;
            profile
                .body
                .get("details")
                .and_then(|details| details.get("iam"))
                .and_then(|iam| iam.get("arn"))
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        };
        let removed = remove_user_owner(&dz, &domain, &unit, &revoked_name).await;
        assert_eq!(
            removed.status, 204,
            "case {:?}: expected 204 revoking {revoked_name:?}, got {} {:?}",
            case.label, removed.status, removed.body
        );

        // RULE 1: the unit's own reader reports the surviving owner, not the principal the
        // create captured.
        let after = get_unit(&dz, &domain, &unit).await;
        assert_eq!(
            after.status, 200,
            "case {:?}: expected 200 re-reading the unit, got {} {:?}",
            case.label, after.status, after.body
        );
        assert_eq!(
            owner_user_ids(&after.body),
            vec![incoming.clone()],
            "case {:?}: expected the surviving owner {incoming:?}, got {:?}",
            case.label,
            after.body
        );
        assert_eq!(
            after.s("createdBy"),
            outgoing,
            "case {:?}: a handover does not change who created the unit, got {:?}",
            case.label,
            after.body
        );
        // ... and the listing of the same entity's owners agrees with it, so neither
        // reader is reading a second copy of the owner state.
        let listed = list_owners(&dz, &domain, &unit).await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: expected 200 listing the owners, got {} {:?}",
            case.label, listed.status, listed.body
        );
        assert_eq!(
            owner_user_ids(&listed.body),
            owner_user_ids(&after.body),
            "case {:?}: the listing and the unit's reader must report the same owners, got {:?}",
            case.label,
            listed.body
        );
        // A read changes nothing: the second read reports the same owner.
        assert_eq!(
            owner_user_ids(&get_unit(&dz, &domain, &unit).await.body),
            vec![incoming],
            "case {:?}: re-reading the unit must report the same owner",
            case.label
        );
    }
}

/// RULE 1, the half about WHO an owner is: one principal is one DataZone user, and two
/// different principals are two — so a create that states the KIND of principal it names
/// (`userType`) repeats the profile of THAT principal and of no other that answers to the
/// same name (smithy_query operation="CreateUserProfile": `userType` ->
/// `UserType` beside `userIdentifier`).
#[tokio::test]
async fn a_typed_create_repeats_only_the_profile_of_the_principal_it_names() {
    let dz = Emulator::new();
    let domain = dz.available_domain("domain-unit-principals").await;
    let account = ::engine::emulator_account_id();

    /// One `CreateUserProfile` call.
    async fn create(dz: &Emulator, domain: &str, identifier: &str, user_type: &str) -> Answer {
        dz.call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({ "userIdentifier": identifier, "userType": user_type })),
        )
        .await
    }

    // (case, the name both spellings share, whether the second create names the SAME
    // principal as the first and so must report its profile)
    let cases = [
        ("the same role, named by ARN then by name", "SpelledRole", "IAM_ROLE", true),
        ("a role and the USER of that name", "TwinName", "IAM_USER", false),
        (
            "a role and a SESSION-typed create of that name",
            "SessionRole",
            "IAM_ROLE_SESSION",
            true,
        ),
    ];
    for (case, name, second_type, same_principal) in cases {
        let first = create(
            &dz,
            &domain,
            &format!("arn:aws:iam::{account}:role/{name}"),
            "IAM_ROLE",
        )
        .await;
        assert_eq!(
            first.status, 201,
            "case {case:?}: expected 201 registering the role by ARN, got {} {:?}",
            first.status, first.body
        );
        let role_profile = first.s("id");

        let second = create(&dz, &domain, name, second_type).await;
        assert_eq!(
            second.status, 201,
            "case {case:?}: expected 201 registering {name:?} as {second_type}, got {} {:?}",
            second.status, second.body
        );
        if same_principal {
            assert_eq!(
                second.s("id"),
                role_profile,
                "case {case:?}: the same principal is one DataZone user, so the create must \
                 report its profile, got {:?}",
                second.body
            );
        } else {
            assert_ne!(
                second.s("id"),
                role_profile,
                "case {case:?}: two different principals are two DataZone users, got {:?}",
                second.body
            );
        }
    }
}

/// What one mutation of a domain unit is: the request that makes it, and the member of the
/// unit it changes.
#[derive(Debug)]
struct MutationCase {
    label: &'static str,
    /// The `UpdateDomainUnit` body, or `None` for the ownership grant below.
    update: Option<Value>,
}

#[tokio::test]
async fn a_change_to_a_domain_unit_records_the_principal_that_made_it() {
    let dz = Emulator::new();
    let domain = dz.available_domain("domain-unit-attribution").await;
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");

    // Every member `UpdateDomainUnit` takes, alone and together (smithy_query
    // operation="UpdateDomainUnit": `name` and `description`), plus a grant, which changes
    // the unit's owner list.
    let cases = [
        MutationCase {
            label: "a rename",
            update: Some(json!({ "name": "renamed unit" })),
        },
        MutationCase {
            label: "a redescribe",
            update: Some(json!({ "description": "a new description" })),
        },
        MutationCase {
            label: "a rename and redescribe together",
            update: Some(json!({ "name": "renamed again", "description": "and redescribed" })),
        },
        MutationCase {
            label: "an ownership grant",
            update: None,
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/domain-units"),
                Some(json!({
                    "name": format!("attributed unit {index}"),
                    "parentDomainUnitIdentifier": root,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 creating the unit, got {} {:?}",
            case.label, created.status, created.body
        );
        let unit = created.s("id");

        // RULE 2: nothing has changed the unit yet, so it names no updating principal.
        let fresh = get_unit(&dz, &domain, &unit).await;
        assert_eq!(
            fresh.s("lastUpdatedBy"),
            "<absent>",
            "case {:?}: a unit nothing has changed names no updating principal, got {:?}",
            case.label,
            fresh.body
        );
        // The principal every call of this emulator speaks for, as the unit's own create
        // recorded it — read from the service, never assumed.
        let caller = fresh.s("createdBy");

        match &case.update {
            Some(body) => {
                let answer = dz
                    .call(
                        "PUT",
                        &format!("/v2/domains/{domain}/domain-units/{unit}"),
                        Some(body.clone()),
                    )
                    .await;
                assert_eq!(
                    answer.status, 200,
                    "case {:?}: expected 200 updating the unit, got {} {:?}",
                    case.label, answer.status, answer.body
                );
                // RULE 2: the mutation's OWN response names the principal that made it.
                assert_eq!(
                    answer.s("lastUpdatedBy"),
                    caller,
                    "case {:?}: the update response must name the updating principal, got {:?}",
                    case.label,
                    answer.body
                );
            }
            None => {
                let answer = add_user_owner(
                    &dz,
                    &domain,
                    &unit,
                    &format!(
                        "arn:aws:iam::{}:role/DataZoneAttributionRole",
                        ::engine::emulator_account_id()
                    ),
                )
                .await;
                assert_eq!(
                    answer.status, 201,
                    "case {:?}: expected 201 granting ownership, got {} {:?}",
                    case.label, answer.status, answer.body
                );
            }
        }

        // ... and every later read of the unit names it too.
        let read_back = get_unit(&dz, &domain, &unit).await;
        assert_eq!(
            read_back.s("lastUpdatedBy"),
            caller,
            "case {:?}: a later read must name the principal that changed the unit, got {:?}",
            case.label,
            read_back.body
        );
        assert_eq!(
            read_back.s("createdBy"),
            caller,
            "case {:?}: a change does not move who created the unit, got {:?}",
            case.label,
            read_back.body
        );
    }
}
