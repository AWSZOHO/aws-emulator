// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `AssociateMemberToFleet`.
//!
//! The rules under test:
//!
//! * a fleet member is an IAM Identity Center user or group, so the association is served
//!   only for a principal the identity store the request names actually HOLDS: the identity
//!   is resolved in the service that owns users and groups, and the membership the
//!   association stores is what `ListFleetMembers` then reports for that principal — the
//!   farm and the fleet of its path, the principal, its type, the identity store it came
//!   from and the level the request assigned;
//! * the association is `@idempotent` (`PUT .../fleets/{fleetId}/members/{principalId}`), so
//!   assigning a level to a principal that already holds one re-assigns that one membership
//!   rather than adding a second record for the same principal;
//! * a principal no identity store of this emulator holds — an identity nothing created, an
//!   identity of the other kind, an identity of another store, or a store holding no records
//!   at all — is refused with 404 `ResourceNotFoundException` whose message is the one fixed
//!   sentence for this condition, whose `resourceType` is the principal kind the request
//!   named and whose `resourceId` is the principal it addressed; nothing is stored;
//! * a membership hangs off its fleet and a fleet off its farm, so both levels of the PATH
//!   are resolved before the principal the body names and the 404 names the level that is
//!   missing: a farm or a fleet this emulator does not hold — never created, deleted, or
//!   addressed through another farm — is refused whatever the body carries, and the
//!   membership a fleet holds is reported under that fleet only.
//!
//! The identities every row is stated in terms of are created through the identity store's
//! OWN `CreateUser`/`CreateGroup`, over the same router and the same shared engine
//! (`Emulator::with_identity_store`), so nothing here asserts against a second copy of them
//! kept by this service; those creates are driven by the helpers `farm_members` already
//! states the farm-level rule with. The rows differ along the principal kind, the membership
//! level, the identity store the principal lives in, the letter case of the principal id and
//! the way a principal or a path level fails to resolve — no row is the recorded case
//! restated.

use serde_json::{json, Value};

use service_com_amazonaws_deadline_deadline::ops::types::{
    DEADLINE_PRINCIPAL_TYPE_VALUES, MEMBERSHIP_LEVEL_VALUES,
};

use crate::farm_members::{
    create_group, create_principal, create_user, unheld_principal_id, OTHER_STORE,
    PRINCIPAL_NOT_FOUND_MESSAGE, PRINCIPAL_TYPE_GROUP, PRINCIPAL_TYPE_USER, STORE, UNUSED_STORE,
    UUID_STORE,
};
use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;

/// Collection path of a fleet's members, from
/// `smithy_query(query="operation", operation="ListFleetMembers")`:
/// `GET /2023-10-12/farms/{farmId}/fleets/{fleetId}/members`.
fn members_path(farm_id: &str, fleet_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/members")
}

/// Single-membership path, from
/// `smithy_query(query="operation", operation="AssociateMemberToFleet")`:
/// `PUT /2023-10-12/farms/{farmId}/fleets/{fleetId}/members/{principalId}`.
fn member_path(farm_id: &str, fleet_id: &str, principal_id: &str) -> String {
    format!("{}/{principal_id}", members_path(farm_id, fleet_id))
}

/// Assign `membership_level` on `farm_id`/`fleet_id` to `principal_id` of
/// `identity_store_id`.
async fn associate(
    emulator: &Emulator,
    farm_id: &str,
    fleet_id: &str,
    principal_id: &str,
    principal_type: &str,
    identity_store_id: &str,
    membership_level: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PUT",
            &member_path(farm_id, fleet_id, principal_id),
            Some(json!({
                "principalType": principal_type,
                "identityStoreId": identity_store_id,
                "membershipLevel": membership_level,
            })),
            None,
        )
        .await
}

