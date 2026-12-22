// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `LastSeenTime` of EVERY gateway that serves one hypervisor, when
//! the call the appliance carries out is named by that hypervisor.
//!
//! The association is a fact of the GATEWAY record alone and `AssociateGatewayToServer`
//! guards only the gateway's own link, so one hypervisor can be served by several gateways
//! (`gateway_server_association` pins that shape). The rule under test is the one
//! `appliance_reached_by_a_hypervisor_named_call` states for a single appliance, on that
//! many-gateway shape: a call this service carries out on the appliance serving a hypervisor
//! is carried out on EVERY gateway associated with that hypervisor, so it moves the
//! `LastSeenTime` of every one of them — never of only the record a singular lookup reaches
//! first — while a gateway that serves no hypervisor, and one that serves another, stand
//! where they stood.
//!
//! The table spans the count the rule generalises over: one, two, three and four gateways
//! associated with the one hypervisor, beside gateways that serve nothing and gateways
//! serving a second hypervisor, with the put driven over mapping sets differing in count and
//! over a set cleared to none. Every assertion is against the window of the call, never
//! against a wall-clock wait.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::VmwareToAwsTagMapping;

use crate::gateway_last_seen_time::{reported_last_seen, set_last_seen, stored_times, WELL_BEFORE};
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, epoch_secs, INSTANT_TOLERANCE_SECS,
};
use crate::gateway_server_association::associate;
use crate::hypervisor_property_mappings::{expected_mappings, import, mapping};

/// The host the hypervisors of these scenes are imported at — inside the modelled
/// `@length(min: 3, max: 128)` of `Host` (`smithy_query(query="shape",shape="Host")`).
const IMPORTED_HOST: &str = "198.51.100.42";

/// The `IamRoleArn` the mappings are put with: of this account, inside the modelled
/// `@length(min: 20, max: 2048)` and pattern
/// `^arn:(aws|aws-cn|aws-us-gov):iam::([0-9]+):role/(\S+)$`
/// (`smithy_query(query="shape",shape="IamRoleArn")`).
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/backup-gateway-shared-hypervisor",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The request body of a put of `mappings` for the hypervisor `hypervisor_arn` names.
fn put_body(hypervisor_arn: &str, mappings: &[VmwareToAwsTagMapping]) -> Value {
    json!({
        "HypervisorArn": hypervisor_arn,
        "IamRoleArn": role_arn(),
        "VmwareToAwsTagMappings": expected_mappings(mappings),
    })
}

/// One row of the table: how many gateways serve the hypervisor the put names, how many
/// serve nothing, how many serve a SECOND hypervisor, and the mappings the put carries.
struct Row {
    case: &'static str,
    /// Gateways associated with the hypervisor the put names. At least one, or the put is
    /// refused rather than carried out.
    serving: usize,
    /// Gateways associated with no hypervisor at all.
    bystanders: usize,
    /// Gateways associated with another hypervisor of the same store.
    serving_another: usize,
    /// The mappings the put carries, built fresh per row.
    mappings: fn() -> Vec<VmwareToAwsTagMapping>,
}

/// The table: the rule generalises over HOW MANY appliances serve the hypervisor, so the rows
/// differ in that count, each against gateways the call must leave alone.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one gateway serving the hypervisor",
            serving: 1,
            bystanders: 1,
            serving_another: 1,
            mappings: || vec![mapping("department", "finance", "Department", "Finance")],
        },
        Row {
            case: "two gateways serving one hypervisor",
            serving: 2,
            bystanders: 1,
            serving_another: 1,
            mappings: || vec![mapping("tier", "gold", "Tier", "Gold")],
        },
        Row {
            case: "three gateways serving one hypervisor",
            serving: 3,
            bystanders: 2,
            serving_another: 1,
            mappings: || {
                vec![
                    mapping("department", "legal", "Department", "Legal"),
                    mapping("tier", "silver", "Tier", "Silver"),
                ]
            },
        },
        Row {
            case: "four gateways serving one hypervisor, the mappings cleared to none",
            serving: 4,
            bystanders: 1,
            serving_another: 2,
            mappings: Vec::new,
        },
    ]
}

/// The scene one row is driven in.
struct Scene {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    /// The hypervisor the put under test names.
    hypervisor_arn: String,
    /// The gateways associated with that hypervisor, in the order they were created.
    serving: Vec<String>,
    /// The gateways the put must leave standing: those serving nothing and those serving the
    /// second hypervisor.
    untouched: Vec<String>,
}

/// Build the scene of one row: every gateway and both hypervisors are created over the wire
/// and every association is driven by the operation that owns it, so the shape under test is
/// one a client can really reach.
async fn scene(index: usize, row: &Row) -> Scene {
    let engine = build_engine();
    let router = build_router(&engine);
    let hypervisor_arn = import(&router, &format!("hv-shared-{index}"), IMPORTED_HOST).await;

    let mut serving = Vec::new();
    for ordinal in 0..row.serving {
        let gateway = create(&router, &format!("gw-serving-{index}-{ordinal}")).await;
        let linked = associate(&router, &gateway, &hypervisor_arn).await;
        assert_eq!(
            linked.status,
            200,
            "case {:?}: associating {gateway} with {hypervisor_arn} must answer 200, got {} {:?}",
            row.case,
            linked.status,
            linked.body
        );
        serving.push(gateway);
    }

    let mut untouched = Vec::new();
    for ordinal in 0..row.bystanders {
        untouched.push(create(&router, &format!("gw-bystander-{index}-{ordinal}")).await);
    }
    if row.serving_another > 0 {
        let other = import(&router, &format!("hv-other-{index}"), IMPORTED_HOST).await;
        for ordinal in 0..row.serving_another {
            let gateway = create(&router, &format!("gw-other-{index}-{ordinal}")).await;
            let linked = associate(&router, &gateway, &other).await;
            assert_eq!(
                linked.status,
                200,
                "case {:?}: associating {gateway} with the other hypervisor must answer 200, \
                 got {} {:?}",
                row.case,
                linked.status,
                linked.body
            );
            untouched.push(gateway);
        }
    }

    Scene {
        engine,
        router,
        hypervisor_arn,
        serving,
        untouched,
    }
}

