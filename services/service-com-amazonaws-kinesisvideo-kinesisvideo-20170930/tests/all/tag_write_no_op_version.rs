// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for the one rule every tagging writer of this service
//! applies to the record's optimistic-concurrency `Version`.
//!
//! RULE: a record's `Version` is re-minted only by a call that CHANGED the stored record,
//! so a tagging call asking for the state the stored tag map is already in — removing a
//! key the record never carried, or re-writing a pair it already holds — writes nothing
//! and leaves the token exactly as it was, and the token a caller read before that call
//! still satisfies every `CurrentVersion`-guarded mutation of the record.
//!
//! The rows span what the rule generalises over: which of the two tagging surfaces
//! carries the call (`StreamName`/`StreamARN`-keyed or bare `ResourceARN`-keyed), which
//! direction it writes in (removal or merge), which of the two record kinds this service
//! mints holds the map, how many keys one request names, and whether the request's keys
//! and values are the ones the record already holds. Each row ends at the record's own
//! `CurrentVersion`-guarded writer, quoting the token read BEFORE the tagging call, which
//! is the difference a caller sees: it is served when the call wrote nothing and refused
//! as stale when the call really wrote.
//!
//! Cases that DO write the record are rows of the same table, so the boundary the rule
//! draws — and not merely one side of it — is what is pinned.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

use crate::stream_data_retention::{call, error_code, harness};

/// How often a poll looks again while a freshly created record settles. Short enough that
/// a case does not sit on a settled record; nothing is asserted about it.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long a poll keeps looking before it gives up. Generous on purpose: the activation
/// span is not what these cases assert, only a bound a hung store trips.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// `Version`'s modelled `@length` bounds, from
/// `smithy_query(query="shape", shape="Version")`.
const VERSION_MIN_LENGTH: usize = 1;
/// See [`VERSION_MIN_LENGTH`].
const VERSION_MAX_LENGTH: usize = 64;

/// The tag map every record below is seeded with before its case runs, so a case can ask
/// for a pair the record already holds and a key it does not.
const SEED: &[(&str, &str)] = &[("owner", "team"), ("tier", "gold")];

/// Which of this service's two tagging surfaces a call arrives on: the trio keyed on the
/// bare `ResourceARN` (`TagResource`, `UntagResource`, `ListTagsForResource`) or the trio
/// keyed on the `StreamName`/`StreamARN` pair (`TagStream`, `UntagStream`,
/// `ListTagsForStream`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// The `ResourceARN`-keyed trio, which addresses either record kind.
    ResourceArn,
    /// The `StreamName`/`StreamARN`-keyed trio, which addresses streams only.
    Stream,
}

/// Which index the record a tagging call addresses belongs to, so a row reaches it through
/// that kind's own reader and its own `CurrentVersion`-guarded writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A Kinesis video stream, read by `DescribeStream` and guarded by `UpdateStream`.
    Stream,
    /// A signaling channel, read by `DescribeSignalingChannel` and guarded by
    /// `UpdateSignalingChannel`.
    Channel,
}

/// What a tagging call asks the stored tag map to become.
#[derive(Debug, Clone, Copy)]
enum Write {
    /// An untagging call naming these keys, each of which the record may or may not carry.
    Remove(&'static [&'static str]),
    /// A tagging call carrying these pairs, each of which the record may or may not
    /// already hold.
    Merge(&'static [(&'static str, &'static str)]),
}

/// One row: a tagging call over one surface against one record kind, the tag map it leaves
/// behind, and whether it WROTE that record at all.
#[derive(Debug, Clone, Copy)]
struct Case {
    /// What this row is, named in every assertion.
    case: &'static str,
    /// The surface the call arrives on.
    surface: Surface,
    /// The index holding the record it addresses.
    kind: Kind,
    /// The call itself.
    write: Write,
    /// The tag map the record carries once the call has been served.
    expected_tags: &'static [(&'static str, &'static str)],
    /// Whether the call changed the stored record, which is what decides the token.
    wrote: bool,
}

