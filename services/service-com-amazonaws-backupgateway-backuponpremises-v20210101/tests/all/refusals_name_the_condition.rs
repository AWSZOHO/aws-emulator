// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about how this service REFUSES a client request.
//!
//! The rule under test: a client refusal of this service states in `ErrorCode` the condition
//! that was refused (the KIND of resource that was not found, the PRECONDITION of the
//! operation the store does not meet, what made the request invalid, or which half of the
//! gateway-to-server link the request contradicts), words it in the
//! sentence AWS states for that condition — whose only variable part, where it has one, is
//! read off the STORE, so nothing the caller sent comes back in it: no ARN, no host, no name,
//! no identifier of the request — and answers it at the status that belongs to the condition:
//! the modelled error shape's own `@httpError`, except for the two conditions this service
//! states a status of its own for. Which modelled shape carries it is the condition's too — an
//! ARN that resolves to no resource is a not-found condition wherever it is resolved — and
//! the condition is a fact of the STORE, so the very same call succeeds once the state it
//! needed is there.
//!
//! A condition is what the REQUEST asked for and was refused, not the record fact underneath
//! it: one fact of the store can be two conditions when two operations ask different things of
//! it, and then each of the two is one answer of its own. The property mappings a hypervisor
//! record carries none of are the case this suite was filed over — a mappings READ of that
//! record asks for a resource that is not there (the not-found condition, `ErrorCode`
//! naming the mappings), while a metadata SYNC of the same record asks for work whose
//! precondition the store does not meet (the permissions condition, `ErrorCode` naming the
//! configuration the caller has to put) — so the table below carries BOTH, each answered the
//! one way wherever it is reached. What it may not carry is one condition answered two ways.
//!
//! So the status column of the table below is not one value: the two conflict conditions are
//! answered at the 409 `ConflictException` declares, while a missing resource and the
//! metadata-sync property-mappings precondition are the two conditions answered at a status
//! this service states rather than their shape's. `overridden_refusal_status_is_one_answer`
//! spans that overriding, and `refusal_status_follows_the_modelled_shape` holds the two
//! halves against each other.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour.
//!
//! The table below spans the class: every condition this service states an `ErrorCode` for,
//! bar the faults a request carries in its own BODY — a missing gateway, a missing
//! hypervisor, a mappings read of a hypervisor that carries none, a metadata sync whose
//! property-mappings precondition the store does not meet, a missing virtual machine, an ARN
//! that identifies no resource of this endpoint at all, a request whose parameters
//! the service will not act on, a request only a gateway can carry out for a hypervisor
//! no gateway serves, a gateway already associated with another server, and a gateway
//! associated with no server — each asked for through the operations that reach it, each
//! with the status, the shape and the sentence that condition is answered with, and each with
//! ARNs that differ in how they came to name nothing and in the resource type they spell.
//! The sibling `missing_resource_refusal_is_one_answer` suite spans the other axis, one
//! condition across every operation that resolves it.
//!
//! That the table really spans the class is not left to the sentence above: the rows are held
//! against this crate's own catalog of refusal `ErrorCode`s (the `src/state.rs` constants the
//! `census_names_the_code_each_answer_carries` suite derives), so the only condition it may
//! leave out is one of the request-BODY faults listed in [`PINNED_BY_ANOTHER_SUITE`] with the
//! suite that owns it, and that suite has to be a file of this crate that really names the
//! code. A condition the state declares a code for with no row here fails this suite.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    gateway_already_associated_message, GATEWAY_ALREADY_ASSOCIATED, GATEWAY_NOT_ASSOCIATED,
    GATEWAY_NOT_ASSOCIATED_MESSAGE, GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE,
    GATEWAY_OUT_OF_DATE, GATEWAY_OUT_OF_DATE_MESSAGE, HYPERVISOR_NOT_FOUND,
    HYPERVISOR_NOT_FOUND_MESSAGE, INVALID_PARAMETER, INVALID_PARAMETER_MESSAGE,
    MAPPINGS_NOT_CONFIGURED, MAPPINGS_NOT_CONFIGURED_MESSAGE, MAPPINGS_NOT_CONFIGURED_STATUS,
    MAPPINGS_NOT_FOUND, MAPPINGS_NOT_FOUND_MESSAGE, VIRTUAL_MACHINE_NOT_FOUND,
    VIRTUAL_MACHINE_NOT_FOUND_MESSAGE,
};

