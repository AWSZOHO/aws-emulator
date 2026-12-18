// SPDX-License-Identifier: CC0-1.0

//! `TestConnection` and `DescribeConnections` — the connection slice of this service.
//!
//! The rules under test:
//!
//! 1. A connection is the record of ONE replication instance having been pointed at ONE
//!    endpoint: `TestConnection` persists it under that pair and answers with it in the
//!    status a running test carries, and `DescribeConnections` reports exactly that record
//!    from then on. The same endpoint tested from two replication instances is two
//!    connections; the same pair tested twice stays one.
//! 2. The test a call starts is not finished when it answers: the connection is reported
//!    `testing` until the transition the clock owes it falls due, and from then on it
//!    carries the status the test settled on.
//! 3. A connection reports the two resources it is between — their ARNs, and the
//!    identifiers those resources carry NOW — so an endpoint renamed after its connection
//!    was tested is reported under its new identifier, and a connection whose endpoint or
//!    replication instance has left the account is no longer reported at all.
//! 4. The report is narrowed by the filter names the `Filters` member doc publishes
//!    ("Valid filter names: endpoint-arn | replication-instance-arn") and paged by
//!    `MaxRecords` and `Marker`, inside the range the member doc publishes ("Default: 100",
//!    "Constraints: Minimum 20, maximum 100"); a name outside that set and a `MaxRecords`
//!    outside that range are each refused as a parameter value DMS does not accept, and a
//!    `Filters` entry naming no resource of the account raises the absent-resource fault the
//!    report models — while a filter naming a resource that has no connection, and the
//!    unfiltered report of an account that holds none, are served with an empty list.
//! 5. A pairing DMS cannot test persists nothing: a value that is not written as an ARN, an
//!    ARN naming no endpoint or no replication instance of the account, and a replication
//!    instance that is not provisioned yet are each refused, and the account holds no
//!    connection afterwards.
//!
//! The rows span what the rules generalise over: which type and engine an endpoint carries,
//! which of two replication instances a connection is from, how many connections the account
//! holds (none, a few, and more than one page), and how many values a filter carries.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    CONNECTION_SUCCESSFUL, CONNECTION_TESTING, INSTANCE_AVAILABLE, INSTANCE_CREATING,
    MAX_RECORDS_MAX, MAX_RECORDS_MIN, REPLICATION_INSTANCE_NOT_FOUND_MESSAGE,
};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State;

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT};

/// The error code the framework answers a request that breaks a rule the model does not
/// express with.
const VALIDATION: &str = "ValidationException";

/// The error code DMS answers a parameter whose value it does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code every absent resource of this slice is reported under, which is the one
/// error `DescribeConnections` models.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The error code a resource that cannot take part in a connection test is reported under.
const INVALID_RESOURCE_STATE: &str = "InvalidResourceStateFault";

/// What DMS answers a `Filters` entry naming an endpoint the account does not hold: fixed
/// text, naming neither the filter nor what the account holds.
const NO_ENDPOINT_FILTER_MATCH: &str = "No Endpoints found using provided filter.";

/// The same verdict about the other resource a connection is between.
const NO_INSTANCE_FILTER_MATCH: &str = "No Replication Instances found using provided filter.";

/// What DMS answers a `MaxRecords` outside the range this report publishes ("Constraints:
/// Minimum 20, maximum 100"): fixed text naming the bounds and nothing the request sent,
/// written out here rather than built from the source's own helper.
const MAX_RECORDS_OUT_OF_RANGE: &str = "Invalid value for max records. Must be between 20 and 100";

/// How often a case looks again at a condition it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long a case waits for a condition the clock owes, which is generous enough that a
/// loaded host does not decide the outcome.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// How far out a case pushes a transition it wants to observe the transient side of.
const HELD_FOR: Duration = Duration::from_secs(3600);

