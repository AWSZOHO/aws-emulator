// SPDX-License-Identifier: CC0-1.0

//! The API Gateway v2 APIs and stages a running configuration recorder discovers, and the
//! verdict the managed detailed-metrics check places each stage at.
//!
//! Two rules are pinned here:
//!
//! 1. while a configuration recorder is recording and its recording group covers a resource
//!    type Config records, every resource of that type the account holds in the owning
//!    service is discovered and recorded as a configuration item read from that service's
//!    own API — so an HTTP API and each of its stages is listed exactly once by
//!    `ListDiscoveredResources` and has a readable configuration history whose document is
//!    the resource as API Gateway reports it, `defaultRouteSettings` included. The rule is
//!    one rule over every observable type; this suite drives it over
//!    `AWS::ApiGatewayV2::Api` and `AWS::ApiGatewayV2::Stage`, which no `PutResourceConfig`
//!    call ever mentions;
//! 2. the managed rule `API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED` places a
//!    recorded stage at `COMPLIANT` exactly while its default route settings have detailed
//!    metrics enabled — reported in the per-rule and the per-resource compliance views
//!    alike.
//!
//! Config and API Gateway's version 2 control plane are mounted on ONE engine: the recorder
//! reads the APIs and stages it records from API Gateway's own API, so without it mounted
//! there is nothing to discover. Config is driven over the wire the way a client drives it,
//! and API Gateway through the AWS SDK over the same in-process callback a handler uses.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every request below is signed for, and the Region the APIs are created in: a
/// configuration recorder records the resources of its own Region.
const REGION: &str = "us-west-2";

/// The account every emulated resource belongs to.
const ACCOUNT_ID: &str = "000000000000";

/// The resource types Config records an API Gateway v2 API and one of its stages under — the
/// `AWS::ApiGatewayV2::Api` and `AWS::ApiGatewayV2::Stage` entries of
/// `com.amazonaws.configservice#ResourceType`, from `smithy_query(query="shape",
/// shape="ResourceType")`.
const API_RESOURCE_TYPE: &str = "AWS::ApiGatewayV2::Api";
/// See [`API_RESOURCE_TYPE`].
const STAGE_RESOURCE_TYPE: &str = "AWS::ApiGatewayV2::Stage";

/// The recording strategy a group that ENUMERATES the types it records uses
/// (`RecordingStrategy$useOnly`, from `smithy_query(query="shape",
/// shape="RecordingStrategyType")`).
const INCLUSION_BY_RESOURCE_TYPES: &str = "INCLUSION_BY_RESOURCE_TYPES";

/// The recorder every test writes.
const RECORDER_NAME: &str = "the-recorder";

/// The managed rule under test, the `SourceIdentifier` Config knows it by.
const DETAILED_METRICS_CHECK: &str = "API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED";

/// `ComplianceType` values (`smithy_query(query="shape", shape="ComplianceType")`).
const COMPLIANT: &str = "COMPLIANT";
/// See [`COMPLIANT`].
const NON_COMPLIANT: &str = "NON_COMPLIANT";

