// SPDX-License-Identifier: CC0-1.0

//! What a configuration recorder records when ONE of the resources it is observing cannot
//! be read.
//!
//! The rule under test: Config records what its recorder OBSERVED. Every resource the
//! recorder could read is recorded as the configuration item that resource owes, and a
//! resource whose own read the owning service could not answer is simply not spoken about
//! by that observation — no item is recorded for it, because an item assembled from a read
//! that failed would record a state the resource was never in, and it is not reported gone
//! either, because nothing that was read says whether it is still there. One resource
//! nothing can be read about therefore costs that resource's recording and no other's.
//!
//! Why it matters: an account's resources are read one by one behind one listing, so in any
//! account that is being used, one resource of a type is routinely unreadable — it was
//! deleted between the listing and the read, or a policy in force on it denies a read of one
//! of its features. A recorder that gave up the whole type for it would record nothing at
//! all for an account that is recording, and would report a healthy recorder while doing so:
//! every read of a configuration item then answers as it would for a resource that never
//! existed, and a client polling for the first item of a resource it has just created waits
//! for ever.
//!
//! Two readings of the same rule are pinned here:
//!
//! * the WRITE, over the store itself, as a table whose rows differ along the resource type
//!   observed, whether the observation spoke about every resource of the type or about named
//!   ones only, and whether the unreadable resource had already been recorded;
//! * the whole path, over Config and Amazon S3 mounted on one engine, where the unreadable
//!   resource is made so the way a client can make it so — the bucket's own policy denies
//!   the tag read — and the recorder's own pass is what has to record the bucket beside it.
//!   The read it is asserted through is `ListDiscoveredResources`, which reports the
//!   inventory of a TYPE, so what it answers is what the recorder observed for the whole
//!   type rather than a read of one named resource.
//!
//! Nothing here asserts on elapsed time: every wait polls the CONDITION under a generous
//! deadline.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    service_state, DiscoveredResourceEntry, ObservedResources, RecorderEntry, RecorderStatusEntry,
    CHANGE_TYPE_DELETE, S3_BUCKET_RESOURCE_TYPE, SQS_QUEUE_RESOURCE_TYPE,
};

use crate::config_recorded_resource_compliance::{Emulator, ACCOUNT_ID};

/// The recorder the store-level rows hold.
const RECORDER_NAME: &str = "unreadable-resource-recorder";

/// The read the whole-path rule is asserted through: "returns a list of resource
/// identifiers for the specified resource types" (`ListDiscoveredResources`), which is the
/// inventory of a TYPE and not a read of one named resource.
const DISCOVERED: &str = "ListDiscoveredResources";

/// The error Amazon S3 answers a read its own policy denies, which is what makes a bucket
/// feature unreadable in the whole-path test.
const ACCESS_DENIED: &str = "AccessDenied";

/// How long a poll waits for the recording the clock owes. A pass falls due a fraction of a
/// second after the call that makes it due, so this is many passes' worth of slack and not a
/// span any assertion depends on: every wait ends on its CONDITION, and the budget is there
/// only so a wedged emulator fails instead of hanging.
const RECORDED_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// One observation of a resource as the recorder's read of the owning service hands it
/// over: the state it found, captured at `at`.
fn observed(
    resource_type: &str,
    resource_id: &str,
    configuration: &str,
    at: SystemTime,
) -> DiscoveredResourceEntry {
    DiscoveredResourceEntry {
        resource_type: resource_type.to_string(),
        resource_id: resource_id.to_string(),
        resource_name: Some(resource_id.to_string()),
        configuration: Some(configuration.to_string()),
        first_recorded_at: Some(at),
        last_recorded_at: Some(at),
        ..DiscoveredResourceEntry::default()
    }
}

