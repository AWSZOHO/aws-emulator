// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH refusal a request gets when more than one answer is possible:
//! the class (status and error code) of a refusal, and the ORDER the checks that produce one
//! run in.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees.
//! The harness and the per-operation request helpers come from the sibling suites; this suite
//! adds no second copy of either.
//!
//! The rules, each asserted over a SET of inputs rather than one recorded call:
//!
//! * a request's own VALUES are judged before anything is resolved: a connection id past the
//!   bound of the narrowing this service resolves a connection through is refused as a
//!   validation error against that narrowing's member, not reported as a connection that does
//!   not exist — over every operation handed a connection id, every length past the bound, and
//!   with the bound itself and a well-formed short id as the contrast rows;
//! * a clause about one of those ids quotes the WHOLE value a caller sent, however long;
//! * an operation whose feature the domain's engine does not provide is refused with the
//!   modelled `DisabledOperationException` naming the domain's version, before anything inside
//!   the domain is resolved — over every direct-query data-source operation and two engine
//!   releases that serve none of them, with a domain whose engine does serve them as the
//!   contrast;
//! * the prerequisites fine-grained access control needs are stated before the master user it
//!   grants everything to, each as a fixed sentence;
//! * a VPC endpoint create that names no subnet is refused for the subnet, before the domain
//!   the endpoint would serve is resolved;
//! * two refusals AWS words as fixed sentences carry no value of the request: a maintenance
//!   start whose parameters the operation cannot act on, and a domain named as its own
//!   replication peer.

use serde_json::{json, Value};

use super::connection_decisions::{accept, delete_inbound, delete_outbound, error_message, reject};
use super::control_plane_refusal_wording::message;
use super::cross_cluster_connections::created_domain;
use super::data_source_registry::{add, get, list};
use super::domain_lifecycle::{error_code, Answer, Emulator, PREFIX, RECORDED_NOT_FOUND_STATUS};
use super::domain_maintenance::{start as start_maintenance, MAINTENANCE_TYPES};
use super::vpc_endpoints::{create_endpoint, vpc_domain};

/// The status and code every refused INPUT of this service travels under: `ValidationException`
/// is `@error("client") @httpError(400)`.
const REFUSED_INPUT: (u16, &str) = (400, "ValidationException");

/// The status and code an operation the domain's software does not serve travels under:
/// `DisabledOperationException` is `@httpError(409)`
/// (`smithy_query(query="operation",operation="GetDataSource")`).
const UNAVAILABLE_OPERATION: (u16, &str) = (409, "DisabledOperationException");

// ---------------------------------------------------------------------------
// A connection id is judged before any connection is looked up
// ---------------------------------------------------------------------------

/// The constraint set the values of a connection report's filter satisfy, as this model
/// declares it (`smithy_query(query="shape",shape="NonEmptyString")`, the element shape of
/// `ValueStringList`: `@length(min: 1, max: 100)` and
/// `@pattern("^[a-zA-Z0-9\\-\\_\\.]+$")`, quoted without the whole-value pair the way this
/// service publishes an expression).
const FILTER_VALUE_SET: &str = "Member must have length less than or equal to 100, Member must \
                                have length greater than or equal to 1, Member must satisfy \
                                regular expression pattern: [a-zA-Z0-9\\-\\_\\.]+";

/// The clause a connection id past that bound earns: stated at the filter member the service
/// narrows by, with the id as the value that member carried.
fn filter_clause(connection_id: &str) -> String {
    format!(
        "1 validation error detected: Value '[{connection_id}]' at 'filters.1.member.values' \
         failed to satisfy constraint: Member must satisfy constraint: [{FILTER_VALUE_SET}]"
    )
}

/// The clause a connection id past the ceiling the model declares for the id ITSELF earns
/// (`smithy_query(query="shape",shape="ConnectionId")`: `@length(min: 10, max: 256)`).
fn ceiling_clause(connection_id: &str) -> String {
    format!(
        "1 validation error detected: Value '{connection_id}' at 'connectionId' failed to \
         satisfy constraint: Member must have length less than or equal to 256"
    )
}

/// A well-formed connection id of `length` characters: `ConnectionId`'s pattern is
/// `^[a-z][a-z0-9\-]+$`, so every row below differs from the others only in LENGTH.
fn connection_id(length: usize) -> String {
    format!("cc-{}", "a".repeat(length.saturating_sub(3)))
}

