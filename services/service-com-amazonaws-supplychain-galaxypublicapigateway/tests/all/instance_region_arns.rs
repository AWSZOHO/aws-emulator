// SPDX-License-Identifier: CC0-1.0

//! Which Region the ARN of a resource INSIDE an AWS Supply Chain instance names, driven over
//! the wire (restJson1, signing name `scn`) through the same `MultiServiceRouter` the
//! emulator's front door uses — so every assertion here is about what a real client observes.
//!
//! THE RULE UNDER TEST: an instance lives in the Region its `CreateInstance` call addressed,
//! and every resource inside it is addressed in THAT Region — so the Region field of the ARN
//! of a namespace, of a dataset and of a namespace the instance came with is the instance's
//! own, whichever Region the call that added or read the resource was signed for. One
//! instance therefore never reports its resources under two different Regions.
//!
//! The table spans what the rule generalises over: the Region the instance was created in
//! (including one that is not the emulator's fallback) and the Region the later calls are
//! signed for (the instance's own, and a different one), across the kinds of resource an
//! instance holds an ARN for — a created namespace, a namespace the instance came with, and a
//! dataset.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::PREDEFINED_NAMESPACES;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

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

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Keep the test independent of how this process was launched: no authenticator, so a
        // request routes on its credential scope alone.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request, signed for `region`, and return its HTTP status and JSON body.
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

    /// A live instance of this account, created by a call signed for `region`.
    async fn given_instance(&self, case: &str, region: &str) -> String {
        let (status, body) = self
            .send(
                "POST",
                region,
                "/api/instance",
                Some(json!({ "instanceName": "region-host" })),
            )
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
}

/// The `arn` member of the `member` of a success body, with its status checked first.
fn arn_of(case: &str, what: &str, status: u16, body: &Value, member: &str) -> String {
    assert_eq!(
        status, 200,
        "case {case:?}: {what} expected 200, got {status} with {body}"
    );
    body.get(member)
        .and_then(|resource| resource.get("arn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: {what} carried no `{member}.arn`: {body}"))
        .to_string()
}

/// The Region an `AscResourceArn` names: the fourth colon-separated field of
/// `arn:aws:scn:<region>:<account>:instance/…`.
fn region_of(case: &str, arn: &str) -> String {
    arn.split(':')
        .nth(3)
        .unwrap_or_else(|| panic!("case {case:?}: {arn} carries no region field"))
        .to_string()
}

/// One row of the table: an instance created in one Region, with every later call signed for
/// another (or for the same one).
struct Row {
    case: &'static str,
    /// The Region the `CreateInstance` call is addressed to, so the Region the instance lives
    /// in.
    instance_region: &'static str,
    /// The Region every LATER call of the row is addressed to.
    caller_region: &'static str,
}

/// The table: the Region the instance was created in, and the Region the calls that add and
/// read its resources are signed for. `us-east-1` is the Region a request with no scope to
/// read falls back to (`state::DEFAULT_REGION`), so rows cover it as the instance's Region, as
/// the caller's, and as neither.
const ROWS: [Row; 4] = [
    Row {
        case: "one Region throughout",
        instance_region: "us-east-1",
        caller_region: "us-east-1",
    },
    Row {
        case: "the resources of a us-east-1 instance added from eu-west-1",
        instance_region: "us-east-1",
        caller_region: "eu-west-1",
    },
    Row {
        case: "the resources of an ap-southeast-2 instance added from us-east-1",
        instance_region: "ap-southeast-2",
        caller_region: "us-east-1",
    },
    Row {
        case: "two Regions, neither of them the fallback",
        instance_region: "eu-central-1",
        caller_region: "sa-east-1",
    },
];

