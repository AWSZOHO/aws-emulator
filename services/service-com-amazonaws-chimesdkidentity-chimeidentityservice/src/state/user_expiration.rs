// SPDX-License-Identifier: CC0-1.0

//! The ONE rule that decides when an `AppInstanceUser` carrying expiration settings stops
//! existing, and the collection that materialises it.
//!
//! `ExpirationSettings` name an interval after which a user is AUTOMATICALLY DELETED
//! (`ExpirationSettings$ExpirationDays`: "The period in days after which an
//! `AppInstanceUser` will be automatically deleted"), measured from the instant the
//! settings' criterion names. Settings are therefore not payload a read echoes back: once
//! the deletion they name has been made the user is one the service no longer holds, so
//! every later call addressed to it is answered as a call addressed to a user this service
//! does not hold, the parent stops listing it, and the id and the capacity slot it occupied
//! are free again.
//!
//! EXPIRING IS NOT BEING DELETED. The model is explicit that the two are separated by a
//! window: "A background process deletes expired `AppInstanceUsers` within 6 hours of
//! expiration. Actual deletion times may vary. Expired `AppInstanceUsers` that have not yet
//! been deleted appear as active, and you can update their expiration settings. The system
//! honors the new settings." A user whose period has elapsed is therefore still served —
//! described, listed, written to — until that deletion falls due
//! ([`BACKGROUND_DELETION_WINDOW`]), and a put that lengthens or clears its settings during
//! the window moves the deletion with them, so the user is retained.
//!
//! AWS deletes an expired user from a process that runs outside any one call, so nothing a
//! caller does is what deletes it. This emulator runs no background task, so the deletion
//! the clock has already made due is materialised HERE instead — from
//! [`super::service_state`], the one function through which every operation of this service
//! reaches the store, before that operation reads or writes anything. Only a deletion that
//! was already owed at that instant is made: a user whose deletion has not fallen due is
//! never touched, so no call changes what a later caller sees beyond what the clock had
//! already decided.
//!
//! What the collection has to reach is wider than this store: a deleted identity leaves no
//! tags, no published name and no administrator promotion behind, which live in the
//! directories the chime family shares. It therefore cascades exactly as
//! `DeleteAppInstanceUser` does — the record removed from this store, the ARN withdrawn in
//! the shared tag directory, the published name forgotten, every promotion of the identity
//! demoted — because the resource is gone for the same reason either way.

use std::time::{Duration, SystemTime};

use ::service_common::chime_app_instance_admins::AppInstanceAdminDirectory;
use ::service_common::chime_identity_names::ChimeIdentityNameDirectory;
use ::service_common::chime_tags::ChimeTagDirectory;

use super::{
    withdrawal_for, AppInstanceUserRecord, ComAmazonawsChimesdkidentityChimeidentityserviceState,
};

/// The `ExpirationCriterion` value that measures the interval from the user's CREATED
/// instant.
///
/// Source: `smithy_query(query="shape",shape="ExpirationCriterion")` — an enum whose only
/// value is this one; it is the sole member of
/// [`crate::ops::types::EXPIRATION_CRITERION_VALUES`], which the unit tests below hold this
/// constant to, so a criterion the model adds later is a value this rule is extended for
/// rather than one it silently treats as this one.
const CREATED_TIMESTAMP_CRITERION: &str = "CREATED_TIMESTAMP";

/// How long a day is, since `ExpirationDays` is a period in DAYS and the records carry an
/// instant.
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// How long after a user's period has elapsed its automatic deletion falls due.
///
/// Source: `smithy_query(query="doc",shape="PutAppInstanceUserExpirationSettings")` — "A
/// background process deletes expired `AppInstanceUsers` within 6 hours of expiration.
/// Actual deletion times may vary. Expired `AppInstanceUsers` that have not yet been
/// deleted appear as active, and you can update their expiration settings." The documented
/// window is the duration kept here; the deletion is placed at its END, because that is the
/// only point in it that gives the state the model describes — expired, still served, still
/// writable — its full documented extent, and "actual deletion times may vary" leaves which
/// point inside the window unspecified.
const BACKGROUND_DELETION_WINDOW: Duration = Duration::from_secs(6 * 60 * 60);

