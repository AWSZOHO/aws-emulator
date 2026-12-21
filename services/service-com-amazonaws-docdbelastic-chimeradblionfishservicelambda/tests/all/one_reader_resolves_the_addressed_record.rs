// SPDX-License-Identifier: CC0-1.0

//! How this service resolves the record a request is ADDRESSED to, and what it answers when
//! it holds none under that identifier.
//!
//! THE RULE: the record a request addresses by ARN is resolved by ONE reader per resource
//! class, and that reader is the single place the class's "no such resource" refusal is
//! worded — so every operation addressed to a record of one class answers the same 404
//! (`ResourceNotFoundException`, the class's fixed sentence, `resourceType` of the class and
//! the identifier the request named in `resourceId`) for a record that is absent, and takes
//! the very record that reader resolves when it is there.
//!
//! What this pins is that the refusal cannot vary by operation. Four of this crate's
//! handlers used to word it by hand twice in one body — once as an existence pre-check and
//! once as the arm of the lookup that takes the record — and the two copies could drift
//! apart in the resource class, the error variant or the constructor they named. One reader
//! cannot: the first test drives every operation addressed to a record of each class and
//! requires their refusals to collapse to exactly one per class, and the second drives the
//! four operations through the reader's other outcome — the record resolves and the call is
//! served — reading each result back through the class's own reporting read.
//!
//! The rows span what the rule generalises over: which operation addresses the record, which
//! resource CLASS it resolves (each with its own sentence and `resourceType`), whether the
//! identifier travels in the URI or in the body, the HTTP method, and the FORM of the
//! identifier (an ARN of the class, an ARN spelling the other class's segment, and a value
//! that is no ARN at all).
//!
//! Every assertion goes through the real request path, so what it pins is the emulator's HTTP
//! behaviour rather than an internal helper.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;

// The `@httpLabel` percent-encoder already exists beside this suite, for the same ARNs: this
// suite addresses a resource through that one rather than a second copy of URI encoding.
use crate::error_type_header_form::label;

/// The region the suite signs with.
const REGION: &str = "ap-southeast-2";

/// The account id every emulated ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The sentence a cluster lookup that finds nothing answers, spelled out here rather than
/// read off the crate so a change of wording fails this suite.
const CLUSTER_SENTENCE: &str = "Unable to find the cluster";

/// The same for the other resource class this service owns.
const SNAPSHOT_SENTENCE: &str = "Unable to find the snapshot";

/// The wire error code a lookup of one named resource class is refused with.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator carrying only this service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Send one request and return its status and parsed JSON body (`Value::Null` when the body
/// is empty).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The wire error code of an error response (`__type`, bare or namespaced).
fn error_code(body: &Value) -> String {
    let raw = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// One member of a response body, as a string, or a marker naming what was missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// The parts of a not-found refusal that belong to the resource CLASS rather than to the
/// request: the status, the wire error code, the sentence and the resource type name. The
/// identifier the refusal reports back is the one part that is per request, so it is asserted
/// row by row instead of collected here.
type ClassRefusal = (u16, String, String, String);

/// A resource class this service owns, with the refusal its reader words.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Class {
    /// What this class is called in every `resourceType` member.
    ///
    /// Source: `ResourceNotFoundException$resourceType` — "The type of the resource that
    /// could not be found".
    type_name: &'static str,
    /// The fixed sentence a lookup of this class that finds nothing answers.
    sentence: &'static str,
    /// The ARN resource segment of this class, and of the other one.
    segment: &'static str,
    other_segment: &'static str,
}

/// The elastic cluster class.
const CLUSTER: Class = Class {
    type_name: "Cluster",
    sentence: CLUSTER_SENTENCE,
    segment: "cluster",
    other_segment: "cluster-snapshot",
};

/// The cluster snapshot class.
const SNAPSHOT: Class = Class {
    type_name: "Snapshot",
    sentence: SNAPSHOT_SENTENCE,
    segment: "cluster-snapshot",
    other_segment: "cluster",
};

/// One call addressed to a record of `class`.
struct Addressed {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    method: &'static str,
    /// The path the call is addressed through, built from the identifier when it travels
    /// there.
    path: fn(&str) -> String,
    /// The body the call carries, built from the identifier when it travels there.
    body: fn(&str) -> Option<Value>,
    class: Class,
}

