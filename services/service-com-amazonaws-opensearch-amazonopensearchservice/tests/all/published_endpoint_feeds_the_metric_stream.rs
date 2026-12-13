// SPDX-License-Identifier: CC0-1.0

//! What a client loads THROUGH the endpoint the control plane published lands in the
//! domain's own records — and so in the `AWS/ES` series this service publishes about it.
//!
//! RULE, one level above the recorded case: **the endpoint member a control plane publishes
//! for a resource's data plane carries an address a client of this emulator opens a
//! connection to, and a write a client sends to exactly that value — nothing added, nothing
//! resolved — is taken by THAT resource, so the metric series this service publishes about
//! the resource reports what arrived there.** `DomainStatus$Endpoint` is "the domain-specific
//! endpoint used to submit index, search, and data upload requests to the domain", so a
//! client configured with it loads its documents there and nowhere else; a published value
//! nothing on this machine answers would leave the `AWS/ES` `SearchableDocuments` gauge at
//! the reading of an empty cluster however much a client loaded, and every alarm over that
//! gauge unreachable.
//!
//! Each half of the chain is already pinned on its own — that the published value is an
//! address this emulator answers ([`super::published_endpoint_is_reachable`]) and that the
//! gauges follow the documents a cluster holds ([`super::cluster_metrics`]). What this suite
//! adds is the JOIN: the load is addressed at the published value alone and the reading is
//! taken through Amazon CloudWatch's own `GetMetricStatistics`, so a published endpoint no
//! client could reach could not pass a row.
//!
//! The rows span what the rule generalises over: how many documents the load carries (one,
//! several, and the ten of the recorded case), how many requests carry them (one batch and
//! two), the spelling of the bulk path a client sends to the published value (the
//! cluster-wide `/_bulk`, whose actions name their own index, and the index-scoped
//! `/{index}/_bulk`), the engine the domain runs (an OpenSearch release and a legacy
//! Elasticsearch one) and the domain name across its modelled length (`DomainName`, 3..28).
//!
//! Nothing here writes into a store to arrange what it then asserts: the domains are created
//! through `CreateDomain`, the endpoint is read through `DescribeDomain`, the documents are
//! loaded over the published address and every reading is taken through CloudWatch. The
//! harness is this crate's own ([`super::domain_lifecycle`],
//! [`super::domain_rest_bulk_and_index_apis`], [`super::published_domain_address`]); the
//! reading of the series is taken here because the sibling metric suite's own readers
//! ([`super::cluster_metrics`]) are private to it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::cluster_metrics::{
    CLIENT_ID_DIMENSION, DOMAIN_NAME_DIMENSION, METRIC_NAMESPACE, SEARCHABLE_DOCUMENTS_METRIC,
};

use super::domain_lifecycle::{settled_domain, Emulator};
use super::domain_rest_bulk_and_index_apis::{bulk, items};
use super::published_domain_address::{
    addresses_the_domains_plane, counted_at, created_index_at, published_endpoint, split_address,
};

/// How long a wait for a reading of the series may take at most.
///
/// Generous on purpose: the gauges are observed on a cadence of seconds
/// (`state::cluster_metrics::SAMPLE_INTERVAL`), so the first or second look finds the reading
/// a load implies. This is only what keeps a loaded machine from hanging the suite, and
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

/// One load through a published endpoint: the domain it is sent to, the engine that domain
/// runs, the index it lands in, how the batches are addressed, and the batches themselves.
struct Row {
    case: &'static str,
    domain: &'static str,
    engine_version: &'static str,
    index: &'static str,
    /// Whether the bulk stream is sent to the index-scoped `/{index}/_bulk` rather than to
    /// the cluster-wide `/_bulk` — both are served, and a client picks either.
    index_scoped: bool,
    /// One entry per bulk request, each the number of documents that request carries.
    batches: &'static [usize],
}

/// The table: the loads the rule is read on.
const ROWS: &[Row] = &[
    Row {
        case: "the recorded case: ten documents in one cluster-wide batch",
        // At `DomainName`'s modelled maximum length (3..28).
        domain: "fed-searchable-documents-ten",
        engine_version: "OpenSearch_2.11",
        index: "catalog",
        index_scoped: false,
        batches: &[10],
    },
    Row {
        case: "a single document on the index-scoped path of a legacy engine",
        domain: "fed",
        engine_version: "Elasticsearch_7.10",
        index: "orders",
        index_scoped: true,
        batches: &[1],
    },
    Row {
        case: "four documents split over two batches",
        domain: "fed-two-batches",
        engine_version: "OpenSearch_2.11",
        index: "ledger",
        index_scoped: false,
        batches: &[3, 1],
    },
];

