// SPDX-License-Identifier: CC0-1.0

//! The CLUSTER a client reaches at the endpoint the control plane published, and the `AWS/ES`
//! series this service publishes about that same cluster.
//!
//! RULE, one level above the recorded case: **the endpoint member a control plane publishes
//! for a resource's data plane carries an address a client of this emulator opens a connection
//! to, and a read a client sends to exactly that value — nothing added, nothing resolved — is
//! answered by THAT resource out of its own records, so the metric series this service
//! publishes about the resource reports the same reading the resource itself answers with.**
//! `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain", so a client configured with it asks the cluster's own
//! `_cluster/health` there and nowhere else; a published value nothing on this machine answers
//! would fail that first hop, leaving every `AWS/ES` health and node series a client reads
//! after it — and every alarm over them — unreachable however healthy the control plane
//! reports the domain.
//!
//! Each half of the chain is already pinned on its own — that the published value is an address
//! this emulator answers ([`super::published_endpoint_is_reachable`],
//! [`super::domain_plane_address`]) and that the health indicators and node census follow the
//! cluster's own allocation ([`super::cluster_metrics`]) — and the document half of the JOIN is
//! pinned beside this one ([`super::published_endpoint_feeds_the_metric_stream`]). What this
//! suite adds is the HEALTH half of that join: the health document is read at the published
//! value alone and the indicator and node readings are taken through Amazon CloudWatch's own
//! `GetMetricStatistics`, so a published endpoint no client could reach could not pass a row.
//!
//! The rows span what the rule generalises over: how many data nodes the cluster provisions
//! (one, two, and two beside dedicated master nodes, so the node census is not the data-node
//! count), what its index asks of that topology — and so which health colour the allocation
//! leaves it in (a cluster holding no index, one whose replica copies all fit, one asking for
//! more copies than its nodes can hold) — the engine the domain runs (an OpenSearch release and
//! a legacy Elasticsearch one) and the domain name across its modelled length (`DomainName`,
//! 3..28).
//!
//! Nothing here writes into a store to arrange what it then asserts: the domains are created
//! through `CreateDomain`, the endpoint is read through `DescribeDomain`, the index is created
//! and the health read over the published address, and every reading is taken through
//! CloudWatch. The harness is this crate's own ([`super::domain_lifecycle`],
//! [`super::published_domain_address`]).

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::cluster_metrics::{
    CLIENT_ID_DIMENSION, DOMAIN_NAME_DIMENSION, METRIC_NAMESPACE, NODES_METRIC,
};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, created_index_at, published_endpoint,
};

/// How long a wait for a reading of a series may take at most.
///
/// Generous on purpose: the gauges are observed on a cadence of seconds
/// (`state::cluster_metrics::SAMPLE_INTERVAL`), so the first or second look finds the reading
/// the cluster implies. This is only what keeps a loaded machine from hanging the suite, and
/// nothing here asserts on how long anything took.
const READING_DEADLINE: Duration = Duration::from_secs(90);

/// How long each look waits before looking again. Short enough that a wait costs little, and
/// non-zero so the runtime gets to run the sampler the wait is for.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The `Period` every reading below is aggregated into, in seconds: the one-minute windows
/// standard-resolution datapoints are stored at ("which CloudWatch stores at 1-minute
/// resolution", `MetricDatum$StorageResolution`).
const PERIOD_SECS: i64 = 60;

/// How far back a reading looks for the series, and how far PAST now its range reaches: well
/// past one period, so the window the newest datapoint falls in is covered whole wherever in a
/// minute the suite happens to run.
const LOOKBACK_SECS: f64 = 600.0;
const PERIOD_ROOM_SECS: f64 = 60.0;

/// The `AWS/ES` cluster-status INDICATOR series, each beside the health colour the engine
/// reports for it.
///
/// Written out here rather than taken from the crate, so a row pins the series name a client
/// subscribes to: the cluster metrics of the Amazon OpenSearch Service developer guide
/// (`managedomains-cloudwatchmetrics`) name them `ClusterStatus.green`, `ClusterStatus.yellow`
/// and `ClusterStatus.red`, and the colours are the ones the engine's own `_cluster/health`
/// answers with.
const CLUSTER_STATUS_SERIES: [(&str, &str); 3] = [
    ("ClusterStatus.green", "green"),
    ("ClusterStatus.yellow", "yellow"),
    ("ClusterStatus.red", "red"),
];

