// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for handing the ownership of a domain's ROOT domain unit from one
//! principal to another (`UpdateRootDomainUnitOwner`, PATCH
//! `/v2/domains/{domainIdentifier}/root-domain-unit-owner` -> 204, smithy_query
//! operation="UpdateRootDomainUnitOwner").
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and asserts on the response bodies alone, so a handover that answered
//! success without writing the owner state every reader reads fails here.
//!
//! The rules under test, each over a TABLE of inputs rather than one request:
//!
//! 1. The handover moves the root unit's ownership from the principal named as its current
//!    owner to the one named as its new owner: each principal is resolved to the DataZone
//!    user profile behind it — whichever spelling of `UserIdentifier` the request used, and
//!    registering a profile for a principal the domain holds none for — and the incoming
//!    owner takes the outgoing one's PLACE in the unit's owner list, so `GetDomainUnit` and
//!    `ListEntityOwners` both report it from then on and no longer the principal that lost
//!    it, while every other owner of the unit stays where it was.
//! 2. A handover names the ownership it hands over, so one whose current owner does not own
//!    the unit — a principal that never did, or one an earlier handover already moved it
//!    away from — is refused as bad input (400 `ValidationException`) and changes nothing,
//!    while a handover naming one principal at both ends leaves the owner it was asked to
//!    keep in place.
//! 3. The call is a WRITE in a domain, so it is decided by authorization on that domain
//!    first and refused while the domain is not available.

use crate::harness::{park_domain_unavailable, Answer, Emulator};
use serde_json::{json, Value};

/// The one member `DataZoneEntityType` declares (smithy_query shape="DataZoneEntityType").
const DOMAIN_UNIT: &str = "DOMAIN_UNIT";

/// `UpdateRootDomainUnitOwner` for one domain.
async fn hand_over(dz: &Emulator, domain: &str, current: &str, new: &str) -> Answer {
    dz.call(
        "PATCH",
        &format!("/v2/domains/{domain}/root-domain-unit-owner"),
        Some(json!({ "currentOwner": current, "newOwner": new })),
    )
    .await
}

/// `GetDomainUnit`.
async fn get_unit(dz: &Emulator, domain: &str, unit: &str) -> Answer {
    dz.call("GET", &format!("/v2/domains/{domain}/domain-units/{unit}"), None)
        .await
}

/// The `userId` of every `user` owner `GetDomainUnit` reports for the unit, in order.
async fn unit_owners(dz: &Emulator, domain: &str, unit: &str) -> Vec<String> {
    owner_user_ids(&get_unit(dz, domain, unit).await.body)
}

/// The `userId` of every `user` owner `ListEntityOwners` reports for the unit, in order.
async fn listed_owners(dz: &Emulator, domain: &str, unit: &str) -> Vec<String> {
    let answer = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/entities/{DOMAIN_UNIT}/{unit}/owners"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "listing the owners: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    owner_user_ids(&answer.body)
}

/// The `userId` of every `user` owner in an `owners` list, in the order reported. Reads both
/// unions a reader renders an owner with: `DomainUnitOwnerProperties` (GetDomainUnit) and
/// `OwnerPropertiesOutput` (ListEntityOwners) spell a user owner the same way.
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

/// `GetUserProfile` for the identity `identifier` names, whichever spelling it uses.
async fn user_profile(dz: &Emulator, domain: &str, identifier: &str) -> Answer {
    let encoded = identifier.replace('/', "%2F").replace(':', "%3A");
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/user-profiles/{encoded}"),
        None,
    )
    .await
}