use crate::census_names_the_code_each_answer_carries::error_codes;
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, never_created_arn, REGION,
};
use crate::gateway_server_association::{arn_of, associate, import, message_of};
use crate::hypervisor_property_mappings::{expected_mappings, get_mappings, mapping};
use crate::metadata_sync_over_the_wire::{role_arn, start_sync, syncable_hypervisor};
use crate::metadata_sync_restart_supersedes_the_pending_sync::start_sync_at;

/// A `Host` the modelled `@length(min: 3, max: 128)` accepts.
const HOST: &str = "198.51.100.90";

/// The `ErrorCode` and the fixed sentence this service states for an ARN whose RESOURCE
/// TYPE is not the kind the member that carried it names — an ARN that identifies no
/// resource of this endpoint at all, which is its own condition and not a resource the
/// operation looked for and missed (`region_scope_is_an_arn_validation_fault`).
const INVALID_RESOURCE_ARN: &str = "InvalidResourceARN";
const UNEXPECTED_TYPE_MESSAGE: &str = "The resource does not have the expected type.";

/// The conditions this suite's class leaves out, each with the suite that pins it: the faults
/// a request carries in its own BODY, which are refused for the value the caller sent and not
/// for the state of any resource, so they are answered the same way whatever resource sits
/// beside them. Every OTHER `ErrorCode` of the crate's catalog has to be a row of the table,
/// and each suite named here has to really pin the code it is named for — both are asserted.
const PINNED_BY_ANOTHER_SUITE: [(&str, &str); 3] = [
    ("ACTIVATION_KEY_NOT_FOUND", "gateway_activation"),
    (
        "BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID",
        "bandwidth_rate_limit_schedule_consistency",
    ),
    ("MAINTENANCE_START_TIME_INVALID", "maintenance_start_time"),
];

/// One refusal reduced to the four parts this rule is about.
///
/// `message` is owned, because the sentence of a condition is not always fixed text: the
/// conflict a stored link states names the server read off that link.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Refusal {
    status: u16,
    /// The awsJson error discriminator, namespace stripped.
    shape: &'static str,
    error_code: &'static str,
    message: String,
}

/// The modelled `ResourceNotFoundException`, as this service answers it: at the 400 it
/// states for a resource it holds no record of, not the 404 the shape declares
/// (`overridden_refusal_status_is_one_answer`).
fn not_found(error_code: &'static str, message: &str) -> Refusal {
    Refusal {
        status: 400,
        shape: "ResourceNotFoundException",
        error_code,
        message: message.to_string(),
    }
}

/// The modelled `AccessDeniedException`, as this service answers it: at the status it states
/// for the one precondition a stored record can fail to meet, not the 403 the shape declares
/// (`overridden_refusal_status_is_one_answer`). A precondition the store judges is a
/// PERMISSION matter here, so it says nothing about what the ARN names.
fn denied(error_code: &'static str, message: &str) -> Refusal {
    Refusal {
        status: MAPPINGS_NOT_CONFIGURED_STATUS,
        shape: "AccessDeniedException",
        error_code,
        message: message.to_string(),
    }
}

/// The common `ValidationException`, as this service answers it — at the 400 the shape's own
/// `@httpError` declares (`smithy_query(query="shape",shape="ValidationException")`).
fn invalid(error_code: &'static str, message: &str) -> Refusal {
    Refusal {
        status: 400,
        shape: "ValidationException",
        error_code,
        message: message.to_string(),
    }
}