/// The table: both tagging surfaces, both write directions, both record kinds, one key and
/// several, and on each the request whose state the record already holds beside the one
/// that really changes it.
const CASES: &[Case] = &[
    Case {
        case: "UntagStream naming one key the stream never carried",
        surface: Surface::Stream,
        kind: Kind::Stream,
        write: Write::Remove(&["never-set"]),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "UntagStream naming three keys the stream never carried",
        surface: Surface::Stream,
        kind: Kind::Stream,
        write: Write::Remove(&["never-set", "also-absent", "third"]),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "UntagStream naming an absent key beside one the stream carries",
        surface: Surface::Stream,
        kind: Kind::Stream,
        write: Write::Remove(&["never-set", "owner"]),
        expected_tags: &[("tier", "gold")],
        wrote: true,
    },
    Case {
        case: "TagStream re-writing both pairs the stream already carries",
        surface: Surface::Stream,
        kind: Kind::Stream,
        write: Write::Merge(SEED),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "TagStream giving a carried key a different value",
        surface: Surface::Stream,
        kind: Kind::Stream,
        write: Write::Merge(&[("owner", "ops")]),
        expected_tags: &[("owner", "ops"), ("tier", "gold")],
        wrote: true,
    },
    Case {
        case: "TagStream re-writing a carried pair beside a key the stream lacks",
        surface: Surface::Stream,
        kind: Kind::Stream,
        write: Write::Merge(&[("owner", "team"), ("fresh", "yes")]),
        expected_tags: &[("fresh", "yes"), ("owner", "team"), ("tier", "gold")],
        wrote: true,
    },
    Case {
        case: "UntagResource naming one key the stream never carried",
        surface: Surface::ResourceArn,
        kind: Kind::Stream,
        write: Write::Remove(&["never-set"]),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "TagResource re-writing both pairs the stream already carries",
        surface: Surface::ResourceArn,
        kind: Kind::Stream,
        write: Write::Merge(SEED),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "UntagResource naming two keys the channel never carried",
        surface: Surface::ResourceArn,
        kind: Kind::Channel,
        write: Write::Remove(&["never-set", "also-absent"]),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "TagResource re-writing one pair the channel already carries",
        surface: Surface::ResourceArn,
        kind: Kind::Channel,
        write: Write::Merge(&[("tier", "gold")]),
        expected_tags: SEED,
        wrote: false,
    },
    Case {
        case: "UntagResource naming one key the channel carries",
        surface: Surface::ResourceArn,
        kind: Kind::Channel,
        write: Write::Remove(&["owner"]),
        expected_tags: &[("tier", "gold")],
        wrote: true,
    },
    Case {
        case: "TagResource carrying a pair the channel lacks",
        surface: Surface::ResourceArn,
        kind: Kind::Channel,
        write: Write::Merge(&[("fresh", "yes")]),
        expected_tags: &[("fresh", "yes"), ("owner", "team"), ("tier", "gold")],
        wrote: true,
    },
];