/// One cluster the rule is read on: what it is, the engine and topology it is provisioned
/// with, what its index asks of that topology, the health colour the allocation leaves it in,
/// and the node census the configuration provisions.
struct Row {
    case: &'static str,
    domain: &'static str,
    engine_version: &'static str,
    /// The `ClusterConfig` the create carries.
    cluster: Value,
    /// The `settings` section the one index is created with, or `None` for a cluster that is
    /// given no index at all.
    index_settings: Option<Value>,
    /// The colour of [`CLUSTER_STATUS_SERIES`] whose indicator reads 1 once the index is
    /// there.
    status: &'static str,
    /// The colours this cluster was NEVER in, at any instant of its life — so their indicator
    /// reads 0 over the whole series rather than only outside the window a change landed in.
    never: &'static [&'static str],
    /// The nodes the configuration provisions: the census `DescribeDomainNodes` reports and
    /// the reading the `Nodes` gauge carries.
    nodes: f64,
}

/// The index every row that has one creates, at the root of its own published address.
const INDEX: &str = "catalog";

/// The table: the clusters the rule is read on.
///
/// The health colours are the ones each topology and index settle on: a replica copy needs a
/// node other than the one holding its primary, so an index asking for more copies than the
/// topology can hold leaves copies unassigned (`yellow`) and one whose copies all fit is fully
/// allocated (`green`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: one data node and a cluster holding no index",
            // At `DomainName`'s modelled maximum length (3..28).
            domain: "health-fed-one-node-no-index",
            engine_version: "OpenSearch_2.11",
            cluster: json!({ "InstanceType": "t3.small.search", "InstanceCount": 1 }),
            index_settings: None,
            status: "green",
            never: &["yellow", "red"],
            nodes: 1.0,
        },
        Row {
            case: "one data node and an index asking for the default replica copy",
            // At `DomainName`'s modelled minimum length (3..28).
            domain: "hfd",
            engine_version: "Elasticsearch_7.10",
            cluster: json!({ "InstanceType": "t3.small.search", "InstanceCount": 1 }),
            index_settings: Some(json!({})),
            status: "yellow",
            never: &["red"],
            nodes: 1.0,
        },
        Row {
            case: "dedicated master nodes beside two data nodes, every copy allocated",
            domain: "health-fed-masters",
            engine_version: "OpenSearch_2.11",
            cluster: json!({
                "InstanceType": "t3.small.search",
                "InstanceCount": 2,
                "DedicatedMasterEnabled": true,
                "DedicatedMasterType": "t3.small.search",
                "DedicatedMasterCount": 3,
            }),
            index_settings: Some(json!({ "number_of_shards": 2, "number_of_replicas": 1 })),
            status: "green",
            never: &["yellow", "red"],
            nodes: 5.0,
        },
    ]
}

