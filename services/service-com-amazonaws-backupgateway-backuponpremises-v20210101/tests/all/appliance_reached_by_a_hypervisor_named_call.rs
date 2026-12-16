// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `LastSeenTime` of the gateway that SERVES a hypervisor, for the
//! calls whose request names that hypervisor rather than the gateway.
//!
//! Every case drives real `POST /` awsJson1_0 requests through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle` and the helpers of `gateway_last_seen_time`,
//! so what is asserted is the wire behaviour and the only way a later request can see what
//! an earlier one wrote is the shared store.
//!
//! The rule under test is the one `gateway_last_seen_time` spans for the calls that name a
//! gateway, on the other half of its class: a gateway's `LastSeenTime` is when its appliance
//! was last heard from, so every call this service carries out ON that appliance — one whose
//! write the appliance itself applies — moves the serving gateway's `LastSeenTime` to the
//! instant of the call and never backwards, WHICHEVER resource the request names; a call
//! that writes the cloud-side record alone, and every read, leave it where it stands. A
//! hypervisor's property mappings are applied to its entities BY the gateway associated with
//! it — which is why a put for a hypervisor no gateway serves is refused outright
//! (`put_hypervisor_property_mappings`) — so a put that goes through took effect only
//! because that appliance was reached.
//!
//! The table below spans that class rather than one request: every operation the MODEL gives
//! a hypervisor member ([`operations_that_name_a_hypervisor`], held against the table by
//! [`the_census_spans_every_operation_that_names_a_hypervisor`], so an operation this service
//! gains makes the table grow with it), with the put driven over mapping sets differing in
//! count, in whether a category repeats, at the published bounds of the modelled members, as
//! a set cleared to none and as an identical repeat of the mappings the record already
//! carries. Every case also pins the gateway that serves NO hypervisor, so what the write
//! marks as reached is the serving appliance and not every record in the store. The movement
//! is asserted against the window of the call, never against a wall-clock wait.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{StoredPropertyMappings, VmwareToAwsTagMapping};

use crate::gateway_last_seen_time::{
    reported_last_seen, set_last_seen, stored_times, WELL_BEFORE,
};
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, epoch_secs, INSTANT_TOLERANCE_SECS,
};
use crate::gateway_server_association::associate;
use crate::hypervisor_property_mappings::{expected_mappings, get_mappings, import, mapping};

/// The host every case imports its hypervisor configuration at — inside the modelled
/// `@length(min: 3, max: 128)` of `Host` (`smithy_query(query="shape",shape="Host")`).
const IMPORTED_HOST: &str = "198.51.100.77";

/// The `IamRoleArn` the mappings are put with: of this account, inside the modelled
/// `@length(min: 20, max: 2048)` and pattern
/// `^arn:(aws|aws-cn|aws-us-gov):iam::([0-9]+):role/(\S+)$`
/// (`smithy_query(query="shape",shape="IamRoleArn")`).
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/backup-gateway-mappings",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The mappings every scene SEEDS on the hypervisor record before the call under test: the
/// record a read of the mappings has something to report for, a sync has its precondition
/// from, and an identical repeat of a put is a repeat OF.
///
/// Seeded through the one field `PutHypervisorPropertyMappings` writes, so the scene does
/// not depend on the operation under test having run.
fn seeded_mappings() -> Vec<VmwareToAwsTagMapping> {
    vec![mapping("tier", "gold", "Tier", "Gold")]
}

/// The request body of a put carrying `mappings`.
fn put_body(hypervisor_arn: &str, mappings: &[VmwareToAwsTagMapping]) -> Value {
    json!({
        "HypervisorArn": hypervisor_arn,
        "IamRoleArn": role_arn(),
        "VmwareToAwsTagMappings": expected_mappings(mappings),
    })
}

/// What one call named by a HYPERVISOR does to the `LastSeenTime` of the gateway serving it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    /// The serving APPLIANCE carries the call out, so the field must move to the instant of
    /// the call.
    ApplianceCarriesItOut,
    /// The call writes the cloud-side record alone, or reports, so the field must stand
    /// where it stood.
    CloudRecordAlone,
}

/// One row of the table: an operation whose request names a hypervisor, and what that call
/// does to the field of the gateway serving it.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The request body, built from the hypervisor's ARN and the serving gateway's ARN.
    body: fn(&str, &str) -> Value,
    /// Whether the gateway is already associated with that hypervisor when the call is
    /// made. `false` for the call that is itself what associates them.
    serving_before_the_call: bool,
    /// Which side of the rule this call falls on.
    effect: Effect,
}