/// The modelled `ConflictException`, as this service answers it: at the 409 the shape's own
/// `@httpError` declares (`smithy_query(query="shape",shape="ConflictException")`), because
/// this service states no status of its own for either half of the gateway-to-server link.
fn conflict(error_code: &'static str, message: &str) -> Refusal {
    Refusal {
        status: 409,
        shape: "ConflictException",
        error_code,
        message: message.to_string(),
    }
}

/// What the service really answered `operation` with, compared against the row's `Refusal`.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    expected: &Refusal,
) {
    let reply = call(router, operation, body).await;
    let observed = (
        reply.status,
        reply.code.as_deref(),
        reply.str_at("/ErrorCode"),
        message_of(&reply),
    );
    assert_eq!(
        observed,
        (
            expected.status,
            Some(expected.shape),
            Some(expected.error_code),
            expected.message.clone(),
        ),
        "case {case:?}: {operation} must be refused with {expected:?}, got {:?}",
        reply.body
    );
    // The sentence is AWS's text for the condition, so nothing the request carried may
    // appear in it — an ARN, a host or a name is a request value, not part of the
    // template. Where the sentence names a resource at all, it is read off the STORE (the
    // server a gateway is already associated with), which is never the one the refused
    // request spelled.
    let message = message_of(&reply);
    for value in request_values(body) {
        assert!(
            !message.contains(&value),
            "case {case:?}: {operation} must not echo the request value {value:?} in its \
             refusal, got {message:?}"
        );
    }
}

/// Every string the request body carries, so a refusal can be checked for echoing one.
fn request_values(body: &Value) -> Vec<String> {
    match body {
        Value::String(text) => vec![text.clone()],
        Value::Array(items) => items.iter().flat_map(request_values).collect(),
        Value::Object(members) => members.values().flat_map(request_values).collect(),
        _ => Vec::new(),
    }
}

/// The request that puts one set of property mappings on `arn`.
fn put_mappings_body(arn: &str, role: &str) -> Value {
    json!({
        "HypervisorArn": arn,
        "IamRoleArn": role,
        "VmwareToAwsTagMappings": expected_mappings(&[mapping(
            "department",
            "finance",
            "Department",
            "Finance",
        )]),
    })
}

