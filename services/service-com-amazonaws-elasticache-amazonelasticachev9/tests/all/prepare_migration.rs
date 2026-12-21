// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `PrepareMigration`.
//!
//! The rule under test: `PrepareMigration` opens the ONE data migration a
//! serverless cache carries — "validating the configuration and setting up the
//! migration resources" — on the single stored copy of the cache the request
//! names, so it refuses with that cache's modelled fault when the store says no
//! migration can be opened on it (the cache is not held, is not reached over
//! IPv4, is not in a state that admits the change, or already carries an open
//! migration), and otherwise records the migration together with the source
//! endpoints the request named and answers with the cache as the store now holds
//! it. That record is what a later read reports and what a `StartMigration`
//! begins its data sync from.
//!
//! The tests are tables: each row is one input along an axis the rule
//! generalises over (which network type the target is on, how many source
//! endpoints the list carries and at which published port bound, how the cache
//! name is spelled, and which gate the store trips), so no single recorded
//! request is what makes them pass.
//!
//! Every assertion goes over the wire, through the same router the production
//! emulator mounts, with the shared `harness` request builder and XML reader. The
//! stored record is read back through `DescribeServerlessCaches` and — for the
//! source endpoints, which no read projects — through the same store the handlers
//! read.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{assert_refusal, params, poll_until, Emulator, REGION};

/// The `awsQuery` code of `InvalidParameterValueException`, which is the code a
/// client branches on rather than the shape's name.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The `CustomerNodeEndpoint` form pairs for one list of source endpoints.
///
/// awsQuery indexes a wrapped list's elements from 1 beneath the member segment,
/// which is the layout the AWS SDKs send (`CustomerNodeEndpointList` declares no
/// `xmlName` on its member, so the segment is the Smithy default `member`).
fn endpoint_params(endpoints: &[(&str, Option<i32>)]) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (index, (address, port)) in endpoints.iter().enumerate() {
        let position = index + 1;
        pairs.push((
            format!("CustomerNodeEndpointList.member.{position}.Address"),
            (*address).to_string(),
        ));
        if let Some(port) = port {
            pairs.push((
                format!("CustomerNodeEndpointList.member.{position}.Port"),
                port.to_string(),
            ));
        }
    }
    pairs
}