/// A store holding one customer managed recorder that is RECORDING every supported resource
/// type, reached the way a handler reaches it.
fn recording_store(
    engine: &Arc<engine::InMemoryEngine>,
    started_at: SystemTime,
) -> ::engine::ServiceState<
    service_com_amazonaws_configservice_starlingdoveservice::state::ComAmazonawsConfigserviceStarlingdoveserviceState,
> {
    let state = service_state(&**engine).expect("the test engine is the shared engine");
    {
        let mut store = state.lock();
        let arn = format!("arn:aws:config:us-west-2:{ACCOUNT_ID}:config-recorder/{RECORDER_NAME}");
        store.recorders.insert(
            RECORDER_NAME.to_string(),
            RecorderEntry {
                name: RECORDER_NAME.to_string(),
                arn: arn.clone(),
                ..RecorderEntry::default()
            },
        );
        let mut status = RecorderStatusEntry::new(RECORDER_NAME, &arn);
        status.note_started(started_at);
        store
            .recorder_status
            .insert(RECORDER_NAME.to_string(), status);
    }
    state
}

/// Whether the SCOPE of an observation is every resource of the type or the named ones
/// only — the two writes behind a recording pass and a read about named resources.
#[derive(Debug, Clone, Copy)]
enum Scope {
    WholeType,
    NamedKeys,
}

/// One row of the store-level table.
struct Row {
    case: &'static str,
    resource_type: &'static str,
    scope: Scope,
    /// Whether the resource that goes unread had already been recorded when it did.
    recorded_before: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a queue whose attributes cannot be read, beside queues that can",
            resource_type: SQS_QUEUE_RESOURCE_TYPE,
            scope: Scope::WholeType,
            recorded_before: true,
        },
        Row {
            case: "a bucket whose tags cannot be read, beside buckets that can",
            resource_type: S3_BUCKET_RESOURCE_TYPE,
            scope: Scope::WholeType,
            recorded_before: true,
        },
        Row {
            case: "a read about NAMED queues, one of them unreadable",
            resource_type: SQS_QUEUE_RESOURCE_TYPE,
            scope: Scope::NamedKeys,
            recorded_before: true,
        },
        Row {
            case: "a queue unreadable the first time it is ever observed",
            resource_type: SQS_QUEUE_RESOURCE_TYPE,
            scope: Scope::WholeType,
            recorded_before: false,
        },
        Row {
            case: "a bucket unreadable the first time it is ever observed",
            resource_type: S3_BUCKET_RESOURCE_TYPE,
            scope: Scope::NamedKeys,
            recorded_before: false,
        },
    ]
}

/// The id of each resource a row observes, by the part it plays.
fn resource_id(resource_type: &str, part: &str) -> String {
    match resource_type {
        SQS_QUEUE_RESOURCE_TYPE => {
            format!("https://localhost/{ACCOUNT_ID}/{part}-queue")
        }
        _ => format!("{part}-bucket"),
    }
}

/// Record `found` and `unread` as one observation of `resource_type`, in the row's scope.
fn record(
    store: &mut service_com_amazonaws_configservice_starlingdoveservice::state::ComAmazonawsConfigserviceStarlingdoveserviceState,
    row: &Row,
    spoken_for: &BTreeSet<String>,
    found: Vec<DiscoveredResourceEntry>,
    unread: BTreeSet<String>,
    at: SystemTime,
) -> Vec<service_com_amazonaws_configservice_starlingdoveservice::state::RecordedItemChange> {
    let observation = ObservedResources {
        read: found,
        unread,
    };
    match row.scope {
        Scope::WholeType => store.record_observed(row.resource_type, observation, at),
        Scope::NamedKeys => {
            store.record_observed_keys(row.resource_type, spoken_for, observation, at)
        }
    }
}