/// Every connection a report lists, in the order it reported them.
fn connections(response: &Value) -> Vec<Value> {
    response
        .pointer("/Connections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `(endpoint, replication instance)` pair of every connection a report lists.
fn pairs(response: &Value) -> Vec<(String, String)> {
    connections(response)
        .iter()
        .map(|connection| {
            (
                text(connection, "/EndpointArn"),
                text(connection, "/ReplicationInstanceArn"),
            )
        })
        .collect()
}

/// The status of every connection a report lists.
fn statuses(response: &Value) -> Vec<String> {
    connections(response)
        .iter()
        .map(|connection| text(connection, "/Status"))
        .collect()
}

/// Every connection the account holds, as the unfiltered report describes them.
async fn report(emulator: &Emulator, case: &str) -> Value {
    emulator
        .ok(case, "DescribeConnections", &json!({}))
        .await
}

/// Test the connection between `endpoint_arn` and `instance_arn`, asserting a 200.
async fn test_connection(
    emulator: &Emulator,
    case: &str,
    endpoint_arn: &str,
    instance_arn: &str,
) -> Value {
    emulator
        .ok(
            case,
            "TestConnection",
            &json!({
                "EndpointArn": endpoint_arn,
                "ReplicationInstanceArn": instance_arn,
            }),
        )
        .await
}

/// Look again at the account's connections until every one of them carries `status`, or the
/// budget runs out — the status a running test settles on is owed by the clock, so a case
/// waits for the CONDITION rather than for a span of time.
async fn poll_until_every_connection_is(emulator: &Emulator, case: &str, status: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let reported = report(emulator, case).await;
        let reached = statuses(&reported);
        if !reached.is_empty() && reached.iter().all(|carried| carried == status) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every connection to reach {status:?}, got {reached:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again at the account's connections until the pairs it holds are exactly `expected`.
async fn poll_until_pairs_are(
    emulator: &Emulator,
    case: &str,
    expected: &[(String, String)],
) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let reported = report(emulator, case).await;
        let mut held = pairs(&reported);
        held.sort();
        let mut wanted = expected.to_vec();
        wanted.sort();
        if held == wanted {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the account to hold {wanted:?}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Push every transition this store still owes — a replication instance's status and a
/// connection's running test — `HELD_FOR` out, so a case about the transient side of one
/// reads it instead of racing the clock that ends it.
///
/// This writes only the due instants the emulator itself stores; each transition is still
/// applied by the store's own settling on the next request, exactly as in production.
fn hold_transitions(engine: &engine::InMemoryEngine) {
    let store = engine.state::<ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State>();
    let mut store = store.lock();
    let held = SystemTime::now() + HELD_FOR;
    for instance in store.replication_instances.values_mut() {
        if let Some(pending) = instance.pending.as_mut() {
            pending.due = held;
        }
    }
    for connection in store.connections.values_mut() {
        if let Some(pending) = connection.pending.as_mut() {
            pending.due = held;
        }
    }
}

/// Bring every held connection transition back into the past, so the next request settles
/// it — the clock the emulator reads, moved rather than waited on.
fn release_connection_transitions(engine: &engine::InMemoryEngine) {
    let store = engine.state::<ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State>();
    let mut store = store.lock();
    let due = SystemTime::now() - Duration::from_secs(1);
    for connection in store.connections.values_mut() {
        if let Some(pending) = connection.pending.as_mut() {
            pending.due = due;
        }
    }
}

/// An ARN of this service that names no resource of the account, built the way this emulator
/// builds one so the value is refused for what it names rather than for its form.
fn absent_arn(resource_type: &str, resource_id: &str) -> String {
    format!("arn:aws:dms:us-east-1:{ACCOUNT}:{resource_type}:{resource_id}")
}

/// A connection the test rule is asserted over: which endpoint, of which type and engine,
/// is tested from which replication instance.
struct Pairing {
    case: &'static str,
    endpoint: &'static str,
    endpoint_type: &'static str,
    engine_name: &'static str,
    instance: &'static str,
}

/// The pairs rule 1 is asserted over: two endpoints of different types and engines on one
/// instance, one of them tested from a SECOND instance as well, and a third endpoint tested
/// only from that second one.
const PAIRINGS: &[Pairing] = &[
    Pairing {
        case: "a source endpoint from the first instance",
        endpoint: "conn-source-mysql",
        endpoint_type: "source",
        engine_name: "mysql",
        instance: "conn-instance-one",
    },
    Pairing {
        case: "a target endpoint from the first instance",
        endpoint: "conn-target-postgres",
        endpoint_type: "target",
        engine_name: "postgres",
        instance: "conn-instance-one",
    },
    Pairing {
        case: "the same source endpoint from a second instance",
        endpoint: "conn-source-mysql",
        endpoint_type: "source",
        engine_name: "mysql",
        instance: "conn-instance-two",
    },
    Pairing {
        case: "a third endpoint from the second instance",
        endpoint: "conn-source-oracle",
        endpoint_type: "source",
        engine_name: "oracle",
        instance: "conn-instance-two",
    },
];

/// A connection is persisted under the pair it is between, answered in the status a running
/// test carries, and read back by the report with the two resources it names.
#[tokio::test]
async fn a_tested_pair_is_persisted_and_read_back_as_a_connection() {
    let emulator = Emulator::new();

    // An account that has tested no endpoint holds no connection, and the UNFILTERED report
    // says so with an empty list rather than a refusal.
    let empty = report(&emulator, "an account that has tested nothing").await;
    assert_eq!(
        connections(&empty),
        Vec::<Value>::new(),
        "case \"an account that has tested nothing\": expected no connections, got {empty}"
    );

    let mut endpoints: Vec<(&str, String)> = Vec::new();
    let mut instances: Vec<(&str, String)> = Vec::new();
    for pairing in PAIRINGS {
        if !instances.iter().any(|(id, _)| *id == pairing.instance) {
            let arn = emulator.available_instance(pairing.instance).await;
            instances.push((pairing.instance, arn));
        }
        if !endpoints.iter().any(|(id, _)| *id == pairing.endpoint) {
            let arn = emulator
                .endpoint(pairing.endpoint, pairing.endpoint_type, pairing.engine_name)
                .await;
            endpoints.push((pairing.endpoint, arn));
        }
    }
    let arn_of = |held: &[(&str, String)], identifier: &str| {
        held.iter()
            .find(|(id, _)| *id == identifier)
            .map(|(_, arn)| arn.clone())
            .expect("a resource created by this case")
    };

    let mut expected: Vec<(String, String)> = Vec::new();
    for pairing in PAIRINGS {
        let endpoint_arn = arn_of(&endpoints, pairing.endpoint);
        let instance_arn = arn_of(&instances, pairing.instance);
        let tested =
            test_connection(&emulator, pairing.case, &endpoint_arn, &instance_arn).await;

        // The call STARTS the test: the connection it answers with is the pair it names, in
        // the status a running test carries, reporting each resource's own identifier.
        let answered = (
            text(&tested, "/Connection/EndpointArn"),
            text(&tested, "/Connection/ReplicationInstanceArn"),
            text(&tested, "/Connection/EndpointIdentifier"),
            text(&tested, "/Connection/ReplicationInstanceIdentifier"),
            text(&tested, "/Connection/Status"),
        );
        let wanted = (
            endpoint_arn.clone(),
            instance_arn.clone(),
            pairing.endpoint.to_string(),
            pairing.instance.to_string(),
            CONNECTION_TESTING.to_string(),
        );
        assert_eq!(
            answered, wanted,
            "case {:?}: expected the test to answer {wanted:?}, got {answered:?}",
            pairing.case
        );
        expected.push((endpoint_arn, instance_arn));
    }

    // Every pair is a connection of its own, and the test each one started settles.
    let reported = poll_until_pairs_are(&emulator, "every tested pair", &expected).await;
    let settled = poll_until_every_connection_is(
        &emulator,
        "every tested pair",
        CONNECTION_SUCCESSFUL,
    )
    .await;
    assert_eq!(
        connections(&settled).len(),
        PAIRINGS.len(),
        "case \"every tested pair\": expected {} connections, got {reported}",
        PAIRINGS.len()
    );

    // Each reported connection names the identifiers of the two resources it is between,
    // read off those resources rather than off the request that tested them.
    for pairing in PAIRINGS {
        let endpoint_arn = arn_of(&endpoints, pairing.endpoint);
        let instance_arn = arn_of(&instances, pairing.instance);
        let found = connections(&settled).into_iter().find(|connection| {
            text(connection, "/EndpointArn") == endpoint_arn
                && text(connection, "/ReplicationInstanceArn") == instance_arn
        });
        let identifiers = found.as_ref().map(|connection| {
            (
                text(connection, "/EndpointIdentifier"),
                text(connection, "/ReplicationInstanceIdentifier"),
            )
        });
        let wanted = Some((
            pairing.endpoint.to_string(),
            pairing.instance.to_string(),
        ));
        assert_eq!(
            identifiers, wanted,
            "case {:?}: expected the report to carry {wanted:?}, got {identifiers:?} in \
             {settled}",
            pairing.case
        );
    }

    // A second test of a pair the account already holds re-tests THAT connection: it does
    // not add a second connection between the same two resources.
    let first = &PAIRINGS[0];
    let retested = test_connection(
        &emulator,
        "the same pair tested twice",
        &arn_of(&endpoints, first.endpoint),
        &arn_of(&instances, first.instance),
    )
    .await;
    assert_eq!(
        text(&retested, "/Connection/Status"),
        CONNECTION_TESTING,
        "case \"the same pair tested twice\": expected the re-test to run again, got \
         {retested}"
    );
    let after = poll_until_pairs_are(&emulator, "the same pair tested twice", &expected).await;
    assert_eq!(
        connections(&after).len(),
        PAIRINGS.len(),
        "case \"the same pair tested twice\": expected still {} connections, got {after}",
        PAIRINGS.len()
    );
}

/// A running test is reported as running until the transition the clock owes it falls due,
/// and from then on the connection carries the status the test settled on.
#[tokio::test]
async fn a_running_test_is_reported_until_the_clock_settles_it() {
    let emulator = Emulator::new();
    let instance = emulator.available_instance("conn-settle-instance").await;
    let endpoint = emulator
        .endpoint("conn-settle-endpoint", "source", "mysql")
        .await;

    test_connection(&emulator, "a running test", &endpoint, &instance).await;
    // Hold the transition out of reach, so what the report says about a test that is still
    // running does not depend on how fast the host ran this case.
    hold_transitions(emulator.engine());

    let running = report(&emulator, "a running test").await;
    assert_eq!(
        statuses(&running),
        vec![CONNECTION_TESTING.to_string()],
        "case \"a running test\": expected the connection to be reported as running, got \
         {running}"
    );

    release_connection_transitions(emulator.engine());
    let settled = report(&emulator, "a settled test").await;
    assert_eq!(
        statuses(&settled),
        vec![CONNECTION_SUCCESSFUL.to_string()],
        "case \"a settled test\": expected the settled status, got {settled}"
    );
}

/// Every filter name the member doc publishes narrows the report to the connections that
/// name the resource it selects on; a name outside that set is refused, and a filter naming
/// no resource of the account raises the one error the report models.
#[tokio::test]
async fn every_documented_filter_narrows_the_report() {
    let emulator = Emulator::new();
    let first_instance = emulator.available_instance("conn-filter-one").await;
    let second_instance = emulator.available_instance("conn-filter-two").await;
    let first_endpoint = emulator
        .endpoint("conn-filter-source", "source", "mysql")
        .await;
    let second_endpoint = emulator
        .endpoint("conn-filter-target", "target", "postgres")
        .await;
    // An endpoint nothing has been tested against, so a filter can select a resource the
    // account holds that no connection names.
    let untested_endpoint = emulator
        .endpoint("conn-filter-untested", "source", "oracle")
        .await;

    let mut expected: Vec<(String, String)> = Vec::new();
    for (case, endpoint, instance) in [
        ("the first pair", &first_endpoint, &first_instance),
        ("the second endpoint", &second_endpoint, &first_instance),
        ("the second instance", &first_endpoint, &second_instance),
        ("both second", &second_endpoint, &second_instance),
    ] {
        test_connection(&emulator, case, endpoint, instance).await;
        expected.push((endpoint.clone(), instance.clone()));
    }
    poll_until_pairs_are(&emulator, "every filter case", &expected).await;

    // One narrowing of the report, and the pairs it must then hold.
    struct Narrowing {
        case: &'static str,
        filters: Value,
        expected: Vec<(String, String)>,
    }
    let rows = vec![
        Narrowing {
            case: "one endpoint, across every instance it was tested from",
            filters: json!({
                "Filters": [{ "Name": "endpoint-arn", "Values": [first_endpoint] }],
            }),
            expected: vec![
                (first_endpoint.clone(), first_instance.clone()),
                (first_endpoint.clone(), second_instance.clone()),
            ],
        },
        Narrowing {
            case: "one replication instance, across every endpoint it tested",
            filters: json!({
                "Filters": [
                    { "Name": "replication-instance-arn", "Values": [second_instance] },
                ],
            }),
            expected: vec![
                (first_endpoint.clone(), second_instance.clone()),
                (second_endpoint.clone(), second_instance.clone()),
            ],
        },
        Narrowing {
            case: "both names together, which narrow to the one pair they share",
            filters: json!({
                "Filters": [
                    { "Name": "endpoint-arn", "Values": [second_endpoint] },
                    { "Name": "replication-instance-arn", "Values": [first_instance] },
                ],
            }),
            expected: vec![(second_endpoint.clone(), first_instance.clone())],
        },
        Narrowing {
            case: "a filter carrying two values, which selects either",
            filters: json!({
                "Filters": [
                    {
                        "Name": "endpoint-arn",
                        "Values": [first_endpoint, second_endpoint],
                    },
                ],
            }),
            expected: expected.clone(),
        },
    ];

    for row in rows {
        let narrowed = emulator
            .ok(row.case, "DescribeConnections", &row.filters)
            .await;
        let mut held = pairs(&narrowed);
        held.sort();
        let mut wanted = row.expected;
        wanted.sort();
        assert_eq!(
            held, wanted,
            "case {:?}: expected the report to narrow to {wanted:?}, got {held:?}",
            row.case
        );
    }

    // A `Filters` entry selects by the ARN of a RESOURCE: one that names no resource of the
    // account is that resource not being found, while one that names a resource with no
    // connection is SERVED with an empty list. `None` below is the served answer; `Some` is
    // the refusal and the sentence it carries.
    for (case, filters, refusal) in [
        (
            "an endpoint of the account no connection names",
            json!({
                "Filters": [{ "Name": "endpoint-arn", "Values": [untested_endpoint] }],
            }),
            None,
        ),
        (
            "both names together, selecting a pair nothing tested",
            json!({
                "Filters": [
                    { "Name": "endpoint-arn", "Values": [untested_endpoint] },
                    { "Name": "replication-instance-arn", "Values": [first_instance] },
                ],
            }),
            None,
        ),
        (
            "an endpoint the account does not hold",
            json!({
                "Filters": [{
                    "Name": "endpoint-arn",
                    "Values": [absent_arn("endpoint", "NOSUCHENDPOINT00000000000")],
                }],
            }),
            Some(NO_ENDPOINT_FILTER_MATCH),
        ),
        (
            "a replication instance the account does not hold",
            json!({
                "Filters": [{
                    "Name": "replication-instance-arn",
                    "Values": [absent_arn("rep", "NOSUCHINSTANCE00000000000")],
                }],
            }),
            Some(NO_INSTANCE_FILTER_MATCH),
        ),
        (
            "an endpoint that exists beside one that does not",
            json!({
                "Filters": [{
                    "Name": "endpoint-arn",
                    "Values": [
                        absent_arn("endpoint", "NOSUCHENDPOINT00000000000"),
                        first_endpoint,
                    ],
                }],
            }),
            None,
        ),
    ] {
        let (status, response) = emulator.call("DescribeConnections", &filters).await;
        match refusal {
            Some(message) => assert_eq!(
                (
                    status,
                    error_code(&response),
                    text(&response, "/message")
                ),
                (400, RESOURCE_NOT_FOUND.to_string(), message.to_string()),
                "case {case:?}: expected 400 {RESOURCE_NOT_FOUND} {message:?}, got {status} \
                 {response}"
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the report to be served, got {status} {response}"
            ),
        }
    }

    // A name the report does not publish selects nothing it knows how to narrow by, so the
    // request is refused rather than answered with connections the caller asked to exclude.
    for name in ["connection-status", "endpoint-id", "ENDPOINT-ARN"] {
        let (status, response) = emulator
            .call(
                "DescribeConnections",
                &json!({ "Filters": [{ "Name": name, "Values": [first_endpoint] }] }),
            )
            .await;
        let expected_message = format!("Unrecognized filter name: {name}");
        assert_eq!(
            (
                status,
                error_code(&response),
                text(&response, "/message")
            ),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                expected_message.clone()
            ),
            "case {name:?}: expected 400 {INVALID_PARAMETER_VALUE} {expected_message:?}, got \
             {status} {response}"
        );
    }
}

/// `MaxRecords` is bounded by the range the member doc publishes, and `Marker` resumes the
/// scan, so the pages cover every connection exactly once in the order the report lists
/// them.
#[tokio::test]
async fn max_records_bounds_the_page_and_a_marker_resumes_the_scan() {
    let emulator = Emulator::new();
    let instance = emulator.available_instance("conn-page-instance").await;

    // One more connection than the smallest page the member doc allows, so a page leaves a
    // remainder to resume at.
    let count = usize::try_from(MAX_RECORDS_MIN).expect("a positive minimum") + 1;
    let mut expected: Vec<(String, String)> = Vec::new();
    for index in 0..count {
        let endpoint = emulator
            .endpoint(&format!("conn-page-{index:02}"), "source", "mysql")
            .await;
        test_connection(&emulator, "a paged account", &endpoint, &instance).await;
        expected.push((endpoint, instance.clone()));
    }
    poll_until_pairs_are(&emulator, "a paged account", &expected).await;

    let page_size = usize::try_from(MAX_RECORDS_MIN).expect("a positive minimum");
    let first = emulator
        .ok(
            "the first page",
            "DescribeConnections",
            &json!({ "MaxRecords": MAX_RECORDS_MIN }),
        )
        .await;
    assert_eq!(
        connections(&first).len(),
        page_size,
        "case \"the first page\": expected {page_size} connections, got {first}"
    );
    let marker = text(&first, "/Marker");
    assert_ne!(
        marker, "<missing>",
        "case \"the first page\": expected a marker to resume at, got {first}"
    );

    let second = emulator
        .ok(
            "the second page",
            "DescribeConnections",
            &json!({ "MaxRecords": MAX_RECORDS_MIN, "Marker": marker }),
        )
        .await;
    assert_eq!(
        (
            connections(&second).len(),
            second.get("Marker").cloned().unwrap_or(Value::Null)
        ),
        (count - page_size, Value::Null),
        "case \"the second page\": expected the remainder and no further marker, got {second}"
    );

    // The pages cover every connection exactly once.
    let mut paged: Vec<(String, String)> = pairs(&first);
    paged.extend(pairs(&second));
    paged.sort();
    let mut wanted = expected.clone();
    wanted.sort();
    assert_eq!(
        paged, wanted,
        "case \"both pages\": expected the pages to cover every connection once"
    );

    // The published bounds are accepted, and a value outside them is refused.
    for (case, max_records) in [
        ("the published minimum", MAX_RECORDS_MIN),
        ("the published maximum", MAX_RECORDS_MAX),
    ] {
        let accepted = emulator
            .ok(
                case,
                "DescribeConnections",
                &json!({ "MaxRecords": max_records }),
            )
            .await;
        assert!(
            !connections(&accepted).is_empty(),
            "case {case:?}: expected a page of connections, got {accepted}"
        );
    }
    for (case, max_records) in [
        ("one below the published minimum", MAX_RECORDS_MIN - 1),
        ("one above the published maximum", MAX_RECORDS_MAX + 1),
        ("a page that holds nothing", 0),
        ("a negative page", -1),
    ] {
        let (status, response) = emulator
            .call("DescribeConnections", &json!({ "MaxRecords": max_records }))
            .await;
        // The sentence names the published bounds and NOTHING of the request, so every row
        // is refused with the same text whatever value it sent.
        assert_eq!(
            (
                status,
                error_code(&response),
                text(&response, "/message")
            ),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                MAX_RECORDS_OUT_OF_RANGE.to_string()
            ),
            "case {case:?}: expected 400 {INVALID_PARAMETER_VALUE} \
             {MAX_RECORDS_OUT_OF_RANGE:?} for MaxRecords {max_records}, got {status} \
             {response}"
        );
    }

    // A marker this emulator did not mint resumes nothing.
    let (status, response) = emulator
        .call(
            "DescribeConnections",
            &json!({ "Marker": "not-a-marker-this-emulator-minted" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response)),
        (400, VALIDATION.to_string()),
        "case \"a marker nothing minted\": expected 400 {VALIDATION}, got {status} {response}"
    );
}

/// A pairing DMS cannot test is refused, and the account holds no connection afterwards.
#[tokio::test]
async fn a_pairing_that_cannot_be_tested_is_refused_and_persists_nothing() {
    let emulator = Emulator::new();
    let instance = emulator.available_instance("conn-refusal-instance").await;
    let endpoint = emulator
        .endpoint("conn-refusal-endpoint", "source", "mysql")
        .await;

    let absent_endpoint = absent_arn("endpoint", "NOSUCHENDPOINT00000000000");
    let absent_instance = absent_arn("rep", "NOSUCHINSTANCE00000000000");

    // `(case, endpoint, instance, status, code, message)`.
    let rows: Vec<(&str, String, String, u16, &str, String)> = vec![
        (
            "an endpoint value that is not an ARN",
            "conn-refusal-endpoint".to_string(),
            instance.clone(),
            400,
            INVALID_PARAMETER_VALUE,
            "Invalid value conn-refusal-endpoint for EndpointArn".to_string(),
        ),
        (
            "a replication instance value that is not an ARN",
            endpoint.clone(),
            "conn-refusal-instance".to_string(),
            400,
            INVALID_PARAMETER_VALUE,
            "Invalid value conn-refusal-instance for ReplicationInstanceArn".to_string(),
        ),
        (
            "an endpoint ARN that names no endpoint",
            absent_endpoint.clone(),
            instance.clone(),
            400,
            RESOURCE_NOT_FOUND,
            format!("Endpoint ARN:{absent_endpoint} does not exist"),
        ),
        (
            "a replication instance ARN that names no instance",
            endpoint.clone(),
            absent_instance.clone(),
            400,
            RESOURCE_NOT_FOUND,
            REPLICATION_INSTANCE_NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "a second replication instance ARN that names no instance",
            endpoint.clone(),
            absent_arn("rep", "ANOTHERABSENTINSTANCE0000"),
            400,
            RESOURCE_NOT_FOUND,
            // The sentence carries no part of the request, so a second absent ARN is
            // refused with the very same text.
            REPLICATION_INSTANCE_NOT_FOUND_MESSAGE.to_string(),
        ),
    ];

    for (case, endpoint_arn, instance_arn, status, code, message) in rows {
        let (answered, response) = emulator
            .call(
                "TestConnection",
                &json!({
                    "EndpointArn": endpoint_arn,
                    "ReplicationInstanceArn": instance_arn,
                }),
            )
            .await;
        assert_eq!(
            (
                answered,
                error_code(&response),
                text(&response, "/message")
            ),
            (status, code.to_string(), message.clone()),
            "case {case:?}: expected {status} {code} {message:?}, got {answered} {response}"
        );
    }

    // A replication instance that is still provisioning cannot run a test: it is the host
    // that opens the connection. The transition to its provisioned status is held out of
    // reach so the case reads the transient status rather than racing it.
    let provisioning = emulator
        .ok(
            "an instance that is still provisioning",
            "CreateReplicationInstance",
            &json!({
                "ReplicationInstanceIdentifier": "conn-refusal-creating",
                "ReplicationInstanceClass": "dms.t3.medium",
            }),
        )
        .await;
    let creating = text(&provisioning, "/ReplicationInstance/ReplicationInstanceArn");
    hold_transitions(emulator.engine());
    let (status, response) = emulator
        .call(
            "TestConnection",
            &json!({
                "EndpointArn": endpoint,
                "ReplicationInstanceArn": creating,
            }),
        )
        .await;
    let expected_message = format!(
        "replication instance {creating} is {INSTANCE_CREATING} and must be \
         {INSTANCE_AVAILABLE} to test a connection"
    );
    assert_eq!(
        (
            status,
            error_code(&response),
            text(&response, "/message")
        ),
        (
            400,
            INVALID_RESOURCE_STATE.to_string(),
            expected_message.clone()
        ),
        "case \"an instance that is still provisioning\": expected 400 \
         {INVALID_RESOURCE_STATE} {expected_message:?}, got {status} {response}"
    );

    // Nothing above persisted a connection.
    let held = report(&emulator, "after every refusal").await;
    assert_eq!(
        connections(&held),
        Vec::<Value>::new(),
        "case \"after every refusal\": expected no connection to have been persisted, got \
         {held}"
    );
}

/// A connection is about a pair of resources: it reports the identifiers they carry now, and
/// it leaves the account when either of them does.
#[tokio::test]
async fn a_connection_follows_the_resources_it_is_between() {
    let emulator = Emulator::new();
    let instance = emulator.available_instance("conn-lifecycle-instance").await;
    let kept = emulator
        .endpoint("conn-lifecycle-kept", "source", "mysql")
        .await;
    let removed = emulator
        .endpoint("conn-lifecycle-removed", "target", "postgres")
        .await;

    test_connection(&emulator, "the kept endpoint", &kept, &instance).await;
    test_connection(&emulator, "the removed endpoint", &removed, &instance).await;
    poll_until_pairs_are(
        &emulator,
        "both endpoints tested",
        &[
            (kept.clone(), instance.clone()),
            (removed.clone(), instance.clone()),
        ],
    )
    .await;

    // The identifier members are facts of the resources, not copies taken when the test
    // ran: an endpoint renamed afterwards is reported under the name it carries now.
    emulator
        .ok(
            "a renamed endpoint",
            "ModifyEndpoint",
            &json!({
                "EndpointArn": kept,
                "EndpointIdentifier": "conn-lifecycle-renamed",
            }),
        )
        .await;
    let renamed = emulator
        .ok(
            "a renamed endpoint",
            "DescribeConnections",
            &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [kept] }] }),
        )
        .await;
    assert_eq!(
        text(&renamed, "/Connections/0/EndpointIdentifier"),
        "conn-lifecycle-renamed",
        "case \"a renamed endpoint\": expected the identifier the endpoint carries now, got \
         {renamed}"
    );

    // A connection whose endpoint has left the account is about a resource that is no
    // longer there, so it leaves with it.
    emulator
        .ok(
            "a deleted endpoint",
            "DeleteEndpoint",
            &json!({ "EndpointArn": removed }),
        )
        .await;
    poll_until_pairs_are(
        &emulator,
        "a deleted endpoint",
        &[(kept.clone(), instance.clone())],
    )
    .await;

    // And so does the connection whose replication instance has left.
    emulator
        .ok(
            "a deleted replication instance",
            "DeleteReplicationInstance",
            &json!({ "ReplicationInstanceArn": instance }),
        )
        .await;
    poll_until_pairs_are(&emulator, "a deleted replication instance", &[]).await;
}
