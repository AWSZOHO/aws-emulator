// SPDX-License-Identifier: CC0-1.0

//! The VOCABULARY this service answers with, against the model that publishes it.
//!
//! RULE: every value this service puts in an enum-typed member — of a reply or of a
//! modelled refusal — is a value that member's enum DECLARES, and so is every such
//! value the service's own source spells as a constant. The emulator invents no
//! member of an enum.
//!
//! The published sets are not written out here. They are the ones rendered from the
//! service's own model into `ops::types` (`CLUSTER_STATUS_VALUES`,
//! `STREAM_STATUS_VALUES`, `ENCRYPTION_TYPE_VALUES`, `ENCRYPTION_STATUS_VALUES`,
//! `CLUSTER_STATUS_REASON_CODE_VALUES`, `STREAM_FAILURE_ERROR_CODE_VALUES`,
//! `METRIC_GROUP_VALUES`, `STREAM_FORMAT_VALUES`, `STREAM_ORDERING_VALUES`,
//! `VALIDATION_EXCEPTION_REASON_VALUES`), each re-rendered from
//! `smithy_query(query="shape", shape="<Enum>")` whenever the upstream model is
//! updated — so a model that renames, drops or adds a value is read here rather than
//! in a literal this suite would have to be told about.
//!
//! The tables span what the rule generalises over: every enum this service writes a
//! value of, every constant it spells for one, and — end to end over the wire — the
//! configurations whose clock takes a cluster or a stream down a different status
//! path, so the enum-typed members of a create, a read, an update, a delete and a
//! refusal are all read back from the emulator.
//!
//! Every call goes through the `Dsql` harness in `tests/all/harness.rs`, this crate's
//! one test client.

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::ops::types::{
    CLUSTER_STATUS_REASON_CODE_VALUES, CLUSTER_STATUS_VALUES, ENCRYPTION_STATUS_VALUES,
    ENCRYPTION_TYPE_VALUES, METRIC_GROUP_VALUES, STREAM_FAILURE_ERROR_CODE_VALUES,
    STREAM_FORMAT_VALUES, STREAM_ORDERING_VALUES, STREAM_STATUS_VALUES,
    VALIDATION_EXCEPTION_REASON_VALUES,
};
use service_com_amazonaws_dsql_dsql::state;

use crate::harness::{Answer, Dsql};
use crate::stream_lifecycle::kinesis_target;

/// How long a case waits for the clock to settle a transient status before giving
/// up. Generous: it bounds a wait for a condition, not the span the emulator
/// settles in.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How often a case looks again while waiting for that status.
const LOOK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(20);

/// One value this service's own source spells for a member of one of the model's
/// enums, and the enum it has to be a member of.
struct Spelled {
    /// The constant, named as the crate names it, so a failure says which one.
    constant: &'static str,
    value: &'static str,
    /// The enum shape the value has to belong to, named as the model names it.
    shape: &'static str,
    published: &'static [&'static str],
}