#[test]
fn one_unreadable_resource_costs_only_its_own_recording() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let first_at = started_at + Duration::from_secs(7);
    let second_at = first_at + Duration::from_secs(11);

    for row in rows() {
        let case = row.case;
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let state = recording_store(&engine, started_at);
        let mut store = state.lock();

        let readable = resource_id(row.resource_type, "readable");
        let unreadable = resource_id(row.resource_type, "unreadable");
        let removed = resource_id(row.resource_type, "removed");
        let spoken_for: BTreeSet<String> = [&readable, &unreadable, &removed]
            .into_iter()
            .cloned()
            .collect();

        // What the account held when every resource could still be read: the first
        // observation records an item for each. The row that makes its unreadable resource
        // unreadable from the very start leaves it out of this one, so it has never been
        // recorded.
        let mut first: Vec<DiscoveredResourceEntry> = vec![
            observed(row.resource_type, &readable, r#"{"state":"first"}"#, first_at),
            observed(row.resource_type, &removed, r#"{"state":"first"}"#, first_at),
        ];
        if row.recorded_before {
            first.push(observed(
                row.resource_type,
                &unreadable,
                r#"{"state":"first"}"#,
                first_at,
            ));
        }
        let recorded = record(
            &mut store,
            &row,
            &spoken_for,
            first,
            BTreeSet::new(),
            first_at,
        );
        let want_first = if row.recorded_before { 3 } else { 2 };
        assert_eq!(
            recorded.len(),
            want_first,
            "case {case:?}: the first observation records one item per resource it read, \
             expected {want_first}, got {recorded:?}"
        );

        // The observation under test: one resource read in a NEW state, one whose own read
        // could not be answered, and one the observation spoke about and did not see at all.
        let unread: BTreeSet<String> = [unreadable.clone()].into_iter().collect();
        let changes = record(
            &mut store,
            &row,
            &spoken_for,
            vec![observed(
                row.resource_type,
                &readable,
                r#"{"state":"second"}"#,
                second_at,
            )],
            unread,
            second_at,
        );

        // The resource that WAS read is recorded, whatever became of the one beside it.
        let held = store
            .discovered_resources
            .get(&(row.resource_type.to_string(), readable.clone()));
        assert_eq!(
            held.and_then(|entry| entry.configuration.as_deref()),
            Some(r#"{"state":"second"}"#),
            "case {case:?}: the resource the observation READ is recorded in the state it \
             found, got {held:?}"
        );
        assert!(
            held.is_some_and(|entry| entry.deleted_at.is_none()),
            "case {case:?}: the resource the observation read is not gone, got {held:?}"
        );

        // The resource it could not read keeps exactly what the inventory held for it: the
        // item recorded before, or no item at all — never an item assembled from a read that
        // failed, and never a deletion.
        let unread_held = store
            .discovered_resources
            .get(&(row.resource_type.to_string(), unreadable.clone()));
        let want_unread = row.recorded_before.then_some(r#"{"state":"first"}"#);
        assert_eq!(
            unread_held.and_then(|entry| entry.configuration.as_deref()),
            want_unread,
            "case {case:?}: the resource the observation could not read keeps the item it \
             held, expected {want_unread:?}, got {unread_held:?}"
        );
        assert!(
            unread_held.is_none_or(|entry| entry.deleted_at.is_none()),
            "case {case:?}: a resource that could not be read is not reported gone, got \
             {unread_held:?}"
        );
        assert!(
            changes
                .iter()
                .all(|change| change.resource_id != unreadable),
            "case {case:?}: a resource that could not be read owes no configuration item, \
             got {changes:?}"
        );

        // And the resource the observation DID speak about and did not see is gone: an
        // unreadable neighbour does not hold back the deletion the observation observed.
        let removed_held = store
            .discovered_resources
            .get(&(row.resource_type.to_string(), removed.clone()));
        assert!(
            removed_held.is_some_and(|entry| entry.deleted_at == Some(second_at)),
            "case {case:?}: a resource the observation spoke about and did not see is \
             recorded as gone, got {removed_held:?}"
        );
        assert!(
            changes.iter().any(|change| change.resource_id == removed
                && change.change_type == CHANGE_TYPE_DELETE),
            "case {case:?}: the deletion is a configuration item the observation recorded, \
             got {changes:?}"
        );
    }
}

/// The ids `ListDiscoveredResources` reports for `resource_type`, through Config's own API.
async fn discovered(emulator: &Emulator, case: &str, resource_type: &str) -> Vec<String> {
    let answered = emulator
        .config(DISCOVERED, &json!({ "resourceType": resource_type }))
        .await;
    answered["resourceIdentifiers"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected resourceIdentifiers in {answered}"))
        .iter()
        .filter_map(|identifier| identifier["resourceId"].as_str().map(ToString::to_string))
        .collect()
}

/// Poll the inventory of `resource_type` until it reports every id in `want`, and answer
/// what it then reported.
///
/// Polls the CONDITION rather than sleeping a span, and fails only at
/// [`RECORDED_DEADLINE`], naming what the read last answered.
async fn await_discovered(
    emulator: &Emulator,
    case: &str,
    resource_type: &str,
    want: &[&str],
) -> Vec<String> {
    let deadline = Instant::now() + RECORDED_DEADLINE;
    loop {
        let reported = discovered(emulator, case, resource_type).await;
        if want
            .iter()
            .all(|wanted| reported.iter().any(|id| id == wanted))
        {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the running recorder to have discovered {want:?}, last \
             read {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The policy that denies EVERY principal a read of the bucket's tag set, which is how a
/// client makes one of a bucket's features unreadable: "an explicit deny ... overrides any
/// allows".
fn deny_tag_read(bucket: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DenyEveryTagRead",
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetBucketTagging",
            "Resource": format!("arn:aws:s3:::{bucket}"),
        }],
    })
}

#[tokio::test]
async fn a_bucket_that_cannot_be_read_leaves_the_others_recorded() {
    let case = "one bucket's tag read denied, two readable beside it";
    let unreadable = "unreadable-tag-read-bucket";
    let readable = ["readable-beside-unreadable", "second-readable-beside-it"];

    let emulator = Emulator::new();
    emulator.recording().await;
    for bucket in readable {
        emulator.create_bucket(bucket, &[("stage", "prod")]).await;
    }
    emulator.create_bucket(unreadable, &[]).await;
    emulator
        .s3()
        .put_bucket_policy()
        .bucket(unreadable)
        .policy(deny_tag_read(unreadable).to_string())
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: policying {unreadable} must succeed, got {error:?}")
        });

    // The premise of the case, asserted rather than assumed: Amazon S3 itself refuses the
    // tag read, for the account's own credential included, so the recorder cannot read that
    // bucket's tags.
    let refused = emulator
        .s3()
        .get_bucket_tagging()
        .bucket(unreadable)
        .send()
        .await
        .err()
        .unwrap_or_else(|| panic!("case {case:?}: a denied tag read must be refused"));
    assert_eq!(
        aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&refused),
        Some(ACCESS_DENIED),
        "case {case:?}: the denied read must be refused {ACCESS_DENIED}, got {refused:?}"
    );

    // The buckets that CAN be read are recorded by the recorder's own observation of the
    // type, and the one that cannot is not — no item is recorded from a read that failed.
    let reported = await_discovered(&emulator, case, S3_BUCKET_RESOURCE_TYPE, &readable).await;
    assert!(
        !reported.iter().any(|id| id == unreadable),
        "case {case:?}: no configuration item is recorded for a bucket whose feature could \
         not be read, got {reported:?}"
    );

    // And nothing the unread observations owed is lost: with the deny gone the read answers
    // again, and the bucket is recorded beside the others.
    let case = "the deny lifted";
    emulator
        .s3()
        .delete_bucket_policy()
        .bucket(unreadable)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: removing {unreadable}'s policy must succeed, got {error:?}")
        });
    let every_bucket = [readable[0], readable[1], unreadable];
    await_discovered(&emulator, case, S3_BUCKET_RESOURCE_TYPE, &every_bucket).await;
}
