// SPDX-License-Identifier: CC0-1.0

//! How an environment's deletion dates the connectors it takes with it, over awsJson1_0.
//!
//! The rule under test: `modifiedAt` is "The date and time that the connector was
//! modified"
//! (`smithy_query(query="doc",shape="Connector",member="modifiedAt",model_path="services/service-com-amazonaws-evs-amazonelasticvmwareservice/smithy-model/com-amazonaws-evs-amazonelasticvmwareservice.json")`),
//! so a change this service APPLIES to a connector leaves a stamp that STATES it: the
//! later of the instant the change was applied at and the millisecond after the stamp the
//! record already carried. That holds for every writer of the field, whichever call applied
//! the change — the per-connector delete, the reconfigure, and the deletion of the whole
//! environment, which moves every live connector of it to `DELETING`
//! (`ConnectorState`, `smithy_query(query="shape",shape="ConnectorState")`). A reader
//! compares the two stamps to see that the record moved, so a connector cannot report the
//! change it has just served as no change at all, and cannot have its stamp pulled
//! backwards while its state advances.
//!
//! What the rule generalises over, and so what the tables span: the state the connector is
//! deleted FROM (every live `ConnectorState` the model declares, and the two terminal ones
//! a cascade leaves exactly as they stand), how many connectors of how many TYPES one
//! deletion moves, and — the part this suite exists for — where the stamp the record
//! carries stands relative to the instant the deletion was accepted: a while behind it, one
//! millisecond behind it, inside that very millisecond (what a connector whose own
//! transition came due then carries), one millisecond ahead of it (what a reconfigure
//! applied in the millisecond its transition came due leaves) and a while ahead of it.
//!
//! `tests/all/environment_deletion_cascade.rs` owns WHAT the deletion takes with it,
//! `tests/all/record_stamp_backwards_guard.rs` the same dating rule for the calls that
//! change one record of an environment, and `tests/all/entitlement_stop_stamp.rs` the
//! `stoppedAt` an entitlement carries; this suite owns the connector stamps the cascade
//! inside the deletion writes.
//!
//! Every test drives the service the way a client does, through the same
//! `MultiServiceRouter` the production router mounts, and reads each connector back through
//! `ListEnvironmentConnectors`.

use std::collections::BTreeMap;

use serde_json::json;
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::connector_create_in_deleting_environment::listed_connectors;
use crate::entitlement_connector::connector_in;
use crate::environment_deletion_cascade::epoch_millis;
use crate::environment_lifecycle::{call, create_settled, emulator, error_type, settle, Emulator};
use crate::held_until_finished::hold_transitions;

/// The connector type the rows below reconfigure and tear down one of.
const VCENTER: &str = "VCENTER";

/// Every `ConnectorType` the model declares, from the catalog this crate generated from
/// the model (`smithy_query(query="shape", shape="ConnectorType")`).
const CONNECTOR_TYPES: &[&str] = evs::ops::types::CONNECTOR_TYPE_VALUES;

/// Every `ConnectorState` the model declares, from the same generated catalog
/// (`smithy_query(query="shape", shape="ConnectorState")`).
const CONNECTOR_STATES: &[&str] = evs::ops::types::CONNECTOR_STATE_VALUES;

/// The appliance a reconfigured connector is pointed at — another one than the fixture
/// gave it, so the update really changes the record.
const MOVED_APPLIANCE: &str = "vcenter-moved.evs.example.com";

/// One row of the end-to-end table.
struct Row {
    case: &'static str,
    /// The connector types the environment holds when the deletion arrives.
    types: &'static [&'static str],
    /// Whether the connectors' own `CREATING` changes are settled first, which dates each
    /// record at the instant that change came due.
    settled: bool,
    /// Whether the vCenter connector is then reconfigured, which dates it at the
    /// millisecond after the stamp that settling left.
    reconfigured: bool,
    /// Whether the vCenter connector's OWN deletion is accepted before the environment's,
    /// so the cascade finds a record whose teardown has already started.
    torn_down: bool,
}