/// Every operation of this service that names a hypervisor, on both sides of the rule — held
/// against the model's own class by
/// [`the_census_spans_every_operation_that_names_a_hypervisor`].
fn rows() -> Vec<Row> {
    // The published bounds of the mapping members
    // (`smithy_query(query="shape",shape="VmwareToAwsTagMapping")`): `VmwareCategory` and
    // `VmwareTagName` `@length(min: 1, max: 80)`, `AwsTagKey` 1..128, `AwsTagValue` 0..256.
    vec![
        Row {
            case: "one tag mapping applied by the serving appliance",
            operation: "PutHypervisorPropertyMappings",
            body: |hypervisor, _| {
                put_body(
                    hypervisor,
                    &[mapping("department", "finance", "Department", "Finance")],
                )
            },
            serving_before_the_call: true,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "three mappings, one category repeated",
            operation: "PutHypervisorPropertyMappings",
            body: |hypervisor, _| {
                put_body(
                    hypervisor,
                    &[
                        mapping("department", "finance", "Department", "Finance"),
                        mapping("department", "legal", "Department", "Legal"),
                        mapping("tier", "silver", "Tier", "Silver"),
                    ],
                )
            },
            serving_before_the_call: true,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "a mapping at each published bound of the modelled members",
            operation: "PutHypervisorPropertyMappings",
            body: |hypervisor, _| {
                put_body(
                    hypervisor,
                    &[mapping(
                        &"c".repeat(80),
                        &"t".repeat(80),
                        &"k".repeat(128),
                        &"v".repeat(256),
                    )],
                )
            },
            serving_before_the_call: true,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "the mappings cleared to none",
            operation: "PutHypervisorPropertyMappings",
            body: |hypervisor, _| put_body(hypervisor, &[]),
            serving_before_the_call: true,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "an identical repeat of the mappings the record already carries",
            operation: "PutHypervisorPropertyMappings",
            body: |hypervisor, _| put_body(hypervisor, &seeded_mappings()),
            serving_before_the_call: true,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "the hypervisor's own cloud-side metadata",
            operation: "UpdateHypervisor",
            body: |hypervisor, _| json!({ "HypervisorArn": hypervisor, "Name": "hv-renamed" }),
            serving_before_the_call: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a read of the hypervisor",
            operation: "GetHypervisor",
            body: |hypervisor, _| json!({ "HypervisorArn": hypervisor }),
            serving_before_the_call: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a read of the mappings the record carries",
            operation: "GetHypervisorPropertyMappings",
            body: |hypervisor, _| json!({ "HypervisorArn": hypervisor }),
            serving_before_the_call: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            // The sync is not gated on a serving appliance at all — its one precondition is
            // the hypervisor's property mappings, so it goes through for a hypervisor no
            // gateway serves (`start_virtual_machines_metadata_sync`) and what it writes is
            // the hypervisor record's own sync state and inventory. No appliance is
            // established as reached, so the field stands.
            case: "a metadata sync started on the hypervisor",
            operation: "StartVirtualMachinesMetadataSync",
            body: |hypervisor, _| json!({ "HypervisorArn": hypervisor }),
            serving_before_the_call: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a listing of the hypervisor's virtual machines",
            operation: "ListVirtualMachines",
            body: |hypervisor, _| json!({ "HypervisorArn": hypervisor }),
            serving_before_the_call: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "the hypervisor record removed",
            operation: "DeleteHypervisor",
            body: |hypervisor, _| json!({ "HypervisorArn": hypervisor }),
            serving_before_the_call: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            // The one operation of this class whose request names the gateway too: it writes
            // the cloud-side link and is no row of the appliance side here, exactly as the
            // gateway-named census has it (`gateway_last_seen_time`). It is also what makes
            // a gateway serve a hypervisor, so this row is the one driven with no
            // association seeded.
            case: "the server the gateway is linked to",
            operation: "AssociateGatewayToServer",
            body: |hypervisor, gateway| {
                json!({ "GatewayArn": gateway, "ServerArn": hypervisor })
            },
            serving_before_the_call: false,
            effect: Effect::CloudRecordAlone,
        },
    ]
}

/// The scene one row is driven in: a hypervisor carrying mappings, the gateway that serves
/// it, and a second gateway that serves no hypervisor at all.
struct Scene {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    hypervisor_arn: String,
    serving_arn: String,
    bystander_arn: String,
}

