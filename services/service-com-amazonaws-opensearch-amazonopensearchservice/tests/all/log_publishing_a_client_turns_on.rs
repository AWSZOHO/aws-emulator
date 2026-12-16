// SPDX-License-Identifier: CC0-1.0

//! What a READER of a destination log group finds in it: the LINE a domain's enabled
//! `LogPublishingOptions` deliver for the work its cluster did.
//!
//! The rule under test, one level above the recorded case: **a log type a domain publishes
//! delivers the engine's own log LINE into the group its option names — the line that log's
//! appender writes, opening with the instant, the level and the component that stated it, then
//! the node it came from, then the message that component stated, and, for a slow log, that
//! message's own CLAUSES, each a name carrying its value in brackets (`took[…]`,
//! `took_millis[…]`, `id[…]`, `source[…]`, …).** That is what every consumer of these groups
//! reads: an operator looking for the query that was slow, a metric filter counting slow
//! writes, a dashboard over `took_millis`. A record delivered in some other shape leaves every
//! one of them with nothing to match, however much the domain publishes.
//!
//! The rows differ along what the rule generalises over: which log type carries the work, which
//! operation produces its record, which group the line has to land in and which clauses that
//! log's own line carries — beside an index at the engine's documented disabled default, which
//! produces no line at all.
//!
//! The walk is the one a client performs: the groups are created and granted through CloudWatch
//! Logs' own API, publishing is turned ON with `UpdateDomainConfig` after the domain is up, the
//! thresholds are written through the index-settings API, and the lines are read back through
//! `logs:FilterLogEvents`.
//!
//! The harness comes from [`super::domain_lifecycle`], the data-plane addressing from
//! [`super::domain_rest_data_plane`] and the group reader from
//! [`super::log_publishing_delivery`]; this suite adds no second copy of any of them.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::log_publishing::{
    INDEX_SLOWLOG_COMPONENT, SEARCH_SLOWLOG_COMPONENT,
};

use super::domain_lifecycle::{
    baseline_create, log_group_arn, settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID, REGION,
};
use super::domain_rest_data_plane::rest;
use super::log_publishing_delivery::events;

/// The group the indexing slow log is published to once a client turns it on.
const INDEX_GROUP: &str = "/aws/opensearch/turned-on/index-slow";

/// The group its search slow log is published to.
const SEARCH_GROUP: &str = "/aws/opensearch/turned-on/search-slow";

/// The group its application log is published to.
const APPLICATION_GROUP: &str = "/aws/opensearch/turned-on/application";

/// The domain this suite provisions.
const DOMAIN: &str = "client-turns-on";

/// The index whose slow-log thresholds every operation reaches, and its twin at the engine's
/// documented default, which disables the level.
const LOGGED: &str = "logged-index";
const QUIET: &str = "quiet-index";

/// The marker the written document carries, which the line of that write states inside the
/// source it logged.
const MARKER: &str = "turn-on-marker";

/// The id the document is written under, which that line states as its own clause.
const DOCUMENT_ID: &str = "marked";

/// The thresholds a client writes, as the engine names them below `index.`, and the two values
/// the rows set them to: one every operation reaches, and the engine's documented default.
const INDEX_THRESHOLD: &str = "index.indexing.slowlog.threshold.index.warn";
const SEARCH_THRESHOLD: &str = "index.search.slowlog.threshold.query.warn";
const REACHED: &str = "0ms";
const DISABLED: &str = "-1";

/// The level a slow-log line is stated at when the work reached the `warn` threshold, and the
/// one the cluster's own application line carries.
const SLOW_LEVEL: &str = "WARN";
const APPLICATION_LEVEL: &str = "INFO";

/// One line of a destination group, as the engine's layout wrote it.
#[derive(Debug)]
struct Line {
    level: String,
    component: String,
    node: String,
    /// The message the component stated, clauses and all.
    stated: String,
}

impl Line {
    /// Read `delivered` as the line the engine's layout writes:
    /// `[<instant>][<LEVEL>][<component>] [<node>] <message>`.
    fn read(case: &str, delivered: &str) -> Self {
        let opened: Vec<&str> = delivered.trim_start_matches('[').splitn(3, "][").collect();
        let [instant, level, rest] = opened.as_slice() else {
            panic!("case {case:?}: expected the engine's own log line, got {delivered:?}");
        };
        assert!(
            instant.contains('T') && instant.contains(','),
            "case {case:?}: expected the instant the layout opens with, got {delivered:?}"
        );
        let (component, stated) = rest.split_once("] ").unwrap_or((rest, ""));
        let (node, message) = stated.split_once(' ').unwrap_or((stated, ""));
        Self {
            level: level.trim_end().to_string(),
            component: component.trim_end().to_string(),
            node: node.trim_matches(|at| at == '[' || at == ']').to_string(),
            stated: message.to_string(),
        }
    }
}

