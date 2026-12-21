// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusals ElastiCache words about a CLASS rather than about one
//! resource: a serverless cache that is not in a usable status, a serverless cache snapshot
//! name the account already holds, and a reset that says twice what it resets.
//!
//! The rule under test: where the refusal is about the state a resource class has to be in,
//! or about two members that cannot be sent together, the sentence states just that — the
//! whole text is fixed, naming neither the resource the request asked for nor the status it
//! found it in — so a client branching on the message reads the same sentence whatever it
//! asked for, and every operation that applies the rule words it the same way.
//!
//! * `InvalidServerlessCacheStateFault` is answered by every operation that holds a
//!   serverless cache to its settled, usable status, in one sentence;
//! * `ServerlessCacheSnapshotAlreadyExistsFault` is answered by every operation that mints
//!   a serverless cache snapshot, in one sentence that states the remedy and echoes no name;
//! * `ResetCacheParameterGroup` takes exactly one of `ResetAllParameters` and
//!   `ParameterNameValues`, and a request where both say what to reset is refused
//!   `InvalidParameterCombination` naming the two members and nothing of the list.
//!
//! The tests are tables: the rows span the operation the refusal comes from, the status the
//! cache is held in, the letter case and length of the name a second mint sends, and the
//! number of parameter names a reset carries beside the flag.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, with the shared `harness` request builder and XML reader. The expected sentences
//! are written out here on purpose: a test that built them from the same constant the
//! handler reads would pass whatever that constant said.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{
    assert_refusal, hold_pending_changes, params, poll_until, settle_pending_changes, Emulator,
    Reply, REGION,
};

/// How ElastiCache refuses an operation on a serverless cache that is not available: wholly
/// fixed text, naming neither the cache nor the status it is in.
const CACHE_NOT_AVAILABLE: &str =
    "Serverless cache is not in an available state to perform the requested action.";

/// How ElastiCache refuses a serverless cache snapshot name the account already holds:
/// wholly fixed text with the remedy, and no name in it.
const SNAPSHOT_NAME_TAKEN: &str =
    "A serverless cache snapshot with the specified name already exists. Please choose a \
     different name.";

/// How ElastiCache refuses a reset that says twice what it resets: wholly fixed text naming
/// the two members that cannot be sent together.
const BOTH_WAYS_OF_RESETTING: &str =
    "May not specify both ResetAllParameters and a list of parameters to reset.";

/// Create one serverless cache and answer with the create's reply.
async fn create_cache(emulator: &Emulator, name: &str) -> Reply {
    let reply = emulator
        .call(
            "CreateServerlessCache",
            &params(&[("ServerlessCacheName", name), ("Engine", state::ENGINE_VALKEY)]),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "the cache {name} must be created, got {} {}",
        reply.status, reply.body
    );
    reply
}

/// The operations that hold a serverless cache to its settled, usable status, each with the
/// form pairs it needs beside the cache's name.
fn state_gated_calls(name: &str) -> Vec<(String, Vec<(String, String)>)> {
    let snapshot_name = format!("{name}-final");
    vec![
        (
            "DeleteServerlessCache".to_string(),
            params(&[("ServerlessCacheName", name)]),
        ),
        (
            "ModifyServerlessCache".to_string(),
            params(&[
                ("ServerlessCacheName", name),
                ("Description", "a change this status does not take"),
            ]),
        ),
        (
            "CreateServerlessCacheSnapshot".to_string(),
            params(&[
                ("ServerlessCacheSnapshotName", snapshot_name.as_str()),
                ("ServerlessCacheName", name),
            ]),
        ),
        (
            "PrepareMigration".to_string(),
            params(&[
                ("ServerlessCacheName", name),
                ("CustomerNodeEndpointList.member.1.Address", "10.0.0.4"),
                ("CustomerNodeEndpointList.member.1.Port", "6379"),
            ]),
        ),
        (
            "StartMigration".to_string(),
            params(&[("ServerlessCacheName", name)]),
        ),
    ]
}