/// Every operation handed a connection id, each answered for `id`.
async fn decided(emulator: &Emulator, id: &str) -> Vec<(&'static str, Answer)> {
    vec![
        ("AcceptInboundConnection", accept(emulator, id).await),
        ("RejectInboundConnection", reject(emulator, id).await),
        ("DeleteInboundConnection", delete_inbound(emulator, id).await),
        (
            "DeleteOutboundConnection",
            delete_outbound(emulator, id).await,
        ),
    ]
}

#[tokio::test]
async fn a_connection_id_past_the_narrowing_bound_is_refused_before_any_lookup() {
    let emulator = Emulator::new();

    // One row per length past the bound: the first value past it, one well inside the id's
    // own ceiling, and the ceiling itself.
    for length in [101usize, 150, 256] {
        let id = connection_id(length);
        for (operation, answer) in decided(&emulator, &id).await {
            let case = format!("{operation} with a {length}-character id");
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                REFUSED_INPUT,
                "case {case}: expected the input to be refused, got {} with {:?}",
                answer.status,
                answer.body
            );
            let expected = filter_clause(&id);
            let stated = error_message(&answer);
            assert_eq!(
                stated, expected,
                "case {case}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The other side of the bound: an id AT it, and one at the id's own minimum length, are
    // values the service narrows by — so what each operation answers is that the connection
    // does not exist.
    for length in [100usize, 10] {
        let id = connection_id(length);
        for (operation, answer) in decided(&emulator, &id).await {
            let case = format!("{operation} with a {length}-character id");
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                (RECORDED_NOT_FOUND_STATUS, "ResourceNotFoundException"),
                "case {case}: expected the missing-connection refusal, got {} with {:?}",
                answer.status,
                answer.body
            );
            let expected = format!("Connection ID {id} does not exist");
            let stated = error_message(&answer);
            assert_eq!(
                stated, expected,
                "case {case}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_clause_about_a_connection_id_quotes_the_whole_value() {
    let emulator = Emulator::new();

    // One row per length past the id's OWN ceiling: the first value past it, and one far
    // past it — the lengths at which a value abbreviated in the clause would differ from the
    // value the caller sent.
    for length in [257usize, 600] {
        let id = connection_id(length);
        for (operation, answer) in decided(&emulator, &id).await {
            let case = format!("{operation} with a {length}-character id");
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                REFUSED_INPUT,
                "case {case}: expected the input to be refused, got {} with {:?}",
                answer.status,
                answer.body
            );
            let expected = ceiling_clause(&id);
            let stated = error_message(&answer);
            assert_eq!(
                stated, expected,
                "case {case}: expected the whole value quoted, got {stated:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// An operation the domain's engine does not serve
// ---------------------------------------------------------------------------

/// What the service answers a call the domain's software does not serve: one fixed sentence,
/// naming neither the domain nor its version nor the resource the call was about.
const OPERATION_UNSUPPORTED: &str = "This operation is not supported for this domain version.";

/// `UpdateDataSource`: `PUT /2021-01-01/opensearch/domain/{DomainName}/dataSource/{Name}`.
async fn update_data_source(emulator: &Emulator, domain: &str, name: &str, body: Value) -> Answer {
    emulator
        .call(
            "PUT",
            &format!("{PREFIX}/opensearch/domain/{domain}/dataSource/{name}"),
            Some(body),
        )
        .await
}

/// `DeleteDataSource`: `DELETE /2021-01-01/opensearch/domain/{DomainName}/dataSource/{Name}`.
async fn delete_data_source(emulator: &Emulator, domain: &str, name: &str) -> Answer {
    emulator
        .call(
            "DELETE",
            &format!("{PREFIX}/opensearch/domain/{domain}/dataSource/{name}"),
            None,
        )
        .await
}

/// The `DataSourceType` an add and an update carry, with the role the catalog is read under.
fn s3_glue() -> Value {
    json!({
        "S3GlueDataCatalog": { "RoleArn": "arn:aws:iam::123456789012:role/s3-glue-reader" },
    })
}

/// Every direct-query data-source operation of `domain`, each answered.
async fn data_source_calls(emulator: &Emulator, domain: &str) -> Vec<(&'static str, Answer)> {
    let name = "a_catalog";
    vec![
        (
            "AddDataSource",
            add(
                emulator,
                domain,
                json!({ "Name": name, "DataSourceType": s3_glue() }),
            )
            .await,
        ),
        ("GetDataSource", get(emulator, domain, name).await),
        ("ListDataSources", list(emulator, domain).await),
        (
            "UpdateDataSource",
            update_data_source(emulator, domain, name, json!({ "DataSourceType": s3_glue() })).await,
        ),
        (
            "DeleteDataSource",
            delete_data_source(emulator, domain, name).await,
        ),
    ]
}

/// `CreateDomain` for `name` on `engine_version`, asserting it was accepted.
async fn created_domain_on(emulator: &Emulator, name: &str, engine_version: &str) {
    let answer = emulator
        .create(json!({ "DomainName": name, "EngineVersion": engine_version }))
        .await;
    assert_eq!(
        answer.status, 200,
        "case CreateDomain({name:?}, {engine_version}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
}

#[tokio::test]
async fn a_data_source_call_on_an_engine_that_serves_none_is_refused_as_unavailable() {
    let emulator = Emulator::new();

    // Two releases of the engine that serves no direct query at all, one of each generation
    // the published catalog carries of it
    // (`smithy_query(query="shape",shape="VersionString")` spells both as
    // `Elasticsearch_X.Y`).
    for (index, engine_version) in ["Elasticsearch_7.10", "Elasticsearch_6.8"]
        .into_iter()
        .enumerate()
    {
        let domain = format!("legacy-engine-{index}");
        created_domain_on(&emulator, &domain, engine_version).await;
        for (operation, answer) in data_source_calls(&emulator, &domain).await {
            let case = format!("{operation} on a {engine_version} domain");
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                UNAVAILABLE_OPERATION,
                "case {case}: expected the operation to be reported unavailable, got {} with \
                 {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                message(&answer),
                OPERATION_UNSUPPORTED,
                "case {case}: expected {OPERATION_UNSUPPORTED:?}, got {:?}",
                answer.body
            );
        }
    }

    // The other side of the gate: on a domain whose engine DOES serve them, the same calls
    // are answered by each operation's own rules — the add is served, and a name no data
    // source of the domain carries is the request-validation refusal rather than this gate.
    let serving = "serving-engine";
    created_domain_on(&emulator, serving, super::domain_lifecycle::default_engine_version()).await;
    for (operation, answer) in data_source_calls(&emulator, serving).await {
        let case = format!("{operation} on a domain whose engine serves direct query");
        assert_ne!(
            error_code(&answer).as_str(),
            UNAVAILABLE_OPERATION.1,
            "case {case}: expected no availability gate, got {} with {:?}",
            answer.status,
            answer.body
        );
        assert_ne!(
            message(&answer),
            OPERATION_UNSUPPORTED,
            "case {case}: expected no availability sentence, got {:?}",
            answer.body
        );
    }
}

// ---------------------------------------------------------------------------
// The order the fine-grained access control rules are stated in
// ---------------------------------------------------------------------------

/// The sentences the service states for the three prerequisites of fine-grained access
/// control, and for the master user it has to name.
const NODE_TO_NODE_ENCRYPTION_REQUIRED: &str =
    "You must enable node-to-node encryption to use advanced security options.";
/// See [`NODE_TO_NODE_ENCRYPTION_REQUIRED`].
const ENCRYPTION_AT_REST_REQUIRED: &str =
    "You must enable encryption at rest to use advanced security options.";
/// See [`NODE_TO_NODE_ENCRYPTION_REQUIRED`].
const ENFORCE_HTTPS_REQUIRED: &str =
    "You must enable EnforceHTTPS in the domain endpoint options to use advanced security.";
/// See [`NODE_TO_NODE_ENCRYPTION_REQUIRED`].
const MASTER_USER_ARN_REQUIRED: &str =
    "You must specify a master user ARN in MasterUserOptions when the internal user database \
     is not enabled.";

#[tokio::test]
async fn the_access_control_prerequisites_are_stated_before_the_master_user() {
    let emulator = Emulator::new();

    // Each row switches fine-grained access control on with NO master user — so both rules
    // have something to say — and differs in how many prerequisites the configuration carries.
    // The sentence expected is the first prerequisite the configuration is missing, and the
    // master user's own sentence only once every prerequisite is met.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "no prerequisite at all",
            json!({}),
            NODE_TO_NODE_ENCRYPTION_REQUIRED,
        ),
        (
            "node-to-node encryption alone",
            json!({ "NodeToNodeEncryptionOptions": { "Enabled": true } }),
            ENCRYPTION_AT_REST_REQUIRED,
        ),
        (
            "both encryptions, no HTTPS-only endpoint",
            json!({
                "NodeToNodeEncryptionOptions": { "Enabled": true },
                "EncryptionAtRestOptions": { "Enabled": true },
            }),
            ENFORCE_HTTPS_REQUIRED,
        ),
        (
            "every prerequisite",
            json!({
                "NodeToNodeEncryptionOptions": { "Enabled": true },
                "EncryptionAtRestOptions": { "Enabled": true },
                "DomainEndpointOptions": { "EnforceHTTPS": true },
            }),
            MASTER_USER_ARN_REQUIRED,
        ),
        (
            "encryption at rest alone, so node-to-node is still the first missing one",
            json!({ "EncryptionAtRestOptions": { "Enabled": true } }),
            NODE_TO_NODE_ENCRYPTION_REQUIRED,
        ),
    ];

    for (index, (case, options, expected)) in rows.iter().enumerate() {
        let name = format!("fgac-order-{index}");
        let mut body = json!({
            "DomainName": name,
            "AdvancedSecurityOptions": { "Enabled": true, "InternalUserDatabaseEnabled": false },
        });
        for (member, value) in options.as_object().expect("every row is an object") {
            body[member] = value.clone();
        }
        let answer = emulator.create(body).await;
        assert_eq!(
            (answer.status, error_code(&answer).as_str()),
            REFUSED_INPUT,
            "case {case}: expected the create to be refused, got {} with {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            message(&answer),
            *expected,
            "case {case}: expected {expected:?}, got {:?}",
            answer.body
        );

        // A refused create leaves no domain behind, whichever rule refused it.
        let read = emulator.describe(&name).await;
        assert_eq!(
            error_code(&read).as_str(),
            "ResourceNotFoundException",
            "case {case}: expected the refused create to have left no domain, got {} with {:?}",
            read.status,
            read.body
        );
    }
}

// ---------------------------------------------------------------------------
// A VPC endpoint create names a subnet before it names a domain
// ---------------------------------------------------------------------------

/// What the service answers a create that names no subnet an endpoint could be placed in.
const SUBNET_ID_REQUIRED: &str = "The request does not contain a valid subnet Id.";

/// What it answers a create whose `DomainArn` names no domain it can serve an endpoint for.
const DOMAIN_UNAVAILABLE_FOR_VPC_ENDPOINT: &str =
    "Either the domain doesn't exist, it doesn't support creation of VPC endpoints, or you \
     don't have permission to create a VPC endpoint for the domain.";

#[tokio::test]
async fn a_vpc_endpoint_create_naming_no_subnet_is_refused_for_the_subnet() {
    let emulator = Emulator::new();
    let held = vpc_domain(&emulator, "endpoint-subnet-rule").await;
    // A well-formed domain ARN of this account naming no domain, derived from the one the
    // control plane itself reported.
    let (prefix, _) = held
        .rsplit_once('/')
        .expect("a domain ARN carries its resource name");
    let absent = format!("{prefix}/never-created-domain");

    // One row per way a request can name no subnet: no member at all, an empty list, and a
    // list whose only entry is blank.
    let rows: Vec<(&str, Value)> = vec![
        ("no SubnetIds member at all", json!({})),
        ("an empty SubnetIds list", json!({ "SubnetIds": [] })),
        ("a blank subnet id", json!({ "SubnetIds": ["  "] })),
        (
            "an empty list beside security groups",
            json!({ "SubnetIds": [], "SecurityGroupIds": ["sg-0123456789abcdef0"] }),
        ),
    ];

    for (case, vpc_options) in &rows {
        // Crossed with WHICH domain the create addresses: one this account holds and one it
        // does not — the subnet is what is wrong either way, so the answer cannot depend on
        // the domain.
        for (addresses, domain_arn) in [
            ("a domain this account holds", held.as_str()),
            ("a domain this account does not hold", absent.as_str()),
        ] {
            let case = format!("{case}, addressing {addresses}");
            let answer = create_endpoint(
                &emulator,
                json!({ "DomainArn": domain_arn, "VpcOptions": vpc_options }),
            )
            .await;
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                REFUSED_INPUT,
                "case {case}: expected the create to be refused, got {} with {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                message(&answer),
                SUBNET_ID_REQUIRED,
                "case {case}: expected {SUBNET_ID_REQUIRED:?}, got {:?}",
                answer.body
            );
        }
    }

    // The other side of the rule: a create that DOES name a subnet is past this check, so a
    // domain the account does not hold is what the next check states.
    let answer = create_endpoint(
        &emulator,
        json!({
            "DomainArn": absent,
            "VpcOptions": { "SubnetIds": ["subnet-0123456789abcdef0"] },
        }),
    )
    .await;
    assert_eq!(
        message(&answer),
        DOMAIN_UNAVAILABLE_FOR_VPC_ENDPOINT,
        "case a named subnet with a domain this account does not hold: expected \
         {DOMAIN_UNAVAILABLE_FOR_VPC_ENDPOINT:?}, got {:?}",
        answer.body
    );
}

// ---------------------------------------------------------------------------
// Two refusals stated as fixed sentences
// ---------------------------------------------------------------------------

/// What the service answers a maintenance start whose parameters it cannot act on.
const INVALID_PARAMETERS_IN_REQUEST: &str = "Invalid parameters provided in request";

#[tokio::test]
async fn a_maintenance_start_without_a_node_states_the_fixed_parameter_sentence() {
    let emulator = Emulator::new();
    let held = "maintenance-parameters";
    created_domain(&emulator, held).await;

    // One row per `MaintenanceType` the model publishes, so the sentence is asserted over the
    // action as well.
    for action in MAINTENANCE_TYPES {
        let case = format!("StartDomainMaintenance({held:?}, {action}, naming no node)");
        let answer = start_maintenance(&emulator, held, action, None).await;
        assert_eq!(
            (answer.status, error_code(&answer).as_str()),
            REFUSED_INPUT,
            "case {case}: expected the input to be refused, got {} with {:?}",
            answer.status,
            answer.body
        );
        let stated = message(&answer);
        assert_eq!(
            stated, INVALID_PARAMETERS_IN_REQUEST,
            "case {case}: expected {INVALID_PARAMETERS_IN_REQUEST:?}, got {stated:?}"
        );
        // The sentence carries nothing of the request: neither the action nor the domain, and
        // not the name of the member the service is missing.
        for value in [action, held, "NodeId"] {
            assert!(
                !stated.contains(value),
                "case {case}: the sentence states no value of the request, got {stated:?}"
            );
        }
    }
}

/// What the service answers a domain named as its own replication peer.
const DOMAIN_CANNOT_REPLICATE_TO_ITSELF: &str = "A domain cannot replicate to itself.";

#[tokio::test]
async fn a_domain_named_as_its_own_peer_states_the_fixed_sentence() {
    let emulator = Emulator::new();

    // One row per domain, so the sentence is asserted to carry no part of the name or of the
    // ARN the request addressed.
    for name in ["self-peer-one", "a-much-longer-self-peer-name"] {
        let created = emulator.create(json!({ "DomainName": name })).await;
        assert_eq!(
            created.status, 200,
            "case CreateDomain({name:?}): expected 200, got {} with {:?}",
            created.status, created.body
        );
        // The domain's own ARN, as the control plane itself reported it.
        let arn = created.body["DomainStatus"]["ARN"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case CreateDomain({name:?}): expected an ARN, got {:?}", created.body)
            })
            .to_owned();
        for dry_run in [None, Some(true)] {
            let case = format!("AddReplicationPeer({name:?} as its own peer, dry run {dry_run:?})");
            let mut body = json!({ "PeerDomainArn": arn });
            if let Some(dry_run) = dry_run {
                body["DryRun"] = json!(dry_run);
            }
            let answer = emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/opensearch/domain/{name}/replication/addPeer"),
                    Some(body),
                )
                .await;
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                REFUSED_INPUT,
                "case {case}: expected the input to be refused, got {} with {:?}",
                answer.status,
                answer.body
            );
            let stated = message(&answer);
            assert_eq!(
                stated, DOMAIN_CANNOT_REPLICATE_TO_ITSELF,
                "case {case}: expected {DOMAIN_CANNOT_REPLICATE_TO_ITSELF:?}, got {stated:?}"
            );
            for value in [name, arn.as_str()] {
                assert!(
                    !stated.contains(value),
                    "case {case}: the sentence states no value of the request, got {stated:?}"
                );
            }
        }
    }
}