/// Build [`Scene`]: both gateways and the hypervisor are created over the wire, the
/// association is driven by the operation that owns it, and the mappings are seeded straight
/// on the record so no scene depends on the put under test.
async fn scene(index: usize, serving_before_the_call: bool) -> Scene {
    let engine = build_engine();
    let router = build_router(&engine);
    let hypervisor_arn = import(&router, &format!("hv-served-{index}"), IMPORTED_HOST).await;
    let serving_arn = create(&router, &format!("gw-serving-{index}")).await;
    let bystander_arn = create(&router, &format!("gw-bystander-{index}")).await;
    if serving_before_the_call {
        let linked = associate(&router, &serving_arn, &hypervisor_arn).await;
        assert_eq!(
            linked.status, 200,
            "the association must answer 200, got {} {:?}",
            linked.status, linked.body
        );
    }
    crate::hypervisor_property_mappings::set_mappings(
        &engine,
        &hypervisor_arn,
        Some(StoredPropertyMappings {
            iam_role_arn: role_arn(),
            vmware_to_aws_tag_mappings: seeded_mappings(),
        }),
    );
    Scene {
        engine,
        router,
        hypervisor_arn,
        serving_arn,
        bystander_arn,
    }
}

/// A call named by a hypervisor that the serving APPLIANCE carries out moves that gateway's
/// `LastSeenTime` to the instant of the call; a call that writes the cloud-side record alone,
/// and every read, leave it where it stands. Neither touches the gateway's created time, and
/// neither moves the field of a gateway that serves no hypervisor.
#[tokio::test]
async fn only_a_hypervisor_named_call_the_appliance_carries_out_moves_the_serving_gateway() {
    for (index, row) in rows().into_iter().enumerate() {
        let scene = scene(index, row.serving_before_the_call).await;
        let Scene {
            engine,
            router,
            hypervisor_arn,
            serving_arn,
            bystander_arn,
        } = &scene;

        let (_, created_time) = stored_times(engine, serving_arn);
        let stood_at = set_last_seen(engine, serving_arn, SystemTime::now() - WELL_BEFORE);
        let bystander_stood_at =
            set_last_seen(engine, bystander_arn, SystemTime::now() - WELL_BEFORE);

        let requested_at = SystemTime::now();
        let reply = call(
            router,
            row.operation,
            &(row.body)(hypervisor_arn, serving_arn),
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: {} must answer 200, got {} {:?}",
            row.case,
            row.operation,
            reply.status,
            reply.body
        );
        let answered_at = SystemTime::now();

        let (seen, created_after) = stored_times(engine, serving_arn);
        if row.effect == Effect::ApplianceCarriesItOut {
            assert!(
                seen >= requested_at && seen <= answered_at,
                "case {:?}: {} is carried out by the appliance serving the hypervisor, so \
                 that gateway's LastSeenTime must move into the window of the call, got \
                 {seen:?} for a record last seen at {stood_at:?} and a call between \
                 {requested_at:?} and {answered_at:?}",
                row.case,
                row.operation
            );
        } else {
            assert_eq!(
                seen, stood_at,
                "case {:?}: {} reaches no appliance, so the serving gateway's LastSeenTime \
                 must stand where it stood, got {seen:?} against {stood_at:?}",
                row.case, row.operation
            );
        }
        assert_eq!(
            created_after, created_time,
            "case {:?}: {} must not move the gateway record's created time, got \
             {created_after:?} against {created_time:?}",
            row.case, row.operation
        );

        // The write reaches the appliance that serves THIS hypervisor: a gateway serving
        // none was not contacted by any of these calls.
        let (bystander_seen, _) = stored_times(engine, bystander_arn);
        assert_eq!(
            bystander_seen, bystander_stood_at,
            "case {:?}: {} must leave the LastSeenTime of a gateway that serves no \
             hypervisor where it stood, got {bystander_seen:?} against \
             {bystander_stood_at:?}",
            row.case, row.operation
        );

        // What a client reads is the instant the record really holds.
        let reported = reported_last_seen(router, serving_arn).await;
        assert!(
            (reported - epoch_secs(seen)).abs() <= INSTANT_TOLERANCE_SECS,
            "case {:?}: GetGateway must report the LastSeenTime the record holds, got \
             {reported} against {}",
            row.case,
            epoch_secs(seen)
        );
    }
}

/// `LastSeenTime` is the LATEST instant the appliance was heard from, so a put made with a
/// clock reading behind what the serving gateway's record already carries leaves it alone:
/// a contact that really happened is never rewound.
#[tokio::test]
async fn a_put_of_property_mappings_never_moves_last_seen_time_backwards() {
    for (index, mappings) in [
        vec![mapping("department", "finance", "Department", "Finance")],
        seeded_mappings(),
        Vec::new(),
    ]
    .into_iter()
    .enumerate()
    {
        let scene = scene(100 + index, true).await;
        // A record whose last contact is dated AHEAD of the call below — the state a clock
        // that has gone back leaves behind.
        let ahead = set_last_seen(
            &scene.engine,
            &scene.serving_arn,
            SystemTime::now() + WELL_BEFORE,
        );

        let reply = call(
            &scene.router,
            "PutHypervisorPropertyMappings",
            &put_body(&scene.hypervisor_arn, &mappings),
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {index}: the put must answer 200, got {} {:?}",
            reply.status,
            reply.body
        );

        let (seen, _) = stored_times(&scene.engine, &scene.serving_arn);
        assert_eq!(
            seen, ahead,
            "case {index}: a put must not move LastSeenTime backwards, got {seen:?} against \
             the later {ahead:?} the record carried"
        );
    }
}