/// RULE: a tagging call that left the stored tag map exactly as it was wrote nothing, so
/// the record's `Version` is the token it already carried and a caller's earlier read of
/// it is still current; a tagging call that changed the map re-mints it and makes that
/// earlier read stale.
#[tokio::test]
async fn a_tagging_call_remints_the_record_s_version_only_when_it_wrote() {
    let router = harness();

    // Every record is created and seeded before any is waited on, so the activation spans
    // overlap instead of running one after the other.
    let mut arns: Vec<String> = Vec::new();
    for (index, case) in CASES.iter().enumerate() {
        let name = format!("no-op-tag-write-{index}");
        let arn = match case.kind {
            Kind::Stream => create_stream(&router, &name).await,
            Kind::Channel => create_channel(&router, &name).await,
        };
        let (status, body) = tag_call(&router, case.surface, Write::Merge(SEED), &arn).await;
        assert_eq!(
            status, 200,
            "case {:?}: seeding the tag map expected HTTP 200, got {status} with {body:?}",
            case.case
        );
        arns.push(arn);
    }
    for (case, arn) in CASES.iter().zip(&arns) {
        poll_until_active(&router, case.kind, case.case, arn).await;
    }

    for (case, arn) in CASES.iter().zip(&arns) {
        let quoted = record_version(&router, case.kind, case.case, arn).await;

        let (status, body) = tag_call(&router, case.surface, case.write, arn).await;
        assert_eq!(
            status, 200,
            "case {:?}: the tagging call expected HTTP 200, got {status} with {body:?}",
            case.case
        );

        // What the stored map holds afterwards, read back through the surface the call
        // arrived on: a row that asserts the token did not move first has to show the map
        // is the one the request asked for.
        let observed = read_tags(&router, case.surface, case.case, arn).await;
        let expected = expected_map(case.expected_tags);
        assert_eq!(
            observed, expected,
            "case {:?}: expected the tag map {expected:?} after the call, got {observed:?}",
            case.case
        );

        let after = record_version(&router, case.kind, case.case, arn).await;
        assert_modeled_version(case.case, &after);
        if case.wrote {
            assert_ne!(
                after, quoted,
                "case {:?}: a call that wrote the record must re-mint its token, still \
                 {after:?}",
                case.case
            );
        } else {
            assert_eq!(
                after, quoted,
                "case {:?}: a call that wrote nothing must leave the token {quoted:?}, got \
                 {after:?}",
                case.case
            );
        }

        // The difference a caller sees: the token read BEFORE the tagging call handed back
        // to the record's own `CurrentVersion`-guarded writer.
        let (status, body) = guarded_update(&router, case.kind, arn, &quoted).await;
        if case.wrote {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "VersionMismatchException"),
                "case {:?}: the token read before a call that wrote must be stale, got \
                 {status} with {body:?}",
                case.case
            );
        } else {
            assert_eq!(
                status, 200,
                "case {:?}: the token read before a call that wrote nothing must still \
                 satisfy the guard, got {status} with {body:?}",
                case.case
            );
        }
    }
}

/// The tag map `pairs` names, as the stored map's readers report one.
fn expected_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Create the stream `name` and return its `StreamARN`.
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case create stream {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    member(&format!("create stream {name}"), &body, "StreamARN")
}

/// Create the signaling channel `name` and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case create channel {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    member(&format!("create channel {name}"), &body, "ChannelARN")
}

/// The string member `name` of `value`.
fn member(case: &str, value: &serde_json::Value, name: &str) -> String {
    value
        .get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no string {name:?} in {value:?}"))
        .to_string()
}

/// Send one tagging call over `surface` against the record `arn` names.
async fn tag_call(
    router: &MultiServiceRouter,
    surface: Surface,
    write: Write,
    arn: &str,
) -> (u16, serde_json::Value) {
    let (path, body) = match (surface, write) {
        (Surface::Stream, Write::Remove(keys)) => (
            "/untagStream",
            serde_json::json!({ "StreamARN": arn, "TagKeyList": keys }),
        ),
        (Surface::Stream, Write::Merge(pairs)) => (
            "/tagStream",
            serde_json::json!({ "StreamARN": arn, "Tags": expected_map(pairs) }),
        ),
        (Surface::ResourceArn, Write::Remove(keys)) => (
            "/UntagResource",
            serde_json::json!({ "ResourceARN": arn, "TagKeyList": keys }),
        ),
        (Surface::ResourceArn, Write::Merge(pairs)) => (
            "/TagResource",
            serde_json::json!({
                "ResourceARN": arn,
                "Tags": pairs
                    .iter()
                    .map(|(key, value)| serde_json::json!({ "Key": key, "Value": value }))
                    .collect::<Vec<serde_json::Value>>(),
            }),
        ),
    };
    call(router, path, body).await
}