/// The state and the stamp of every connector of one environment, keyed by `connectorId`,
/// as `ListEnvironmentConnectors` reports them — read through the lister this crate already
/// owns ([`listed_connectors`], which also holds that one page carries the whole
/// population), so this suite shares that one reader rather than repeating the call.
async fn listed(
    router: &Emulator,
    case: &str,
    environment_id: &str,
) -> BTreeMap<String, (String, i64)> {
    listed_connectors(router, case, environment_id)
        .await
        .iter()
        .map(|connector| {
            let connector_id = connector["connectorId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no connectorId in {connector}"))
                .to_string();
            let state = connector["state"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no state in {connector}"))
                .to_string();
            (
                connector_id,
                (state, epoch_millis(&connector["modifiedAt"])),
            )
        })
        .collect()
}

/// Point one connector at another appliance, failing the case if it is refused.
async fn reconfigure(router: &Emulator, case: &str, environment_id: &str, connector_id: &str) {
    let (status, body) = call(
        router,
        "UpdateEnvironmentConnector",
        &json!({
            "environmentId": environment_id,
            "connectorId": connector_id,
            "applianceFqdn": MOVED_APPLIANCE,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reconfigure expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
}

/// Accept one connector's own deletion, failing the case if it is refused.
async fn remove_connector(router: &Emulator, case: &str, environment_id: &str, connector_id: &str) {
    let (status, body) = call(
        router,
        "DeleteEnvironmentConnector",
        &json!({ "environmentId": environment_id, "connectorId": connector_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the connector delete expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
}

/// Whether a connector in `state` is one the cascade moves: a record whose teardown has
/// already started is left exactly as it stands, whatever the deletion does to the rest.
fn is_live(state: &str) -> bool {
    state != "DELETING" && state != "DELETED"
}

#[tokio::test]
async fn an_accepted_environment_deletion_states_the_change_on_every_connector_it_moves() {
    let router = emulator();

    let rows: [Row; 5] = [
        Row {
            case: "a connector still being created when the deletion arrives",
            types: &[VCENTER],
            settled: false,
            reconfigured: false,
            torn_down: false,
        },
        Row {
            case: "a connector dated at the instant its own transition came due",
            types: &[VCENTER],
            settled: true,
            reconfigured: false,
            torn_down: false,
        },
        Row {
            case: "a connector reconfigured after that transition came due",
            types: &[VCENTER],
            settled: true,
            reconfigured: true,
            torn_down: false,
        },
        Row {
            case: "every modelled connector type at once",
            types: CONNECTOR_TYPES,
            settled: true,
            reconfigured: false,
            torn_down: false,
        },
        Row {
            case: "a connector whose own teardown had already started, beside a live one",
            types: CONNECTOR_TYPES,
            settled: true,
            reconfigured: false,
            torn_down: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let environment = create_settled(&router, None).await;
        let mut vcenter: Option<String> = None;
        for connector_type in row.types {
            let connector_id = connector_in(&router, case, &environment, connector_type).await;
            if *connector_type == VCENTER {
                vcenter = Some(connector_id);
            }
        }
        let vcenter = vcenter.unwrap_or_else(|| panic!("case {case:?}: every row holds a vCenter"));
        if row.settled {
            settle(&router);
        }
        if row.reconfigured {
            reconfigure(&router, case, &environment, &vcenter).await;
        }
        if row.torn_down {
            remove_connector(&router, case, &environment, &vcenter).await;
        }
        // Whatever change is still owed stays owed for the rest of the case, so the state
        // each record is deleted FROM is the one the row set up, however loaded the host
        // is.
        hold_transitions(&router);

        let before = listed(&router, case, &environment).await;
        assert_eq!(
            before.len(),
            row.types.len(),
            "case {case:?}: expected {} connector(s) before the deletion, got {before:?}",
            row.types.len()
        );

        // The deletion is applied no earlier than this instant and no later than the one
        // read once it has answered, so the stamp it writes is pinned between them — or at
        // the millisecond after the one the record carried, where that is later still.
        let arrived_at_ms = evs::state::now_ms();
        let (status, deleted) = call(
            &router,
            "DeleteEnvironment",
            &json!({ "environmentId": environment }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the deletion expected 200, got {status} ({}) {deleted}",
            error_type(&deleted)
        );
        let answered_at_ms = evs::state::now_ms();
        // The `DELETED` the deletion now owes every one of them stays owed, so the records
        // are read back in the state the deletion left them in.
        hold_transitions(&router);
        assert_eq!(
            deleted["environment"]["environmentState"],
            json!("DELETING"),
            "case {case:?}: the deletion reports the environment going away, got {deleted}"
        );

        let after = listed(&router, case, &environment).await;
        for (connector_id, (before_state, before_ms)) in &before {
            let (after_state, after_ms) = after.get(connector_id).unwrap_or_else(|| {
                panic!("case {case:?}: the list still reports {connector_id}, got {after:?}")
            });
            if !is_live(before_state) {
                assert_eq!(
                    (after_state.as_str(), *after_ms),
                    (before_state.as_str(), *before_ms),
                    "case {case:?}: {connector_id} was already being torn down, so the \
                     deletion leaves it exactly as it stood ({before_state}, {before_ms}), \
                     got ({after_state}, {after_ms})"
                );
                continue;
            }
            assert_eq!(
                after_state, "DELETING",
                "case {case:?}: {connector_id} goes away with its environment, expected \
                 DELETING, got {after_state}"
            );
            assert!(
                *after_ms > *before_ms,
                "case {case:?}: {connector_id} moved from {before_state} to {after_state}, so \
                 its stamp must state the change, expected past {before_ms}, got {after_ms}"
            );
            let earliest = arrived_at_ms.max(before_ms + 1);
            let latest = answered_at_ms.max(before_ms + 1);
            assert!(
                (earliest..=latest).contains(after_ms),
                "case {case:?}: {connector_id} is dated at the instant the deletion was \
                 applied, or at the earliest instant that states the change, expected \
                 {earliest}..={latest}, got {after_ms}"
            );
        }
    }
}

#[tokio::test]
async fn the_cascade_dates_a_connector_past_whatever_stamp_it_carries() {
    // The same rule, driven over the stamp relations an end-to-end row cannot place to the
    // millisecond: the cascade is applied to a stored environment directly, with the stamp
    // each row is about written onto the connector first. The environment is a real one,
    // created through the API and taken out of this service's store, so the record the
    // cascade runs against is the record a create makes.
    let router = emulator();
    let case = "the cascade over a stored environment";
    let environment_id = create_settled(&router, None).await;
    let connector_id = connector_in(&router, case, &environment_id, VCENTER).await;
    let stored = {
        let state = evs::state::service_state(&*router.engine)
            .expect("the in-memory engine carries this service's store");
        let store = state.lock();
        store
            .environments
            .get(&environment_id)
            .unwrap_or_else(|| panic!("the store holds the environment {environment_id}"))
            .clone()
    };

    // (how the stamp the record carries stands against the instant the deletion was
    //  accepted, that stamp, that instant, the stamp the cascade must leave)
    let stamps: &[(&str, i64, i64, i64)] = &[
        ("a stamp a while behind it", 1_000, 1_500, 1_500),
        ("a stamp one millisecond behind it", 1_000, 1_001, 1_001),
        ("a stamp inside the very millisecond it was accepted in", 1_000, 1_000, 1_001),        ("a stamp one millisecond ahead of it", 1_001, 1_000, 1_002),
        ("a stamp a while ahead of it", 1_500, 1_000, 1_501),
    ];
    // Every state the model declares a connector can be in, so the table cannot drift from
    // the catalog: the live ones are moved, the terminal ones are left as they stand.
    for state in CONNECTOR_STATES {
        for (relation, carried_ms, accepted_at_ms, expected_ms) in stamps {
            let case = format!("a {state} connector with {relation}");
            let mut environment = stored.clone();
            let connector = environment
                .connectors
                .get_mut(&connector_id)
                .unwrap_or_else(|| panic!("case {case:?}: the environment holds {connector_id}"));
            connector.state = (*state).to_string();
            connector.modified_at_ms = *carried_ms;
            connector.pending = None;

            let deletion = evs::state::PendingTransition::starting_now(
                evs::state::STATE_DELETED,
                evs::state::STATE_DELETED,
            );
            environment.start_dependent_deletions(&deletion, *accepted_at_ms);

            let moved = environment
                .connectors
                .get(&connector_id)
                .unwrap_or_else(|| panic!("case {case:?}: the environment keeps {connector_id}"));
            if !is_live(state) {
                assert_eq!(
                    (moved.state.as_str(), moved.modified_at_ms),
                    (*state, *carried_ms),
                    "case {case:?}: a record whose teardown has started is left exactly as it \
                     stands, got ({}, {})",
                    moved.state,
                    moved.modified_at_ms
                );
                continue;
            }
            assert_eq!(
                moved.state,
                evs::state::CONNECTOR_DELETING,
                "case {case:?}: a live connector goes away with its environment, got {}",
                moved.state
            );
            assert_eq!(
                moved.modified_at_ms, *expected_ms,
                "case {case:?}: the stamp must state the change the cascade applied, expected \
                 {expected_ms}, got {}",
                moved.modified_at_ms
            );
            assert!(
                moved.modified_at_ms > *carried_ms,
                "case {case:?}: a change applied to a record is a later change than the stamp \
                 it carried ({carried_ms}), got {}",
                moved.modified_at_ms
            );
            assert_eq!(
                moved.pending.as_ref().map(|pending| pending.state),
                Some(evs::state::CONNECTOR_DELETED),
                "case {case:?}: the clock then owes the connector DELETED, got {:?}",
                moved.pending
            );
        }
    }
}

/// The two end-to-end readers agree, so nothing above rests on one projection: the stamp
/// `ListEnvironmentConnectors` reports for a cascaded connector is the one the store holds.
#[tokio::test]
async fn the_connector_list_reports_the_cascaded_stamp_the_store_holds() {
    let router = emulator();
    let case = "a settled connector whose environment is deleted";
    let environment = create_settled(&router, None).await;
    let connector_id = connector_in(&router, case, &environment, VCENTER).await;
    settle(&router);
    hold_transitions(&router);

    let (status, deleted) = call(
        &router,
        "DeleteEnvironment",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the deletion expected 200, got {status} ({}) {deleted}",
        error_type(&deleted)
    );

    // The `DELETED` the deletion owes the connector stays owed, so both readers are asked
    // about the record the cascade left.
    hold_transitions(&router);

    let reported: BTreeMap<String, (String, i64)> = listed(&router, case, &environment).await;
    let (reported_state, reported_ms) = reported
        .get(&connector_id)
        .unwrap_or_else(|| panic!("case {case:?}: the list reports {connector_id}, got {reported:?}"));
    let stored: (String, i64) = {
        let state = evs::state::service_state(&*router.engine)
            .expect("the in-memory engine carries this service's store");
        let store = state.lock();
        let connector = store
            .environments
            .get(&environment)
            .unwrap_or_else(|| panic!("case {case:?}: the store holds {environment}"))
            .connectors
            .get(&connector_id)
            .unwrap_or_else(|| panic!("case {case:?}: the environment holds {connector_id}"));
        (connector.state.clone(), connector.modified_at_ms)
    };
    assert_eq!(
        (reported_state.clone(), *reported_ms),
        stored,
        "case {case:?}: the list must report the record the store holds, got \
         ({reported_state}, {reported_ms})"
    );
}
