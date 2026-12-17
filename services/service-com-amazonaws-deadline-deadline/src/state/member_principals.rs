// SPDX-License-Identifier: CC0-1.0

//! The IAM Identity Center PRINCIPAL a membership of this service names, and how a
//! membership for one that does not exist is refused.
//!
//! A member of a farm, a queue, a fleet or a job is a user or a group of an IAM Identity
//! Center identity store — `AssociateMemberToFarm` carries the `identityStoreId` the
//! principal comes from beside the `principalId` itself — and those users and groups
//! belong to the identity store rather than to this service: nothing here keeps a second
//! copy of them. They are read out of the identity store service's OWN state, reached
//! through the SAME shared engine this service's store lives in, so the principals a
//! membership can be assigned to are exactly the ones `CreateUser`/`CreateGroup` wrote
//! there and `DescribeUser`/`DescribeGroup` report — the same seam
//! [`::service_com_amazonaws_identitystore_awsidentitystore`] is read through wherever one
//! service's resource names an Identity Center identity.
//!
//! A READ of the other service: nothing here writes to it, so assigning a membership
//! cannot change what a later identity-store caller sees.

use crate::ops::types::ResourceNotFoundException;

/// `DeadlinePrincipalType` value for an Identity Center user
/// (`crate::ops::types::DEADLINE_PRINCIPAL_TYPE_VALUES`), which is the kind of identity the
/// store holds under `users`.
pub const PRINCIPAL_TYPE_USER: &str = "USER";

/// `DeadlinePrincipalType` value for an Identity Center group, held by the store under
/// `groups`.
pub const PRINCIPAL_TYPE_GROUP: &str = "GROUP";

/// How many memberships one farm holds at once. See [`super::MAX_FARMS`] for why each level
/// of this store carries a bound of its own.
pub const MAX_MEMBERS_PER_FARM: usize = 500;

/// The message a membership request earns when the principal it names cannot be resolved.
///
/// WHOLLY FIXED TEXT, and one sentence for both halves of the lookup — the identity store
/// and the principal inside it — because the service does not tell the caller which of the
/// two it failed on. The same wording serves every membership of this service: what was not
/// found is an Identity Center principal, not a resource of any one resource hierarchy.
pub const PRINCIPAL_NOT_FOUND_MESSAGE: &str = "Principal ID or Identity Store ID not found.";

/// The modelled 404 for a principal this emulator's Identity Center does not hold.
///
/// `resourceType` is the principal KIND the request named (its `principalType`), and
/// `resourceId` the `principalId` it addressed — the resource reported missing is the
/// principal itself, so it is named by what the request called it rather than by a farm,
/// queue or fleet id.
pub fn principal_not_found(
    principal_type: &str,
    principal_id: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: PRINCIPAL_NOT_FOUND_MESSAGE.to_string(),
        resource_id: principal_id.to_string(),
        resource_type: principal_type.to_string(),
        context: None,
    }
}

/// Resolve the Identity Center principal a membership request names, answering the modelled
/// [`principal_not_found`] when this emulator holds no such principal.
///
/// The question is asked of the service that OWNS users and groups, and asked exactly the
/// way that service answers it for one of its own reads: the store is addressed by the key
/// an `IdentityStoreId` reduces to and the identity by the key a `ResourceId` reduces to
/// (`identity_store_key` / `resource_key`), so a principal a `DescribeUser` or
/// `DescribeGroup` would report is one a membership may be assigned to and nothing else is.
///
/// A `USER` is looked for among the store's users and a `GROUP` among its groups, because
/// the request states which kind of identity it means. Three things make a request name no
/// principal, and all three earn the one message: no identity store service to ask, an
/// identity store this emulator holds no record of, and an identity the store does not
/// hold.
///
/// LOCK ORDER: this takes the identity store state's lock and releases it before
/// returning, so a handler calls it BEFORE locking this service's own state and the two
/// locks are never held together.
pub fn resolve_member_principal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identity_store_id: &str,
    principal_id: &str,
    principal_type: &str,
) -> Result<(), ResourceNotFoundException> {
    use ::service_com_amazonaws_identitystore_awsidentitystore::state as identity_store;

    let held = identity_store::service_state(engine).is_some_and(|state| {
        let state = state.lock();
        let Some(store) = state.store(identity_store_id) else {
            return false;
        };
        let key = identity_store::resource_key(principal_id);
        match principal_type {
            PRINCIPAL_TYPE_GROUP => store.groups.contains_key(&key),
            PRINCIPAL_TYPE_USER => store.users.contains_key(&key),
            // `DeadlinePrincipalType` declares no other value, so the boundary validator
            // has already refused anything else before a handler runs.
            _ => false,
        }
    });
    if held {
        Ok(())
    } else {
        Err(principal_not_found(principal_type, principal_id))
    }
}
