// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule: the refusal this service answers at a bounded store's
//! ceiling is composed in ONE place for both operations that can reach it — the common
//! `ValidationException` carrying NO `ErrorCode` member, at the 400 that shape's
//! `@httpError` declares, stating the ceiling the call was refused at and naming no member
//! of the request.
//!
//! The behaviour is not new: the branch used to be written out once per handler — the count
//! against the ceiling, the record of the refusal, the shape and the sentence — and this
//! suite is what holds the two handlers to one answer now that the four parts are composed
//! in one place (`backup_gateway::state::BoundedStore::admits_another`), as the sibling
//! `missing_resource_refusal_has_one_constructor` holds every operation that cannot resolve
//! a resource to one answer. A handler that stopped calling the shared constructor, or a
//! constructor that lost a part of the answer, fails here rather than in whichever operation
//! happens to be read next.
//!
//! The table spans the class the rule generalises over: every store of this service a
//! caller's own calls grow — the gateway store `CreateGateway` grows and the hypervisor
//! store `ImportHypervisorConfiguration` grows — each driven at its ceiling and, after one
//! record is deleted, one short of it, so what the rows differ in is the store, its ceiling,
//! the operation that grows it and the words its sentence names it by.
//!
//! Each sentence is written out HERE as a template filled from the ceiling constant, rather
//! than read off the code under test: a sentence is only pinned by a test that does not get
//! it from the code it is pinning, so re-wording the shared constructor has to fail here.
//! The ceiling itself is read off the crate, because the bound is the emulator's own and no
//! client depends on its value.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{BoundedStore, MAX_STORED_GATEWAYS, MAX_STORED_HYPERVISORS};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create_body, gateway_count, hypervisor_count,
    issued_activation_key,
};
use crate::gateway_server_association::message_of;
use crate::validation_census_names_every_cause::{
    fill_gateway_store, fill_hypervisor_store, source_files, src_dir,
};

/// The sentence this emulator states at a store ceiling, written out as the template it is
/// — the ceiling it refused at, what the store counts, and what to delete a record before
/// doing again — so that re-wording the one constructor fails in this suite.
fn stated_at_the_ceiling(ceiling: usize, records: &str, act: &str) -> String {
    format!(
        "This emulator stores at most {ceiling} {records} and already holds that many; \
         delete one before {act} another."
    )
}

/// How many records a store holds, read out of the store rather than off a response.
type Held = fn(&Arc<engine::InMemoryEngine>) -> usize;

/// What brings a store to its ceiling, through the state API rather than one request per
/// record: what a row drives is the handler's answer AT that store, not the operation that
/// filled it.
type Fill = fn(&Arc<engine::InMemoryEngine>);

/// The request that would write one more record, built from an activation key this service
/// really ISSUED — which only the create redeems, the import redeeming none — so what
/// refuses the call is the ceiling and nothing beside it.
type Body = fn(&str) -> Value;

/// One store of this service a caller's own calls grow, and everything a row needs to drive
/// the call that would grow it past the ceiling and to take the store back below it.
struct Row {
    case: &'static str,
    /// The operation that grows the store, as `X-Amz-Target` names it.
    operation: &'static str,
    body: Body,
    fill: Fill,
    held: Held,
    /// The ceiling the store is bounded at, read off the crate.
    ceiling: usize,
    /// What the sentence COUNTS, and what it says to delete a record before doing again.
    records: &'static str,
    act: &'static str,
    /// The listing that reports the records of this store, the member it reports them
    /// under, and the member carrying one record's ARN — which is also the member the
    /// accepted call reports its own minted record under.
    listing: &'static str,
    listed: &'static str,
    arn_member: &'static str,
    /// The operation that removes one record, so the remedy the sentence states can be
    /// driven rather than asserted in prose.
    delete: &'static str,
}

fn rows() -> [Row; 2] {
    [
        Row {
            case: "the gateway store at its ceiling",
            operation: "CreateGateway",
            body: |activation_key| {
                create_body("gw-at-the-ceiling", activation_key, &BTreeMap::new())
            },
            fill: fill_gateway_store,
            held: gateway_count,
            ceiling: MAX_STORED_GATEWAYS,
            records: "gateways",
            act: "creating",
            listing: "ListGateways",
            listed: "Gateways",
            arn_member: "GatewayArn",
            delete: "DeleteGateway",
        },
        Row {
            case: "the hypervisor store at its ceiling",
            operation: "ImportHypervisorConfiguration",
            // A `Host` inside the modelled `@length(min: 3, max: 128)`
            // (`smithy_query(query="shape",shape="Host")`), and no activation to redeem.
            body: |_activation_key| {
                json!({ "Name": "hv-at-the-ceiling", "Host": "198.51.100.202" })
            },
            fill: fill_hypervisor_store,
            held: hypervisor_count,
            ceiling: MAX_STORED_HYPERVISORS,
            records: "hypervisors",
            act: "importing",
            listing: "ListHypervisors",
            listed: "Hypervisors",
            arn_member: "HypervisorArn",
            delete: "DeleteHypervisor",
        },
    ]
}

