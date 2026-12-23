// SPDX-License-Identifier: CC0-1.0

//! The members every `DataShare` of this service publishes, end to end over the
//! awsQuery wire: `DataShareId`, `ProducerNamespaceArn` and
//! `DataShareInternalType`.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`]), so each assertion is about what a client would
//! see: form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The RULE the tables assert, stated over every datashare rather than over one
//! recorded response: a datashare the SERVICE created carries, beside the
//! members the model snapshot declares, the numeric identifier the service
//! assigned it, the ARN of the namespace that PRODUCES it, and the internal kind
//! of share it is — and EVERY projection of that record reports all three, the
//! three reads and the five writes alike, identically and however often it is
//! read. A datashare created on a producer's DATABASE is no share the service
//! minted: it carries the producing namespace and nothing the service assigned.
//!
//! The three members are absent from the published model snapshot and are
//! declared by this crate from the overlay `smithy-model/local-additions.json`
//! (see `smithy-model/LOCAL-ADDITIONS.md` and
//! `src/ops/types/data_share_projections.rs`), so the last test pins that
//! declaration against the snapshot itself: everything the overlay restates must
//! still BE what the snapshot declares, and the only members it may add are
//! these three.
//!
//! The clock is STOPPED between the advances, so a case that reads a datashare in
//! its transient status reads it in that status however long the host takes over
//! the calls, and nothing here waits for a span to pass.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_db_revision_patch_revision::shapes_of;
use crate::cluster_lifecycle::{Answer, Emulator};
use crate::namespace_registration::{provisioned, register, settle};
use crate::namespace_registration_data_shares::{available_namespace, shares, value};

/// The three members this crate declares itself, which the snapshot does not.
const LOCAL_MEMBERS: [&str; 3] = [
    "DataShareId",
    "ProducerNamespaceArn",
    "DataShareInternalType",
];

/// The shape the overlay restates with those members.
const DATA_SHARE_SHAPE: &str = "com.amazonaws.redshift#DataShare";

/// The consumer accounts the rows register their namespaces to: two example
/// account ids and the emulator's own, so the rule is driven over more than one
/// consumer.
const CONSUMERS: [&str; 3] = ["111122223333", "444455556666", "000000000000"];

/// Read the datashares of one producer namespace.
async fn for_producer(emulator: &Emulator, producer_arn: &str) -> Answer {
    emulator
        .call(
            "DescribeDataSharesForProducer",
            &[("ProducerArn", producer_arn)],
        )
        .await
}

/// Assert the three members on ONE datashare block: the identifier is a number
/// the service assigned, the producing namespace is `producer_arn`, and the
/// internal kind is the one a Data-Catalog registration creates.
fn assert_published_members(case: &str, share: &str, producer_arn: &str) -> String {
    let data_share_id = value(share, "DataShareId").unwrap_or_default();
    assert!(
        !data_share_id.is_empty()
            && data_share_id.chars().all(|digit| digit.is_ascii_digit())
            && data_share_id != "0",
        "case {case}: expected the identifier the service assigned the share, got \
         {data_share_id:?} in {share}"
    );
    assert_eq!(
        value(share, "ProducerNamespaceArn").as_deref(),
        Some(producer_arn),
        "case {case}: expected the producing namespace's ARN, got {:?}",
        value(share, "ProducerNamespaceArn")
    );
    assert_eq!(
        value(share, "DataShareInternalType").as_deref(),
        Some(state::REGISTRATION_DATA_SHARE_INTERNAL_TYPE),
        "case {case}: expected the internal kind of a Data-Catalog share, got {:?}",
        value(share, "DataShareInternalType")
    );
    data_share_id
}

/// The ONE datashare of `producer_arn` the read `answer` reported.
fn only_share(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    let reported = shares(answer);
    assert_eq!(
        reported.len(),
        1,
        "case {case}: expected exactly one datashare, got {reported:?} in body {}",
        answer.body
    );
    reported[0].clone()
}