/// How long a poll waits for the observation the clock owes. A pass falls due a fraction of
/// a second after the call that makes it due, so this is many passes' worth of slack and not
/// a span the behaviour depends on: the deadline is here only so a condition that never
/// holds reports what the read did answer instead of hanging, and it is generous enough that
/// a host running the whole suite at once never reaches it.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Config and API Gateway v2 over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One Config call (`awsJson1_1`), answering the status and the parsed body.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/config/\
             aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One Config call required to answer 200.
    async fn config(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// An API Gateway v2 client over the in-process callback, addressed at [`REGION`] exactly
    /// as the recorder's own client is.
    fn apigatewayv2(&self) -> aws_sdk_apigatewayv2::Client {
        let config = aws_sdk_apigatewayv2::Config::builder()
            .behavior_version(aws_sdk_apigatewayv2::config::BehaviorVersion::latest())
            .region(aws_sdk_apigatewayv2::config::Region::new(
                REGION.to_string(),
            ))
            .endpoint_url(format!("https://apigateway.{REGION}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_apigatewayv2::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_apigatewayv2::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_apigatewayv2::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_apigatewayv2::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_apigatewayv2::Client::from_conf(config)
    }

    /// A recorder recording API Gateway v2 APIs and their stages and nothing else, with the
    /// delivery channel a recorder needs, started.
    async fn recording(&self) {
        self.config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": RECORDER_NAME,
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                    "recordingGroup": {
                        "allSupported": false,
                        "resourceTypes": [API_RESOURCE_TYPE, STAGE_RESOURCE_TYPE],
                        "recordingStrategy": { "useOnly": INCLUSION_BY_RESOURCE_TYPES },
                    },
                }
            }),
        )
        .await;
        self.config(
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": "config-delivery" } }),
        )
        .await;
        self.config(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": RECORDER_NAME }),
        )
        .await;
    }

    /// Create ONE HTTP API through API Gateway itself and answer the id it minted. Config is
    /// told nothing about it.
    async fn create_api(&self, name: &str) -> String {
        let created = self
            .apigatewayv2()
            .create_api()
            .name(name)
            .protocol_type(aws_sdk_apigatewayv2::types::ProtocolType::Http)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: API Gateway must create the API {name}, got {error:?}")
            });
        created
            .api_id
            .unwrap_or_else(|| panic!("setup: API Gateway must answer an id for {name}"))
    }

    /// Create ONE stage on `api_id` through API Gateway itself, with the detailed-metrics
    /// preference `detailed_metrics` names — `None` for a stage that configures no default
    /// route settings at all.
    async fn create_stage(&self, api_id: &str, stage_name: &str, detailed_metrics: Option<bool>) {
        let settings = detailed_metrics.map(|enabled| {
            aws_sdk_apigatewayv2::types::RouteSettings::builder()
                .detailed_metrics_enabled(enabled)
                .build()
        });
        self.apigatewayv2()
            .create_stage()
            .api_id(api_id)
            .stage_name(stage_name)
            .set_default_route_settings(settings)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: API Gateway must create the stage {stage_name}, got {error:?}")
            });
    }

    /// The stage `stage_name` of `api_id` as `GetStage` reports it, which is what the
    /// recorded configuration item has to agree with.
    async fn read_stage(
        &self,
        api_id: &str,
        stage_name: &str,
    ) -> aws_sdk_apigatewayv2::operation::get_stage::GetStageOutput {
        self.apigatewayv2()
            .get_stage()
            .api_id(api_id)
            .stage_name(stage_name)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: API Gateway must report the stage {stage_name}, got {error:?}")
            })
    }
}

/// One stage the recorder must discover: what the row exercises, the API it is deployed on,
/// its name, the detailed-metrics preference it was created with, the id Config has to
/// discover it under and the verdict the managed check has to place it at.
struct Deployed {
    case: &'static str,
    api_id: String,
    stage_name: &'static str,
    detailed_metrics: Option<bool>,
    resource_id: String,
    verdict: &'static str,
}

/// The ARN API Gateway addresses the stage `stage_name` of `api_id` at — the resource path
/// `GetStage` takes without its version prefix (`smithy_query(query="operation",
/// operation="GetStage")`: `/v2/apis/{ApiId}/stages/{StageName}`), in an ARN that names the
/// Region and no account. Spelled here rather than read out of the emulator, so the suite
/// states the identity it expects.
fn stage_arn(api_id: &str, stage_name: &str) -> String {
    format!("arn:aws:apigateway:{REGION}::/apis/{api_id}/stages/{stage_name}")
}