/// The id of the DataZone user profile this domain holds for `identifier`, read through
/// `GetUserProfile` — the handle every owner reader reports an owner by.
async fn profile_id(dz: &Emulator, domain: &str, identifier: &str) -> String {
    let answer = user_profile(dz, domain, identifier).await;
    assert_eq!(
        answer.status, 200,
        "GetUserProfile for {identifier:?}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    answer.s("id")
}

/// The IAM principal behind the profile `identifier` names, as the profile itself reports
/// it (`details.iam.arn`) — read back through the service rather than composed here.
async fn principal_arn(dz: &Emulator, domain: &str, identifier: &str) -> String {
    let answer = user_profile(dz, domain, identifier).await;
    answer
        .body
        .get("details")
        .and_then(|details| details.get("iam"))
        .and_then(|iam| iam.get("arn"))
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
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

/// `CreateUserProfile` for one identity, stating the KIND of principal it names.
async fn register_profile(
    dz: &Emulator,
    domain: &str,
    identifier: &str,
    user_type: &str,
) -> String {
    let answer = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({ "userIdentifier": identifier, "userType": user_type })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "registering {identifier:?}: expected 201, got {} {:?}",
        answer.status, answer.body
    );
    answer.s("id")
}

/// How a case spells the principal that currently owns the root unit — the two forms
/// `UserIdentifier` admits for a principal this domain holds a profile for (smithy_query
/// shape="UserIdentifier"): the profile's own id and the IAM ARN behind it.
#[derive(Debug)]
enum Spelling {
    ProfileId,
    PrincipalArn,
}

/// One handover: how the outgoing owner is spelled, the identifier the incoming owner is
/// named by, and the identity (if any) the domain is made to hold a profile for first.
#[derive(Debug)]
struct HandoverCase {
    label: &'static str,
    current: Spelling,
    new_owner: String,
    /// The `userIdentifier` and `userType` a `CreateUserProfile` registers the SAME principal
    /// with before the handover, when the case registers it beforehand. A different spelling
    /// of one principal is the same DataZone user, so the handover must resolve to the
    /// profile this created rather than registering a second one.
    registered_as: Option<(String, &'static str)>,
}

fn handover_cases() -> Vec<HandoverCase> {
    let account = ::engine::emulator_account_id();
    vec![
        HandoverCase {
            label: "to an IAM role the domain holds no profile for, from the owner by its \
                    profile id",
            current: Spelling::ProfileId,
            new_owner: format!("arn:aws:iam::{account}:role/DataZoneRootHandoverRole"),
            registered_as: None,
        },
        HandoverCase {
            label: "to a principal named without an ARN, from the owner by its IAM ARN",
            current: Spelling::PrincipalArn,
            new_owner: "datazone_root_handover_principal".to_string(),
            registered_as: None,
        },
        HandoverCase {
            label: "to an IAM user registered by ARN and named by its NAME",
            current: Spelling::ProfileId,
            new_owner: "datazone-root-handover-user".to_string(),
            registered_as: Some((
                format!("arn:aws:iam::{account}:user/datazone-root-handover-user"),
                "IAM_USER",
            )),
        },
        HandoverCase {
            label: "to an IAM role registered by NAME and named by its ARN",
            current: Spelling::PrincipalArn,
            new_owner: format!("arn:aws:iam::{account}:role/DataZoneRootRegisteredRole"),
            registered_as: Some(("DataZoneRootRegisteredRole".to_string(), "IAM_ROLE")),
        },
    ]
}

/// RULE 1: each handover installs the principal it names as the root unit's owner, and both
/// readers of that unit report it.
#[tokio::test]
async fn a_root_owner_handover_is_what_every_reader_of_the_unit_reports() {
    let dz = Emulator::new();
    let domain = dz.available_domain("root-owner-handover").await;
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");

    // WHO owns the root unit before any handover: the principal that created the domain,
    // which the unit's own reader names — read from the service, never assumed.
    let created = get_unit(&dz, &domain, &root).await;
    let caller = created.s("createdBy");
    assert_eq!(
        owner_user_ids(&created.body),
        vec![caller.clone()],
        "the root unit starts owned by the principal that created the domain, got {:?}",
        created.body
    );

    // Each case hands the unit on from the owner the previous case installed, so a handover
    // is read against the state the last one left.
    let mut outgoing = caller.clone();
    for case in handover_cases() {
        let registered = match &case.registered_as {
            Some((identifier, user_type)) => {
                Some(register_profile(&dz, &domain, identifier, user_type).await)
            }
            None => None,
        };
        let current = match case.current {
            Spelling::ProfileId => outgoing.clone(),
            Spelling::PrincipalArn => principal_arn(&dz, &domain, &outgoing).await,
        };

        let answer = hand_over(&dz, &domain, &current, &case.new_owner).await;
        assert_eq!(
            answer.status, 204,
            "case {:?}: expected 204 handing ownership to {:?}, got {} {:?}",
            case.label, case.new_owner, answer.status, answer.body
        );

        // The handover makes the incoming principal a user of the domain, so the id every
        // reader reports it by is the one its profile carries.
        let incoming = profile_id(&dz, &domain, &case.new_owner).await;
        assert_ne!(
            incoming, outgoing,
            "case {:?}: the incoming owner is a different user from the outgoing one",
            case.label
        );
        if let Some(registered) = registered {
            assert_eq!(
                incoming, registered,
                "case {:?}: one principal is one DataZone user, so the handover must name the \
                 profile the domain already held for it, got {incoming:?}",
                case.label
            );
        }

        assert_eq!(
            unit_owners(&dz, &domain, &root).await,
            vec![incoming.clone()],
            "case {:?}: expected the unit's reader to report the new owner {incoming:?}",
            case.label
        );
        // ... and the listing of the same entity's owners agrees with it, so neither reader
        // is reading a second copy of the owner state.
        assert_eq!(
            listed_owners(&dz, &domain, &root).await,
            vec![incoming.clone()],
            "case {:?}: expected the owners listing to report the new owner {incoming:?}",
            case.label
        );
        // The handover CHANGED the unit, so it stamps the calling principal onto the unit's
        // update bookkeeping, and leaves who created it alone.
        let read_back = get_unit(&dz, &domain, &root).await;
        assert_eq!(
            read_back.s("lastUpdatedBy"),
            caller,
            "case {:?}: the handover must name the principal that made it, got {:?}",
            case.label,
            read_back.body
        );
        assert_eq!(
            read_back.s("createdBy"),
            caller,
            "case {:?}: a handover does not change who created the unit, got {:?}",
            case.label,
            read_back.body
        );
        outgoing = incoming;
    }
}

/// RULE 1, the half about the unit's OTHER owners: the incoming owner takes the outgoing
/// one's place, so an owner the handover does not name keeps its own position — and a
/// handover to a principal that already owns the unit leaves it owning the unit once.
#[tokio::test]
async fn a_root_owner_handover_leaves_the_unit_s_other_owners_in_place() {
    let dz = Emulator::new();
    let domain = dz.available_domain("root-owner-handover-others").await;
    let account = ::engine::emulator_account_id();
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");
    let caller = get_unit(&dz, &domain, &root).await.s("createdBy");

    let kept = format!("arn:aws:iam::{account}:role/DataZoneRootKeptOwner");
    let added = add_user_owner(&dz, &domain, &root, &kept).await;
    assert_eq!(
        added.status, 201,
        "expected 201 granting the second owner, got {} {:?}",
        added.status, added.body
    );
    let kept_id = profile_id(&dz, &domain, &kept).await;
    assert_eq!(
        listed_owners(&dz, &domain, &root).await,
        vec![caller.clone(), kept_id.clone()],
        "the unit must hold both owners in the order they were recorded"
    );

    let taking_over = format!("arn:aws:iam::{account}:role/DataZoneRootTakingOver");
    let answer = hand_over(&dz, &domain, &caller, &taking_over).await;
    assert_eq!(
        answer.status, 204,
        "expected 204 handing ownership over, got {} {:?}",
        answer.status, answer.body
    );
    let taken_id = profile_id(&dz, &domain, &taking_over).await;
    assert_eq!(
        listed_owners(&dz, &domain, &root).await,
        vec![taken_id.clone(), kept_id.clone()],
        "the incoming owner takes the outgoing one's place and the other owner stays"
    );
    assert_eq!(
        unit_owners(&dz, &domain, &root).await,
        vec![taken_id.clone(), kept_id.clone()],
        "the unit's own reader must report the same owners as the listing"
    );

    // Handing the unit over to a principal that ALREADY owns it leaves that principal owning
    // it exactly once: the end state is the one the request asks for.
    let answer = hand_over(&dz, &domain, &taken_id, &kept).await;
    assert_eq!(
        answer.status, 204,
        "expected 204 handing over to an owner the unit already has, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        listed_owners(&dz, &domain, &root).await,
        vec![kept_id.clone()],
        "the principal that already owned the unit must own it once, and alone"
    );
}

/// The `ValidationException` message a handover naming a principal that does not own the root
/// unit is refused with — fixed text, the recorded wording.
const OWNER_DOES_NOT_EXIST: &str = "Owner does not exist";

/// RULE 2: a handover whose current owner does not own the unit is refused and changes
/// nothing, and one naming the same principal at both ends keeps that owner.
#[tokio::test]
async fn a_handover_naming_no_current_owner_is_refused_and_changes_nothing() {
    let dz = Emulator::new();
    let domain = dz.available_domain("root-owner-handover-refusals").await;
    let account = ::engine::emulator_account_id();
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");
    let caller = get_unit(&dz, &domain, &root).await.s("createdBy");

    // One handover that DID happen, so the principal it moved ownership away from is a
    // principal the unit no longer has as an owner.
    let owner_arn = format!("arn:aws:iam::{account}:role/DataZoneRootRefusalOwner");
    let applied = hand_over(&dz, &domain, &caller, &owner_arn).await;
    assert_eq!(
        applied.status, 204,
        "expected 204 applying the handover, got {} {:?}",
        applied.status, applied.body
    );
    let owner_id = profile_id(&dz, &domain, &owner_arn).await;

    // A profile the domain holds for a principal that owns nothing, so a refusal cannot be
    // read as "the domain knows no such user".
    let bystander = register_profile(
        &dz,
        &domain,
        &format!("arn:aws:iam::{account}:role/DataZoneRootBystander"),
        "IAM_ROLE",
    )
    .await;

    // (case, the `currentOwner` the handover names) — the ways a principal can fail to own
    // the unit: one an earlier handover moved ownership away from, spelled either way; a
    // principal the domain holds a profile for that never owned it; and one the domain holds
    // no profile for at all.
    let refused = [
        ("the principal the applied handover moved ownership away from", caller.clone()),
        (
            "that same principal by its IAM ARN",
            principal_arn(&dz, &domain, &caller).await,
        ),
        ("a user of the domain that never owned the unit", bystander),
        (
            "a principal the domain holds no profile for",
            format!("arn:aws:iam::{account}:role/DataZoneRootStranger"),
        ),
    ];
    for (case, current) in refused {
        let answer = hand_over(
            &dz,
            &domain,
            &current,
            &format!("arn:aws:iam::{account}:role/DataZoneRootUsurper"),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str(), answer.s("message").as_str()),
            (400, "ValidationException", OWNER_DOES_NOT_EXIST),
            "case {case:?}: expected the handover refused as bad input, got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            listed_owners(&dz, &domain, &root).await,
            vec![owner_id.clone()],
            "case {case:?}: a refused handover must leave the owner it did not move"
        );
    }

    // A handover naming ONE principal at both ends — here by its profile id and by its ARN —
    // asks for the state already in place, so it keeps the owner rather than dropping it.
    let same = hand_over(
        &dz,
        &domain,
        &owner_id,
        &principal_arn(&dz, &domain, &owner_id).await,
    )
    .await;
    assert_eq!(
        same.status, 204,
        "expected 204 handing the unit over to its own owner, got {} {:?}",
        same.status, same.body
    );
    assert_eq!(
        listed_owners(&dz, &domain, &root).await,
        vec![owner_id.clone()],
        "a handover naming one principal at both ends keeps that owner"
    );
}

/// RULE 3: the call is a write in a domain — denied on a domain this store serves no record
/// of, refused while the domain is not available, and refused for a `newOwner` that names no
/// principal at all.
#[tokio::test]
async fn a_root_owner_handover_is_decided_by_the_domain_it_is_scoped_to() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("root-owner-handover-scope").await;
    let root = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");
    let caller = get_unit(&dz, &domain, &root).await.s("createdBy");
    let account = ::engine::emulator_account_id();
    let new_owner = format!("arn:aws:iam::{account}:role/DataZoneRootScopeOwner");

    // A domain identifier satisfying `DomainId`'s pattern that names no stored domain: a
    // permission is held ON a domain, so the caller holds none here.
    let denied = hand_over(&dz, "dzd_norootownerdomain", &caller, &new_owner).await;
    assert_eq!(
        (denied.status, denied.error_code.as_str(), denied.s("message").as_str()),
        (
            403,
            "AccessDeniedException",
            "User is not permitted to perform operation: UpdateRootDomainUnitOwner"
        ),
        "a handover scoped to an unserved domain must be denied, got {} {:?}",
        denied.status,
        denied.body
    );

    // A `newOwner` with no principal in it names no value for the member the operation
    // requires one for.
    let blank = hand_over(&dz, &domain, &caller, "   ").await;
    assert_eq!(
        (blank.status, blank.error_code.as_str()),
        (400, "ValidationException"),
        "a handover naming no new owner must be refused as bad input, got {} {:?}",
        blank.status,
        blank.body
    );
    assert!(
        blank.s("message").contains("newOwner"),
        "the refusal must name the member to fix, got {:?}",
        blank.body
    );
    assert_eq!(
        listed_owners(&dz, &domain, &root).await,
        vec![caller.clone()],
        "neither refusal may move the unit's owner"
    );

    // A domain that is not available takes no write to its hierarchy.
    park_domain_unavailable(&engine, &domain);
    let parked = hand_over(&dz, &domain, &caller, &new_owner).await;
    assert_eq!(
        (parked.status, parked.error_code.as_str()),
        (409, "ConflictException"),
        "a handover in a domain that is not available must conflict, got {} {:?}",
        parked.status,
        parked.body
    );
    assert_eq!(
        listed_owners(&dz, &domain, &root).await,
        vec![caller],
        "a refused handover must leave the unit's owner where it was"
    );
}