/// Create one serverless cache — on `network_type` when a row names one — and
/// read it back until the clock has settled it at `available` with no migration:
/// the state a cache a migration can be prepared on is in.
async fn available_cache(emulator: &Emulator, case: &str, name: &str, network_type: Option<&str>) {
    let mut request = params(&[("ServerlessCacheName", name), ("Engine", "valkey")]);
    if let Some(network_type) = network_type {
        request.extend(params(&[("NetworkType", network_type)]));
    }
    let created = emulator.call("CreateServerlessCache", &request).await;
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

/// The form pairs of a `PrepareMigration` naming `name` and `endpoints`.
fn prepare_params(name: &str, endpoints: &[(&str, Option<i32>)]) -> Vec<(String, String)> {
    let mut request = params(&[("ServerlessCacheName", name)]);
    request.extend(endpoint_params(endpoints));
    request
}

// ──────────────────── the migration a preparation opens ──────────────────────

/// One accepted preparation.
#[derive(Debug, Clone, Copy)]
struct PreparedCase {
    case: &'static str,
    name: &'static str,
    /// The source endpoint the list carries, address and port.
    endpoint: (&'static str, i32),
}

/// The axis: which port the one source endpoint names — the engine's own, and
/// both published bounds of a TCP port — and under which name the cache is held.
const PREPARED_CASES: &[PreparedCase] = &[
    PreparedCase {
        case: "a source endpoint on the engine's port",
        name: "engine-port-target",
        endpoint: ("one.source.example.internal", 6379),
    },
    PreparedCase {
        case: "a source endpoint on the lowest port",
        name: "low-port-target",
        endpoint: ("low.source.example.internal", 1),
    },
    PreparedCase {
        case: "a source endpoint on the highest port",
        name: "high-port-target",
        endpoint: ("high.source.example.internal", 65_535),
    },
];

/// RULE: an accepted preparation records the migration — `prepared`, with the
/// cache's own endpoint as the migration endpoint and the source endpoints the
/// request named — on the stored cache, so a later read reports it, a second
/// preparation is refused, and a `StartMigration` begins its data sync from that
/// record.
#[tokio::test]
async fn a_preparation_records_the_migration_the_cache_then_carries() {
    for case in PREPARED_CASES {
        let emulator = Emulator::new();
        available_cache(&emulator, case.case, case.name, None).await;

        let (address, port) = case.endpoint;
        let request = prepare_params(case.name, &[(address, Some(port))]);
        let prepared = emulator.call("PrepareMigration", &request).await;
        assert_eq!(
            prepared.status, 200,
            "case {:?}: PrepareMigration must answer 200, got {} {}",
            case.case, prepared.status, prepared.body
        );
        assert_eq!(
            prepared.text("ServerlessCacheName"),
            Some(case.name),
            "case {:?}: the answer must be the cache the request named, got {:?}",
            case.case,
            prepared.text("ServerlessCacheName")
        );
        assert_eq!(
            prepared.text("Migration/Status"),
            Some(state::MIGRATION_STATUS_PREPARED),
            "case {:?}: the migration must report {:?}, got {:?}",
            case.case,
            state::MIGRATION_STATUS_PREPARED,
            prepared.text("Migration/Status")
        );
        // "The standard endpoint of the serverless cache" is what a migration
        // reports as its endpoint, so it is the cache's own rather than the
        // source's.
        assert_eq!(
            prepared.text("Migration/MigrationEndpoint/Address"),
            prepared.text("Endpoint/Address"),
            "case {:?}: the migration endpoint must be the cache's own, got {:?} beside {:?}",
            case.case,
            prepared.text("Migration/MigrationEndpoint/Address"),
            prepared.text("Endpoint/Address")
        );
        // No side has been asked to cut over yet: that is what a `StartMigration`
        // says.
        assert_eq!(
            prepared.text("Migration/CutoverMode"),
            None,
            "case {:?}: a prepared migration names no cutover mode, got {}",
            case.case,
            prepared.body
        );

        // The answer is not a value the handler made up for this response: the
        // stored cache carries the migration, and a read of the cache reports it.
        let described = emulator
            .call(
                "DescribeServerlessCaches",
                &params(&[("ServerlessCacheName", case.name)]),
            )
            .await;
        assert_eq!(
            (described.status, described.text("Migration/Status")),
            (200, Some(state::MIGRATION_STATUS_PREPARED)),
            "case {:?}: the read must report the prepared migration, got {} {}",
            case.case,
            described.status,
            described.body
        );
        // The endpoints the request named are what the migration will read FROM;
        // no read projects them, so they are asserted against the same store the
        // handlers read.
        let stored = emulator.with_state(|store| {
            store
                .serverless_caches
                .get(case.name)
                .and_then(|cache| cache.migration.as_ref())
                .map(|migration| migration.source_endpoints.clone())
        });
        assert_eq!(
            stored,
            Some(vec![state::SourceEndpointRecord {
                address: address.to_string(),
                port,
            }]),
            "case {:?}: the migration must carry the source endpoint the request named, got {:?}",
            case.case,
            stored
        );

        // One migration per target: the second preparation is refused for the
        // migration the cache carries, in the sentence this service answers for
        // that class.
        let again = emulator.call("PrepareMigration", &request).await;
        assert_refusal(
            case.case,
            &again,
            400,
            "ServerlessCacheAlreadyUnderMigrationFault",
            "Serverless cache already under migration.",
        );

        // The prepared record is what a data sync begins from: `StartMigration`
        // names no source of its own for a serverless cache and moves exactly
        // this migration on.
        let started = emulator
            .call(
                "StartMigration",
                &params(&[("ServerlessCacheName", case.name)]),
            )
            .await;
        assert_eq!(
            (started.status, started.text("Migration/Status")),
            (200, Some(state::MIGRATION_STATUS_SYNCING)),
            "case {:?}: the sync must begin from the prepared migration, got {} {}",
            case.case,
            started.status,
            started.body
        );
    }
}

// ───────────────────────── the target's network type ─────────────────────────

/// Every value the modelled `NetworkType` takes (`smithy_query(query="shape",
/// shape="NetworkType")`: `ipv4 | ipv6 | dual_stack`), beside whether a
/// serverless cache created on it can be the target of a data migration, and the
/// way ElastiCache NAMES that address family in the refusal — written out here
/// rather than read from the service's own helper, so the spelling is pinned
/// instead of being whatever that helper says: the migration reads into the cache
/// over IPv4, so that is the one network type it is prepared on.
const NETWORK_TYPES: &[(&str, bool, &str)] = &[
    ("ipv4", true, "IPv4"),
    ("ipv6", false, "IPv6"),
    ("dual_stack", false, "Dual Stack"),
];

/// RULE: a serverless cache that is not reached over IPv4 is no migration
/// target, so a preparation naming one is refused 400
/// `InvalidParameterValueException` over the CLASS of cache it named — a
/// serverless cache on that network type, named the way the API's prose names an
/// address family — and nothing is recorded on it.
#[tokio::test]
async fn a_target_not_reached_over_ipv4_is_refused_with_its_network_type() {
    for (network_type, prepared, prose) in NETWORK_TYPES {
        let emulator = Emulator::new();
        let name = format!("{}-target", network_type.replace('_', "-"));
        available_cache(&emulator, network_type, &name, Some(network_type)).await;

        let answered = emulator
            .call(
                "PrepareMigration",
                &prepare_params(&name, &[("source.example.internal", Some(6379))]),
            )
            .await;
        if *prepared {
            assert_eq!(
                (answered.status, answered.text("Migration/Status")),
                (200, Some(state::MIGRATION_STATUS_PREPARED)),
                "case {network_type:?}: a cache on this network type must be prepared, got {} {}",
                answered.status,
                answered.body
            );
            continue;
        }
        assert_refusal(
            network_type,
            &answered,
            400,
            INVALID_PARAMETER_VALUE,
            &format!("Migration is not supported for serverless caches with {prose} network type."),
        );
        // A refused preparation sets nothing up: the cache carries no migration
        // afterwards, and the read says so.
        let described = emulator
            .call(
                "DescribeServerlessCaches",
                &params(&[("ServerlessCacheName", &name)]),
            )
            .await;
        assert_eq!(
            described.text("Migration/Status"),
            None,
            "case {network_type:?}: the refused preparation must record no migration, got {}",
            described.body
        );
    }
}

// ───────────────────── what the store cannot serve ───────────────────────────

/// RULE: a preparation the store cannot serve is refused with the cache's own
/// modelled fault — the name of a cache the account does not hold is a 404
/// `ServerlessCacheNotFoundFault` quoting the name as the request spelled it,
/// and a cache that is not provisioned and idle is a 400
/// `InvalidServerlessCacheStateFault` stating that the cache is not available.
#[tokio::test]
async fn a_preparation_the_store_cannot_serve_is_refused_with_the_caches_fault() {
    let emulator = Emulator::new();
    available_cache(&emulator, "held cache", "held-cache", None).await;
    // The cache is held where the gate is, rather than racing the transition the
    // clock owes a create: a suite that asserts about the GATE holds the record
    // there.
    emulator.with_state(|store| {
        let cache = store
            .serverless_caches
            .get_mut("held-cache")
            .expect("the cache this suite created must be stored");
        cache.status = state::SERVERLESS_STATUS_CREATING.to_string();
        cache.pending_status = Some(state::PendingTransition {
            due: ::std::time::SystemTime::now() + crate::harness::HELD_OUT_OF_REACH,
            status: state::SERVERLESS_STATUS_AVAILABLE.to_string(),
        });
    });

    // The name is spelled differently in each row, so a sentence that quoted a
    // fixed name would differ from the one answered.
    for spelling in ["no-such-cache", "No-Such-Cache"] {
        let refused = emulator
            .call(
                "PrepareMigration",
                &prepare_params(spelling, &[("source.example.internal", Some(6379))]),
            )
            .await;
        assert_refusal(
            spelling,
            &refused,
            404,
            "ServerlessCacheNotFoundFault",
            &format!("Serverless cache with name {spelling} not found."),
        );
    }

    let refused = emulator
        .call(
            "PrepareMigration",
            &prepare_params("held-cache", &[("source.example.internal", Some(6379))]),
        )
        .await;
    assert_refusal(
        "a cache that is still being created",
        &refused,
        400,
        "InvalidServerlessCacheStateFault",
        "Serverless cache is not in an available state to perform the requested action.",
    );
}

/// One refused request: the case, the form pairs beside the cache name, and the
/// sentence the refusal carries. Every row here is answered 400
/// `InvalidParameterValueException`.
struct RequestCase {
    case: &'static str,
    endpoints: &'static [(&'static str, Option<i32>)],
    /// The cache name the row names, when it is not the available cache.
    name: Option<&'static str>,
    message: &'static str,
}