/// RULE: every condition is answered with the status, the `ErrorCode` and the sentence that
/// belong to THAT condition, whichever operation and whichever ARN reached it — where the
/// condition is what the request asked for and was refused, so two operations asking
/// different things of one record state meet two conditions and take each one's own answer.
///
/// The rows are held against the crate's catalog of refusal codes at the end, so the census
/// spans every condition the state declares one for bar the request-body faults
/// [`PINNED_BY_ANOTHER_SUITE`] hands to their own suites.
#[tokio::test]
async fn every_refusal_states_its_own_condition() {
    let engine = build_engine();
    let router = build_router(&engine);

    // The scene: a gateway and a hypervisor that really exist (so a refusal is about what
    // the request named and not about an empty store), and a hypervisor no gateway serves.
    let live_gateway = create(&router, "gw-live").await;
    let unserved = import(&router, "hv-unserved", HOST).await;
    let role = role_arn("aws", "refusals");

    // The other end of the same scene: a gateway this store holds a server link for, and a
    // SECOND server a later association can name. The two conflict conditions are facts of
    // that link — one request contradicts a link that exists, the other a link that does
    // not — and the sentence of the first names the server read off the record, which is
    // never the server the refused request carried.
    let linked_gateway = create(&router, "gw-linked").await;
    let held_server = import(&router, "hv-held", "198.51.100.92").await;
    let other_server = import(&router, "hv-other", "198.51.100.93").await;
    let linked = associate(&router, &linked_gateway, &held_server).await;
    assert_eq!(
        linked.status, 200,
        "the association the conflict rows stand on must answer 200, got {} {:?}",
        linked.status, linked.body
    );

    // (case, operation, request body, the refusal it must take). The rows differ in the
    // condition, in the operation that reaches it, in the status the condition is answered
    // at, and in how the ARN came to name nothing (never created, a resource type this
    // service names for something else, another partition).
    let rows: Vec<(String, &str, Value, Refusal)> = vec![
        (
            "a gateway that was never created".to_string(),
            "DisassociateGatewayFromServer",
            json!({ "GatewayArn": never_created_arn() }),
            not_found(GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE),
        ),
        (
            "a GatewayArn naming a hypervisor resource".to_string(),
            "DisassociateGatewayFromServer",
            json!({ "GatewayArn": unserved.clone() }),
            invalid(INVALID_RESOURCE_ARN, UNEXPECTED_TYPE_MESSAGE),
        ),
        (
            "an association whose gateway names nothing".to_string(),
            "AssociateGatewayToServer",
            json!({ "GatewayArn": never_created_arn(), "ServerArn": unserved.clone() }),
            not_found(GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE),
        ),
        (
            "an association whose server names nothing".to_string(),
            "AssociateGatewayToServer",
            json!({
                "GatewayArn": live_gateway.clone(),
                "ServerArn": arn_of("hypervisor", "hv-1111111111nonexistent"),
            }),
            not_found(HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE),
        ),
        (
            "a connection test whose gateway names nothing".to_string(),
            "TestHypervisorConfiguration",
            json!({ "GatewayArn": never_created_arn(), "Host": HOST }),
            invalid(INVALID_PARAMETER, INVALID_PARAMETER_MESSAGE),
        ),
        (
            "a connection test naming a gateway of another partition".to_string(),
            "TestHypervisorConfiguration",
            json!({
                "GatewayArn": format!(
                    "arn:aws-cn:backup-gateway:{REGION}:{}:gateway/bgw-0000000000000888",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "Host": HOST,
            }),
            invalid(INVALID_PARAMETER, INVALID_PARAMETER_MESSAGE),
        ),
        (
            "a connection test of a host no record carries".to_string(),
            "TestHypervisorConfiguration",
            json!({ "GatewayArn": live_gateway.clone(), "Host": "203.0.113.77" }),
            not_found(HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE),
        ),
        (
            "a mappings read of a hypervisor that carries none".to_string(),
            "GetHypervisorPropertyMappings",
            json!({ "HypervisorArn": unserved.clone() }),
            not_found(MAPPINGS_NOT_FOUND, MAPPINGS_NOT_FOUND_MESSAGE),
        ),
        (
            "a mappings read of an ARN naming no hypervisor".to_string(),
            "GetHypervisorPropertyMappings",
            json!({ "HypervisorArn": arn_of("hypervisor", "hv-2222222222nonexistent") }),
            not_found(HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE),
        ),
        // The same record state as the mappings read two rows up, asked for by the one
        // operation that needs those mappings CONFIGURED rather than needing them to report:
        // a precondition of the sync, answered as the permissions condition it is.
        (
            "a metadata sync of a hypervisor that carries no mappings".to_string(),
            "StartVirtualMachinesMetadataSync",
            json!({ "HypervisorArn": unserved.clone() }),
            denied(MAPPINGS_NOT_CONFIGURED, MAPPINGS_NOT_CONFIGURED_MESSAGE),
        ),
        // ... and the precondition is asked before any record is looked for, so an ARN that
        // names nothing takes that same condition's answer and not the not-found of the row
        // above: the condition decides the answer, not what the ARN turned out to name.
        (
            "a metadata sync of an ARN naming no hypervisor".to_string(),
            "StartVirtualMachinesMetadataSync",
            json!({ "HypervisorArn": arn_of("hypervisor", "hv-3333333333nonexistent") }),
            denied(MAPPINGS_NOT_CONFIGURED, MAPPINGS_NOT_CONFIGURED_MESSAGE),
        ),
        (
            "a mappings put for a hypervisor no gateway serves".to_string(),
            "PutHypervisorPropertyMappings",
            put_mappings_body(&unserved, &role),
            invalid(GATEWAY_OUT_OF_DATE, GATEWAY_OUT_OF_DATE_MESSAGE),
        ),
        (
            "a machine ARN no sync ever reported".to_string(),
            "GetVirtualMachine",
            json!({ "ResourceArn": arn_of("vm", "vm-1111111111111111") }),
            not_found(
                VIRTUAL_MACHINE_NOT_FOUND,
                VIRTUAL_MACHINE_NOT_FOUND_MESSAGE,
            ),
        ),
        (
            "a machine read naming a gateway that exists".to_string(),
            "GetVirtualMachine",
            json!({ "ResourceArn": live_gateway.clone() }),
            invalid(INVALID_RESOURCE_ARN, UNEXPECTED_TYPE_MESSAGE),
        ),
        (
            "a disassociation of a gateway associated with no server".to_string(),
            "DisassociateGatewayFromServer",
            json!({ "GatewayArn": live_gateway.clone() }),
            conflict(GATEWAY_NOT_ASSOCIATED, GATEWAY_NOT_ASSOCIATED_MESSAGE),
        ),
        (
            "an association of a gateway already associated with another server".to_string(),
            "AssociateGatewayToServer",
            json!({ "GatewayArn": linked_gateway.clone(), "ServerArn": other_server.clone() }),
            conflict(
                GATEWAY_ALREADY_ASSOCIATED,
                &gateway_already_associated_message(&held_server),
            ),
        ),
    ];

    for (case, operation, body, expected) in &rows {
        assert_refused(&router, case, operation, body, expected).await;
    }

    // The completeness claim this census makes, checked rather than asserted in prose: every
    // `ErrorCode` this service can refuse a client with is a row above, or one of the
    // request-body faults another suite owns — and that suite is a file of this crate which
    // really names the code, so a carve-out cannot point at a suite that pins nothing. The
    // catalog comes from the crate's own state constants, so a condition declared there with
    // no row here fails this suite.
    let catalog = error_codes();
    let code_of = |constant: &str| -> &'static str {
        catalog
            .iter()
            .find(|(name, _)| *name == constant)
            .unwrap_or_else(|| panic!("case {constant:?}: it must be a code of the catalog"))
            .1
    };
    let mut spanned: BTreeSet<&str> = rows
        .iter()
        .map(|(_, _, _, expected)| expected.error_code)
        .collect();
    for (constant, suite) in PINNED_BY_ANOTHER_SUITE {
        let owner = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/all")
            .join(format!("{suite}.rs"));
        let text = fs::read_to_string(&owner).unwrap_or_else(|error| {
            panic!(
                "case {constant:?}: the suite this census leaves the condition to must be a \
                 suite of this crate, reading {} gave {error}",
                owner.display()
            )
        });
        let code = code_of(constant);
        assert!(
            text.contains(constant) || text.contains(code),
            "case {constant:?}: the suite {suite:?} this census leaves the condition to must \
             pin it, and it names neither the constant nor {code:?}"
        );
        spanned.insert(code);
    }
    let every_code: BTreeSet<&str> = catalog.iter().map(|(_, value)| *value).collect();
    assert_eq!(
        spanned,
        every_code,
        "the table must span every condition this service refuses with, bar the request-body \
         faults {PINNED_BY_ANOTHER_SUITE:?} their own suites pin, got {spanned:?}"
    );
}

