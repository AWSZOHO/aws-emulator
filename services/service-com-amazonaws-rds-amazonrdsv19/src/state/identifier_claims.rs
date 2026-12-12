// SPDX-License-Identifier: CC0-1.0

//! The CLAIM a create holds on the identifier a caller chose, from the moment the create
//! is admitted until the record it mints is in the store.
//!
//! An identifier is unique per account and Region, so of N creates racing on one
//! identifier exactly one may be admitted and every other must be refused with that
//! resource's already-exists fault. A create cannot decide that from the record map
//! alone: between reading the map and inserting its record it resolves other services'
//! resources, opens the resource's engine endpoint and mints the master user's secret, and
//! none of those hops can be made under the store's guard — so a second create reading the
//! map inside that window sees the identifier free and mints a second resource under it.
//!
//! The claim closes the window. The check that the identifier is free and the claim on it
//! are made under ONE hold of the store's guard
//! ([`ComAmazonawsRdsAmazonrdsv19State::claim_identifier`]), and from then on every other
//! caller reads that identifier as taken
//! ([`ComAmazonawsRdsAmazonrdsv19State::identifier_is_taken`]) — the stored records and
//! the claims together — so the loser of the race is refused before it mints anything.
//!
//! A claim is held by an [`IdentifierClaim`] guard and released when that guard is
//! dropped, whichever way the create ended: once the record is stored, the record itself
//! is what the name resolves to; a create that was refused or that failed leaves the name
//! free for the next caller. So the set holds at most one entry per create in flight.
//!
//! The claims sit behind a lock of their OWN inside this store, taken only while the
//! store's own guard is held (and, by a released claim, on its own). A claim can therefore
//! be dropped by a handler that still holds the store's guard — which is what every
//! refusal below the claim does — without the two locks ever being taken in the other
//! order.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::*;

/// Which kind of resource an identifier is claimed as: one Region can hold a DB instance,
/// a DB cluster and a DB proxy of the same name, each being unique only among its own
/// kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClaimedIdentifier {
    /// A `DBInstanceIdentifier`, keyed as
    /// [`ComAmazonawsRdsAmazonrdsv19State::db_instances`] keys it.
    DbInstance,
    /// A `DBClusterIdentifier`, keyed as [`ComAmazonawsRdsAmazonrdsv19State::db_clusters`]
    /// keys it.
    DbCluster,
    /// A `DBProxyName`, keyed as [`ComAmazonawsRdsAmazonrdsv19State::db_proxies`] keys it.
    DbProxy,
}

/// The identifiers the creates now in flight have claimed and stored no record under yet.
///
/// `Clone` hands back the SAME registry, not a copy of it: that is what lets a claim hold
/// the registry it must be released into.
#[derive(Debug, Default, Clone)]
pub struct IdentifierClaims {
    /// Behind a lock of its own, so a claim can be released by a caller that is holding
    /// the store's guard: see this module's doc.
    held: Arc<Mutex<BTreeSet<(ClaimedIdentifier, RegionalKey)>>>,
}

impl IdentifierClaims {
    /// The claims, recovering a lock a panicking handler poisoned the way the engine
    /// recovers its own: a single bad request must not wedge every later create.
    fn held(&self) -> MutexGuard<'_, BTreeSet<(ClaimedIdentifier, RegionalKey)>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a create in flight holds `key` as an identifier of `kind`.
    pub fn holds(&self, kind: ClaimedIdentifier, key: &RegionalKey) -> bool {
        self.held().contains(&(kind, key.clone()))
    }

    /// Take `key` for `kind` and hand back the guard that holds it, or `None` when another
    /// create in flight holds it already.
    fn take(&self, kind: ClaimedIdentifier, key: RegionalKey) -> Option<IdentifierClaim> {
        if !self.held().insert((kind, key.clone())) {
            return None;
        }
        Some(IdentifierClaim {
            claims: self.clone(),
            kind,
            key,
        })
    }