/// The `members` array `ListFleetMembers` reports for `farm_id`/`fleet_id`.
async fn members_of(emulator: &Emulator, case: &str, farm_id: &str, fleet_id: &str) -> Vec<Value> {
    let (status, body) = emulator.get(&members_path(farm_id, fleet_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListFleetMembers to answer 200, got {status} with {body}"
    );
    body["members"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a members list in {body}"))
        .clone()
}

/// The membership `ListFleetMembers` reports for `principal_id`, or `None` when the fleet
/// holds none for it.
async fn reported_member(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    fleet_id: &str,
    principal_id: &str,
) -> Option<Value> {
    members_of(emulator, case, farm_id, fleet_id)
        .await
        .into_iter()
        .find(|member| string_at(member, "principalId") == principal_id)
}

/// Every modelled member of a `FleetMember`, from
/// `smithy_query(query="shape", shape="FleetMember")`.
fn expected_member(
    farm_id: &str,
    fleet_id: &str,
    principal_id: &str,
    principal_type: &str,
    identity_store_id: &str,
    membership_level: &str,
) -> Value {
    json!({
        "farmId": farm_id,
        "fleetId": fleet_id,
        "principalId": principal_id,
        "principalType": principal_type,
        "identityStoreId": identity_store_id,
        "membershipLevel": membership_level,
    })
}

#[tokio::test]
async fn a_fleet_membership_is_stored_for_a_principal_the_identity_store_holds() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Fleet membership farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Fleet membership fleet").await;

    // The rule: the association stores the membership the request assigned to a principal
    // the identity store holds, and the list reports exactly that. One row per pair of the
    // modelled `DeadlinePrincipalType` and `MembershipLevel` values, each with an identity
    // of its own kind created in the identity store beforehand.
    let mut rows: Vec<(String, String, String, String)> = Vec::new();
    for principal_type in DEADLINE_PRINCIPAL_TYPE_VALUES {
        for membership_level in MEMBERSHIP_LEVEL_VALUES {
            let case = format!("a {principal_type} at {membership_level} on a fleet");
            let principal_id = create_principal(&emulator, &case, STORE, principal_type).await;
            rows.push((
                case,
                principal_id,
                (*principal_type).to_string(),
                (*membership_level).to_string(),
            ));
        }
    }

    for (case, principal_id, principal_type, membership_level) in &rows {
        let (status, answered) = associate(
            &emulator,
            &farm_id,
            &fleet_id,
            principal_id,
            principal_type,
            STORE,
            membership_level,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFleet to answer 200, got {status} with \
             {answered}"
        );

        let reported = reported_member(&emulator, case, &farm_id, &fleet_id, principal_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the fleet reports no member {principal_id}"));
        assert_eq!(
            reported,
            expected_member(
                &farm_id,
                &fleet_id,
                principal_id,
                principal_type,
                STORE,
                membership_level
            ),
            "case {case:?}: expected the stored membership, got {reported}"
        );
    }

    // Every row is one membership of its own: the fleet holds exactly as many as were
    // assigned.
    let held = members_of(&emulator, "every membership", &farm_id, &fleet_id).await;
    assert_eq!(
        held.len(),
        rows.len(),
        "expected one membership per association, got {held:?}"
    );
}

#[tokio::test]
async fn the_identity_store_a_fleet_members_principal_comes_from_is_the_one_stored() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Two-store fleet farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Two-store fleet").await;

    // The rule: the principal is resolved in the store the request names, so an identity of
    // a second store is assigned a membership that reports THAT store, and an id in the
    // other letter case the modelled pattern admits names the same identity — the identity
    // store matches its own ids without regard to case.
    let seeded = create_user(&emulator, "the advertised store", STORE, "mary.jackson").await;
    let other = create_user(&emulator, "a second store", OTHER_STORE, "dorothy.vaughan").await;
    let rows = [
        ("an identity of the advertised store", STORE, seeded.clone()),
        ("an identity of a second store", OTHER_STORE, other.clone()),
        ("the same identity in upper case", STORE, seeded.to_uppercase()),
    ];

    for (case, store, principal_id) in rows {
        let (status, answered) = associate(
            &emulator,
            &farm_id,
            &fleet_id,
            &principal_id,
            PRINCIPAL_TYPE_USER,
            store,
            MEMBERSHIP_LEVEL_VALUES[0],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFleet to answer 200, got {status} with \
             {answered}"
        );

        let reported = reported_member(&emulator, case, &farm_id, &fleet_id, &principal_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the fleet reports no member {principal_id}"));
        assert_eq!(
            reported,
            expected_member(
                &farm_id,
                &fleet_id,
                &principal_id,
                PRINCIPAL_TYPE_USER,
                store,
                MEMBERSHIP_LEVEL_VALUES[0]
            ),
            "case {case:?}: expected the membership to report the store it came from, got \
             {reported}"
        );
    }
}

#[tokio::test]
async fn re_assigning_a_fleet_principal_changes_the_one_membership_it_holds() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Re-assigned fleet farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Re-assigned fleet").await;
    let principal_id = create_user(&emulator, "re-assignment", STORE, "margaret.hamilton").await;
    let other_principal = create_group(&emulator, "bystander", STORE, "fleet-wranglers").await;

    let (status, answered) = associate(
        &emulator,
        &farm_id,
        &fleet_id,
        &other_principal,
        PRINCIPAL_TYPE_GROUP,
        STORE,
        MEMBERSHIP_LEVEL_VALUES[0],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the bystander's association to answer 200, got {status} with {answered}"
    );

    // The rule: the principal is the identity of the membership, so each re-assignment
    // replaces the level that principal holds and adds no second record — walked over every
    // modelled level in turn, including the one it already holds.
    for membership_level in MEMBERSHIP_LEVEL_VALUES
        .iter()
        .chain(MEMBERSHIP_LEVEL_VALUES.iter().take(1))
    {
        let case = format!("re-assigned to {membership_level}");
        let (status, answered) = associate(
            &emulator,
            &farm_id,
            &fleet_id,
            &principal_id,
            PRINCIPAL_TYPE_USER,
            STORE,
            membership_level,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFleet to answer 200, got {status} with \
             {answered}"
        );

        let held = members_of(&emulator, &case, &farm_id, &fleet_id).await;
        assert_eq!(
            held.len(),
            2,
            "case {case:?}: expected the fleet to hold one membership per principal, got {held:?}"
        );
        let reported = held
            .iter()
            .find(|member| string_at(member, "principalId") == principal_id)
            .unwrap_or_else(|| panic!("case {case:?}: the fleet reports no member {principal_id}"));
        assert_eq!(
            reported,
            &expected_member(
                &farm_id,
                &fleet_id,
                &principal_id,
                PRINCIPAL_TYPE_USER,
                STORE,
                membership_level
            ),
            "case {case:?}: expected the re-assigned level, got {reported}"
        );
    }
}

#[tokio::test]
async fn a_principal_no_identity_store_holds_is_refused_on_a_fleet() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Refusing fleet farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Refusing fleet").await;
    let user_id = create_user(&emulator, "a held user", STORE, "jean.bartik").await;
    let group_id = create_group(&emulator, "a held group", STORE, "lighting-leads").await;
    let other_store_user = create_user(&emulator, "another store", OTHER_STORE, "betty").await;

    // The rule: a membership is assigned only to a principal the named identity store holds,
    // so every way of naming one it does not hold earns the same 404 and stores nothing. The
    // rows span the kind of identity, an identity of the WRONG kind, an identity of another
    // store, and two identity store ids — one of each form the modelled pattern accepts —
    // that no record of this emulator answers for.
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "a user id nothing created",
            unheld_principal_id(11),
            PRINCIPAL_TYPE_USER,
            STORE,
        ),
        (
            "a group id nothing created",
            unheld_principal_id(12),
            PRINCIPAL_TYPE_GROUP,
            STORE,
        ),
        (
            "a held group addressed as a user",
            group_id.clone(),
            PRINCIPAL_TYPE_USER,
            STORE,
        ),
        (
            "a held user addressed as a group",
            user_id.clone(),
            PRINCIPAL_TYPE_GROUP,
            STORE,
        ),
        (
            "a user of another identity store",
            other_store_user.clone(),
            PRINCIPAL_TYPE_USER,
            STORE,
        ),
        (
            "a held user named under a store with no records",
            user_id.clone(),
            PRINCIPAL_TYPE_USER,
            UNUSED_STORE,
        ),
        (
            "a held user named under a store id in the other form",
            user_id.clone(),
            PRINCIPAL_TYPE_USER,
            UUID_STORE,
        ),
    ];

    for (case, principal_id, principal_type, store) in rows {
        let (status, body) = associate(
            &emulator,
            &farm_id,
            &fleet_id,
            &principal_id,
            principal_type,
            store,
            MEMBERSHIP_LEVEL_VALUES[0],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected AssociateMemberToFleet to answer 404, got {status} with \
             {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "message"),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                PRINCIPAL_NOT_FOUND_MESSAGE.to_string(),
                principal_type.to_string(),
                principal_id.clone(),
            ),
            "case {case:?}: expected the 404 to name the principal, got {body}"
        );
        assert!(
            reported_member(&emulator, case, &farm_id, &fleet_id, &principal_id)
                .await
                .is_none(),
            "case {case:?}: a refused association stored a membership for {principal_id}"
        );
    }

    // Nothing above was stored, so the fleet still holds no member at all.
    let held = members_of(&emulator, "after the refusals", &farm_id, &fleet_id).await;
    assert!(
        held.is_empty(),
        "expected a refused association to store nothing, got {held:?}"
    );
}