/// The instant at which `record` falls due for automatic deletion, or `None` when it never
/// does.
///
/// A user carrying no settings never expires — the member is optional on both the create
/// and the put, so "absent" is how a caller says exactly that. A user that carries them
/// expires `ExpirationDays` days after the instant its `ExpirationCriterion` names, which
/// is the period AWS documents and is kept as written rather than shortened.
pub fn expires_at(record: &AppInstanceUserRecord) -> Option<SystemTime> {
    let settings = record.expiration_settings.as_ref()?;
    let from = match settings.expiration_criterion.as_str() {
        CREATED_TIMESTAMP_CRITERION => record.created_timestamp,
        // A criterion outside the modelled enum is refused long before it can be stored, so
        // there is no instant to measure from and nothing is ever due for it.
        _ => return None,
    };
    let days = u64::try_from(settings.expiration_days).ok()?;
    let interval = days.checked_mul(SECONDS_PER_DAY)?;
    from.checked_add(Duration::from_secs(interval))
}

/// Whether `record` is a user whose period has elapsed as of `now` — EXPIRED, which is not
/// the same as deleted: such a user is still served until its deletion falls due
/// ([`is_due_for_deletion_at`]).
pub fn is_expired_at(record: &AppInstanceUserRecord, now: SystemTime) -> bool {
    expires_at(record).is_some_and(|due| due <= now)
}

/// The instant at which the background deletion of `record` falls due, or `None` when it
/// never does: [`BACKGROUND_DELETION_WINDOW`] after the user's period elapses.
pub fn deletion_due_at(record: &AppInstanceUserRecord) -> Option<SystemTime> {
    expires_at(record)?.checked_add(BACKGROUND_DELETION_WINDOW)
}

/// Whether the automatic deletion of `record` is owed as of `now`.
pub fn is_due_for_deletion_at(record: &AppInstanceUserRecord, now: SystemTime) -> bool {
    deletion_due_at(record).is_some_and(|due| due <= now)
}

/// The ARN of every user this store holds whose period has elapsed as of `now`, in the
/// store's own stable key order — expired, whether or not its deletion has fallen due yet.
pub fn users_expired_at(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    now: SystemTime,
) -> Vec<String> {
    users_matching(store, |user| is_expired_at(user, now))
}

/// The ARN of every user this store holds whose automatic deletion is owed as of `now`,
/// in the store's own stable key order.
///
/// Reads only: the collection itself is [`collect_expired_app_instance_users`].
pub fn users_due_for_deletion_at(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    now: SystemTime,
) -> Vec<String> {
    users_matching(store, |user| is_due_for_deletion_at(user, now))
}

/// The ARN of every user this store holds that `predicate` accepts, in the store's own
/// stable key order.
fn users_matching(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    predicate: impl Fn(&AppInstanceUserRecord) -> bool,
) -> Vec<String> {
    store
        .app_instances
        .values()
        .flat_map(|instance| instance.users.values())
        .filter(|user| predicate(user))
        .map(|user| user.arn.clone())
        .collect()
}