/// RULE: the configuration a preparation validates is the request's as well —
/// the cache it names and the ONE source endpoint it reads from, each with an
/// address and a port a TCP endpoint can carry — and each row states the rule
/// the value broke.
#[tokio::test]
async fn a_preparation_whose_configuration_is_invalid_is_refused_per_member() {
    let rows: &[RequestCase] = &[
        RequestCase {
            case: "a blank cache name",
            endpoints: &[("source.example.internal", Some(6379))],
            name: Some("   "),
            message: "The parameter ServerlessCacheName must be provided and must not be blank.",
        },
        RequestCase {
            // The framework finds an absent required parameter before the
            // handler runs, and this service words that absence its own way
            // (`crate::service::absent_parameter`): the same code, with the
            // sentence for a parameter the request never carried.
            case: "no source endpoint at all",
            endpoints: &[],
            name: None,
            message: "The parameter CustomerNodeEndpointList must be provided.",
        },
        RequestCase {
            case: "a source endpoint with no address",
            endpoints: &[("", Some(6379))],
            name: None,
            message: "The parameter CustomerNodeEndpoint.Address must be provided and must not be \
                      blank.",
        },
        RequestCase {
            case: "a source endpoint with no port",
            endpoints: &[("source.example.internal", None)],
            name: None,
            message: "The parameter CustomerNodeEndpoint.Port must be provided and must not be \
                      blank.",
        },
        RequestCase {
            case: "a port one below the lowest",
            endpoints: &[("source.example.internal", Some(0))],
            name: None,
            message: "Invalid value 0 for Port: must be between 1 and 65535.",
        },
        RequestCase {
            case: "a port one above the highest",
            endpoints: &[("source.example.internal", Some(65_536))],
            name: None,
            message: "Invalid value 65536 for Port: must be between 1 and 65535.",
        },
        RequestCase {
            case: "two source endpoints for one serverless keyspace",
            endpoints: &[
                ("first.source.example.internal", Some(6379)),
                ("second.source.example.internal", Some(6380)),
            ],
            name: None,
            message: "List should have only one element.",
        },
    ];

    let emulator = Emulator::new();
    available_cache(&emulator, "the target of every row", "idle-cache", None).await;
    for row in rows {
        let refused = emulator
            .call(
                "PrepareMigration",
                &prepare_params(row.name.unwrap_or("idle-cache"), row.endpoints),
            )
            .await;
        assert_refusal(
            row.case,
            &refused,
            400,
            INVALID_PARAMETER_VALUE,
            row.message,
        );
    }
    // Every row above was refused before anything was set up: the cache the rows
    // named carries no migration.
    let described = emulator
        .call(
            "DescribeServerlessCaches",
            &params(&[("ServerlessCacheName", "idle-cache")]),
        )
        .await;
    assert_eq!(
        described.text("Migration/Status"),
        None,
        "a refused preparation must record no migration, got {}",
        described.body
    );
}