#[tokio::test]
async fn a_cache_that_is_not_available_is_refused_in_one_sentence() {
    // The axis: the status the cache is held in — the one a create leaves it in, and the
    // one a delete leaves it in — and the operation the request asks for.
    let emulator = Emulator::new();

    // A cache inside its create span: the clock owes it `available`, and the suite holds it
    // where the gate is rather than racing that span.
    create_cache(&emulator, "creating-cache").await;
    hold_pending_changes(&emulator);
    for (action, request) in state_gated_calls("creating-cache") {
        let case = format!("{action} on a cache inside its create span");
        let refused = emulator.call(&action, &request).await;
        assert_refusal(
            &case,
            &refused,
            400,
            "InvalidServerlessCacheStateFault",
            CACHE_NOT_AVAILABLE,
        );
    }

    // A cache on its way out: the delete that started its removal left it `deleting`, and
    // the removal the clock owes it is held out of reach while the table runs.
    create_cache(&emulator, "doomed-cache").await;
    settle_pending_changes(&emulator);
    let deleted = emulator
        .call(
            "DeleteServerlessCache",
            &params(&[("ServerlessCacheName", "doomed-cache")]),
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "the delete must be accepted, got {} {}",
        deleted.status, deleted.body
    );
    hold_pending_changes(&emulator);
    for (action, request) in state_gated_calls("doomed-cache") {
        let case = format!("{action} on a cache on its way out");
        let refused = emulator.call(&action, &request).await;
        assert_refusal(
            &case,
            &refused,
            400,
            "InvalidServerlessCacheStateFault",
            CACHE_NOT_AVAILABLE,
        );
    }
}

/// A 64-character snapshot name: `ServerlessCacheSnapshotName` "must be between 1 and 255
/// characters", so a long name collides exactly as a short one does.
const LONG_SNAPSHOT_NAME: &str = "a-serverless-cache-snapshot-name-of-sixty-four-characters-exactl";

#[tokio::test]
async fn a_serverless_snapshot_name_the_account_holds_is_refused_in_one_sentence() {
    let emulator = Emulator::new();
    create_cache(&emulator, "source-cache").await;
    // A snapshot is copied from a cache in its settled status; the clock owes the new cache
    // that status from the call that created it.
    settle_pending_changes(&emulator);

    // The axis: the name a first mint took, and how the colliding request spells it — a
    // snapshot name "is stored as a lowercase string", so a name in another case is the
    // same snapshot.
    let rows: &[(&str, &str, &str)] = &[
        ("the same name again", "taken-name", "taken-name"),
        ("the same name shouted", "cased-name", "CASED-NAME"),
        ("a long name in mixed case", LONG_SNAPSHOT_NAME, LONG_SNAPSHOT_NAME),
    ];

    for (case, first, second) in rows {
        let taken = emulator
            .call(
                "CreateServerlessCacheSnapshot",
                &params(&[
                    ("ServerlessCacheSnapshotName", first),
                    ("ServerlessCacheName", "source-cache"),
                ]),
            )
            .await;
        assert_eq!(
            taken.status, 200,
            "case {case:?}: the first snapshot must be taken, got {} {}",
            taken.status, taken.body
        );
        settle_pending_changes(&emulator);

        // Every operation of this service that MINTS a serverless cache snapshot is held
        // to the same rule, in the same words: the create, the copy, and the final
        // snapshot a delete takes.
        let mints: [(&str, Vec<(String, String)>); 3] = [
            (
                "CreateServerlessCacheSnapshot",
                params(&[
                    ("ServerlessCacheSnapshotName", second),
                    ("ServerlessCacheName", "source-cache"),
                ]),
            ),
            (
                "CopyServerlessCacheSnapshot",
                params(&[
                    ("SourceServerlessCacheSnapshotName", first),
                    ("TargetServerlessCacheSnapshotName", second),
                ]),
            ),
            (
                "DeleteServerlessCache",
                params(&[
                    ("ServerlessCacheName", "source-cache"),
                    ("FinalSnapshotName", second),
                ]),
            ),
        ];
        for (action, request) in mints {
            let refused = emulator.call(action, &request).await;
            assert_refusal(
                &format!("{action} with {case}"),
                &refused,
                400,
                "ServerlessCacheSnapshotAlreadyExistsFault",
                SNAPSHOT_NAME_TAKEN,
            );
        }

        // The refused mints changed nothing: the snapshot the first create took is still
        // the only one under that name, and the cache a refused delete named is still
        // there.
        let stored_first = first.to_ascii_lowercase();
        let read = emulator
            .call(
                "DescribeServerlessCacheSnapshots",
                &params(&[("ServerlessCacheSnapshotName", second)]),
            )
            .await;
        assert_eq!(
            read.all("ServerlessCacheSnapshotName"),
            vec![stored_first.as_str()],
            "case {case:?}: the stored snapshot must be the one the first create took, got {}",
            read.body
        );
        let cache = poll_until(
            &emulator,
            REGION,
            case,
            "the source cache still being reported",
            "DescribeServerlessCaches",
            &params(&[("ServerlessCacheName", "source-cache")]),
            |reply| reply.text("Status") == Some(state::SERVERLESS_STATUS_AVAILABLE),
        )
        .await;
        assert_eq!(
            cache.text("ServerlessCacheName"),
            Some("source-cache"),
            "case {case:?}: the refused delete must leave the cache in place, got {}",
            cache.body
        );
    }
}