/// A `CreateDomain` body for one row.
fn create_body(row: &Row) -> Value {
    json!({
        "DomainName": row.domain,
        "EngineVersion": row.engine_version,
        "ClusterConfig": row.cluster.clone(),
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// `GET /_cluster/health` at the ADDRESS the control plane published for the domain, dialled
/// as a client dials it, asserting the cluster answered it.
async fn health_at(emulator: &Emulator, address: &str, case: &str) -> Value {
    let answer = at_address(
        emulator,
        address,
        DEFAULT_ACCESS_KEY_ID,
        "GET",
        "/_cluster/health",
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from GET /_cluster/health at the published endpoint \
         {address:?}, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// Wall-clock now as epoch seconds — the clock the metric windows are measured against.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// The LOWEST and HIGHEST reading of the newest window the `AWS/ES` series `metric` of
/// `domain` holds, read through CloudWatch's own `GetMetricStatistics` — or `None` while the
/// series holds no datapoint at all.
///
/// A gauge sampled several times a minute leaves several readings in one window, so a quantity
/// that rose into the window is its highest reading and one that held one value throughout is
/// both bounds at once.
async fn newest_window(emulator: &Emulator, domain: &str, metric: &str) -> Option<(f64, f64)> {
    // One period past now, so the window the newest datapoint falls in is inside the range
    // whichever instant of a minute this read is taken at.
    let end = now_secs() + PERIOD_ROOM_SECS;
    let answer = emulator
        .metrics_call(
            "GetMetricStatistics",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricName": metric,
                "Dimensions": [
                    { "Name": CLIENT_ID_DIMENSION, "Value": ::engine::emulator_account_id() },
                    { "Name": DOMAIN_NAME_DIMENSION, "Value": domain },
                ],
                "StartTime": end - LOOKBACK_SECS,
                "EndTime": end,
                "Period": PERIOD_SECS,
                "Statistics": ["Minimum", "Maximum"],
            }),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {domain:?}/{metric}: expected 200 from GetMetricStatistics, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .max_by(|left, right| {
            left["Timestamp"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&right["Timestamp"].as_f64().unwrap_or_default())
        })
        .map(|point| {
            (
                point["Minimum"].as_f64().unwrap_or(f64::NAN),
                point["Maximum"].as_f64().unwrap_or(f64::NAN),
            )
        })
}

/// Wait until the highest reading of the newest window of `metric` is `expected`, and fail
/// with the readings it did carry when it never is.
///
/// The wait is for the CONDITION — the reading the cluster behind the published endpoint
/// implies — rather than for a span of time.
async fn gauge_reached(
    emulator: &Emulator,
    case: &str,
    domain: &str,
    metric: &str,
    expected: f64,
) {
    let deadline = Instant::now() + READING_DEADLINE;
    loop {
        let window = newest_window(emulator, domain, metric).await;
        if window.is_some_and(|(_, highest)| highest == expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the highest reading of {domain:?}'s {metric} to be \
             {expected}, got {window:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the cluster-health document a client reads at the value `DomainStatus$Endpoint`
/// published is that domain's own, and the `AWS/ES` series this service publishes about the
/// domain — one 0/1 indicator per health colour and the node census — report the same reading
/// under `ClientId` and `DomainName`.
#[tokio::test]
async fn the_health_read_at_the_published_endpoint_is_the_series_published_about_the_domain() {
    let emulator = Emulator::with_metrics();
    let table = rows();

    // Every domain is created before the first wait, so the provisioning spans the clock owes
    // the rows overlap instead of running end to end.
    for row in &table {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    for row in &table {
        settled_domain(&emulator, row.domain).await;
        // The value a client is handed, read through `DescribeDomain` over the wire.
        let address = published_endpoint(&emulator, row.domain, row.case).await;
        assert!(
            addresses_the_domains_plane(&emulator, &address, row.domain),
            "case {:?}: expected the published endpoint to be the address this emulator \
             answers the domain at, got {address:?}",
            row.case
        );
        if let Some(settings) = &row.index_settings {
            created_index_at(
                &emulator,
                &address,
                row.case,
                INDEX,
                json!({ "settings": settings.clone() }),
            )
            .await;
        }

        // The first hop a client makes with the published value: the cluster's own health,
        // answered out of THAT domain's records — its cluster, its topology, its allocation.
        let health = health_at(&emulator, &address, row.case).await;
        assert_eq!(
            (
                health["cluster_name"].as_str(),
                health["status"].as_str(),
                health["number_of_nodes"].as_f64(),
            ),
            (
                Some(format!("{}:{}", ::engine::emulator_account_id(), row.domain).as_str()),
                Some(row.status),
                Some(row.nodes),
            ),
            "case {:?}: expected the health document at {address:?} to be this domain's own, \
             got {health:?}",
            row.case
        );
    }

    // And the series this service publishes about each domain carry that same reading: the
    // indicator of the colour its own health reports, and the nodes its configuration
    // provisions.
    for row in &table {
        let indicator = CLUSTER_STATUS_SERIES
            .iter()
            .find(|(_, colour)| *colour == row.status)
            .map(|(metric, _)| *metric)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {:?} is not a published health colour",
                    row.case, row.status
                )
            });
        gauge_reached(&emulator, row.case, row.domain, indicator, 1.0).await;
        gauge_reached(&emulator, row.case, row.domain, NODES_METRIC, row.nodes).await;

        // A colour this cluster was never in reads 0 over every reading of the window, not
        // just outside the one a change landed in — so an indicator stuck at 1 for every
        // colour could not pass.
        for colour in row.never {
            let (metric, _) = CLUSTER_STATUS_SERIES
                .iter()
                .find(|(_, published)| published == colour)
                .unwrap_or_else(|| {
                    panic!("case {:?}: {colour:?} is not a published health colour", row.case)
                });
            let window = newest_window(&emulator, row.domain, metric).await;
            assert_eq!(
                window,
                Some((0.0, 0.0)),
                "case {:?}: expected every reading of {:?}'s {metric} to be 0 for a colour the \
                 cluster was never in, got {window:?}",
                row.case,
                row.domain
            );
        }
    }
}