/// RULE: every ARN of a resource inside one instance carries the Region that INSTANCE was
/// created in — a namespace a caller created, a namespace the instance came with, and a
/// dataset alike — whichever Region the call that created or read it was signed for. So the
/// ARNs of one instance all name one Region, and it is the instance's.
#[tokio::test]
async fn every_resource_of_an_instance_is_addressed_in_the_instance_region() {
    for Row {
        case,
        instance_region,
        caller_region,
    } in ROWS
    {
        let emulator = Emulator::new();
        let instance = emulator.given_instance(case, instance_region).await;

        // Each ARN of this instance, as the resource's own create reported it and as a later
        // read reports it, with what the resource was.
        let mut reported: Vec<(String, String)> = Vec::new();

        // A namespace a caller creates, from `caller_region`.
        let (status, body) = emulator
            .send(
                "PUT",
                caller_region,
                &format!("/api/datalake/instance/{instance}/namespaces/orders"),
                Some(json!({ "description": "orders of this instance" })),
            )
            .await;
        reported.push((
            "the create of namespace orders".to_string(),
            arn_of(case, "CreateDataLakeNamespace", status, &body, "namespace"),
        ));

        // A dataset inside it, from `caller_region` too.
        let (status, body) = emulator
            .send(
                "PUT",
                caller_region,
                &format!("/api/datalake/instance/{instance}/namespaces/orders/datasets/lines"),
                Some(json!({
                    "schema": {
                        "name": "MinimalSchema",
                        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
                    },
                })),
            )
            .await;
        reported.push((
            "the create of dataset lines".to_string(),
            arn_of(case, "CreateDataLakeDataset", status, &body, "dataset"),
        ));

        // The same two resources read back, and the namespaces the instance came with, each
        // read from the instance's own Region and from the caller's.
        for read_region in [instance_region, caller_region] {
            let (status, body) = emulator
                .send(
                    "GET",
                    read_region,
                    &format!("/api/datalake/instance/{instance}/namespaces/orders"),
                    None,
                )
                .await;
            reported.push((
                format!("namespace orders read from {read_region}"),
                arn_of(case, "GetDataLakeNamespace", status, &body, "namespace"),
            ));

            let (status, body) = emulator
                .send(
                    "GET",
                    read_region,
                    &format!("/api/datalake/instance/{instance}/namespaces/orders/datasets/lines"),
                    None,
                )
                .await;
            reported.push((
                format!("dataset lines read from {read_region}"),
                arn_of(case, "GetDataLakeDataset", status, &body, "dataset"),
            ));

            // The namespaces the instance COMES WITH are resources of the same instance, so
            // they are addressed in the same Region.
            for predefined in PREDEFINED_NAMESPACES {
                let (status, body) = emulator
                    .send(
                        "GET",
                        read_region,
                        &format!("/api/datalake/instance/{instance}/namespaces/{predefined}"),
                        None,
                    )
                    .await;
                reported.push((
                    format!("namespace {predefined} read from {read_region}"),
                    arn_of(case, "GetDataLakeNamespace", status, &body, "namespace"),
                ));
            }
        }

        for (what, arn) in &reported {
            let actual = region_of(case, arn);
            assert_eq!(
                actual, instance_region,
                "case {case:?}: {what} expected the instance's Region {instance_region:?}, got \
                 {actual:?} (in {arn})"
            );
        }

        // The invariant the rule states of the instance as a whole: one instance, one Region
        // across every ARN it reports.
        let regions: BTreeSet<String> = reported
            .iter()
            .map(|(_, arn)| region_of(case, arn))
            .collect();
        assert_eq!(
            regions,
            BTreeSet::from([instance_region.to_string()]),
            "case {case:?}: expected every ARN of the instance to name only \
             {instance_region:?}, got {regions:?} from {reported:?}"
        );
    }
}

/// RULE, the other half of the same one: the Region is a property of the INSTANCE, so two
/// instances created in two Regions report their own resources under their own Region even
/// when every later call is signed for a third.
#[tokio::test]
async fn two_instances_keep_their_own_regions_apart() {
    let emulator = Emulator::new();
    // The Region every call below the creates is signed for — neither instance's, so nothing
    // can pass by echoing it.
    let caller_region = "us-west-2";
    let rows = [
        ("an instance of eu-west-1", "eu-west-1"),
        ("an instance of ap-northeast-1", "ap-northeast-1"),
    ];

    for (case, instance_region) in rows {
        let instance = emulator.given_instance(case, instance_region).await;
        let (status, body) = emulator
            .send(
                "PUT",
                caller_region,
                &format!("/api/datalake/instance/{instance}/namespaces/shipments"),
                Some(json!({})),
            )
            .await;
        let created = arn_of(case, "CreateDataLakeNamespace", status, &body, "namespace");
        let expected = engine::emulator_arn(
            "scn",
            instance_region,
            &format!("instance/{instance}/namespaces/shipments"),
        );
        assert_eq!(
            created, expected,
            "case {case:?}: expected the namespace ARN {expected}, got {created}"
        );

        let (status, body) = emulator
            .send(
                "GET",
                caller_region,
                &format!("/api/datalake/instance/{instance}/namespaces/shipments"),
                None,
            )
            .await;
        let read = arn_of(case, "GetDataLakeNamespace", status, &body, "namespace");
        assert_eq!(
            read, created,
            "case {case:?}: expected the read to report the ARN the create persisted \
             ({created}), got {read}"
        );
    }
}