/// The stages this suite spans, created through API Gateway's own API and nowhere else.
///
/// The rows differ along the detailed-metrics preference the stage was created with — on,
/// off, and not configured at all — and along the API the stage is deployed on: the last row
/// repeats a stage NAME under a second API, which is two resources rather than one, because
/// a stage name is unique only within its own API.
async fn one_of_each(emulator: &Emulator) -> Vec<Deployed> {
    let first = emulator.create_api("metered-api").await;
    let second = emulator.create_api("another-api").await;
    let rows: [(&'static str, &str, &'static str, Option<bool>, &'static str); 4] = [
        (
            "a stage created with detailed metrics on",
            &first,
            "metered",
            Some(true),
            COMPLIANT,
        ),
        (
            "a stage created with detailed metrics off",
            &first,
            "unmetered",
            Some(false),
            NON_COMPLIANT,
        ),
        (
            "a stage that configured no default route settings",
            &first,
            "plain",
            None,
            NON_COMPLIANT,
        ),
        (
            "the same stage name under a second API",
            &second,
            "metered",
            Some(true),
            COMPLIANT,
        ),
    ];

    let mut deployed = Vec::new();
    for (case, api_id, stage_name, detailed_metrics, verdict) in rows {
        emulator
            .create_stage(api_id, stage_name, detailed_metrics)
            .await;
        deployed.push(Deployed {
            case,
            api_id: api_id.to_string(),
            stage_name,
            detailed_metrics,
            resource_id: stage_arn(api_id, stage_name),
            verdict,
        });
    }
    deployed
}

/// The resource ids `ListDiscoveredResources` reports under `resource_type`, as a sorted
/// list — one entry per row it answered, so a resource listed twice shows up twice.
async fn discovered(emulator: &Emulator, resource_type: &str) -> Vec<String> {
    let body = emulator
        .config(
            "ListDiscoveredResources",
            &json!({ "resourceType": resource_type }),
        )
        .await;
    let mut ids: Vec<String> = body["resourceIdentifiers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|identifier| {
            identifier["resourceId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    ids.sort();
    ids
}

/// Poll `ListDiscoveredResources` for `resource_type` until it reports exactly `expected`,
/// and answer what it reported.
///
/// What is being waited for is the observation the recorder owes, never a value: the
/// assertion that fails at the deadline names what the read did report.
async fn await_discovered(
    emulator: &Emulator,
    resource_type: &str,
    expected: &[String],
) -> Vec<String> {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let reported = discovered(emulator, resource_type).await;
        if reported == expected {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "expected {resource_type} to be discovered as {expected:?}, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The configuration items `GetResourceConfigHistory` reports for `resource_id`.
async fn history(emulator: &Emulator, resource_type: &str, resource_id: &str) -> Vec<Value> {
    let body = emulator
        .config(
            "GetResourceConfigHistory",
            &json!({ "resourceType": resource_type, "resourceId": resource_id }),
        )
        .await;
    body["configurationItems"]
        .as_array()
        .unwrap_or_else(|| panic!("expected configurationItems, got {body}"))
        .clone()
}

/// The `configuration` document of the latest configuration item recorded for `resource_id`,
/// parsed.
async fn recorded_configuration(
    emulator: &Emulator,
    case: &str,
    resource_type: &str,
    resource_id: &str,
) -> Value {
    let items = history(emulator, resource_type, resource_id).await;
    let latest = items
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected an item, got {items:?}"));
    latest["configuration"]
        .as_str()
        .map(|document| {
            serde_json::from_str(document).unwrap_or_else(|error| {
                panic!("case {case:?}: the configuration is JSON, got {error} in {latest}")
            })
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected a configuration, got {latest}"))
}

#[tokio::test]
async fn every_apigatewayv2_stage_is_recorded_as_api_gateway_reports_it() {
    let emulator = Emulator::new();
    emulator.recording().await;
    let deployed = one_of_each(&emulator).await;

    // Every stage the account holds is listed exactly once, under the id Config discovers it
    // by.
    let mut expected: Vec<String> = deployed
        .iter()
        .map(|deployed| deployed.resource_id.clone())
        .collect();
    expected.sort();
    await_discovered(&emulator, STAGE_RESOURCE_TYPE, &expected).await;

    // So is every API they are deployed on, under the id API Gateway minted for it.
    let mut apis: Vec<String> = deployed
        .iter()
        .map(|deployed| deployed.api_id.clone())
        .collect();
    apis.sort();
    apis.dedup();
    await_discovered(&emulator, API_RESOURCE_TYPE, &apis).await;

    for deployed in &deployed {
        let case = deployed.case;
        let items = history(&emulator, STAGE_RESOURCE_TYPE, &deployed.resource_id).await;

        // Every item is about THAT stage: the type Config records a stage under, the id it
        // discovered it under, and the ARN API Gateway addresses it at.
        for item in &items {
            assert_eq!(
                (
                    item["resourceType"].as_str(),
                    item["resourceId"].as_str(),
                    item["resourceName"].as_str(),
                    item["arn"].as_str(),
                ),
                (
                    Some(STAGE_RESOURCE_TYPE),
                    Some(deployed.resource_id.as_str()),
                    Some(deployed.stage_name),
                    Some(deployed.resource_id.as_str()),
                ),
                "case {case:?}: every configuration item names the stage it records, got {item}"
            );
        }

        // The item's configuration is the stage as API Gateway reports it, read back through
        // API Gateway's own `GetStage` rather than written by this test.
        let reported = emulator
            .read_stage(&deployed.api_id, deployed.stage_name)
            .await;
        let reported_detailed_metrics = reported
            .default_route_settings
            .as_ref()
            .and_then(|settings| settings.detailed_metrics_enabled);
        let configuration = recorded_configuration(
            &emulator,
            case,
            STAGE_RESOURCE_TYPE,
            &deployed.resource_id,
        )
        .await;
        assert_eq!(
            (
                configuration["apiId"].as_str(),
                configuration["stageName"].as_str(),
                configuration["defaultRouteSettings"]["detailedMetricsEnabled"].as_bool(),
            ),
            (
                Some(deployed.api_id.as_str()),
                Some(deployed.stage_name),
                reported_detailed_metrics,
            ),
            "case {case:?}: the recorded document is the stage API Gateway reports (created \
             with {:?}), got {configuration}",
            deployed.detailed_metrics
        );
    }
}

/// Every verdict the rule `rule` holds, as the PER-RULE view reports it: the resource id each
/// result is about, paired with the `ComplianceType` it places that resource at.
async fn verdicts_by_rule(emulator: &Emulator, rule: &str) -> Vec<(String, String)> {
    let body = emulator
        .config(
            "GetComplianceDetailsByConfigRule",
            &json!({ "ConfigRuleName": rule }),
        )
        .await;
    body["EvaluationResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| {
            let qualifier = &result["EvaluationResultIdentifier"]["EvaluationResultQualifier"];
            (
                qualifier["ResourceId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                result["ComplianceType"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Every verdict the PER-RESOURCE view reports for the stage `resource_id`.
async fn verdicts_by_resource(emulator: &Emulator, resource_id: &str) -> Vec<String> {
    let body = emulator
        .config(
            "GetComplianceDetailsByResource",
            &json!({ "ResourceType": STAGE_RESOURCE_TYPE, "ResourceId": resource_id }),
        )
        .await;
    body["EvaluationResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| {
            result["ComplianceType"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn the_detailed_metrics_check_grades_each_recorded_stage_by_its_default_route_setting() {
    let emulator = Emulator::new();
    emulator.recording().await;
    let deployed = one_of_each(&emulator).await;

    // The rule, scoped to the type it judges, created the way a client creates one: writing
    // it is what makes Config evaluate the account's resources against it.
    emulator
        .config(
            "PutConfigRule",
            &json!({
                "ConfigRule": {
                    "ConfigRuleName": "detailed-metrics",
                    "Source": { "Owner": "AWS", "SourceIdentifier": DETAILED_METRICS_CHECK },
                    "Scope": { "ComplianceResourceTypes": [STAGE_RESOURCE_TYPE] },
                }
            }),
        )
        .await;

    // What the rule must hold once the pass it was written for has run: one verdict per
    // stage, each placed by the default route setting that stage was created with.
    let mut expected: Vec<(String, String)> = deployed
        .iter()
        .map(|deployed| (deployed.resource_id.clone(), deployed.verdict.to_string()))
        .collect();
    expected.sort();

    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    let reported = loop {
        let mut reported = verdicts_by_rule(&emulator, "detailed-metrics").await;
        reported.sort();
        if reported == expected {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "expected the rule to place every recorded stage at {expected:?}, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        reported, expected,
        "expected the per-rule view to report {expected:?}, got {reported:?}"
    );

    // The PER-RESOURCE view reports the same verdict for the same stage: one evaluation,
    // read through two surfaces.
    for deployed in &deployed {
        let case = deployed.case;
        let reported = verdicts_by_resource(&emulator, &deployed.resource_id).await;
        assert_eq!(
            reported,
            vec![deployed.verdict.to_string()],
            "case {case:?}: expected the per-resource view to report {}, got {reported:?}",
            deployed.verdict
        );
    }
}