/// `ResetCacheParameterGroup` for `group`, naming `names` beside whatever `extra` sends.
///
/// `ParameterNameValueList`'s member carries the `xmlName` `ParameterNameValue`, which is
/// what an `awsQuery` client indexes the names under.
async fn reset_with(
    emulator: &Emulator,
    group: &str,
    names: &[&str],
    extra: &[(&str, &str)],
) -> Reply {
    let mut form = params(&[("CacheParameterGroupName", group)]);
    form.extend(params(extra));
    for (index, name) in names.iter().enumerate() {
        let position = index + 1;
        form.push((
            format!("ParameterNameValues.ParameterNameValue.{position}.ParameterName"),
            (*name).to_string(),
        ));
    }
    emulator.call("ResetCacheParameterGroup", &form).await
}

#[tokio::test]
async fn a_reset_that_says_twice_what_it_resets_names_both_members() {
    let emulator = Emulator::new();
    // Two groups of different engine catalogs, so the sentence is shown to be the rule's
    // rather than one family's. The families are ones
    // `CacheParameterGroupFamily` publishes (`state::PARAMETER_GROUP_FAMILIES`).
    for (group, family) in [("both-redis", "redis7"), ("both-memcached", "memcached1.6")] {
        let created = emulator
            .call(
                "CreateCacheParameterGroup",
                &params(&[
                    ("CacheParameterGroupName", group),
                    ("CacheParameterGroupFamily", family),
                    ("Description", "a group the combination rule judges"),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "the group {group} must be created, got {} {}",
            created.status, created.body
        );
    }

    // The axis: the group's family, how many names arrive beside the flag, and how the
    // flag is spelled — `xsd:boolean` takes `1` for true as well as `true`.
    let rows: &[(&str, &str, &[&str], &str)] = &[
        ("one name on a redis group", "both-redis", &["timeout"], "true"),
        (
            "three names on a redis group",
            "both-redis",
            &["timeout", "maxmemory-policy", "slowlog-max-len"],
            "true",
        ),
        (
            "one name on a memcached group",
            "both-memcached",
            &["chunk_size"],
            "true",
        ),
        (
            "the flag spelled as the numeral",
            "both-memcached",
            &["chunk_size"],
            "1",
        ),
    ];

    for (case, group, names, flag) in rows {
        let refused = reset_with(&emulator, group, names, &[("ResetAllParameters", flag)]).await;
        assert_refusal(
            case,
            &refused,
            400,
            "InvalidParameterCombination",
            BOTH_WAYS_OF_RESETTING,
        );
    }

    // Each member ALONE says what to reset, and both of those requests are served: the
    // sentence above is about the two arriving together.
    let all = reset_with(&emulator, "both-redis", &[], &[("ResetAllParameters", "true")]).await;
    assert_eq!(
        all.status, 200,
        "a reset of the whole group must be served, got {} {}",
        all.status, all.body
    );
    let named = reset_with(&emulator, "both-redis", &["timeout"], &[]).await;
    assert_eq!(
        named.status, 200,
        "a reset naming one parameter must be served, got {} {}",
        named.status, named.body
    );
}