/// Every datashare the service created publishes the three members, on every read
/// that projects it and on every write that answers with it.
///
/// The rows differ along what the rule generalises over: the namespace that
/// produces the share, the consumer account it is registered to, and the
/// operation the share is read or written through.
#[tokio::test]
async fn every_projection_of_a_service_created_datashare_publishes_its_own_members() {
    let emulator = Emulator::new();

    let mut assigned: Vec<String> = Vec::new();
    for (index, consumer) in CONSUMERS.iter().copied().enumerate() {
        let cluster_identifier = format!("dsmembers-{index}");
        let case = format!("the namespace of {cluster_identifier} registered to {consumer}");
        let producer_arn = available_namespace(&emulator, &cluster_identifier).await;
        let registered = register(&emulator, &provisioned(&cluster_identifier), consumer).await;
        assert_eq!(
            registered.status, 200,
            "case {case}: expected the registration to answer 200, got {} with body {}",
            registered.status, registered.body
        );
        settle(&emulator);

        // The read the issue was filed about, and the two other reads that
        // project the same record.
        let produced = for_producer(&emulator, &producer_arn).await;
        let share = only_share(&case, &produced);
        let data_share_id = assert_published_members(&case, &share, &producer_arn);
        assigned.push(data_share_id.clone());

        let data_share_arn = value(&share, "DataShareArn").unwrap_or_default();
        assert!(
            !data_share_arn.is_empty(),
            "case {case}: expected the datashare to carry its own ARN, got {share}"
        );

        let by_arn = emulator
            .call("DescribeDataShares", &[("DataShareArn", &data_share_arn)])
            .await;
        assert_eq!(
            assert_published_members(
                &format!("{case}, read by its ARN"),
                &only_share(&format!("{case}, read by its ARN"), &by_arn),
                &producer_arn,
            ),
            data_share_id,
            "case {case}: every read of one share reports the identifier it was assigned"
        );

        let for_consumer = emulator
            .call(
                "DescribeDataSharesForConsumer",
                &[("ConsumerArn", &producer_arn)],
            )
            .await;
        assert_eq!(
            for_consumer.status, 200,
            "case {case}: expected the consumer read to answer 200, got {} with body {}",
            for_consumer.status, for_consumer.body
        );

        // And every WRITE that answers with the datashare: the five of them, each
        // reporting the record as it stands afterwards.
        let writes: Vec<(&str, Vec<(&str, &str)>)> = vec![
            (
                "AuthorizeDataShare",
                vec![("ConsumerIdentifier", consumer)],
            ),
            (
                "AssociateDataShareConsumer",
                vec![("ConsumerArn", producer_arn.as_str())],
            ),
            (
                "DisassociateDataShareConsumer",
                vec![("ConsumerArn", producer_arn.as_str())],
            ),
            ("RejectDataShare", Vec::new()),
            (
                "DeauthorizeDataShare",
                vec![("ConsumerIdentifier", consumer)],
            ),
        ];
        for (action, extra) in writes {
            let mut params: Vec<(&str, &str)> = vec![("DataShareArn", &data_share_arn)];
            params.extend(extra.iter().copied());
            let answer = emulator.call(action, &params).await;
            assert_eq!(
                answer.status, 200,
                "case {case} through {action}: expected 200, got {} with body {}",
                answer.status, answer.body
            );
            // A write answers the datashare UNWRAPPED, so the envelope itself is
            // the record's block.
            assert_eq!(
                assert_published_members(
                    &format!("{case} through {action}"),
                    &answer.body,
                    &producer_arn,
                ),
                data_share_id,
                "case {case} through {action}: expected the identifier the share was assigned"
            );
        }
    }

    // Each share got an identifier of its OWN: a value that was not assigned per
    // share would be the same for every one of them.
    let mut distinct = assigned.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        assigned.len(),
        "case the identifiers of every share: expected one per datashare, got {assigned:?}"
    );
}

/// A datashare created on the producer's DATABASE is no share the service minted:
/// it publishes the namespace that produces it and nothing the service assigned.
///
/// The rows differ along the datashare: two shares of one namespace, named the
/// way a `CREATE DATASHARE` names one.
#[tokio::test]
async fn a_datashare_the_service_did_not_create_publishes_no_identifier_of_its_own() {
    let emulator = Emulator::new();
    let producer_arn = available_namespace(&emulator, "dsmembers-database").await;

    for name in ["sales", "marketing_q3"] {
        let data_share_arn = format!(
            "{}/{name}",
            producer_arn.replace(":namespace:", ":datashare:")
        );
        let store = state::service_state(&*emulator.engine).expect("the Redshift store");
        store.lock().data_shares.push(state::StoredDataShare {
            data_share_arn: Some(data_share_arn.clone()),
            producer_arn: Some(producer_arn.clone()),
            producer_namespace_arn: Some(producer_arn.clone()),
            ..state::StoredDataShare::default()
        });

        let read = emulator
            .call("DescribeDataShares", &[("DataShareArn", &data_share_arn)])
            .await;
        let share = only_share(name, &read);
        assert_eq!(
            value(&share, "ProducerNamespaceArn").as_deref(),
            Some(producer_arn.as_str()),
            "case {name}: expected the producing namespace's ARN, got {:?}",
            value(&share, "ProducerNamespaceArn")
        );
        for member in ["DataShareId", "DataShareInternalType"] {
            assert_eq!(
                value(&share, member),
                None,
                "case {name}: a share the service did not create publishes no {member}, got {:?}",
                value(&share, member)
            );
        }
    }
}

/// The overlay model restates the snapshot's `DataShare` exactly, and differs
/// from it by exactly the three members AWS answers with and the snapshot does
/// not declare.
///
/// This is the guard on the overlay (see `smithy-model/LOCAL-ADDITIONS.md`): a
/// snapshot refreshed with those members, with a member the overlay does not
/// restate, or with a changed target, fails here — and the local declaration
/// should then give way to the modelled shape.
#[test]
fn the_overlay_restates_the_snapshots_data_share_shape() {
    let snapshot =
        shapes_of("smithy-model/com-amazonaws-redshift-redshiftserviceversion20121201.json");
    let overlay = shapes_of("smithy-model/local-additions.json");

    let members_of = |shapes: &serde_json::Map<String, serde_json::Value>| {
        shapes[DATA_SHARE_SHAPE]["members"]
            .as_object()
            .expect("DataShare declares members")
            .clone()
    };
    let snapshot_members = members_of(&snapshot);
    let overlay_members = members_of(&overlay);

    // Every member the snapshot declares is restated, at the SAME target: the
    // overlay generates the five types this crate answers a datashare through, so
    // a member it dropped would leave the wire a member short.
    for (name, declared) in &snapshot_members {
        let restated = overlay_members.get(name).unwrap_or_else(|| {
            panic!("case {name}: the overlay must restate every member the snapshot declares")
        });
        assert_eq!(
            restated["target"], declared["target"],
            "case {name}: expected the overlay to target the shape the snapshot targets, got \
             {:?} against {:?}",
            restated["target"], declared["target"]
        );
    }

    // And it adds exactly the three.
    let mut added: Vec<&str> = overlay_members
        .keys()
        .filter(|name| !snapshot_members.contains_key(*name))
        .map(String::as_str)
        .collect();
    added.sort_unstable();
    let mut expected: Vec<&str> = LOCAL_MEMBERS.to_vec();
    expected.sort_unstable();
    assert_eq!(
        added, expected,
        "case the overlay's own members: expected exactly the members AWS answers with and the \
         snapshot omits, got {added:?}"
    );
}