/// A put of property mappings is applied to the hypervisor's entities by every appliance
/// associated with it, so it moves the `LastSeenTime` of EVERY serving gateway into the
/// window of the call — whatever its ARN sorts as — and leaves every gateway that serves
/// this hypervisor not at all where it stood.
#[tokio::test]
async fn a_put_marks_every_gateway_serving_the_hypervisor_as_reached() {
    for (index, row) in rows().into_iter().enumerate() {
        let scene = scene(index, &row).await;

        // Every record's last contact is put well back, so "the put moved it" needs no wait.
        let stood_at: Vec<SystemTime> = scene
            .serving
            .iter()
            .map(|arn| set_last_seen(&scene.engine, arn, SystemTime::now() - WELL_BEFORE))
            .collect();
        let untouched_stood_at: Vec<SystemTime> = scene
            .untouched
            .iter()
            .map(|arn| set_last_seen(&scene.engine, arn, SystemTime::now() - WELL_BEFORE))
            .collect();

        let requested_at = SystemTime::now();
        let reply = call(
            &scene.router,
            "PutHypervisorPropertyMappings",
            &put_body(&scene.hypervisor_arn, &(row.mappings)()),
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: the put must answer 200, got {} {:?}",
            row.case,
            reply.status,
            reply.body
        );
        let answered_at = SystemTime::now();

        for (arn, stood) in scene.serving.iter().zip(&stood_at) {
            let (seen, _) = stored_times(&scene.engine, arn);
            assert!(
                seen >= requested_at && seen <= answered_at,
                "case {:?}: {arn} serves the hypervisor and so applies these mappings, so its \
                 LastSeenTime must move into the window of the call, got {seen:?} for a record \
                 last seen at {stood:?} and a call between {requested_at:?} and {answered_at:?}",
                row.case
            );

            // What a client with only this API reads is the instant the record holds.
            let reported = reported_last_seen(&scene.router, arn).await;
            assert!(
                (reported - epoch_secs(seen)).abs() <= INSTANT_TOLERANCE_SECS,
                "case {:?}: GetGateway must report the LastSeenTime {arn} holds, got {reported} \
                 against {}",
                row.case,
                epoch_secs(seen)
            );
        }

        for (arn, stood) in scene.untouched.iter().zip(&untouched_stood_at) {
            let (seen, _) = stored_times(&scene.engine, arn);
            assert_eq!(
                seen, *stood,
                "case {:?}: {arn} does not serve this hypervisor, so the put must leave its \
                 LastSeenTime where it stood, got {seen:?} against {stood:?}",
                row.case
            );
        }
    }
}

/// `LastSeenTime` is the LATEST instant an appliance was heard from, and that holds of each
/// serving gateway on its own: a put moves the record of every gateway it reaches forward,
/// and leaves alone one already dated ahead of the call rather than rewinding a contact that
/// really happened.
#[tokio::test]
async fn a_put_moves_each_serving_gateway_forward_and_never_backwards() {
    let row = Row {
        case: "three gateways, the middle one dated ahead of the call",
        serving: 3,
        bystanders: 1,
        serving_another: 0,
        mappings: || vec![mapping("tier", "bronze", "Tier", "Bronze")],
    };
    let scene = scene(500, &row).await;

    // The second serving gateway carries a contact dated AHEAD of the put — the state a clock
    // that has gone back leaves behind — while the others stand well before it.
    let ahead = set_last_seen(
        &scene.engine,
        &scene.serving[1],
        SystemTime::now() + WELL_BEFORE,
    );
    let behind: Vec<SystemTime> = [0usize, 2]
        .iter()
        .map(|ordinal| {
            set_last_seen(
                &scene.engine,
                &scene.serving[*ordinal],
                SystemTime::now() - WELL_BEFORE,
            )
        })
        .collect();

    let requested_at = SystemTime::now();
    let reply = call(
        &scene.router,
        "PutHypervisorPropertyMappings",
        &put_body(&scene.hypervisor_arn, &(row.mappings)()),
    )
    .await;
    assert_eq!(
        reply.status,
        200,
        "case {:?}: the put must answer 200, got {} {:?}",
        row.case,
        reply.status,
        reply.body
    );
    let answered_at = SystemTime::now();

    for (ordinal, stood) in [0usize, 2].iter().zip(&behind) {
        let arn = &scene.serving[*ordinal];
        let (seen, _) = stored_times(&scene.engine, arn);
        assert!(
            seen >= requested_at && seen <= answered_at,
            "case {:?}: {arn} serves the hypervisor, so its LastSeenTime must move into the \
             window of the call, got {seen:?} against the {stood:?} it stood at",
            row.case
        );
    }

    let (seen_ahead, _) = stored_times(&scene.engine, &scene.serving[1]);
    assert_eq!(
        seen_ahead, ahead,
        "case {:?}: a put must not move a serving gateway's LastSeenTime backwards, got \
         {seen_ahead:?} against the later {ahead:?} the record carried",
        row.case
    );
}