/// Every operation of this service that resolves the record it is addressed to: the four that
/// used to word the refusal twice, plus each class's own reporting read as the control.
fn addressed_calls() -> Vec<Addressed> {
    vec![
        Addressed {
            case: "GetCluster, the cluster in the URI",
            method: "GET",
            path: |arn| format!("/cluster/{}", label(arn)),
            body: |_| None,
            class: CLUSTER,
        },
        Addressed {
            case: "UpdateCluster, the cluster in the URI",
            method: "PUT",
            path: |arn| format!("/cluster/{}", label(arn)),
            body: |_| Some(json!({"shardCount": 2})),
            class: CLUSTER,
        },
        Addressed {
            case: "CreateClusterSnapshot, the cluster in the body",
            method: "POST",
            path: |_| "/cluster-snapshot".to_string(),
            body: |arn| Some(json!({"clusterArn": arn, "snapshotName": "never-taken"})),
            class: CLUSTER,
        },
        Addressed {
            case: "GetClusterSnapshot, the snapshot in the URI",
            method: "GET",
            path: |arn| format!("/cluster-snapshot/{}", label(arn)),
            body: |_| None,
            class: SNAPSHOT,
        },
        Addressed {
            case: "CopyClusterSnapshot, the snapshot in the URI",
            method: "POST",
            path: |arn| format!("/cluster-snapshot/{}/copy", label(arn)),
            body: |_| Some(json!({"targetSnapshotName": "copy-of-nothing"})),
            class: SNAPSHOT,
        },
        Addressed {
            case: "RestoreClusterFromSnapshot, the snapshot in the URI",
            method: "POST",
            path: |arn| format!("/cluster-snapshot/{}/restore", label(arn)),
            body: |_| Some(json!({"clusterName": "restoredfromnothing"})),
            class: SNAPSHOT,
        },
    ]
}

/// Identifiers this store holds no record under, differing in form: an ARN of the class, an
/// ARN spelling the other class's resource segment, and a value that is no ARN at all.
fn absent_identifiers(class: Class) -> Vec<(&'static str, String)> {
    vec![
        (
            "an ARN of this class",
            format!(
                "arn:aws:docdb-elastic:{REGION}:{ACCOUNT}:{}/44444444-5555-6666-7777-888888888888",
                class.segment
            ),
        ),
        (
            "an ARN spelling the other class's segment",
            format!(
                "arn:aws:docdb-elastic:{REGION}:{ACCOUNT}:{}/99999999-8888-7777-6666-555555555555",
                class.other_segment
            ),
        ),
        ("a value that is no ARN at all", "no-such-record".to_string()),
    ]
}