    /// Give `key` back, so a later create can claim it.
    fn release(&self, kind: ClaimedIdentifier, key: &RegionalKey) {
        self.held().remove(&(kind, key.clone()));
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// Whether `key` is TAKEN as an identifier of `kind`: a record is stored under it, or a
    /// create in flight has claimed it.
    ///
    /// This is what every door that mints or renames a resource under a caller-chosen
    /// identifier holds the name to, so one identifier can only ever name one resource.
    pub fn identifier_is_taken(&self, kind: ClaimedIdentifier, key: &RegionalKey) -> bool {
        let stored = match kind {
            ClaimedIdentifier::DbInstance => self.db_instances.contains_key(key),
            ClaimedIdentifier::DbCluster => self.db_clusters.contains_key(key),
            ClaimedIdentifier::DbProxy => self.db_proxies.contains_key(key),
        };
        stored || self.identifier_claims.holds(kind, key)
    }

    /// Claim `key` as an identifier of `kind` for this create, under the hold of the
    /// store's guard this is called through.
    ///
    /// `None` when the identifier is already taken — by a stored record or by another
    /// create in flight — which is the caller's already-exists fault, and the whole reason
    /// the claim exists: the check and the claim are one step, so of N racing creates
    /// exactly one is answered with a guard and every other with that fault.
    ///
    /// The guard must be held for as long as the create runs; dropping it frees the
    /// identifier.
    pub fn claim_identifier(
        &self,
        kind: ClaimedIdentifier,
        key: &RegionalKey,
    ) -> Option<IdentifierClaim> {
        if self.identifier_is_taken(kind, key) {
            return None;
        }
        self.identifier_claims.take(kind, key.clone())
    }
}

/// One create's claim on one identifier, held for as long as that create runs.
///
/// Dropping it releases the identifier, so a create that was refused or that failed after
/// claiming leaves the name free for the next caller, and a create that stored its record
/// leaves that record as what the name resolves to.
#[derive(Debug)]
pub struct IdentifierClaim {
    /// The claims this one is held in, so it can be released without the store.
    claims: IdentifierClaims,
    /// Which kind of identifier is claimed.
    kind: ClaimedIdentifier,
    /// The `(region, identifier)` claimed.
    key: RegionalKey,
}

impl Drop for IdentifierClaim {
    fn drop(&mut self) {
        self.claims.release(self.kind, &self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One identifier can be claimed once: the second caller is told it is taken, and only
    /// once the first claim is dropped is it free again.
    ///
    /// The table spans the three kinds this registry keys, and each claimed key leaves the
    /// same identifier in another Region free.
    #[test]
    fn a_claim_is_exclusive_until_it_is_dropped() {
        let cases = [
            (ClaimedIdentifier::DbInstance, "us-east-1", "db-one"),
            (ClaimedIdentifier::DbCluster, "eu-west-3", "cluster-one"),
            (ClaimedIdentifier::DbProxy, "ap-south-1", "proxy-one"),
        ];
        for (kind, region, identifier) in cases {
            let store = ComAmazonawsRdsAmazonrdsv19State::default();
            let key = (region.to_string(), identifier.to_string());
            let elsewhere = ("sa-east-1".to_string(), identifier.to_string());

            let first = store.claim_identifier(kind, &key);
            assert!(
                first.is_some(),
                "case {kind:?}/{identifier}: the first claim must be granted"
            );
            let second = store.claim_identifier(kind, &key);
            assert!(
                second.is_none(),
                "case {kind:?}/{identifier}: the second claim must be refused, got {second:?}"
            );
            assert!(
                store.identifier_is_taken(kind, &key),
                "case {kind:?}/{identifier}: the claimed identifier must read as taken"
            );
            assert!(
                !store.identifier_is_taken(kind, &elsewhere),
                "case {kind:?}/{identifier}: the same name in another Region must stay free"
            );

            drop(first);
            assert!(
                !store.identifier_is_taken(kind, &key),
                "case {kind:?}/{identifier}: a released identifier must read as free"
            );
            assert!(
                store.claim_identifier(kind, &key).is_some(),
                "case {kind:?}/{identifier}: a released identifier must be claimable again"
            );
        }
    }

    /// The three kinds are independent: one name claimed as a DB instance leaves the same
    /// name free as a DB cluster and as a DB proxy.
    #[test]
    fn the_kinds_do_not_share_a_namespace() {
        let store = ComAmazonawsRdsAmazonrdsv19State::default();
        let key = ("us-west-2".to_string(), "shared-name".to_string());
        let claimed = store.claim_identifier(ClaimedIdentifier::DbInstance, &key);
        assert!(claimed.is_some(), "the DB instance claim must be granted");
        for kind in [ClaimedIdentifier::DbCluster, ClaimedIdentifier::DbProxy] {
            assert!(
                !store.identifier_is_taken(kind, &key),
                "case {kind:?}: the name must stay free for another kind of resource"
            );
        }
    }

    /// A claim is exclusive across THREADS racing on one identifier: whatever the arrival
    /// order, exactly one of them gets the claim.
    #[test]
    fn concurrent_claims_admit_exactly_one() {
        let store = Arc::new(ComAmazonawsRdsAmazonrdsv19State::default());
        for racers in [2usize, 3, 8] {
            let key = (
                "us-east-2".to_string(),
                format!("raced-by-{racers}-callers"),
            );
            let granted = Arc::new(Mutex::new(Vec::new()));
            let threads: Vec<_> = (0..racers)
                .map(|_| {
                    let store = Arc::clone(&store);
                    let granted = Arc::clone(&granted);
                    let key = key.clone();
                    std::thread::spawn(move || {
                        let claim = store.claim_identifier(ClaimedIdentifier::DbInstance, &key);
                        let won = claim.is_some();
                        // The claim is held until every racer has tried, exactly as a
                        // create holds it until it is answered.
                        granted.lock().expect("the tally lock").push((won, claim));
                    })
                })
                .collect();
            for thread in threads {
                thread.join().expect("a racing claimer must not panic");
            }
            let tally = granted.lock().expect("the tally lock");
            let winners = tally.iter().filter(|(won, _)| *won).count();
            assert_eq!(
                winners, 1,
                "case {racers} racers: expected exactly 1 winner, got {winners}"
            );
        }
    }
}