/// The stored tag map, read back through the listing of `surface`.
async fn read_tags(
    router: &MultiServiceRouter,
    surface: Surface,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (path, body) = match surface {
        Surface::Stream => (
            "/listTagsForStream",
            serde_json::json!({ "StreamARN": arn }),
        ),
        Surface::ResourceArn => (
            "/ListTagsForResource",
            serde_json::json!({ "ResourceARN": arn }),
        ),
    };
    let (status, body) = call(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {path} expected HTTP 200, got {status} with {body:?}"
    );
    let tags = body
        .get("Tags")
        .and_then(serde_json::Value::as_object)
        .unwrap_or_else(|| panic!("case {case:?}: {path} returned no Tags map: {body:?}"));
    tags.iter()
        .map(|(key, value)| {
            (
                key.clone(),
                value
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: tag {key:?} is not a string: {value:?}")
                    })
                    .to_string(),
            )
        })
        .collect()
}

/// The record's own `Describe` projection — `StreamInfo` or `ChannelInfo` — read by the
/// ARN either kind is addressed by.
async fn record_info(
    router: &MultiServiceRouter,
    kind: Kind,
    case: &str,
    arn: &str,
) -> serde_json::Value {
    let (path, request, projection) = match kind {
        Kind::Stream => (
            "/describeStream",
            serde_json::json!({ "StreamARN": arn }),
            "StreamInfo",
        ),
        Kind::Channel => (
            "/describeSignalingChannel",
            serde_json::json!({ "ChannelARN": arn }),
            "ChannelInfo",
        ),
    };
    let (status, body) = call(router, path, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {path} expected HTTP 200, got {status} with {body:?}"
    );
    body.get(projection)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {path} returned no {projection}: {body:?}"))
}

/// The `Version` the record's own read reports.
async fn record_version(router: &MultiServiceRouter, kind: Kind, case: &str, arn: &str) -> String {
    let info = record_info(router, kind, case, arn).await;
    member(case, &info, "Version")
}

/// Look at the record's own read until it reports `ACTIVE`, the status a
/// `CurrentVersion`-guarded write is served in.
///
/// The CONDITION is what this waits on rather than a stretch of the clock, so a loaded
/// host only takes longer; the deadline is a hung-store bound, not a timing assertion.
async fn poll_until_active(router: &MultiServiceRouter, kind: Kind, case: &str, arn: &str) {
    let status_member = match kind {
        Kind::Stream => "Status",
        Kind::Channel => "ChannelStatus",
    };
    let deadline = Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let info = record_info(router, kind, case, arn).await;
        let status = info
            .get(status_member)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == kvs::state::STATUS_ACTIVE {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: never reached {}, last {status_member} {status:?} in {info:?}",
            kvs::state::STATUS_ACTIVE
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The record's own `CurrentVersion`-guarded mutation, quoting `version`.
async fn guarded_update(
    router: &MultiServiceRouter,
    kind: Kind,
    arn: &str,
    version: &str,
) -> (u16, serde_json::Value) {
    let (path, body) = match kind {
        Kind::Stream => (
            "/updateStream",
            serde_json::json!({
                "StreamARN": arn,
                "CurrentVersion": version,
                "DeviceName": "cam",
            }),
        ),
        Kind::Channel => (
            "/updateSignalingChannel",
            serde_json::json!({
                "ChannelARN": arn,
                "CurrentVersion": version,
                // Inside `MessageTtlSeconds`' modelled `@range` 5..120.
                "SingleMasterConfiguration": { "MessageTtlSeconds": 45 },
            }),
        ),
    };
    call(router, path, body).await
}

/// Assert a token still satisfies the modelled `Version` shape — `@length` 1..64 over
/// `@pattern` `^[a-zA-Z0-9]+$` — so what a record reports is a token the next caller can
/// quote, whether or not this call re-minted it.
fn assert_modeled_version(case: &str, token: &str) {
    assert!(
        token.chars().all(|symbol| symbol.is_ascii_alphanumeric()),
        "case {case:?}: a token must satisfy ^[a-zA-Z0-9]+$, got {token:?}"
    );
    let length = token.chars().count();
    assert!(
        (VERSION_MIN_LENGTH..=VERSION_MAX_LENGTH).contains(&length),
        "case {case:?}: expected a length within {VERSION_MIN_LENGTH}..={VERSION_MAX_LENGTH}, \
         got {length} in {token:?}"
    );
}