/// RULE: a call that would write a record past the ceiling of the store it grows is refused
/// with the one answer this service composes for that condition — 400, the common
/// `ValidationException`, no `ErrorCode` member, and the sentence stating the ceiling and
/// naming no member — nothing is written, and the remedy that sentence states really works:
/// with one record deleted the very same call is served.
#[tokio::test]
async fn every_bounded_store_states_the_one_refusal_at_its_ceiling() {
    let engine = build_engine();
    let router = build_router(&engine);

    for row in rows() {
        let case = row.case;
        (row.fill)(&engine);
        assert_eq!(
            (row.held)(&engine),
            row.ceiling,
            "case {case:?}: the store must hold its ceiling before the refused call"
        );

        // Each attempt carries an activation of its own: a key is minted by the activation
        // handshake a deployed appliance makes and redeemed by one create.
        let refused = call(
            &router,
            row.operation,
            &(row.body)(&issued_activation_key(&router).await),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_deref(),
                refused.str_at("/ErrorCode")
            ),
            (400, Some("ValidationException"), None),
            "case {case:?}: {} at the ceiling must be refused with the common \
             ValidationException at 400 carrying no ErrorCode member, got {} {:?}",
            row.operation,
            refused.status,
            refused.body
        );
        assert_eq!(
            message_of(&refused),
            stated_at_the_ceiling(row.ceiling, row.records, row.act),
            "case {case:?}: the refusal must state the one sentence this service composes \
             for a store ceiling, got {:?}",
            refused.body
        );
        assert_eq!(
            (row.held)(&engine),
            row.ceiling,
            "case {case:?}: a refused call must write no record"
        );

        // The remedy the sentence states, driven: one record deleted takes the store one
        // short of its ceiling, where the same call is served and mints a record of its own.
        let page = call(&router, row.listing, &json!({ "MaxResults": 1 })).await;
        let deletable = page
            .body
            .pointer(&format!("/{}/0/{}", row.listed, row.arn_member))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} must report a record of the filled store, got {:?}",
                    row.listing, page.body
                )
            })
            .to_string();
        let delete_body = Value::Object(
            [(row.arn_member.to_string(), Value::String(deletable))]
                .into_iter()
                .collect(),
        );
        let deleted = call(&router, row.delete, &delete_body).await;
        assert_eq!(
            (deleted.status, (row.held)(&engine)),
            (200, row.ceiling - 1),
            "case {case:?}: {} must remove the one record, got {} {:?}",
            row.delete,
            deleted.status,
            deleted.body
        );

        let served = call(
            &router,
            row.operation,
            &(row.body)(&issued_activation_key(&router).await),
        )
        .await;
        assert_eq!(
            (served.status, served.code.as_deref()),
            (200, None),
            "case {case:?}: one record short of the ceiling the same call must be served, \
             got {} {:?}",
            served.status,
            served.body
        );
        assert!(
            served.str_at(&format!("/{}", row.arn_member)).is_some(),
            "case {case:?}: an accepted call must report the record it minted, got {:?}",
            served.body
        );
        assert_eq!(
            (row.held)(&engine),
            row.ceiling,
            "case {case:?}: the accepted call must have written its record"
        );
    }
}

/// The text the store-ceiling sentence opens with, written out rather than read off the
/// crate for the reason the template above is.
const OPENS_THE_SENTENCE: &str = "This emulator stores at most";

/// RULE, the other half: that one answer is composed in exactly ONE place in this crate's
/// own source — the module that composes this service's other refusal classes — so a change
/// to the shape, the absent `ErrorCode`, the record or the sentence cannot leave one of the
/// two operations behind.
///
/// Derived from the source rather than claimed in prose: every `.rs` file of `src/` is
/// walked (the walk the sibling censuses of this crate share), and the sentence is counted
/// where it is written as CODE rather than in a comment.
#[test]
fn the_ceiling_sentence_is_worded_in_one_place_of_the_source() {
    let mut wording: BTreeMap<String, usize> = BTreeMap::new();
    for file in source_files() {
        let path = src_dir().join(&file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "the source file {} must be readable, got {error}",
                path.display()
            )
        });
        let stated = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .filter(|line| line.contains(OPENS_THE_SENTENCE))
            .count();
        if stated > 0 {
            wording.insert(file, stated);
        }
    }
    assert_eq!(
        wording,
        BTreeMap::from([("state.rs".to_string(), 1usize)]),
        "case the derivation: the store-ceiling sentence must be worded once, in the module \
         that composes this service's refusals, got {wording:?}"
    );
}

/// RULE, the gate the one constructor decides: a store admits another record exactly while
/// it holds fewer than its ceiling — the question both operations ask of it, asked here of
/// the constructor itself over the counts either side of the boundary.
#[test]
fn a_bounded_store_admits_another_record_exactly_below_its_ceiling() {
    for store in [BoundedStore::Gateways, BoundedStore::Hypervisors] {
        let ceiling = store.ceiling();
        for (case, held, admits) in [
            ("an empty store", 0usize, true),
            ("one record short of the ceiling", ceiling - 1, true),
            ("the ceiling itself", ceiling, false),
            ("one record past the ceiling", ceiling + 1, false),
        ] {
            let answered = store
                .admits_another(held, "CreateGateway", "us-west-2", "CREATOR", |refusal| {
                    refusal
                })
                .is_ok();
            assert_eq!(
                answered, admits,
                "case {store:?} / {case:?}: holding {held} of {ceiling} records the store \
                 must {} another, got {answered}",
                if admits { "admit" } else { "refuse" }
            );
        }
    }
}