/// One row: the work a client does on the domain's own data plane, and the line it leaves in one
/// group and in no other.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    status: u16,
    /// The group the line lands in and the component that stated it — `None` for work no
    /// threshold of its index makes slow, which leaves every group as it was.
    delivered: Option<(&'static str, &'static str)>,
    level: &'static str,
    /// The clauses the line carries, as `(name, value)`.
    clauses: Vec<(&'static str, String)>,
    /// The clause names the line must NOT carry.
    without: Vec<&'static str>,
}

/// The table: the three log types a domain publishes, each carrying the work it is the log of,
/// beside the same work on the twin index whose own threshold it does not reach.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a document written into the index whose threshold every write reaches",
            method: "PUT",
            path: format!("/{LOGGED}/_doc/{DOCUMENT_ID}"),
            body: Some(json!({ "marker": MARKER })),
            status: 201,
            delivered: Some((INDEX_GROUP, INDEX_SLOWLOG_COMPONENT)),
            level: SLOW_LEVEL,
            clauses: vec![
                ("id", DOCUMENT_ID.to_string()),
                ("doc_type", "_doc".to_string()),
                ("source", format!("{{\"marker\":\"{MARKER}\"}}")),
            ],
            without: vec!["search_type"],
        },
        Row {
            case: "the same write into the twin index at the engine's disabled default",
            method: "PUT",
            path: format!("/{QUIET}/_doc/{DOCUMENT_ID}"),
            body: Some(json!({ "marker": MARKER })),
            status: 201,
            delivered: None,
            level: SLOW_LEVEL,
            clauses: Vec::new(),
            without: Vec::new(),
        },
        Row {
            case: "a search of the index whose threshold every read reaches",
            method: "POST",
            path: format!("/{LOGGED}/_search"),
            body: Some(json!({ "query": { "match_all": {} } })),
            status: 200,
            delivered: Some((SEARCH_GROUP, SEARCH_SLOWLOG_COMPONENT)),
            level: SLOW_LEVEL,
            clauses: vec![
                ("search_type", "QUERY_THEN_FETCH".to_string()),
                ("total_shards", "1".to_string()),
            ],
            without: vec!["id", "doc_type"],
        },
        Row {
            case: "the same search of the twin index",
            method: "POST",
            path: format!("/{QUIET}/_search"),
            body: Some(json!({ "query": { "match_all": {} } })),
            status: 200,
            delivered: None,
            level: SLOW_LEVEL,
            clauses: Vec::new(),
            without: Vec::new(),
        },
        Row {
            case: "a change to the indexes the cluster holds, which its application log states",
            method: "PUT",
            path: format!("/{LOGGED}/_settings"),
            body: Some(json!({ "index.number_of_replicas": "0" })),
            status: 200,
            delivered: Some((APPLICATION_GROUP, "o.o.c.m.MetadataUpdateSettingsService")),
            level: APPLICATION_LEVEL,
            clauses: Vec::new(),
            // The application log states a line for a change whatever it took, so it times
            // nothing.
            without: vec!["took", "took_millis"],
        },
    ]
}

/// The access policy the client writes: its own account's root, on this domain's paths.
fn account_root_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {
                "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()),
            },
            "Action": "es:*",
            "Resource": format!(
                "arn:aws:es:{REGION}:{}:domain/{DOMAIN}/*",
                ::engine::emulator_account_id()
            ),
        }],
    })
    .to_string()
}