/// Every enum value this service spells in its own source: the statuses it drives a
/// cluster and a stream through, the encryption configuration it reports, the reason
/// codes it answers behind a failure, and the `ValidationExceptionReason` its refusals
/// carry.
fn spelled_vocabulary() -> Vec<Spelled> {
    let cluster_status = |constant, value| Spelled {
        constant,
        value,
        shape: "ClusterStatus",
        published: CLUSTER_STATUS_VALUES,
    };
    let stream_status = |constant, value| Spelled {
        constant,
        value,
        shape: "StreamStatus",
        published: STREAM_STATUS_VALUES,
    };
    let encryption_type = |constant, value| Spelled {
        constant,
        value,
        shape: "EncryptionType",
        published: ENCRYPTION_TYPE_VALUES,
    };
    let encryption_status = |constant, value| Spelled {
        constant,
        value,
        shape: "EncryptionStatus",
        published: ENCRYPTION_STATUS_VALUES,
    };
    let reason_code = |constant, value| Spelled {
        constant,
        value,
        shape: "ClusterStatusReasonCode",
        published: CLUSTER_STATUS_REASON_CODE_VALUES,
    };
    let stream_failure = |constant, value| Spelled {
        constant,
        value,
        shape: "StreamFailureErrorCode",
        published: STREAM_FAILURE_ERROR_CODE_VALUES,
    };
    let validation_reason = |constant, value| Spelled {
        constant,
        value,
        shape: "ValidationExceptionReason",
        published: VALIDATION_EXCEPTION_REASON_VALUES,
    };
    vec![
        cluster_status("STATUS_CREATING", state::STATUS_CREATING),
        cluster_status("STATUS_ACTIVE", state::STATUS_ACTIVE),
        cluster_status("STATUS_IDLE", state::STATUS_IDLE),
        cluster_status("STATUS_UPDATING", state::STATUS_UPDATING),
        cluster_status("STATUS_DELETING", state::STATUS_DELETING),
        cluster_status("STATUS_DELETED", state::STATUS_DELETED),
        cluster_status("STATUS_FAILED", state::STATUS_FAILED),
        cluster_status("STATUS_PENDING_SETUP", state::STATUS_PENDING_SETUP),
        cluster_status("STATUS_PENDING_DELETE", state::STATUS_PENDING_DELETE),
        stream_status("STREAM_STATUS_CREATING", state::STREAM_STATUS_CREATING),
        stream_status("STREAM_STATUS_ACTIVE", state::STREAM_STATUS_ACTIVE),
        stream_status("STREAM_STATUS_DELETING", state::STREAM_STATUS_DELETING),
        stream_status("STREAM_STATUS_DELETED", state::STREAM_STATUS_DELETED),
        stream_status("STREAM_STATUS_FAILED", state::STREAM_STATUS_FAILED),
        encryption_type("ENCRYPTION_AWS_OWNED", state::ENCRYPTION_AWS_OWNED),
        encryption_type(
            "ENCRYPTION_CUSTOMER_MANAGED",
            state::ENCRYPTION_CUSTOMER_MANAGED,
        ),
        encryption_status("ENCRYPTION_STATUS_ENABLED", state::ENCRYPTION_STATUS_ENABLED),
        encryption_status(
            "ENCRYPTION_STATUS_ENABLING",
            state::ENCRYPTION_STATUS_ENABLING,
        ),
        encryption_status(
            "ENCRYPTION_STATUS_UPDATING",
            state::ENCRYPTION_STATUS_UPDATING,
        ),
        reason_code(
            "STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE",
            state::STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE,
        ),
        reason_code(
            "STATUS_REASON_INTERNAL_ERROR",
            state::STATUS_REASON_INTERNAL_ERROR,
        ),
        stream_failure(
            "STREAM_FAILURE_KINESIS_STREAM_NOT_FOUND",
            state::STREAM_FAILURE_KINESIS_STREAM_NOT_FOUND,
        ),
        stream_failure(
            "STREAM_FAILURE_KINESIS_ACCESS_DENIED",
            state::STREAM_FAILURE_KINESIS_ACCESS_DENIED,
        ),
        validation_reason(
            "VALIDATION_REASON_FIELD_VALIDATION_FAILED",
            state::VALIDATION_REASON_FIELD_VALIDATION_FAILED,
        ),
        validation_reason(
            "VALIDATION_REASON_CANNOT_PARSE",
            state::VALIDATION_REASON_CANNOT_PARSE,
        ),
        validation_reason("VALIDATION_REASON_OTHER", state::VALIDATION_REASON_OTHER),
    ]
}

/// Assert that `value` is one the model publishes for `shape`.
fn assert_published(case: &str, member: &str, value: &str, shape: &str, published: &[&str]) {
    assert!(
        published.contains(&value),
        "case {case:?}: {member} must be a value the model declares for {shape}, one of \
         {published:?}, got {value:?}"
    );
}

/// A string member of a structure a reply nests, or `None` when either is absent.
fn nested(body: &Value, structure: &str, member: &str) -> Option<String> {
    body.get(structure)?
        .get(member)?
        .as_str()
        .map(str::to_string)
}

/// Every enum-typed member a CLUSTER reply — a success or a modelled refusal — can
/// carry, asserted against its own enum's published set. An absent optional member
/// carries no value to check, so each is read rather than defaulted: that is what lets
/// one reading cover a 200 and a 4xx alike.
fn assert_cluster_vocabulary(case: &str, answer: &Answer) {
    let body = &answer.body;
    if let Some(status) = body.get("status").and_then(Value::as_str) {
        assert_published(case, "status", status, "ClusterStatus", CLUSTER_STATUS_VALUES);
    }
    if let Some(kind) = nested(body, "encryptionDetails", "encryptionType") {
        assert_published(
            case,
            "encryptionDetails.encryptionType",
            &kind,
            "EncryptionType",
            ENCRYPTION_TYPE_VALUES,
        );
    }
    if let Some(state_of_it) = nested(body, "encryptionDetails", "encryptionStatus") {
        assert_published(
            case,
            "encryptionDetails.encryptionStatus",
            &state_of_it,
            "EncryptionStatus",
            ENCRYPTION_STATUS_VALUES,
        );
    }
    if let Some(error) = nested(body, "statusReason", "error") {
        assert_published(
            case,
            "statusReason.error",
            &error,
            "ClusterStatusReasonCode",
            CLUSTER_STATUS_REASON_CODE_VALUES,
        );
    }
    let groups = answer.get("metricGroups");
    for group in groups.as_array().into_iter().flatten() {
        if let Some(name) = group.get("metricGroup").and_then(Value::as_str) {
            assert_published(
                case,
                "metricGroups[].metricGroup",
                name,
                "MetricGroup",
                METRIC_GROUP_VALUES,
            );
        }
    }
    assert_refusal_vocabulary(case, answer);
}