#[tokio::test]
async fn the_fleet_in_the_path_is_resolved_before_the_principal() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Path-checked fleet farm").await;
    let other_farm = emulator.farm("Other fleet farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Path-checked fleet").await;
    let doomed = create_fleet(&emulator, &farm_id, "Doomed membership fleet").await;
    let user_id = create_user(&emulator, "the fleet's own", STORE, "annie.easley").await;

    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/2023-10-12/farms/{farm_id}/fleets/{doomed}"),
            None,
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteFleet: expected 200, got {status} with {body}"
    );
    let deleted_farm = emulator.farm("Doomed fleet-membership farm").await;
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/2023-10-12/farms/{deleted_farm}"),
            None,
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteFarm: expected 200, got {status} with {body}"
    );

    // The rule: a membership hangs off its fleet and a fleet off its farm, so an unheld
    // level of the PATH is a 404 naming that level — whether it was never created, has been
    // deleted or is addressed through a farm that does not hold it, and whether the body
    // names a principal the identity store holds or one it does not.
    let absent_farm = absent_id("farm", "0000000000000000000000000000000f");
    let absent_fleet = absent_id("fleet", "0000000000000000000000000000000f");
    let unheld = unheld_principal_id(21);
    let rows: Vec<(&str, &String, &String, &str, &String, &String)> = vec![
        (
            "a farm never created, held principal",
            &absent_farm,
            &fleet_id,
            "farm",
            &absent_farm,
            &user_id,
        ),
        (
            "a farm never created, unheld principal",
            &absent_farm,
            &fleet_id,
            "farm",
            &absent_farm,
            &unheld,
        ),
        (
            "a deleted farm, held principal",
            &deleted_farm,
            &fleet_id,
            "farm",
            &deleted_farm,
            &user_id,
        ),
        (
            "a fleet never created",
            &farm_id,
            &absent_fleet,
            "fleet",
            &absent_fleet,
            &user_id,
        ),
        (
            "a fleet never created, unheld principal",
            &farm_id,
            &absent_fleet,
            "fleet",
            &absent_fleet,
            &unheld,
        ),
        (
            "a deleted fleet",
            &farm_id,
            &doomed,
            "fleet",
            &doomed,
            &user_id,
        ),
        (
            "a fleet of another farm",
            &other_farm,
            &fleet_id,
            "fleet",
            &fleet_id,
            &user_id,
        ),
    ];

    for (case, farm, fleet, resource_type, resource_id, principal_id) in rows {
        let (status, body) = associate(
            &emulator,
            farm,
            fleet,
            principal_id,
            PRINCIPAL_TYPE_USER,
            STORE,
            MEMBERSHIP_LEVEL_VALUES[0],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected AssociateMemberToFleet to answer 404, got {status} with \
             {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                resource_type.to_string(),
                resource_id.to_string(),
            ),
            "case {case:?}: expected the 404 to name the missing level of the path, got {body}"
        );
    }

    // The fleet that IS held under its own farm took none of those memberships.
    let held = members_of(&emulator, "after the path refusals", &farm_id, &fleet_id).await;
    assert!(
        held.is_empty(),
        "expected a refused association to store nothing, got {held:?}"
    );
}

