// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `AssociateMemberToFarm`.
//!
//! The rules under test:
//!
//! * a farm member is an IAM Identity Center user or group, so the association is served
//!   only for a principal the identity store the request names actually HOLDS: the identity
//!   is resolved in the service that owns users and groups, and the membership the
//!   association stores is what `ListFarmMembers` then reports for that principal — the
//!   farm of its path, the principal, its type, the identity store it came from and the
//!   level the request assigned;
//! * the association is `@idempotent` (`PUT .../members/{principalId}`), so assigning a
//!   level to a principal that already holds one re-assigns that one membership rather than
//!   adding a second record for the same principal;
//! * a principal no identity store of this emulator holds — an identity nothing created, an
//!   identity of the other kind, an identity of another store, or a store holding no
//!   records at all — is refused with 404 `ResourceNotFoundException` whose message is the
//!   one fixed sentence for this condition, whose `resourceType` is the principal kind the
//!   request named and whose `resourceId` is the principal it addressed; nothing is stored;
//! * a membership hangs off its farm, so the farm the PATH names is resolved before the
//!   principal the body names: a farm this emulator does not hold — never created, or
//!   deleted — is a 404 naming the farm whatever principal the body carries.
//!
//! The identities every row is stated in terms of are created through the identity store's
//! OWN `CreateUser`/`CreateGroup`, over the same router and the same shared engine
//! (`Emulator::with_identity_store`), so nothing here asserts against a second copy of them
//! kept by this service. The rows differ along the principal kind, the membership level,
//! the identity store the principal lives in, the letter case of the principal id and the
//! way a principal fails to resolve — no row is the recorded case restated.

use serde_json::{json, Value};

use service_com_amazonaws_deadline_deadline::ops::types::{
    DEADLINE_PRINCIPAL_TYPE_VALUES, MEMBERSHIP_LEVEL_VALUES,
};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator, DEFAULT_ACCESS_KEY_ID};

/// The two values of the modelled `DeadlinePrincipalType`, from
/// `smithy_query(query="shape", shape="DeadlinePrincipalType")`: `GROUP`, `USER`.
pub(crate) const PRINCIPAL_TYPE_USER: &str = "USER";
pub(crate) const PRINCIPAL_TYPE_GROUP: &str = "GROUP";

/// The sentence AWS Deadline Cloud refuses a membership whose principal it cannot resolve
/// with, as the response recorded from the service shows it: wholly fixed text, naming
/// neither the principal nor the store, because the service does not say which of the two it
/// failed on.
pub(crate) const PRINCIPAL_NOT_FOUND_MESSAGE: &str = "Principal ID or Identity Store ID not found.";

/// The identity store this emulator advertises, named by the service that owns it rather
/// than transcribed here.
pub(crate) const STORE: &str = ::service_com_amazonaws_identitystore_awsidentitystore::state::SEED_IDENTITY_STORE_ID;

/// A SECOND identity store, in the `^d-[0-9a-f]{10}$` form both this service's
/// `IdentityStoreId` and the identity store's own admit: the identity store registers a
/// record for it on the first create addressed to it.
pub(crate) const OTHER_STORE: &str = "d-0123456789";

/// An identity store id in the same form that nothing is ever created in, so this emulator
/// holds no record of it.
pub(crate) const UNUSED_STORE: &str = "d-00000000ff";