/// Every enum-typed member a STREAM reply can carry, read the same way.
fn assert_stream_vocabulary(case: &str, answer: &Answer) {
    let body = &answer.body;
    if let Some(status) = body.get("status").and_then(Value::as_str) {
        assert_published(case, "status", status, "StreamStatus", STREAM_STATUS_VALUES);
    }
    if let Some(ordering) = body.get("ordering").and_then(Value::as_str) {
        assert_published(
            case,
            "ordering",
            ordering,
            "StreamOrdering",
            STREAM_ORDERING_VALUES,
        );
    }
    if let Some(format) = body.get("format").and_then(Value::as_str) {
        assert_published(case, "format", format, "StreamFormat", STREAM_FORMAT_VALUES);
    }
    if let Some(error) = nested(body, "statusReason", "error") {
        assert_published(
            case,
            "statusReason.error",
            &error,
            "StreamFailureErrorCode",
            STREAM_FAILURE_ERROR_CODE_VALUES,
        );
    }
    assert_refusal_vocabulary(case, answer);
}

/// The one enum a modelled refusal of this service carries: `ValidationException`'s
/// `@required` `reason`.
fn assert_refusal_vocabulary(case: &str, answer: &Answer) {
    if let Some(reason) = answer.body.get("reason").and_then(Value::as_str) {
        assert_published(
            case,
            "reason",
            reason,
            "ValidationExceptionReason",
            VALIDATION_EXCEPTION_REASON_VALUES,
        );
    }
}

/// One cluster this suite drives through its whole life, and therefore one status
/// path its clock takes.
struct ClusterCase {
    name: &'static str,
    region: &'static str,
    request: Value,
}

fn cluster_cases() -> Vec<ClusterCase> {
    let every_metric_group: Vec<Value> = METRIC_GROUP_VALUES
        .iter()
        .map(|group| json!({"metricGroup": group}))
        .collect();
    vec![
        ClusterCase {
            name: "a single-Region cluster with deletion protection off",
            region: "us-east-1",
            request: json!({"deletionProtectionEnabled": false}),
        },
        ClusterCase {
            name: "a single-Region cluster collecting every published metric group",
            region: "eu-west-1",
            request: json!({
                "deletionProtectionEnabled": false,
                "metricGroups": every_metric_group,
            }),
        },
        ClusterCase {
            name: "a multi-Region cluster waiting for its peering",
            region: "us-east-1",
            request: json!({
                "deletionProtectionEnabled": false,
                "multiRegionProperties": {"witnessRegion": "us-west-2"},
            }),
        },
        ClusterCase {
            name: "a cluster whose deletion protection is left on, so its delete is refused",
            region: "ap-southeast-2",
            request: json!({}),
        },
        ClusterCase {
            name: "a cluster opted out of point-in-time recovery",
            region: "us-west-2",
            request: json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": 0}),
        },
    ]
}

/// RULE, in the service's own source: every enum value this crate spells is one the
/// model declares for that enum.
#[test]
fn every_enum_value_this_service_spells_is_published() {
    for spelled in spelled_vocabulary() {
        assert!(
            !spelled.published.is_empty(),
            "case {:?}: the model's value set for {} is empty, so there is nothing to \
             check against",
            spelled.constant,
            spelled.shape
        );
        assert_published(
            spelled.constant,
            spelled.constant,
            spelled.value,
            spelled.shape,
            spelled.published,
        );
    }
}

