// SPDX-License-Identifier: CC0-1.0

//! WHERE the Amazon S3 sources of a data-integration flow are read — the Region the following
//! of those sources addresses the object store in — driven over the wire (restJson1, signing
//! name `scn`) through the same `MultiServiceRouter` the emulator's front door uses.
//!
//! RULE under test: a data-integration flow is a resource INSIDE an instance, exactly as a
//! namespace or a dataset is, so everything about it is addressed in the Region its INSTANCE
//! lives in — including the Region its S3 sources are read in — whichever Region the create or
//! the update that wrote the flow was signed for. One instance's flows are therefore never
//! followed under two Regions, however many Regions its writes arrive from.
//!
//! The table spans what the rule generalises over: the Region the instance was created in
//! (the emulator's fallback Region and others), the Region the CREATE was signed for and the
//! Region the UPDATE was signed for, each the instance's own or a different one.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::service_state;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The bucket the flows of this suite name as their source.
const BUCKET: &str = "supply-following";

/// How long the ingestion case waits for the run it expects before it gives up.
///
/// Generous: the case looks again until the run is there, so this bounds only how long a
/// BROKEN emulator is waited for, and nothing here is asserted about how fast the host got
/// there.
const CONVERGE_WITHIN: Duration = Duration::from_secs(60);