/// RULE: every line a domain delivers is the one the engine's own appender writes, and it lands
/// in the group the option for THAT log type names.
#[tokio::test]
async fn each_log_type_delivers_the_line_the_engines_appender_writes() {
    let emulator = Emulator::with_log_groups();
    for group in [INDEX_GROUP, SEARCH_GROUP, APPLICATION_GROUP] {
        emulator.created_log_group(group).await;
    }

    let mut body = baseline_create(DOMAIN);
    body["AccessPolicies"] = Value::String(account_root_policy());
    let created = emulator.create(body).await;
    assert_eq!(
        created.status, 200,
        "setup CreateDomain({DOMAIN:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    let status = settled_domain(&emulator, DOMAIN).await;
    let endpoint = status["Endpoint"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a published Endpoint, got {status:?}"))
        .to_string();

    // A client turns publishing on once the domain is up, naming each log type's own group.
    let updated = emulator
        .update_config(
            DOMAIN,
            json!({
                "DomainName": DOMAIN,
                "LogPublishingOptions": {
                    "INDEX_SLOW_LOGS": {
                        "Enabled": true,
                        "CloudWatchLogsLogGroupArn": log_group_arn(INDEX_GROUP),
                    },
                    "SEARCH_SLOW_LOGS": {
                        "Enabled": true,
                        "CloudWatchLogsLogGroupArn": log_group_arn(SEARCH_GROUP),
                    },
                    "ES_APPLICATION_LOGS": {
                        "Enabled": true,
                        "CloudWatchLogsLogGroupArn": log_group_arn(APPLICATION_GROUP),
                    },
                },
            }),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "setup UpdateDomainConfig({DOMAIN:?}): expected 200, got {} with {:?}",
        updated.status, updated.body
    );
    settled_domain(&emulator, DOMAIN).await;

    // The two indexes, and their thresholds written the way a client writes them: through the
    // index-settings API, after each index exists.
    for (index, threshold) in [(LOGGED, REACHED), (QUIET, DISABLED)] {
        let created = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &endpoint,
            "PUT",
            &format!("/{index}"),
            Some(json!({ "settings": { "number_of_shards": 1 } })),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "setup PUT /{index}: expected 200, got {} with {:?}",
            created.status, created.body
        );
        let settings = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &endpoint,
            "PUT",
            &format!("/{index}/_settings"),
            Some(json!({
                INDEX_THRESHOLD: threshold,
                SEARCH_THRESHOLD: threshold,
            })),
        )
        .await;
        assert_eq!(
            settings.status, 200,
            "setup PUT /{index}/_settings: expected 200, got {} with {:?}",
            settings.status, settings.body
        );
    }

    for row in rows() {
        let groups = [INDEX_GROUP, SEARCH_GROUP, APPLICATION_GROUP];
        let mut before = Vec::new();
        for group in groups {
            before.push(events(&emulator, group).await.len());
        }
        let answer = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &endpoint,
            row.method,
            &row.path,
            row.body.clone(),
        )
        .await;
        assert_eq!(
            answer.status, row.status,
            "case {:?}: expected HTTP {}, got {} with {:?}",
            row.case, row.status, answer.status, answer.body
        );

        for (position, group) in groups.into_iter().enumerate() {
            let after = events(&emulator, group).await;
            let produced = &after[before[position].min(after.len())..];
            let Some((_, component)) = row.delivered.filter(|(named, _)| *named == group) else {
                assert!(
                    produced.is_empty(),
                    "case {:?}: expected {group} to take no line, got {produced:?}",
                    row.case
                );
                continue;
            };
            assert_eq!(
                produced.len(),
                1,
                "case {:?}: expected one line in {group}, got {produced:?}",
                row.case
            );
            let line = Line::read(row.case, &produced[0]);
            assert_eq!(
                (
                    line.level.as_str(),
                    line.component.as_str(),
                    line.node.is_empty(),
                    line.stated.starts_with(&format!("[{LOGGED}]")),
                ),
                (row.level, component, false, true),
                "case {:?}: expected the {component} line of this cluster, got {line:?}",
                row.case
            );
            for (name, value) in &row.clauses {
                assert!(
                    line.stated.contains(&format!("{name}[{value}]")),
                    "case {:?}: expected the clause {name}[{value}], got {line:?}",
                    row.case
                );
            }
            for name in &row.without {
                assert!(
                    !line.stated.contains(&format!("{name}[")),
                    "case {:?}: expected no {name} clause, got {line:?}",
                    row.case
                );
            }
            // A slow log states how long the work took, which is the figure a reader of the
            // group filters on, and it states it in BOTH the forms the engine does: the time
            // value and the whole milliseconds beside it.
            let slow = group != APPLICATION_GROUP;
            assert_eq!(
                line.stated.contains("took[") && line.stated.contains("took_millis["),
                slow,
                "case {:?}: expected took/took_millis on a slow-log line only, got {line:?}",
                row.case
            );
        }
    }

    // And the marker the write carried is in the group a reader looks for it in — the whole of
    // what a client turning slow-log publishing on is after.
    let indexing = events(&emulator, INDEX_GROUP).await;
    assert!(
        indexing.iter().any(|line| line.contains(LOGGED)
            && line.contains("took[")
            && line.contains(MARKER)),
        "case \"the line a consumer of the group matches\": expected a line naming {LOGGED} with \
         its duration and the written marker, got {indexing:?}"
    );
    assert!(
        !indexing.iter().any(|line| line.contains(QUIET)),
        "case \"the twin at the disabled default\": expected nothing naming {QUIET} in \
         {INDEX_GROUP}, got {indexing:?}"
    );
}