/// The movement is visible to a client that has only this API: after a put, `GetGateway`
/// reports the instant of that put for the gateway serving the hypervisor, and the mappings
/// the put wrote are what `GetHypervisorPropertyMappings` reports.
#[tokio::test]
async fn a_client_reads_back_both_the_mappings_and_the_moved_last_seen_time() {
    let scene = scene(200, true).await;
    let mappings = [
        mapping("department", "finance", "Department", "Finance"),
        mapping("tier", "gold", "Tier", "Gold"),
    ];

    // The record's last contact is put well back, so "the put moved it" needs no wait.
    let stood_at = set_last_seen(
        &scene.engine,
        &scene.serving_arn,
        SystemTime::now() - WELL_BEFORE,
    );
    let before = reported_last_seen(&scene.router, &scene.serving_arn).await;
    assert!(
        (before - epoch_secs(stood_at)).abs() <= INSTANT_TOLERANCE_SECS,
        "GetGateway must report the instant the record stood at, got {before} against {}",
        epoch_secs(stood_at)
    );

    let requested_at = SystemTime::now();
    let reply = call(
        &scene.router,
        "PutHypervisorPropertyMappings",
        &put_body(&scene.hypervisor_arn, &mappings),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "the put must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let answered_at = SystemTime::now();

    let after = reported_last_seen(&scene.router, &scene.serving_arn).await;
    assert!(
        after >= epoch_secs(requested_at) - INSTANT_TOLERANCE_SECS
            && after <= epoch_secs(answered_at) + INSTANT_TOLERANCE_SECS,
        "a put the serving appliance applied must move the reported LastSeenTime into the \
         window of the call, got {after} for a put between {} and {}, against the {before} \
         the record stood at",
        epoch_secs(requested_at),
        epoch_secs(answered_at)
    );

    let read = get_mappings(&scene.router, &scene.hypervisor_arn).await;
    assert_eq!(
        read.status, 200,
        "GetHypervisorPropertyMappings must answer 200, got {} {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body.get("VmwareToAwsTagMappings"),
        Some(&expected_mappings(&mappings)),
        "the mappings the put wrote must be the ones a read reports, got {:?}",
        read.body
    );
}

/// The members the MODEL names a hypervisor with, wherever an operation's input carries one:
/// the hypervisor end of this service's ARNs is modelled as `ServerArn` and carried by a
/// member spelled either way
/// (`smithy_query(query="operation",operation="GetHypervisor,AssociateGatewayToServer")`).
const MODELLED_HYPERVISOR_MEMBERS: [&str; 2] = ["HypervisorArn", "ServerArn"];

/// Every operation whose INPUT the model declares a hypervisor member on, read off the model
/// rather than written out beside the table a second time
/// (`crate::regional_single_resource_scope::arn_members_of_the_model`).
fn operations_that_name_a_hypervisor() -> BTreeSet<String> {
    crate::regional_single_resource_scope::arn_members_of_the_model()
        .into_iter()
        .filter(|(_, member)| MODELLED_HYPERVISOR_MEMBERS.contains(&member.as_str()))
        .map(|(operation, _)| operation)
        .collect()
}

/// The census is COMPLETE: the table spans exactly the operations whose request names a
/// hypervisor. So a maintainer reads off the table which of them are carried out by the
/// appliance serving that hypervisor and which reach none — and an operation this service
/// gains, or one whose input grows a hypervisor member, fails here until the table carries
/// it.
#[test]
fn the_census_spans_every_operation_that_names_a_hypervisor() {
    let expected = operations_that_name_a_hypervisor();
    assert!(
        !expected.is_empty(),
        "case the model: the model must declare operations naming a hypervisor"
    );

    let covered: BTreeSet<String> = rows()
        .iter()
        .map(|row| row.operation.to_string())
        .collect();
    assert_eq!(
        covered, expected,
        "case the census: the table must span exactly every operation that names a \
         hypervisor, got {covered:?} against {expected:?}"
    );

    // Each side of the rule is really driven, so the table is a census of the rule and not a
    // list of one side's operations.
    for effect in [Effect::ApplianceCarriesItOut, Effect::CloudRecordAlone] {
        assert!(
            rows().iter().any(|row| row.effect == effect),
            "case {effect:?}: the table must carry a row on this side of the rule"
        );
    }
}
