// SPDX-License-Identifier: CC0-1.0

//! HOW this service words the refusal of a migration operation on a serverless cache that
//! carries no open data migration.
//!
//! RULE: the message a refusal carries is the sentence the SERVICE answers for that error
//! class, which is not the sentence the model DOCUMENTS the error shape with — a shape's
//! documentation describes the condition the fault stands for, and a client reading the
//! message reads the service's own text. For `ServerlessCacheNotUnderMigrationFault` that
//! sentence is wholly fixed, carrying nothing of the request or of the store, and every
//! operation that answers the fault for a serverless cache words it the same way. Beside it,
//! the contrast case: `ServerlessCacheNotFoundFault`'s sentence has a variable part, the name
//! as the request spelled it, between two halves of fixed text.
//!
//! The rows span what the rule generalises over: every operation of this service that answers
//! the not-under-migration fault for a serverless cache (`StopMigration`, `StartMigration`,
//! `CompleteMigration`), and more than one cache name, so a sentence that quoted the request
//! would differ between rows. The spelling of the name is varied too, for the one sentence
//! that does carry it.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts:
//! the status, the `awsQuery` error code and the message of each refusal.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{assert_refusal, params, poll_until, Emulator, REGION};

/// The sentence AWS answers for `ServerlessCacheNotUnderMigrationFault`, written out here
/// rather than read off the handler's constant: what is under test is the TEXT, so a suite
/// quoting the constant would pass whatever that constant said.
const NOT_UNDER_MIGRATION: &str = "Serverless cache not under migration.";

/// The operations that answer the fault for a serverless cache, with the member each of them
/// names the cache by — the one list, so a row cannot name an operation that does not refuse
/// this way.
const OPERATIONS: &[&str] = &["StopMigration", "StartMigration", "CompleteMigration"];

/// The names the caches of this suite are created under: more than one, so a message that
/// quoted the cache would differ between the rows.
const NAMES: &[&str] = &["idle-valkey-cache", "another-idle-cache"];

/// Create one serverless cache and read it back until the clock has settled it at `available`
/// with no migration — the state a cache no migration targets is in.
async fn available_cache(emulator: &Emulator, case: &str, name: &str) {
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[("ServerlessCacheName", name), ("Engine", "valkey")]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateServerlessCache must answer 200, got {} {}",
        created.status, created.body
    );
    let settled = poll_until(
        emulator,
        REGION,
        case,
        "the new cache settling at available",
        "DescribeServerlessCaches",
        &params(&[("ServerlessCacheName", name)]),
        |reply| reply.text("Status") == Some(state::SERVERLESS_STATUS_AVAILABLE),
    )
    .await;
    assert_eq!(
        settled.text("Migration/Status"),
        None,
        "case {case:?}: the new cache must carry no migration, got {}",
        settled.body
    );
}

/// RULE: a migration operation on an available serverless cache that no migration targets is
/// refused 400 `ServerlessCacheNotUnderMigrationFault` carrying the sentence the service
/// answers for that class — fixed text, the same for every operation and every cache.
#[tokio::test]
async fn the_not_under_migration_refusal_carries_the_services_own_sentence() {
    for name in NAMES {
        let emulator = Emulator::new();
        available_cache(&emulator, name, name).await;
        for operation in OPERATIONS {
            let case = format!("{operation} on {name}");
            let refused = emulator
                .call(operation, &params(&[("ServerlessCacheName", name)]))
                .await;
            assert_refusal(
                &case,
                &refused,
                400,
                "ServerlessCacheNotUnderMigrationFault",
                NOT_UNDER_MIGRATION,
            );
            assert!(
                !refused.error_message().contains(name),
                "case {case:?}: the sentence is wholly fixed text, so it names no cache of the \
                 request, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// RULE (the contrast): the not-found sentence of the same operations DOES carry a value — the
/// `ServerlessCacheName` as the request spelled it — between its two halves of fixed text, so
/// the two refusals are told apart by what each of them quotes.
#[tokio::test]
async fn the_not_found_refusal_quotes_the_name_the_request_spelled() {
    let emulator = Emulator::new();
    // A cache the account holds, to show the not-found answer is about the name asked for and
    // not about an empty store.
    available_cache(&emulator, "a cache the account holds", NAMES[0]).await;
    // The spellings a request may name an absent cache by, including one carrying upper case:
    // a serverless cache "name is stored as a lowercase string", so the name is resolved
    // lowercased while the SENTENCE quotes it as the request wrote it.
    for asked in ["no-such-cache", "No-Such-Cache"] {
        for operation in OPERATIONS {
            let case = format!("{operation} on {asked}");
            let refused = emulator
                .call(operation, &params(&[("ServerlessCacheName", asked)]))
                .await;
            assert_refusal(
                &case,
                &refused,
                404,
                "ServerlessCacheNotFoundFault",
                &format!("Serverless cache with name {asked} not found."),
            );
        }
    }
}