/// A `CreateDomain` body for one row: the smallest cluster the model admits, so what a row
/// observes is the load and not a placement decision.
fn create_body(row: &Row) -> Value {
    json!({
        "DomainName": row.domain,
        "EngineVersion": row.engine_version,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// The documents a row loads in all.
fn total_documents(row: &Row) -> usize {
    row.batches.iter().sum()
}

/// The `index` actions of one batch, with the ids the documents already loaded leave free, as
/// the newline-delimited stream the bulk API takes.
///
/// A cluster-wide batch names the index in each action, which is the only place the
/// cluster-wide path can read it from; an index-scoped batch leaves it to the path.
fn batch_lines(row: &Row, loaded: usize, documents: usize) -> Vec<Value> {
    let mut lines = Vec::new();
    for position in loaded..loaded + documents {
        let mut action = json!({ "_id": position.to_string() });
        if !row.index_scoped {
            action["_index"] = json!(row.index);
        }
        lines.push(json!({ "index": action }));
        lines.push(json!({ "position": position }));
    }
    lines
}

/// Load one batch at the ADDRESS the control plane published, dialled as a client dials it:
/// the authority of the published value is the host the request carries and signs, and
/// whatever that value carries after it is the prefix of the path
/// ([`split_address`]).
///
/// `refresh=true` because what the gauge counts is the documents a search can SEE, which is
/// what a client that loads documents in order to have them found asks for.
async fn load_batch(
    emulator: &Emulator,
    row: &Row,
    address: &str,
    loaded: usize,
    documents: usize,
) {
    let (authority, prefix) = split_address(address);
    let path = if row.index_scoped {
        format!("{prefix}/{}/_bulk?refresh=true", row.index)
    } else {
        format!("{prefix}/_bulk?refresh=true")
    };
    let lines = batch_lines(row, loaded, documents);
    let answered = bulk(emulator, authority, &path, &lines).await;
    assert_eq!(
        (answered.status, answered.body["errors"].as_bool()),
        (200, Some(false)),
        "case {:?}: expected the bulk load of {documents} document(s) at {address:?} to be \
         served without errors, got {} with {:?}",
        row.case,
        answered.status,
        answered.body
    );
    let reported = items(&answered);
    assert_eq!(
        reported.len(),
        documents,
        "case {:?}: expected one item per action, got {reported:?}",
        row.case
    );
    for (action, status, result, error) in &reported {
        assert_eq!(
            (action.as_str(), *status, result.as_deref(), error.as_deref()),
            ("index", 201, Some("created"), None),
            "case {:?}: expected every action of the load to create its document, got \
             {reported:?}",
            row.case
        );
    }
}

/// Wall-clock now as epoch seconds — the clock the metric windows are measured against.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// The HIGHEST reading of the newest window the `AWS/ES` series `metric` of `domain` holds,
/// read through CloudWatch's own `GetMetricStatistics` — or `None` while the series holds no
/// datapoint at all.
///
/// The highest reading is the one a quantity that only ROSE shows up as in the window it rose
/// in: the gauge is sampled several times a minute, so the readings taken before the load fall
/// in the same window as the ones taken after it.
async fn newest_highest(emulator: &Emulator, domain: &str, metric: &str) -> Option<f64> {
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
                "Statistics": ["Maximum"],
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
        .map(|point| point["Maximum"].as_f64().unwrap_or(f64::NAN))
}

/// Wait until the newest window of `metric` reads `expected` as its highest reading, and fail
/// with the reading it did carry when it never does.
///
/// The wait is for the CONDITION — the reading the documents loaded through the published
/// endpoint imply — rather than for a span of time.
async fn gauge_reached(
    emulator: &Emulator,
    case: &str,
    domain: &str,
    metric: &str,
    expected: f64,
) {
    let deadline = Instant::now() + READING_DEADLINE;
    loop {
        let reading = newest_highest(emulator, domain, metric).await;
        if reading == Some(expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the highest reading of {domain:?}'s {metric} to be \
             {expected}, got {reading:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the documents a client bulk-loads at the value `DomainStatus$Endpoint` published are
/// held by that domain and reported by its own `AWS/ES` `SearchableDocuments` series.
#[tokio::test]
async fn documents_loaded_at_the_published_endpoint_move_the_domains_document_gauge() {
    let emulator = Emulator::with_metrics();

    // Every domain is created before the first wait, so the provisioning spans the clock owes
    // the rows overlap instead of running end to end.
    for row in ROWS {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    for row in ROWS {
        settled_domain(&emulator, row.domain).await;
        // The value a client is handed, read through `DescribeDomain` over the wire.
        let address = published_endpoint(&emulator, row.domain, row.case).await;
        assert!(
            addresses_the_domains_plane(&emulator, &address, row.domain),
            "case {:?}: expected the published endpoint to be the address this emulator \
             answers the domain at, got {address:?}",
            row.case
        );

        // The index, and then the load — both addressed at the published value alone.
        created_index_at(
            &emulator,
            &address,
            row.case,
            row.index,
            json!({ "settings": { "index": { "number_of_shards": 1 } } }),
        )
        .await;
        let mut loaded = 0;
        for documents in row.batches {
            load_batch(&emulator, row, &address, loaded, *documents).await;
            loaded += documents;
        }

        // The documents are the domain's own, read back through the same published value.
        let counted = counted_at(&emulator, &address, row.case, row.index).await;
        assert_eq!(
            counted,
            total_documents(row) as i64,
            "case {:?}: expected the cluster behind {address:?} to hold every loaded \
             document, got {counted}",
            row.case
        );
    }

    // And the series this service publishes about each domain reports exactly what was loaded
    // through that domain's own published endpoint: the documents only ever rose on these
    // clusters, so the loaded total is the highest reading of the window the load landed in.
    for row in ROWS {
        gauge_reached(
            &emulator,
            row.case,
            row.domain,
            SEARCHABLE_DOCUMENTS_METRIC,
            total_documents(row) as f64,
        )
        .await;
    }
}