/// Delete every `AppInstanceUser` whose automatic deletion is owed as of `now`, and answer
/// the ARNs of the ones deleted.
///
/// A user that is expired but whose deletion has not fallen due yet is NOT one of them: it
/// is still served, and a put of its settings still reaches it.
///
/// The cascade is `DeleteAppInstanceUser`'s: the record leaves this store and the family's
/// shared directories lose what they held for the ARN, so nothing the deleted user owned
/// outlives it in a directory a sibling service reads.
///
/// LOCK ORDER: this store first, a shared directory second — the order
/// [`super::chime_tags`] documents and every writer that spans the two takes.
pub fn collect_expired_app_instance_users(
    engine: &::engine::InMemoryEngine,
    now: SystemTime,
) -> Vec<String> {
    // Resolved before any guard is taken, so the handles are in hand whichever users turn
    // out to be due and no lock is held while another is resolved.
    let state = engine.state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
    let tag_directory = engine.state::<ChimeTagDirectory>();
    let name_directory = engine.state::<ChimeIdentityNameDirectory>();
    let admin_directory = engine.state::<AppInstanceAdminDirectory>();

    let mut store = state.lock();
    let expired = users_due_for_deletion_at(&store, now);
    let mut collected = Vec::with_capacity(expired.len());
    for arn in expired {
        if store.remove_user(&arn).is_none() {
            continue;
        }
        // The ARN is WITHDRAWN rather than merely forgotten, for the reason the delete
        // handler withdraws it: the member serving the next tagging call may be a sibling
        // that cannot read this store, and would otherwise report a deleted resource as a
        // live, untagged one. The withdrawal is read AFTER the removal, so the ARN already
        // reads as one this service does not hold.
        let withdrawal = withdrawal_for(&store, &arn);
        tag_directory.lock().withdraw(&arn, withdrawal);
        name_directory.lock().forget(&arn);
        let _demoted = admin_directory.lock().demote_identity(&arn);
        collected.push(arn);
    }
    collected
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::ops::types::{ExpirationSettings, EXPIRATION_CRITERION_VALUES};
    use crate::state::{AppInstanceRecord, MAX_APP_INSTANCE_USERS};

    /// The published bounds of `ExpirationDays`.
    ///
    /// Source: `smithy_query(query="shape",shape="ExpirationDays")` — an integer with
    /// `range { min: 1, max: 5475 }`.
    const MIN_EXPIRATION_DAYS: i32 = 1;
    const MAX_EXPIRATION_DAYS: i32 = 5475;

    fn user(
        arn: &str,
        created: SystemTime,
        settings: Option<ExpirationSettings>,
    ) -> AppInstanceUserRecord {
        AppInstanceUserRecord {
            arn: arn.to_string(),
            app_instance_arn: "arn:aws:chime:us-east-1:000000000000:app-instance/i".to_string(),
            user_id: "u".to_string(),
            name: "u".to_string(),
            metadata: None,
            created_timestamp: created,
            last_updated_timestamp: created,
            expiration_settings: settings,
            endpoints: BTreeMap::new(),
        }
    }

    fn settings(days: i32) -> ExpirationSettings {
        ExpirationSettings {
            expiration_days: days,
            expiration_criterion: CREATED_TIMESTAMP_CRITERION.to_string(),
        }
    }

    fn days(count: u64) -> Duration {
        Duration::from_secs(count * SECONDS_PER_DAY)
    }

    /// RULE: the criterion this rule measures from is one the model declares.
    #[test]
    fn the_criterion_measured_from_is_a_modelled_one() {
        assert!(
            EXPIRATION_CRITERION_VALUES.contains(&CREATED_TIMESTAMP_CRITERION),
            "expected {CREATED_TIMESTAMP_CRITERION:?} to be one of the modelled criteria, \
             got {EXPIRATION_CRITERION_VALUES:?}"
        );
    }

    /// RULE: a user carrying settings falls due exactly `ExpirationDays` days after the
    /// instant its criterion names, for every value of `ExpirationDays`; one carrying none
    /// never falls due.
    #[test]
    fn the_due_instant_is_the_criterion_instant_plus_the_period_in_days() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        // Both published bounds, one step inside each, and values between them.
        for count in [
            MIN_EXPIRATION_DAYS,
            MIN_EXPIRATION_DAYS + 1,
            7,
            365,
            MAX_EXPIRATION_DAYS - 1,
            MAX_EXPIRATION_DAYS,
        ] {
            let record = user("arn", created, Some(settings(count)));
            let expected = created + days(u64::try_from(count).expect("a positive period"));
            let actual = expires_at(&record);
            assert_eq!(
                actual,
                Some(expected),
                "case {count} days: expected the due instant {expected:?}, got {actual:?}"
            );
            // The instant itself, and every instant after it, is owed; the one before it is
            // not.
            assert!(
                !is_expired_at(&record, expected - Duration::from_secs(1)),
                "case {count} days: a user one second short of its due instant is not owed"
            );
            assert!(
                is_expired_at(&record, expected),
                "case {count} days: a user at its due instant is owed"
            );
            assert!(
                is_expired_at(&record, expected + days(1)),
                "case {count} days: a user a day past its due instant is owed"
            );
        }

        let never = user("arn", created, None);
        assert_eq!(
            expires_at(&never),
            None,
            "expected a user carrying no settings never to fall due, got {:?}",
            expires_at(&never)
        );
        assert!(
            !is_expired_at(&never, created + days(u64::try_from(MAX_EXPIRATION_DAYS).unwrap_or(0))),
            "expected a user carrying no settings never to be owed, however long it has \
             existed"
        );
    }

    /// RULE: a criterion outside the modelled enum names no instant to measure from, so
    /// nothing is ever owed for it.
    #[test]
    fn a_criterion_the_model_does_not_declare_never_falls_due() {
        let created = SystemTime::UNIX_EPOCH;
        for criterion in ["", "LAST_UPDATED_TIMESTAMP", "created_timestamp"] {
            let record = user(
                "arn",
                created,
                Some(ExpirationSettings {
                    expiration_days: MIN_EXPIRATION_DAYS,
                    expiration_criterion: criterion.to_string(),
                }),
            );
            let actual = expires_at(&record);
            assert_eq!(
                actual, None,
                "case {criterion:?}: expected no due instant, got {actual:?}"
            );
        }
    }

    /// Build a store holding one app instance and the users `rows` describe, each row an
    /// `(id, age in days, settings)` triple.
    fn store_with(
        rows: &[(&str, u64, Option<ExpirationSettings>)],
        now: SystemTime,
    ) -> (
        ComAmazonawsChimesdkidentityChimeidentityserviceState,
        Vec<String>,
    ) {
        let instance_arn = "arn:aws:chime:us-east-1:000000000000:app-instance/i".to_string();
        let mut store = ComAmazonawsChimesdkidentityChimeidentityserviceState::default();
        store.app_instances.insert(
            instance_arn.clone(),
            AppInstanceRecord {
                arn: instance_arn.clone(),
                name: "i".to_string(),
                metadata: None,
                created_timestamp: now,
                last_updated_timestamp: None,
                users: BTreeMap::new(),
                bots: BTreeMap::new(),
                retention_settings: None,
                retention_deletion_initiated_at: None,
            },
        );
        let mut arns = Vec::new();
        for (id, age, row_settings) in rows {
            let arn = format!("{instance_arn}/user/{id}");
            let mut record = user(&arn, now - days(*age), row_settings.clone());
            record.user_id = (*id).to_string();
            let stored = store.insert_user(record);
            assert_eq!(
                stored,
                crate::state::InsertUser::Stored,
                "case {id}: the fixture must store its user, got {stored:?}"
            );
            arns.push(arn);
        }
        (store, arns)
    }

    /// RULE: exactly the users whose period has elapsed are the ones owed — whatever their
    /// age, their period, and how many of each a parent holds.
    #[test]
    fn only_the_users_whose_period_has_elapsed_are_owed() {
        let now = SystemTime::UNIX_EPOCH + days(10_000);
        let rows: &[(&str, u64, Option<ExpirationSettings>)] = &[
            ("a-no-settings", 9_000, None),
            ("b-one-day-young", 0, Some(settings(MIN_EXPIRATION_DAYS))),
            ("c-one-day-elapsed", 2, Some(settings(MIN_EXPIRATION_DAYS))),
            ("d-year-young", 100, Some(settings(365))),
            ("e-year-elapsed", 400, Some(settings(365))),
            ("f-max-young", 5_000, Some(settings(MAX_EXPIRATION_DAYS))),
            ("g-max-elapsed", 6_000, Some(settings(MAX_EXPIRATION_DAYS))),
        ];
        let (store, arns) = store_with(rows, now);
        let expected: Vec<String> = ["c-one-day-elapsed", "e-year-elapsed", "g-max-elapsed"]
            .iter()
            .map(|id| {
                arns.iter()
                    .find(|arn| arn.ends_with(id))
                    .cloned()
                    .unwrap_or_else(|| panic!("case {id}: no ARN was stored"))
            })
            .collect();
        let actual = users_expired_at(&store, now);
        assert_eq!(
            actual, expected,
            "expected exactly the elapsed users to be owed {expected:?}, got {actual:?}"
        );
        assert!(
            store.users_by_arn.len() <= MAX_APP_INSTANCE_USERS,
            "case bounds: the fixture must stay inside the store's own capacity, got {}",
            store.users_by_arn.len()
        );
    }

    /// RULE: collecting the owed users deletes them from this store and takes with them
    /// everything the family's shared directories held for their ARNs, and leaves every user
    /// that is not owed exactly as it was.
    #[test]
    fn collecting_deletes_the_owed_users_and_what_the_shared_directories_held_for_them() {
        let now = SystemTime::UNIX_EPOCH + days(10_000);
        let rows: &[(&str, u64, Option<ExpirationSettings>)] = &[
            ("kept-no-settings", 9_000, None),
            ("kept-young", 10, Some(settings(365))),
            ("owed-short", 2, Some(settings(MIN_EXPIRATION_DAYS))),
            ("owed-long", 6_000, Some(settings(MAX_EXPIRATION_DAYS))),
        ];
        let (built, arns) = store_with(rows, now);
        let engine = ::engine::InMemoryEngine::new();
        *engine
            .state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>()
            .lock() = built;

        // Every user is known to the shared directories, so the collection's cascade is
        // observable for the ones it deletes and its absence for the ones it keeps.
        let instance_arn = "arn:aws:chime:us-east-1:000000000000:app-instance/i";
        for arn in &arns {
            engine
                .state::<ChimeTagDirectory>()
                .lock()
                .tag(arn, [("k".to_string(), "v".to_string())]);
            engine
                .state::<ChimeIdentityNameDirectory>()
                .lock()
                .register(arn, "u");
            engine
                .state::<AppInstanceAdminDirectory>()
                .lock()
                .promote(instance_arn, arn, 0);
        }

        let collected = collect_expired_app_instance_users(&engine, now);
        // The collection answers in the store's own stable key order, which is the ARN
        // order — not the order the fixture happened to write its rows in.
        let mut owed: Vec<String> = arns
            .iter()
            .filter(|arn| arn.contains("/owed-"))
            .cloned()
            .collect();
        owed.sort();
        assert_eq!(
            collected, owed,
            "expected the collection to delete exactly {owed:?}, got {collected:?}"
        );

        for arn in &arns {
            let is_owed = arn.contains("/owed-");
            let store = engine.state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
            let store = store.lock();
            assert_eq!(
                store.user(arn).is_none(),
                is_owed,
                "case {arn:?}: expected the store to hold it: {}, got the opposite",
                !is_owed
            );
            drop(store);
            let tags = engine.state::<ChimeTagDirectory>();
            let tagged = !tags.lock().tags_of(arn).is_empty();
            assert_eq!(
                tagged, !is_owed,
                "case {arn:?}: expected tags to survive: {}, got {tagged}",
                !is_owed
            );
            let withdrawn = tags.lock().withdrawn_refusal(arn).is_some();
            assert_eq!(
                withdrawn, is_owed,
                "case {arn:?}: expected the ARN to be withdrawn: {is_owed}, got {withdrawn}"
            );
            let named = engine
                .state::<ChimeIdentityNameDirectory>()
                .lock()
                .name_of(arn)
                .is_some();

            assert_eq!(
                named, !is_owed,
                "case {arn:?}: expected the published name to survive: {}, got {named}",
                !is_owed
            );
            let administers = engine
                .state::<AppInstanceAdminDirectory>()
                .lock()
                .administers(instance_arn, arn);
            assert_eq!(
                administers, !is_owed,
                "case {arn:?}: expected the promotion to survive: {}, got {administers}",
                !is_owed
            );
        }

        // Nothing is owed any more, so a second collection deletes nothing at all.
        let again = collect_expired_app_instance_users(&engine, now);
        assert!(
            again.is_empty(),
            "expected a second collection at the same instant to delete nothing, got {again:?}"
        );
    }

    /// RULE: a user whose period has elapsed is EXPIRED but not yet deleted — its deletion
    /// falls due exactly one background-deletion window later, for every value of
    /// `ExpirationDays`, and a user carrying no settings never falls due at all.
    #[test]
    fn the_deletion_falls_due_one_window_after_the_period_elapses() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        // Both published bounds, one step inside each, and values between them.
        for count in [
            MIN_EXPIRATION_DAYS,
            MIN_EXPIRATION_DAYS + 1,
            7,
            365,
            MAX_EXPIRATION_DAYS - 1,
            MAX_EXPIRATION_DAYS,
        ] {
            let record = user("arn", created, Some(settings(count)));
            let elapsed = created + days(u64::try_from(count).expect("a positive period"));
            let expected = elapsed + BACKGROUND_DELETION_WINDOW;
            let actual = deletion_due_at(&record);
            assert_eq!(
                actual,
                Some(expected),
                "case {count} days: expected the deletion to fall due at {expected:?}, got \
                 {actual:?}"
            );
            // Through the whole window the user is expired and its deletion is NOT owed:
            // at the instant the period elapses, inside the window, and one second short
            // of its end.
            for inside in [
                Duration::ZERO,
                BACKGROUND_DELETION_WINDOW / 2,
                BACKGROUND_DELETION_WINDOW - Duration::from_secs(1),
            ] {
                let now = elapsed + inside;
                assert!(
                    is_expired_at(&record, now),
                    "case {count} days +{inside:?}: expected the user to be expired"
                );
                assert!(
                    !is_due_for_deletion_at(&record, now),
                    "case {count} days +{inside:?}: expected the deletion not to be owed \
                     before {expected:?}"
                );
            }
            // The window's end, and every instant after it, is owed.
            for past in [Duration::ZERO, Duration::from_secs(1), days(1)] {
                let now = expected + past;
                assert!(
                    is_due_for_deletion_at(&record, now),
                    "case {count} days, {past:?} past {expected:?}: expected the deletion \
                     to be owed"
                );
            }
        }

        let never = user("arn", created, None);
        let actual = deletion_due_at(&never);
        assert_eq!(
            actual, None,
            "expected a user carrying no settings never to fall due for deletion, got \
             {actual:?}"
        );
    }

    /// RULE: collecting leaves every expired user whose deletion has not fallen due where it
    /// is — it is still one the store holds, with the directories' entries intact — and
    /// deletes exactly those whose window has closed.
    #[test]
    fn collecting_keeps_an_expired_user_until_its_deletion_falls_due() {
        let now = SystemTime::UNIX_EPOCH + days(10_000);
        // Rows span the period carried and how far past the period's end the user is: just
        // past it, inside the window, at the window's end, and well past it.
        let window = BACKGROUND_DELETION_WINDOW;
        let rows: &[(&str, Duration, Option<ExpirationSettings>)] = &[
            (
                "kept-just-expired",
                days(1) + Duration::from_secs(1),
                Some(settings(MIN_EXPIRATION_DAYS)),
            ),
            ("kept-mid-window", days(30) + window / 2, Some(settings(30))),
            (
                "kept-window-short",
                days(365) + window - Duration::from_secs(1),
                Some(settings(365)),
            ),
            (
                "owed-at-window-end",
                days(7) + window,
                Some(settings(7)),
            ),
            (
                "owed-well-past",
                days(u64::try_from(MAX_EXPIRATION_DAYS).unwrap_or(1)) + days(1),
                Some(settings(MAX_EXPIRATION_DAYS)),
            ),
        ];

        let instance_arn = "arn:aws:chime:us-east-1:000000000000:app-instance/i".to_string();
        let mut built = ComAmazonawsChimesdkidentityChimeidentityserviceState::default();
        built.app_instances.insert(
            instance_arn.clone(),
            AppInstanceRecord {
                arn: instance_arn.clone(),
                name: "i".to_string(),
                metadata: None,
                created_timestamp: now,
                last_updated_timestamp: None,
                users: BTreeMap::new(),
                bots: BTreeMap::new(),
                retention_settings: None,
                retention_deletion_initiated_at: None,
            },
        );
        let mut arns = Vec::new();
        for (id, age, row_settings) in rows {
            let arn = format!("{instance_arn}/user/{id}");
            let mut record = user(&arn, now - *age, row_settings.clone());
            record.user_id = (*id).to_string();
            let stored = built.insert_user(record);
            assert_eq!(
                stored,
                crate::state::InsertUser::Stored,
                "case {id}: the fixture must store its user, got {stored:?}"
            );
            arns.push(arn);
        }

        let engine = ::engine::InMemoryEngine::new();
        *engine
            .state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>()
            .lock() = built;
        for arn in &arns {
            engine
                .state::<ChimeTagDirectory>()
                .lock()
                .tag(arn, [("k".to_string(), "v".to_string())]);
        }

        let collected = collect_expired_app_instance_users(&engine, now);
        let mut owed: Vec<String> = arns
            .iter()
            .filter(|arn| arn.contains("/owed-"))
            .cloned()
            .collect();
        owed.sort();
        assert_eq!(
            collected, owed,
            "expected the collection to delete exactly the users whose window has closed \
             {owed:?}, got {collected:?}"
        );

        for arn in &arns {
            let is_owed = arn.contains("/owed-");
            let store = engine.state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
            let held = store.lock().user(arn).is_some();
            assert_eq!(
                held, !is_owed,
                "case {arn:?}: expected the store to hold it: {}, got {held}",
                !is_owed
            );
            let tags = engine.state::<ChimeTagDirectory>();
            let tagged = !tags.lock().tags_of(arn).is_empty();
            assert_eq!(
                tagged, !is_owed,
                "case {arn:?}: expected its tags to survive: {}, got {tagged}",
                !is_owed
            );
        }
    }
}