/// Create one cluster and return its `clusterArn`.
async fn create_cluster(router: &MultiServiceRouter, name: &str) -> String {
    let (status, response) = call(
        router,
        "POST",
        "/cluster",
        Some(json!({
            "clusterName": name,
            "authType": "PLAIN_TEXT",
            "adminUserName": "admin",
            "adminUserPassword": "Secret123!",
            "shardCapacity": 2,
            "shardCount": 1,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateCluster must answer 200, got {status} with {response}"
    );
    response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: the created cluster must carry its ARN"))
        .to_string()
}

/// Read one cluster back through `GetCluster`, which is the class's reporting read.
async fn get_cluster(router: &MultiServiceRouter, case: &str, cluster_arn: &str) -> Value {
    let (status, response) = call(
        router,
        "GET",
        &format!("/cluster/{}", label(cluster_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCluster must answer 200, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// Read one snapshot back through `GetClusterSnapshot`.
async fn get_snapshot(router: &MultiServiceRouter, case: &str, snapshot_arn: &str) -> Value {
    let (status, response) = call(
        router,
        "GET",
        &format!("/cluster-snapshot/{}", label(snapshot_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetClusterSnapshot must answer 200, got {status} with {response}"
    );
    response["snapshot"].clone()
}

#[tokio::test]
async fn one_refusal_per_class_serves_every_call_addressed_to_an_absent_record() {
    let router = emulator();
    // A cluster and a snapshot DO exist, so every row below addresses a record that is
    // genuinely absent from a store that is not empty.
    let present = create_cluster(&router, "onereaderpresent").await;
    let (status, taken) = call(
        &router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": present, "snapshotName": "one-reader-present"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture snapshot must be taken, got {status} with {taken}"
    );

    // What each class's refusal looks like, collected over every operation and every
    // identifier form. The identifier itself is asserted per row, because it is the one part
    // of the refusal that is per request.
    let mut cluster_refusals: BTreeSet<ClassRefusal> = BTreeSet::new();
    let mut snapshot_refusals: BTreeSet<ClassRefusal> = BTreeSet::new();

    for row in addressed_calls() {
        for (form, identifier) in absent_identifiers(row.class) {
            let case = format!("{} / {form}", row.case);
            let (status, response) =
                call(&router, row.method, &(row.path)(&identifier), (row.body)(&identifier)).await;

            assert_eq!(
                (
                    status,
                    error_code(&response).as_str(),
                    member(&response, "message").as_str(),
                    member(&response, "resourceType").as_str(),
                    member(&response, "resourceId").as_str(),
                ),
                (
                    404,
                    NOT_FOUND_CODE,
                    row.class.sentence,
                    row.class.type_name,
                    identifier.as_str(),
                ),
                "case {case:?}: expected the one refusal of the {} class, got {status} with \
                 {response}",
                row.class.type_name
            );

            let bucket = if row.class == CLUSTER {
                &mut cluster_refusals
            } else {
                &mut snapshot_refusals
            };
            bucket.insert((
                status,
                error_code(&response),
                member(&response, "message"),
                member(&response, "resourceType"),
            ));
        }
    }

    // The property the one reader has and two hand-written copies do not: whichever operation
    // asked, and in whatever form the identifier arrived, the class answers ONE refusal.
    for (type_name, seen) in [
        (CLUSTER.type_name, &cluster_refusals),
        (SNAPSHOT.type_name, &snapshot_refusals),
    ] {
        assert_eq!(
            seen.len(),
            1,
            "case {type_name:?}: every call addressed to an absent record of one class must \
             answer one and the same refusal, got {seen:?}"
        );
    }
    assert!(
        cluster_refusals.is_disjoint(&snapshot_refusals),
        "case both classes: each class states its own refusal, got {cluster_refusals:?} and \
         {snapshot_refusals:?}"
    );
}

#[tokio::test]
async fn every_addressed_call_takes_the_record_the_reader_resolves() {
    // The reader's other outcome, driven through each operation that used to resolve the
    // record twice: the record is there, so the call acts on THAT record, and what it did is
    // read back through the class's own reporting read.
    let router = emulator();
    let cluster_arn = create_cluster(&router, "onereaderresolves").await;

    // UpdateCluster: the member it carried is applied to the cluster it addressed.
    let case = "UpdateCluster applies to the cluster it addressed";
    let (status, updated) = call(
        &router,
        "PUT",
        &format!("/cluster/{}", label(&cluster_arn)),
        Some(json!({"shardCount": 3})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateCluster must answer 200, got {status} with {updated}"
    );
    assert_eq!(
        updated["cluster"]["clusterArn"].as_str(),
        Some(cluster_arn.as_str()),
        "case {case:?}: the answer must carry the cluster addressed, got {updated}"
    );
    let read_back = get_cluster(&router, case, &cluster_arn).await;
    assert_eq!(
        read_back["shardCount"].as_i64(),
        Some(3),
        "case {case:?}: the applied member must be what a later read reports, got {read_back}"
    );

    // CreateClusterSnapshot: the snapshot it minted is of the cluster it addressed.
    let case = "CreateClusterSnapshot snapshots the cluster it addressed";
    let (status, taken) = call(
        &router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": "one-reader-source"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateClusterSnapshot must answer 200, got {status} with {taken}"
    );
    let snapshot_arn = taken["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the snapshot must carry its ARN, got {taken}"))
        .to_string();
    let stored = get_snapshot(&router, case, &snapshot_arn).await;
    assert_eq!(
        stored["clusterArn"].as_str(),
        Some(cluster_arn.as_str()),
        "case {case:?}: the stored snapshot must name the cluster it was taken of, got {stored}"
    );

    // CopyClusterSnapshot: the copy inherits from the snapshot it addressed.
    let case = "CopyClusterSnapshot copies the snapshot it addressed";
    let (status, copied) = call(
        &router,
        "POST",
        &format!("/cluster-snapshot/{}/copy", label(&snapshot_arn)),
        Some(json!({"targetSnapshotName": "one-reader-copy"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CopyClusterSnapshot must answer 200, got {status} with {copied}"
    );
    let copy_arn = copied["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the copy must carry its ARN, got {copied}"))
        .to_string();
    let stored_copy = get_snapshot(&router, case, &copy_arn).await;
    assert_eq!(
        (
            stored_copy["snapshotName"].as_str(),
            stored_copy["clusterArn"].as_str(),
        ),
        (Some("one-reader-copy"), Some(cluster_arn.as_str())),
        "case {case:?}: the copy must carry its own name and the source's cluster, got \
         {stored_copy}"
    );

    // RestoreClusterFromSnapshot: the restored cluster is rebuilt from the snapshot it
    // addressed, so it carries the shard count that snapshot captured.
    let case = "RestoreClusterFromSnapshot rebuilds from the snapshot it addressed";
    let (status, restored) = call(
        &router,
        "POST",
        &format!("/cluster-snapshot/{}/restore", label(&snapshot_arn)),
        Some(json!({"clusterName": "onereaderrestored"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RestoreClusterFromSnapshot must answer 200, got {status} with {restored}"
    );
    let restored_arn = restored["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the restored cluster must carry its ARN, got {restored}")
        })
        .to_string();
    assert_ne!(
        restored_arn, cluster_arn,
        "case {case:?}: a restore mints a cluster of its own, got {restored}"
    );
    let stored_restore = get_cluster(&router, case, &restored_arn).await;
    assert_eq!(
        (
            stored_restore["clusterName"].as_str(),
            stored_restore["shardCount"].as_i64(),
        ),
        (Some("onereaderrestored"), Some(3)),
        "case {case:?}: the restored cluster must carry its own name and the snapshot's shard \
         count, got {stored_restore}"
    );
}