/// The counterpart: each refusal above is a fact of the STORE and not of the request, so
/// the very same call succeeds once the state it needed exists — a refusal this service
/// states is never the only answer an operation has.
#[tokio::test]
async fn the_same_call_succeeds_once_the_state_it_needed_exists() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A gateway associated with a hypervisor whose host this service holds: the scene every
    // refusal of the suite above was missing — and the association itself is the counterpart
    // of the conflict a gateway already associated with another server is refused with, since
    // this gateway carries no link yet.
    let hypervisor = import(&router, "hv-served", HOST).await;
    let gateway = create(&router, "gw-served").await;
    let associated = associate(&router, &gateway, &hypervisor).await;
    assert_eq!(
        associated.status, 200,
        "the association must answer 200, got {} {:?}",
        associated.status, associated.body
    );

    // The connection test the unresolvable gateway was refused for.
    let tested = call(
        &router,
        "TestHypervisorConfiguration",
        &json!({ "GatewayArn": gateway.clone(), "Host": HOST }),
    )
    .await;
    assert_eq!(
        tested.status, 200,
        "case connection test: a gateway this store holds must pass, got {} {:?}",
        tested.status, tested.body
    );

    // The mappings put the unserved hypervisor was refused for, and the read that was
    // refused as missing mappings before it.
    let role = role_arn("aws", "accepted");
    let put = call(
        &router,
        "PutHypervisorPropertyMappings",
        &put_mappings_body(&hypervisor, &role),
    )
    .await;
    assert_eq!(
        (put.status, put.str_at("/HypervisorArn")),
        (200, Some(hypervisor.as_str())),
        "case mappings put: a served hypervisor must take the mappings, got {} {:?}",
        put.status,
        put.body
    );
    let read = get_mappings(&router, &hypervisor).await;
    assert_eq!(
        (read.status, read.str_at("/IamRoleArn")),
        (200, Some(role.as_str())),
        "case mappings read: the mappings just written must read back, got {} {:?}",
        read.status,
        read.body
    );

    // The metadata sync the hypervisor with no mappings was refused for: the put above is
    // exactly the state its precondition wanted, so the same call is now served.
    let started = start_sync(&router, &hypervisor).await;
    assert_eq!(
        (started.status, started.str_at("/HypervisorArn")),
        (200, Some(hypervisor.as_str())),
        "case metadata sync: a hypervisor whose mappings are configured must sync, got {} {:?}",
        started.status,
        started.body
    );

    // The disassociation the unresolvable gateway, and the gateway associated with no
    // server, were both refused for: here the gateway exists and the link does too.
    let cleared = call(
        &router,
        "DisassociateGatewayFromServer",
        &json!({ "GatewayArn": gateway.clone() }),
    )
    .await;
    assert_eq!(
        (cleared.status, cleared.str_at("/GatewayArn")),
        (200, Some(gateway.as_str())),
        "case disassociation: a stored gateway must be disassociated, got {} {:?}",
        cleared.status,
        cleared.body
    );

    // And the machine read: a machine a succeeded sync discovered reads back, where an ARN
    // no sync ever reported is refused as a missing machine.
    let machine = synced_machine(&engine, &router).await;
    let found = call(
        &router,
        "GetVirtualMachine",
        &json!({ "ResourceArn": machine.clone() }),
    )
    .await;
    assert_eq!(
        (found.status, found.str_at("/VirtualMachine/ResourceArn")),
        (200, Some(machine.as_str())),
        "case machine read: a machine the service reports must read back, got {} {:?}",
        found.status,
        found.body
    );
}

/// The ARN of one virtual machine this service reports: a hypervisor a sync can run on,
/// with a sync started far enough in the past that its inventory has already fallen due.
async fn synced_machine(engine: &Arc<engine::InMemoryEngine>, router: &MultiServiceRouter) -> String {
    let hypervisor = syncable_hypervisor(router, "hv-synced", "198.51.100.91").await;
    start_sync_at(
        engine,
        &hypervisor,
        SystemTime::now() - Duration::from_secs(3_600),
    );
    let listed = call(
        router,
        "ListVirtualMachines",
        &json!({ "HypervisorArn": hypervisor }),
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "ListVirtualMachines must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    let arn = listed
        .body
        .pointer("/VirtualMachines/0/ResourceArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "a sync that has fallen due must report an inventory, got {:?}",
                listed.body
            )
        });
    arn.to_string()
}