#[tokio::test]
async fn a_fleet_membership_is_held_by_the_fleet_in_its_path_only() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Scoped fleet membership farm").await;
    let other_farm = emulator.farm("Scoped other fleet farm").await;
    let left = create_fleet(&emulator, &farm_id, "Left fleet").await;
    let right = create_fleet(&emulator, &farm_id, "Right fleet").await;
    let elsewhere = create_fleet(&emulator, &other_farm, "Elsewhere fleet").await;
    let principal_id = create_group(&emulator, "a shared group", STORE, "shared-group").await;

    // The rule: a membership hangs off the fleet in its path, so the same principal assigned
    // on several fleets holds one membership on each and none on a fleet it was not assigned
    // on. The rows span two fleets of one farm and a fleet of another farm.
    let rows: Vec<(&str, &String, &String, &str)> = vec![
        (
            "the first fleet of the farm",
            &farm_id,
            &left,
            MEMBERSHIP_LEVEL_VALUES[0],
        ),
        (
            "a fleet of another farm",
            &other_farm,
            &elsewhere,
            MEMBERSHIP_LEVEL_VALUES[1],
        ),
    ];
    for (case, farm, fleet, membership_level) in &rows {
        let (status, answered) = associate(
            &emulator,
            farm,
            fleet,
            &principal_id,
            PRINCIPAL_TYPE_GROUP,
            STORE,
            membership_level,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFleet to answer 200, got {status} with \
             {answered}"
        );
    }

    for (case, farm, fleet, membership_level) in &rows {
        let reported = reported_member(&emulator, case, farm, fleet, &principal_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the fleet reports no member {principal_id}"));
        assert_eq!(
            reported,
            expected_member(
                farm,
                fleet,
                &principal_id,
                PRINCIPAL_TYPE_GROUP,
                STORE,
                membership_level
            ),
            "case {case:?}: expected the membership of this fleet alone, got {reported}"
        );
    }

    // The fleet nothing was assigned on holds nothing.
    let held = members_of(&emulator, "a fleet never assigned on", &farm_id, &right).await;
    assert!(
        held.is_empty(),
        "expected the fleet nothing was assigned on to hold no member, got {held:?}"
    );
}