/// How long one look waits before the next, so a case that is waiting is not spinning.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header whose credential scope names this service (`scn`) in
/// `region`, which is how the router picks the service that claims the request and how the
/// service reads the Region the call was addressed to. Signature verification is switched off
/// for the test router, so the signature itself is never read.
fn scn_credential(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/scn/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// The emulator under test: one engine, this service and the object store mounted on it the
/// way the assembled router mounts every service.
struct Emulator {
    router: MultiServiceRouter,
    /// The SAME engine the service was built from, so a case can read the store the following
    /// of a flow's sources answers from.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Pinned off, so the suite is independent of the process-wide switch.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// Send one request to this service, signed for `region`, and return its HTTP status and
    /// JSON body.
    async fn send(
        &self,
        method: &str,
        region: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{region}.amazonaws.com{path}"))
            .header("host", format!("scn.{region}.amazonaws.com"))
            .header("authorization", scn_credential(region))
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// An instance of this account created by a call signed for `region`, so an instance that
    /// LIVES in `region`, returning its `instanceId`.
    async fn given_instance(&self, case: &str, region: &str) -> String {
        let (status, body) = self
            .send("POST", region, "/api/instance", Some(json!({})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// `CreateDataIntegrationFlow`, signed for `region`, for a flow reading the S3 source
    /// `prefix` of the staging bucket.
    async fn given_flow(&self, case: &str, region: &str, instance_id: &str, name: &str, prefix: &str) {
        let (status, body) = self
            .send(
                "PUT",
                region,
                &flow_path(instance_id, name),
                Some(flow_request(prefix)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `UpdateDataIntegrationFlow`, signed for `region`, pointing the flow at the S3 source
    /// `prefix` instead.
    async fn point_flow_at(
        &self,
        case: &str,
        region: &str,
        instance_id: &str,
        name: &str,
        prefix: &str,
    ) {
        let (status, body) = self
            .send(
                "PATCH",
                region,
                &flow_path(instance_id, name),
                Some(json!({ "sources": [s3_source(prefix)] })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// What one round of the following of this flow reads, as the store answers it: the Region
    /// its S3 sources are read IN, and the `(bucket, prefix)` of each source it reads.
    ///
    /// Read through the accessor the following itself reads on every round, because WHERE a
    /// source is read is not a member of any response: it is the configuration of the hop into
    /// the object store.
    fn following(&self, case: &str, instance_id: &str, name: &str) -> (String, Vec<(String, String)>) {
        let state = service_state(&*self.engine).expect("the supplychain store");
        let following = state.lock().flow_s3_following(instance_id, name);
        let (region, sources) = following.unwrap_or_else(|| {
            panic!("case {case:?}: the store follows the S3 sources of the flow {name:?}")
        });
        let sources = sources
            .iter()
            .map(|source| (source.bucket_name.clone(), source.prefix.clone()))
            .collect();
        (region, sources)
    }

    /// An Amazon S3 client for `region` over this emulator's own in-process callback — the seam
    /// the following lists a flow's source through.
    fn s3(&self, region: &str) -> aws_sdk_s3::Client {
        let callback = smithy_server_runtime::EmbeddedEmulator::from_router(self.router.clone());
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(region.to_string()))
            .endpoint_url(format!("https://s3.{region}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(aws_sdk_s3::config::StalledStreamProtectionConfig::disabled())
            .build();
        aws_sdk_s3::Client::from_conf(config)
    }

    /// The staging bucket, created in `region` through Amazon S3's own `CreateBucket`.
    async fn given_bucket(&self, region: &str) {
        let created = self.s3(region).create_bucket().bucket(BUCKET).send().await;
        assert!(
            created.is_ok(),
            "setup: Amazon S3 must create the staging bucket, got {created:?}"
        );
    }

    /// One object at `key`, put through Amazon S3's own `PutObject` — the put the model names
    /// as the trigger for ingestion.
    async fn given_object(&self, region: &str, key: &str) {
        let put = self
            .s3(region)
            .put_object()
            .bucket(BUCKET)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from_static(b"id\n1\n"))
            .send()
            .await;
        assert!(
            put.is_ok(),
            "setup: Amazon S3 must hold the object {key}, got {put:?}"
        );
    }

    /// The objects the runs `ListDataIntegrationFlowExecutions` reports for one flow were begun
    /// over, as a set.
    async fn ingested_keys(&self, case: &str, region: &str, instance_id: &str, name: &str) -> BTreeSet<String> {
        let (status, body) = self
            .send(
                "GET",
                region,
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-flows/\
                     {name}/executions"
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDataIntegrationFlowExecutions expected 200, got {status} with \
             {body}"
        );
        body["flowExecutions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing carried no flowExecutions: {body}"))
            .iter()
            .filter_map(|run| run["sourceInfo"]["s3Source"]["key"].as_str())
            .map(str::to_string)
            .collect()
    }
}

/// The path both flow writes address one flow at.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// One S3 source configuration reading `prefix` of the staging bucket.
fn s3_source(prefix: &str) -> Value {
    json!({
        "sourceType": "S3",
        "sourceName": "landing",
        "s3Source": { "bucketName": BUCKET, "prefix": prefix },
    })
}

/// A create request for a flow reading `prefix` and writing to the exports prefix.
fn flow_request(prefix: &str) -> Value {
    json!({
        "sources": [s3_source(prefix)],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": BUCKET, "prefix": "exports" },
        },
    })
}

/// One row of the table: an instance living in one Region, whose flow is created by a call
/// signed for one Region and updated by a call signed for another.
struct Row {
    case: &'static str,
    /// The Region the `CreateInstance` call is addressed to, so the Region the instance lives
    /// in.
    instance_region: &'static str,
    /// The Region the `CreateDataIntegrationFlow` call is signed for.
    create_region: &'static str,
    /// The Region the `UpdateDataIntegrationFlow` call is signed for.
    update_region: &'static str,
}

/// RULE: the Region a flow's Amazon S3 sources are read in is the Region of the flow's
/// INSTANCE, whichever Region the write that defined those sources was signed for — so neither
/// a create nor an update addressed from another Region moves it.
#[tokio::test]
async fn a_flows_s3_sources_are_read_in_the_region_of_its_instance() {
    // The rows differ along the three Regions the rule generalises over: where the instance
    // lives, where the create was signed, and where the update was signed — each the
    // instance's own or another, including instances outside the emulator's fallback Region.
    let rows: &[Row] = &[
        Row {
            case: "every write signed for the instance's own Region",
            instance_region: "us-east-1",
            create_region: "us-east-1",
            update_region: "us-east-1",
        },
        Row {
            case: "the create signed for another Region",
            instance_region: "us-east-1",
            create_region: "eu-west-2",
            update_region: "us-east-1",
        },
        Row {
            case: "the update signed for another Region",
            instance_region: "eu-west-2",
            create_region: "eu-west-2",
            update_region: "us-east-1",
        },
        Row {
            case: "an instance outside the fallback Region, both writes from elsewhere",
            instance_region: "ap-southeast-2",
            create_region: "eu-central-1",
            update_region: "us-east-1",
        },
        Row {
            case: "both writes signed for one other Region",
            instance_region: "eu-central-1",
            create_region: "sa-east-1",
            update_region: "sa-east-1",
        },
    ];

    let emulator = Emulator::new();
    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            instance_region,
            create_region,
            update_region,
        } = *row;
        let instance_id = emulator.given_instance(case, instance_region).await;
        let name = format!("followed-{index}");

        emulator
            .given_flow(case, create_region, &instance_id, &name, "orders")
            .await;
        let (region, sources) = emulator.following(case, &instance_id, &name);
        assert_eq!(
            region, instance_region,
            "case {case:?}: after a create signed for {create_region:?}, expected the \
             instance's Region {instance_region:?}, got {region:?}"
        );
        assert_eq!(
            sources,
            vec![(BUCKET.to_string(), "orders".to_string())],
            "case {case:?}: the following reads the sources the flow was created with, got \
             {sources:?}"
        );

        // The update re-points the flow at another prefix of the same bucket: the sources the
        // following reads move with the definition, and the Region it reads them in does not
        // move with the call.
        emulator
            .point_flow_at(case, update_region, &instance_id, &name, "inbound")
            .await;
        let (region, sources) = emulator.following(case, &instance_id, &name);
        assert_eq!(
            region, instance_region,
            "case {case:?}: after an update signed for {update_region:?}, expected the \
             instance's Region {instance_region:?}, got {region:?}"
        );
        assert_eq!(
            sources,
            vec![(BUCKET.to_string(), "inbound".to_string())],
            "case {case:?}: the following reads the sources the update left, got {sources:?}"
        );
    }
}

/// RULE, end to end: a flow written from another Region than its instance's is still followed
/// at its sources — the write's Region changes where nothing — so an object put under its
/// prefix in the instance's Region begins its run.
#[tokio::test]
async fn a_flow_written_from_another_region_ingests_the_objects_of_its_instances_region() {
    let case = "a flow created and updated from Regions other than its instance's";
    let instance_region = "us-east-1";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance(case, instance_region).await;
    emulator.given_bucket(instance_region).await;
    emulator.given_object(instance_region, "cross/one.csv").await;

    emulator
        .given_flow(case, "eu-west-2", &instance_id, "cross-region", "cross")
        .await;

    let expected: BTreeSet<String> = BTreeSet::from(["cross/one.csv".to_string()]);
    let deadline = Instant::now() + CONVERGE_WITHIN;
    let mut seen = BTreeSet::new();
    while Instant::now() < deadline {
        seen = emulator
            .ingested_keys(case, instance_region, &instance_id, "cross-region")
            .await;
        if seen == expected {
            break;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    assert_eq!(
        seen, expected,
        "case {case:?}: expected the flow to have ingested {expected:?}, got {seen:?}"
    );

    // And an update signed for a third Region leaves the following exactly where it was: the
    // objects under the prefix it now names are ingested too.
    emulator
        .given_object(instance_region, "moved/two.csv")
        .await;
    emulator
        .point_flow_at(case, "ap-southeast-2", &instance_id, "cross-region", "moved")
        .await;
    let expected: BTreeSet<String> =
        BTreeSet::from(["cross/one.csv".to_string(), "moved/two.csv".to_string()]);
    let deadline = Instant::now() + CONVERGE_WITHIN;
    while Instant::now() < deadline {
        seen = emulator
            .ingested_keys(case, instance_region, &instance_id, "cross-region")
            .await;
        if seen == expected {
            break;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    assert_eq!(
        seen, expected,
        "case {case:?}: expected the flow to have ingested {expected:?}, got {seen:?}"
    );
}