/// RULE over the wire: every enum-typed member a cluster's create, reads, update and
/// delete answer with is one the model declares — and so is the `reason` of a refusal
/// those same calls can answer instead.
#[tokio::test]
async fn every_enum_value_a_cluster_reply_carries_is_published() {
    for case in cluster_cases() {
        let dsql = Dsql::in_region(case.region);
        let created = dsql.create(case.request.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateCluster must succeed, got {} {:?}",
            case.name, created.status, created.body
        );
        assert!(
            !created.str("status").is_empty(),
            "case {:?}: the @required status must be present, got {:?}",
            case.name,
            created.body
        );
        assert_cluster_vocabulary(case.name, &created);
        let identifier = created.str("identifier");

        // While the clock still owes the cluster the status its configuration
        // settles into, and once it has come due. The emulator never sleeps for a
        // transition it owes, so the settled read waits for the CONDITION.
        assert_cluster_vocabulary(case.name, &dsql.get(&identifier).await);
        let settled = waited_out_of(&dsql, &identifier, state::STATUS_CREATING).await;
        assert!(
            !settled.str("status").is_empty(),
            "case {:?}: the @required status must be present, got {:?}",
            case.name,
            settled.body
        );
        assert_cluster_vocabulary(case.name, &settled);

        // An update and a delete: whichever each answers, a success carries a
        // `ClusterStatus` and a modelled refusal carries a `ValidationExceptionReason`.
        assert_cluster_vocabulary(
            case.name,
            &dsql
                .update(&identifier, json!({"deletionProtectionEnabled": false}))
                .await,
        );
        waited_out_of(&dsql, &identifier, state::STATUS_UPDATING).await;
        assert_cluster_vocabulary(case.name, &dsql.delete(&identifier).await);
        assert_cluster_vocabulary(case.name, &dsql.get(&identifier).await);
    }
}

/// RULE over the wire, for the other resource this service holds: every enum-typed
/// member a stream's create, reads and delete answer with is one the model declares.
/// Every published `StreamFormat` / `StreamOrdering` pair is driven, so a model that
/// publishes another one is tested too.
#[tokio::test]
async fn every_enum_value_a_stream_reply_carries_is_published() {
    let dsql = Dsql::new();
    let created_cluster = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        created_cluster.status, 200,
        "CreateCluster must succeed, got {} {:?}",
        created_cluster.status, created_cluster.body
    );
    let cluster = created_cluster.str("identifier");
    waited_out_of(&dsql, &cluster, state::STATUS_CREATING).await;
    for format in STREAM_FORMAT_VALUES {
        for ordering in STREAM_ORDERING_VALUES {
            let case = format!("a {format} stream ordered {ordering}");
            let created = dsql
                .create_stream(
                    &cluster,
                    json!({
                        "targetDefinition": kinesis_target(dsql.region(), "changes", "dsql-cdc"),
                        "format": format,
                        "ordering": ordering,
                    }),
                )
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: CreateStream must succeed, got {} {:?}",
                created.status, created.body
            );
            assert!(
                !created.str("status").is_empty(),
                "case {case:?}: the @required status must be present, got {:?}",
                created.body
            );
            assert_stream_vocabulary(&case, &created);
            let stream = created.str("streamIdentifier");

            assert_stream_vocabulary(&case, &dsql.get_stream(&cluster, &stream).await);
            let settled =
                waited_out_of_stream(&dsql, &cluster, &stream, state::STREAM_STATUS_CREATING).await;
            assert!(
                !settled.str("status").is_empty(),
                "case {case:?}: the @required status must be present, got {:?}",
                settled.body
            );
            assert_stream_vocabulary(&case, &settled);

            assert_stream_vocabulary(&case, &dsql.delete_stream(&cluster, &stream, "").await);
            assert_stream_vocabulary(&case, &dsql.get_stream(&cluster, &stream).await);
        }
    }
}

/// Look at `GetCluster` until the cluster has left `status`, or the deadline
/// passes, and answer that read.
///
/// The emulator never sleeps for a transition it owes — it stores the instant it
/// falls due — so a case that wants the settled state waits for the CONDITION. A
/// read the cluster no longer answers is settled too: the clock can have carried it
/// out of the store.
async fn waited_out_of(dsql: &Dsql, identifier: &str, status: &str) -> Answer {
    let giving_up_at = std::time::SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get(identifier).await;
        if read.status != 200 || read.str("status") != status {
            return read;
        }
        assert!(
            std::time::SystemTime::now() < giving_up_at,
            "the cluster {identifier} must leave {status}, got {:?}",
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// [`waited_out_of`] for a stream of a cluster.
async fn waited_out_of_stream(
    dsql: &Dsql,
    cluster: &str,
    stream: &str,
    status: &str,
) -> Answer {
    let giving_up_at = std::time::SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get_stream(cluster, stream).await;
        if read.status != 200 || read.str("status") != status {
            return read;
        }
        assert!(
            std::time::SystemTime::now() < giving_up_at,
            "the stream {stream} must leave {status}, got {:?}",
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}
