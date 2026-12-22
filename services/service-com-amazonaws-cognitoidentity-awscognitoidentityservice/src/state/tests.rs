// SPDX-License-Identifier: CC0-1.0

//! The state module's own unit tests: the bounded stores this service keeps, read through
//! the records and readings [`super`] holds.

use super::*;

/// A stored pool carrying only what a delete reads, under `identity_pool_id`.
fn stored_pool(identity_pool_id: &str) -> IdentityPool {
    IdentityPool {
        identity_pool_id: identity_pool_id.to_string(),
        identity_pool_name: "bounded".to_string(),
        allow_unauthenticated_identities: true,
        allow_classic_flow: None,
        supported_login_providers: None,
        developer_provider_name: None,
        open_id_connect_provider_arns: None,
        cognito_identity_providers: None,
        saml_provider_arns: None,
        identity_pool_tags: None,
        creation_date: SystemTime::UNIX_EPOCH,
        last_modified_date: SystemTime::UNIX_EPOCH,
    }
}

/// Store `count` identities of `identity_pool_id`, as a mint of each would.
fn mint_identities(
    store: &mut ComAmazonawsCognitoidentityAwscognitoidentityserviceState,
    identity_pool_id: &str,
    count: usize,
) -> Vec<String> {
    let now = SystemTime::UNIX_EPOCH;
    let mut minted = Vec::new();
    for index in 0..count {
        let identity_id = format!("us-east-1:{identity_pool_id}-{index}");
        store.identities.insert(
            identity_id.clone(),
            Identity {
                identity_id: identity_id.clone(),
                identity_pool_id: identity_pool_id.to_string(),
                logins: Vec::new(),
                disabled: false,
                merged_away: false,
                merged_into: None,
                creation_date: now,
                last_modified_date: now,
            },
        );
        store
            .identities_by_pool
            .entry(identity_pool_id.to_string())
            .or_default()
            .push(identity_id.clone());
        minted.push(identity_id);
    }
    minted
}

/// The records a pool delete orphans are kept so an identity-scoped call can report the
/// POOL that is missing, and that retention is BOUNDED: the delete releases the per-pool
/// ceiling the records were counted against, so the queue never holds more than
/// [`MAX_ORPHANED_IDENTITY_RECORDS`] of them and the oldest go first — however many
/// pools a caller creates, fills and deletes.
#[test]
fn the_records_a_pool_delete_orphans_are_kept_within_one_ceiling() {
    // Rows differ along how the orphans arrive: in one delete at the ceiling, in one
    // past it, and spread over several deletes that pass it together.
    // (case, the identities each successive pool is filled with)
    let cases: [(&str, &[usize]); 4] = [
        ("one pool exactly at the ceiling", &[MAX_ORPHANED_IDENTITY_RECORDS]),
        (
            "one pool one past the ceiling",
            &[MAX_ORPHANED_IDENTITY_RECORDS + 1],
        ),
        (
            "two pools passing the ceiling together",
            &[MAX_ORPHANED_IDENTITY_RECORDS - 1, 2],
        ),
        (
            "many small pools, each created, filled and deleted",
            &[7; 16],
        ),
    ];

    for (case, pool_sizes) in cases {
        let mut store = ComAmazonawsCognitoidentityAwscognitoidentityserviceState::default();
        let mut orphaned_in_order: Vec<String> = Vec::new();
        for (index, count) in pool_sizes.iter().enumerate() {
            let identity_pool_id = format!("pool{index}");
            store
                .identity_pools
                .insert(identity_pool_id.clone(), stored_pool(&identity_pool_id));
            orphaned_in_order.extend(mint_identities(&mut store, &identity_pool_id, *count));
            assert!(
                store.delete_identity_pool(&identity_pool_id),
                "case {case:?}: the pool must be deleted, not reported missing"
            );
        }

        let kept = orphaned_in_order.len().min(MAX_ORPHANED_IDENTITY_RECORDS);
        assert_eq!(
            store.identities.len(),
            kept,
            "case {case:?}: expected {kept} identity records kept, got {}",
            store.identities.len()
        );
        assert_eq!(
            store.orphaned_identities.len(),
            kept,
            "case {case:?}: expected the queue to hold {kept} entries, got {}",
            store.orphaned_identities.len()
        );
        // The oldest orphans are the ones given up, so the records kept are the LAST
        // `kept` to be orphaned — which is what makes a call about a recently deleted
        // pool report that pool.
        for identity_id in &orphaned_in_order[orphaned_in_order.len() - kept..] {
            assert!(
                store.identities.contains_key(identity_id),
                "case {case:?}: {identity_id} was orphaned last and must be kept"
            );
        }
        for identity_id in &orphaned_in_order[..orphaned_in_order.len() - kept] {
            assert!(
                !store.identities.contains_key(identity_id),
                "case {case:?}: {identity_id} was orphaned first and must be given up"
            );
        }
    }
}