/// An identity store id in the OTHER form this service's `IdentityStoreId` admits
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`, from
/// `smithy_query(query="operation", operation="AssociateMemberToFarm")`), naming no store
/// this emulator holds a record of.
pub(crate) const UUID_STORE: &str = "12345678-1234-1234-1234-123456789012";

/// Collection path of a farm's members, from
/// `smithy_query(query="operation", operation="ListFarmMembers")`:
/// `GET /2023-10-12/farms/{farmId}/members`.
fn members_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/members")
}

/// Single-membership path, from
/// `smithy_query(query="operation", operation="AssociateMemberToFarm")`:
/// `PUT /2023-10-12/farms/{farmId}/members/{principalId}`.
fn member_path(farm_id: &str, principal_id: &str) -> String {
    format!("{}/{principal_id}", members_path(farm_id))
}

/// A well-formed `IdentityCenterPrincipalId` (`^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-…$`) that
/// names no identity the identity store ever minted, distinct per `n`.
pub(crate) fn unheld_principal_id(n: u32) -> String {
    format!("{n:08x}-dead-4bee-8fad-{n:012x}")
}

/// One `awsJson1_1` call to the identity store mounted beside this service, over the same
/// router: `POST /` with `X-Amz-Target: AWSIdentityStore.<Operation>`.
async fn identity_store_call(emulator: &Emulator, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSIdentityStore.{operation}"))
        .header("host", "identitystore.us-east-1.amazonaws.com")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={DEFAULT_ACCESS_KEY_ID}/20231012/us-east-1/identitystore/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    emulator.send(request).await
}

/// An Identity Center USER of `store`, through the identity store's own `CreateUser`.
pub(crate) async fn create_user(
    emulator: &Emulator,
    case: &str,
    store: &str,
    user_name: &str,
) -> String {
    let (status, body) = identity_store_call(
        emulator,
        "CreateUser",
        json!({"IdentityStoreId": store, "UserName": user_name, "DisplayName": user_name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateUser to answer 200, got {status} with {body}"
    );
    string_at(&body, "UserId")
}

/// An Identity Center GROUP of `store`, through the identity store's own `CreateGroup`.
pub(crate) async fn create_group(
    emulator: &Emulator,
    case: &str,
    store: &str,
    display_name: &str,
) -> String {
    let (status, body) = identity_store_call(
        emulator,
        "CreateGroup",
        json!({"IdentityStoreId": store, "DisplayName": display_name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateGroup to answer 200, got {status} with {body}"
    );
    string_at(&body, "GroupId")
}

/// An identity of `principal_type` in `store`, named after `case`, through the identity
/// store's own create for that kind.
pub(crate) async fn create_principal(
    emulator: &Emulator,
    case: &str,
    store: &str,
    principal_type: &str,
) -> String {
    let name = format!("deadline-{}", case.replace(' ', "-"));
    if principal_type == PRINCIPAL_TYPE_GROUP {
        create_group(emulator, case, store, &name).await
    } else {
        create_user(emulator, case, store, &name).await
    }
}

/// Assign `membership_level` on `farm_id` to `principal_id` of `identity_store_id`.
async fn associate(
    emulator: &Emulator,
    farm_id: &str,
    principal_id: &str,
    principal_type: &str,
    identity_store_id: &str,
    membership_level: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PUT",
            &member_path(farm_id, principal_id),
            Some(json!({
                "principalType": principal_type,
                "identityStoreId": identity_store_id,
                "membershipLevel": membership_level,
            })),
            None,
        )
        .await
}

/// The `members` array `ListFarmMembers` reports for `farm_id`.
async fn members_of(emulator: &Emulator, case: &str, farm_id: &str) -> Vec<Value> {
    let (status, body) = emulator.get(&members_path(farm_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListFarmMembers to answer 200, got {status} with {body}"
    );
    body["members"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a members list in {body}"))
        .clone()
}

/// The membership `ListFarmMembers` reports for `principal_id`, or `None` when the farm
/// holds none for it.
async fn reported_member(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    principal_id: &str,
) -> Option<Value> {
    members_of(emulator, case, farm_id)
        .await
        .into_iter()
        .find(|member| string_at(member, "principalId") == principal_id)
}

/// Every modelled member of a `FarmMember`, from
/// `smithy_query(query="shape", shape="FarmMember")`.
fn expected_member(
    farm_id: &str,
    principal_id: &str,
    principal_type: &str,
    identity_store_id: &str,
    membership_level: &str,
) -> Value {
    json!({
        "farmId": farm_id,
        "principalId": principal_id,
        "principalType": principal_type,
        "identityStoreId": identity_store_id,
        "membershipLevel": membership_level,
    })
}

#[tokio::test]
async fn a_membership_is_stored_for_a_principal_the_identity_store_holds() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Membership farm").await;

    // The rule: the association stores the membership the request assigned to a principal
    // the identity store holds, and the list reports exactly that. One row per pair of the
    // modelled `DeadlinePrincipalType` and `MembershipLevel` values, each with an identity
    // of its own kind created in the identity store beforehand.
    let mut rows: Vec<(String, String, String, String)> = Vec::new();
    for principal_type in DEADLINE_PRINCIPAL_TYPE_VALUES {
        for membership_level in MEMBERSHIP_LEVEL_VALUES {
            let case = format!("a {principal_type} at {membership_level}");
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
            principal_id,
            principal_type,
            STORE,
            membership_level,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFarm to answer 200, got {status} with \
             {answered}"
        );

        let reported = reported_member(&emulator, case, &farm_id, principal_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the farm reports no member {principal_id}"));
        assert_eq!(
            reported,
            expected_member(
                &farm_id,
                principal_id,
                principal_type,
                STORE,
                membership_level
            ),
            "case {case:?}: expected the stored membership, got {reported}"
        );
    }

    // Every row is one membership of its own: the farm holds exactly as many as were
    // assigned.
    let held = members_of(&emulator, "every membership", &farm_id).await;
    assert_eq!(
        held.len(),
        rows.len(),
        "expected one membership per association, got {held:?}"
    );
}

#[tokio::test]
async fn the_identity_store_the_principal_comes_from_is_the_one_stored() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Two-store farm").await;

    // The rule: the principal is resolved in the store the request names, so an identity of
    // a second store is assigned a membership that reports THAT store, and an id in the
    // other letter case the modelled pattern admits names the same identity — the identity
    // store matches its own ids without regard to case.
    let seeded = create_user(&emulator, "the advertised store", STORE, "ada.lovelace").await;
    let other = create_user(&emulator, "a second store", OTHER_STORE, "grace.hopper").await;
    let rows = [
        ("an identity of the advertised store", STORE, seeded.clone()),
        ("an identity of a second store", OTHER_STORE, other.clone()),
        ("the same identity in upper case", STORE, seeded.to_uppercase()),
    ];

    for (case, store, principal_id) in rows {
        let (status, answered) = associate(
            &emulator,
            &farm_id,
            &principal_id,
            PRINCIPAL_TYPE_USER,
            store,
            MEMBERSHIP_LEVEL_VALUES[0],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFarm to answer 200, got {status} with \
             {answered}"
        );

        let reported = reported_member(&emulator, case, &farm_id, &principal_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the farm reports no member {principal_id}"));
        assert_eq!(
            reported,
            expected_member(
                &farm_id,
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
async fn re_assigning_a_principal_changes_the_one_membership_it_holds() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Re-assigned farm").await;
    let principal_id = create_user(&emulator, "re-assignment", STORE, "linus.torvalds").await;
    let other_principal = create_group(&emulator, "bystander", STORE, "render-wranglers").await;

    let (status, answered) = associate(
        &emulator,
        &farm_id,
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
            &principal_id,
            PRINCIPAL_TYPE_USER,
            STORE,
            membership_level,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateMemberToFarm to answer 200, got {status} with \
             {answered}"
        );

        let held = members_of(&emulator, &case, &farm_id).await;
        assert_eq!(
            held.len(),
            2,
            "case {case:?}: expected the farm to hold one membership per principal, got {held:?}"
        );
        let reported = held
            .iter()
            .find(|member| string_at(member, "principalId") == principal_id)
            .unwrap_or_else(|| panic!("case {case:?}: the farm reports no member {principal_id}"));
        assert_eq!(
            reported,
            &expected_member(
                &farm_id,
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
async fn a_principal_no_identity_store_holds_is_refused() {
    let emulator = Emulator::with_identity_store();
    let farm_id = emulator.farm("Refusing farm").await;
    let user_id = create_user(&emulator, "a held user", STORE, "alan.turing").await;
    let group_id = create_group(&emulator, "a held group", STORE, "compositors").await;
    let other_store_user = create_user(&emulator, "another store", OTHER_STORE, "edsger").await;

    // The rule: a membership is assigned only to a principal the named identity store holds,
    // so every way of naming one it does not hold earns the same 404 and stores nothing. The
    // rows span the kind of identity, an identity of the WRONG kind, an identity of another
    // store, and three identity store ids no record of this emulator answers for.
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "a user id nothing created",
            unheld_principal_id(1),
            PRINCIPAL_TYPE_USER,
            STORE,
        ),
        (
            "a group id nothing created",
            unheld_principal_id(2),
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
            &principal_id,
            principal_type,
            store,
            MEMBERSHIP_LEVEL_VALUES[0],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected AssociateMemberToFarm to answer 404, got {status} with \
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
            reported_member(&emulator, case, &farm_id, &principal_id)
                .await
                .is_none(),
            "case {case:?}: a refused association stored a membership for {principal_id}"
        );
    }

    // Nothing above was stored, so the farm still holds no member at all.
    let held = members_of(&emulator, "after the refusals", &farm_id).await;
    assert!(
        held.is_empty(),
        "expected a refused association to store nothing, got {held:?}"
    );
}

#[tokio::test]
async fn the_farm_in_the_path_is_resolved_before_the_principal() {
    let emulator = Emulator::with_identity_store();
    let user_id = create_user(&emulator, "the farm's own", STORE, "katherine.johnson").await;
    let deleted = emulator.farm("Doomed membership farm").await;
    let (status, body) = emulator
        .call("DELETE", &format!("/2023-10-12/farms/{deleted}"), None, None)
        .await;
    assert_eq!(
        status, 200,
        "DeleteFarm: expected 200, got {status} with {body}"
    );

    // The rule: a membership hangs off its farm, so a farm this emulator does not hold is a
    // 404 naming the farm — whether it was never created or has been deleted, and whether
    // the body names a principal the identity store holds or one it does not.
    let never_created = absent_id("farm", "0000000000000000000000000000000f");
    let rows: Vec<(&str, &String, String)> = vec![
        ("a farm never created, held principal", &never_created, user_id.clone()),
        (
            "a farm never created, unheld principal",
            &never_created,
            unheld_principal_id(7),
        ),
        ("a deleted farm, held principal", &deleted, user_id.clone()),
    ];

    for (case, farm_id, principal_id) in rows {
        let (status, body) = associate(
            &emulator,
            farm_id,
            &principal_id,
            PRINCIPAL_TYPE_USER,
            STORE,
            MEMBERSHIP_LEVEL_VALUES[0],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected AssociateMemberToFarm to answer 404, got {status} with \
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
                "farm".to_string(),
                farm_id.to_string(),
            ),
            "case {case:?}: expected the 404 to name the farm, got {body}"
        );
    }
}
