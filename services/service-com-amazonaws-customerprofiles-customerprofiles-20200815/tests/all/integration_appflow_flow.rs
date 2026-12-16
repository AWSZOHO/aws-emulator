// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Amazon AppFlow flow a `PutIntegration` carrying a
//! `FlowDefinition` has created, and for the integration record that put persists.
//!
//! The rule under test: a service that creates a resource of ANOTHER service on the
//! caller's behalf creates it in that service's own store, so the owning service's reads
//! serve it. `PutIntegration`'s `FlowDefinition` is "[t]he configurations that control how
//! Customer Profiles retrieves data from the source, Amazon AppFlow. Customer Profiles
//! uses this information to create an AppFlow flow on behalf of customers", so after a
//! successful put the named flow is a flow of the account: `appflow:DescribeFlow` answers
//! 200 with the definition the put carried — the source it named, the Customer Profiles
//! destination naming this domain and object type, its tasks and trigger, its key, its
//! schema version and an active status — and `appflow:ListFlows` lists it. The integration
//! is then addressed by the ARN AppFlow minted for that flow, which is the `Uri` the put
//! answers with and the handle `GetIntegration` reads it back by. A put the service cannot
//! serve creates no flow at all.
//!
//! Both services are mounted on ONE shared engine and driven through the real router, so
//! what is asserted is the wire behaviour a client sees from each of them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::EmulatedService as AppFlow;
use service_com_amazonaws_customerprofiles_customerprofiles_20200815::EmulatedService as Profiles;

use crate::domain_profile_lifecycle::{error_code, error_message};

/// The Region every request below is signed for, and therefore the Region the domains
/// these cases create live in and the minted ARNs name.
const REGION: &str = "us-east-1";

/// The key the flows in these cases are encrypted with: a `KmsArn` satisfying the member's
/// `^arn:aws:kms:.*:[0-9]+:` pattern.
pub(crate) const KMS_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/9f7c1d26-5a3b-4f10-8c62-0d4e5f6a7b81";

/// Customer Profiles and Amazon AppFlow on one shared engine, behind the router the
/// emulator binary mounts. Shared with the sibling suites that need BOTH services, so the
/// two-service plumbing is spelled exactly once.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(Profiles::new(Arc::clone(&engine)));
        router.register_service(AppFlow::new(Arc::clone(&engine)));
        Self { router }
    }

    /// One request to the service whose signing name `signing_name` is — the field the
    /// router picks the claiming service from — answering its status and parsed body.
    pub(crate) async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=unverified"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.body();
        let value = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(body).unwrap_or(Value::Null)
        };
        (status, value)
    }

    /// `CreateDomain`: `POST /domains/{DomainName}`.
    pub(crate) async fn create_domain(&self, domain: &str) {
        let (status, body) = self
            .call(
                "profile",
                "POST",
                &format!("/domains/{domain}"),
                Some(json!({ "DefaultExpirationDays": 90 })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {domain:?}: expected CreateDomain 200, got {status} {body:?}"
        );
    }

    /// `PutIntegration`: `PUT /domains/{DomainName}/integrations`.
    pub(crate) async fn put_integration(&self, domain: &str, body: Value) -> (u16, Value) {
        self.call(
            "profile",
            "PUT",
            &format!("/domains/{domain}/integrations"),
            Some(body),
        )
        .await
    }

    /// `GetIntegration`: `POST /domains/{DomainName}/integrations`.
    async fn get_integration(&self, domain: &str, uri: &str) -> (u16, Value) {
        self.call(
            "profile",
            "POST",
            &format!("/domains/{domain}/integrations"),
            Some(json!({ "Uri": uri })),
        )
        .await
    }

    /// `DeleteIntegration`: `POST /domains/{DomainName}/integrations/delete`.
    pub(crate) async fn delete_integration(&self, domain: &str, uri: &str) -> (u16, Value) {
        self.call(
            "profile",
            "POST",
            &format!("/domains/{domain}/integrations/delete"),
            Some(json!({ "Uri": uri })),
        )
        .await
    }

    /// `appflow:DescribeFlow`: `POST /describe-flow`.
    async fn describe_flow(&self, flow_name: &str) -> (u16, Value) {
        self.call(
            "appflow",
            "POST",
            "/describe-flow",
            Some(json!({ "flowName": flow_name })),
        )
        .await
    }

    /// The `flowName`s `appflow:ListFlows` reports, in the order it reported them.
    async fn listed_flows(&self) -> Vec<String> {
        let (status, body) = self
            .call("appflow", "POST", "/list-flows", Some(json!({})))
            .await;
        assert_eq!(status, 200, "expected ListFlows 200, got {status} {body:?}");
        body.get("flows")
            .and_then(Value::as_array)
            .map(|flows| {
                flows
                    .iter()
                    .map(|flow| {
                        flow.get("flowName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The ARN Amazon AppFlow mints for a flow of this account: the namespace, the Region the
/// request was signed for, and the flow's name as the resource.
fn flow_arn(flow_name: &str) -> String {
    engine::emulator_arn("appflow", REGION, &format!("flow/{flow_name}"))
}

/// The `destinationFlowConfigList` every flow an integration has created carries: one
/// entry writing into the integration's own domain and object type.
fn expected_destination(domain: &str, object_type: &str) -> Value {
    json!([{
        "connectorType": "CustomerProfiles",
        "destinationConnectorProperties": {
            "CustomerProfiles": { "domainName": domain, "objectTypeName": object_type }
        }
    }])
}

/// One row of the table below: a `FlowDefinition` a put carries, and the definition the
/// flow is then described with.
struct Row {
    case: &'static str,
    flow_name: &'static str,
    object_type: &'static str,
    description: Option<&'static str>,
    /// `SourceFlowConfig` as `PutIntegration` declares it.
    source: Value,
    /// `sourceFlowConfig` as `DescribeFlow` declares it.
    expected_source: Value,
    /// `Tasks` as `PutIntegration` declares them.
    tasks: Value,
    /// `tasks` as `DescribeFlow` declares them.
    expected_tasks: Value,
    /// `TriggerConfig` as `PutIntegration` declares it.
    trigger: Value,
    /// `triggerConfig` as `DescribeFlow` declares it.
    expected_trigger: Value,
}

/// RULE: a put carrying a `FlowDefinition` creates that flow in Amazon AppFlow, so that
/// service describes it with the definition the put carried, the destination that feeds
/// this integration, and the identity that asked for it — and the integration is addressed
/// by the ARN AppFlow minted.
#[tokio::test]
async fn a_flow_definition_creates_the_flow_appflow_describes() {
    let emulator = Emulator::new();
    emulator.create_domain("ingestdom").await;

    // The rows differ along what the rule generalises over: the source connector and the
    // properties it is configured with, the shape and number of the tasks, the trigger
    // that runs the flow, and whether the definition carries a description.
    let rows = vec![
        Row {
            case: "an on-demand Amazon S3 source with a prefix and one mapping",
            flow_name: "sim-s3-ondemand",
            object_type: "sim_orders",
            description: Some("Orders dropped in Amazon S3"),
            source: json!({
                "ConnectorType": "S3",
                "SourceConnectorProperties": {
                    "S3": { "BucketName": "sim-orders-inbound", "BucketPrefix": "incoming" }
                }
            }),
            expected_source: json!({
                "connectorType": "S3",
                "sourceConnectorProperties": {
                    "S3": { "bucketName": "sim-orders-inbound", "bucketPrefix": "incoming" }
                }
            }),
            tasks: json!([{
                "SourceFields": ["order_id"],
                "TaskType": "Map",
                "DestinationField": "_profile.AccountNumber",
                "ConnectorOperator": { "S3": "NO_OP" }
            }]),
            expected_tasks: json!([{
                "sourceFields": ["order_id"],
                "taskType": "Map",
                "destinationField": "_profile.AccountNumber",
                "connectorOperator": { "S3": "NO_OP" },
                "taskProperties": {}
            }]),
            trigger: json!({ "TriggerType": "OnDemand" }),
            expected_trigger: json!({ "triggerType": "OnDemand", "triggerProperties": {} }),
        },
        Row {
            case: "a scheduled Amazon S3 source with no prefix, a filter and two mappings",
            flow_name: "sim_s3_scheduled.1",
            object_type: "sim_visits",
            description: None,
            source: json!({
                "ConnectorType": "S3",
                "SourceConnectorProperties": { "S3": { "BucketName": "sim-visits" } },
                "IncrementalPullConfig": { "DatetimeTypeFieldName": "observed_at" }
            }),
            expected_source: json!({
                "connectorType": "S3",
                "sourceConnectorProperties": { "S3": { "bucketName": "sim-visits" } },
                "incrementalPullConfig": { "datetimeTypeFieldName": "observed_at" }
            }),
            tasks: json!([
                {
                    "SourceFields": ["visitor_id", "observed_at"],
                    "TaskType": "Filter",
                    "ConnectorOperator": { "S3": "PROJECTION" }
                },
                {
                    "SourceFields": ["visitor_id"],
                    "TaskType": "Map",
                    "DestinationField": "_profile.AccountNumber",
                    "TaskProperties": { "SOURCE_DATA_TYPE": "string" }
                }
            ]),
            expected_tasks: json!([
                {
                    "sourceFields": ["visitor_id", "observed_at"],
                    "taskType": "Filter",
                    "connectorOperator": { "S3": "PROJECTION" },
                    "taskProperties": {}
                },
                {
                    "sourceFields": ["visitor_id"],
                    "taskType": "Map",
                    "destinationField": "_profile.AccountNumber",
                    "taskProperties": { "SOURCE_DATA_TYPE": "string" }
                }
            ]),
            trigger: json!({
                "TriggerType": "Scheduled",
                "TriggerProperties": {
                    "Scheduled": {
                        "ScheduleExpression": "rate(1hours)",
                        "DataPullMode": "Incremental",
                        "Timezone": "UTC"
                    }
                }
            }),
            expected_trigger: json!({
                "triggerType": "Scheduled",
                "triggerProperties": {
                    "Scheduled": {
                        "scheduleExpression": "rate(1hours)",
                        "dataPullMode": "Incremental",
                        "timezone": "UTC"
                    }
                }
            }),
        },
        Row {
            case: "an event-driven Salesforce source",
            flow_name: "sim-salesforce-event",
            object_type: "Salesforce-Account",
            description: Some("Salesforce accounts"),
            source: json!({
                "ConnectorType": "Salesforce",
                "ConnectorProfileName": "sim-salesforce",
                "SourceConnectorProperties": {
                    "Salesforce": {
                        "Object": "Account",
                        "EnableDynamicFieldUpdate": true,
                        "IncludeDeletedRecords": true
                    }
                }
            }),
            expected_source: json!({
                "connectorType": "Salesforce",
                "connectorProfileName": "sim-salesforce",
                "sourceConnectorProperties": {
                    "Salesforce": {
                        "object": "Account",
                        "enableDynamicFieldUpdate": true,
                        "includeDeletedRecords": true
                    }
                }
            }),
            tasks: json!([{
                "SourceFields": ["Id"],
                "TaskType": "Map",
                "DestinationField": "_profile.AccountNumber",
                "ConnectorOperator": { "Salesforce": "NO_OP" }
            }]),
            expected_tasks: json!([{
                "sourceFields": ["Id"],
                "taskType": "Map",
                "destinationField": "_profile.AccountNumber",
                "connectorOperator": { "Salesforce": "NO_OP" },
                "taskProperties": {}
            }]),
            trigger: json!({ "TriggerType": "Event" }),
            expected_trigger: json!({ "triggerType": "Event", "triggerProperties": {} }),
        },
        Row {
            case: "a ServiceNow source and no task mapping at all",
            flow_name: "sim-servicenow",
            object_type: "sim_incidents",
            description: None,
            source: json!({
                "ConnectorType": "Servicenow",
                "ConnectorProfileName": "sim-servicenow",
                "SourceConnectorProperties": { "ServiceNow": { "Object": "incident" } }
            }),
            expected_source: json!({
                "connectorType": "Servicenow",
                "connectorProfileName": "sim-servicenow",
                "sourceConnectorProperties": { "ServiceNow": { "object": "incident" } }
            }),
            tasks: json!([]),
            expected_tasks: json!([]),
            trigger: json!({ "TriggerType": "OnDemand" }),
            expected_trigger: json!({ "triggerType": "OnDemand", "triggerProperties": {} }),
        },
    ];

    for row in &rows {
        let case = row.case;
        let mut flow_definition = json!({
            "FlowName": row.flow_name,
            "KmsArn": KMS_ARN,
            "SourceFlowConfig": row.source,
            "Tasks": row.tasks,
            "TriggerConfig": row.trigger,
        });
        if let Some(description) = row.description {
            flow_definition["Description"] = json!(description);
        }
        let (status, put) = emulator
            .put_integration(
                "ingestdom",
                json!({
                    "ObjectTypeName": row.object_type,
                    "FlowDefinition": flow_definition,
                    "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest",
                    "Tags": { "team": "crm" },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutIntegration 200, got {status} {put:?}"
        );

        // The integration is addressed by the ARN AppFlow minted for the flow it reads
        // through: the flow IS that source.
        let arn = flow_arn(row.flow_name);
        assert_eq!(
            put.get("Uri").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: expected the put to answer with the flow's ARN {arn:?}, got {:?}",
            put.get("Uri")
        );

        // Amazon AppFlow holds the flow and describes it with the definition the put
        // carried.
        let (status, flow) = emulator.describe_flow(row.flow_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeFlow 200 for the flow the integration created, \
             got {status} {flow:?}"
        );
        for (member, expected) in [
            ("flowArn", json!(arn)),
            ("flowName", json!(row.flow_name)),
            ("flowStatus", json!("Active")),
            ("kmsArn", json!(KMS_ARN)),
            ("schemaVersion", json!(1)),
            ("sourceFlowConfig", row.expected_source.clone()),
            (
                "destinationFlowConfigList",
                expected_destination("ingestdom", row.object_type),
            ),
            ("tasks", row.expected_tasks.clone()),
            ("triggerConfig", row.expected_trigger.clone()),
            ("metadataCatalogConfig", json!({})),
            // The flow carries the integration's own tags: the flow is part of the
            // integration, so what organises one organises the other.
            ("tags", json!({ "team": "crm" })),
        ] {
            assert_eq!(
                flow.get(member),
                Some(&expected),
                "case {case:?}: expected DescribeFlow {member} = {expected:?}, got {:?}",
                flow.get(member)
            );
        }
        assert_eq!(
            flow.get("description").and_then(Value::as_str),
            row.description,
            "case {case:?}: expected the description the definition carried ({:?}), got {:?}",
            row.description,
            flow.get("description")
        );
        // The flow records when it was created and who asked for it.
        for member in ["createdAt", "lastUpdatedAt"] {
            let instant = flow.get(member).cloned().unwrap_or(Value::Null);
            assert!(
                instant.is_number(),
                "case {case:?}: expected a {member} timestamp, got {instant:?}"
            );
        }
        for member in ["createdBy", "lastUpdatedBy"] {
            let principal = flow.get(member).and_then(Value::as_str).unwrap_or_default();
            assert!(
                principal.starts_with("arn:"),
                "case {case:?}: expected {member} to name the principal that asked for the \
                 flow, got {principal:?}"
            );
        }

        // A read reports, so a second one answers exactly the same.
        let (status, again) = emulator.describe_flow(row.flow_name).await;
        assert_eq!(
            (status, &again),
            (200, &flow),
            "case {case:?}: a read of the flow must not change what a later caller sees"
        );

        // The integration itself reads back by that same handle.
        let (status, read) = emulator.get_integration("ingestdom", &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetIntegration 200, got {status} {read:?}"
        );
        for (member, expected) in [
            ("DomainName", json!("ingestdom")),
            ("Uri", json!(arn)),
            ("ObjectTypeName", json!(row.object_type)),
            ("Tags", json!({ "team": "crm" })),
            ("RoleArn", json!("arn:aws:iam::000000000000:role/sim-ingest")),
            ("CreatedAt", put.get("CreatedAt").cloned().unwrap_or(Value::Null)),
        ] {
            assert_eq!(
                read.get(member),
                Some(&expected),
                "case {case:?}: expected GetIntegration {member} = {expected:?}, got {:?}",
                read.get(member)
            );
        }
    }

    // Every flow the puts asked for is one flow of the account, listed by the service that
    // owns it.
    let mut expected: Vec<String> = rows.iter().map(|row| row.flow_name.to_string()).collect();
    expected.sort();
    assert_eq!(
        emulator.listed_flows().await,
        expected,
        "expected ListFlows to report every flow the integrations created"
    );
}

/// RULE: a put that re-states an integration re-defines the flow it had created rather
/// than minting a second one, so the flow keeps the ARN and the creation instant it was
/// created with and reports the definition last written.
#[tokio::test]
async fn restating_an_integration_redefines_its_flow() {
    let emulator = Emulator::new();
    emulator.create_domain("restatedom").await;

    let put_with = |description: &'static str, bucket_prefix: &'static str, field: &'static str| {
        json!({
            "ObjectTypeName": "sim_orders",
            "FlowDefinition": {
                "FlowName": "sim-restated",
                "Description": description,
                "KmsArn": KMS_ARN,
                "SourceFlowConfig": {
                    "ConnectorType": "S3",
                    "SourceConnectorProperties": {
                        "S3": { "BucketName": "sim-restated", "BucketPrefix": bucket_prefix }
                    }
                },
                "Tasks": [{
                    "SourceFields": [field],
                    "TaskType": "Map",
                    "DestinationField": "_profile.AccountNumber"
                }],
                "TriggerConfig": { "TriggerType": "OnDemand" }
            }
        })
    };

    let (status, first) = emulator
        .put_integration("restatedom", put_with("first", "in", "order_id"))
        .await;
    assert_eq!(
        status, 200,
        "case \"the first put\": expected 200, got {status} {first:?}"
    );
    let arn = flow_arn("sim-restated");
    let (_, created) = emulator.describe_flow("sim-restated").await;

    // The same integration, restated with a different definition.
    let (status, second) = emulator
        .put_integration("restatedom", put_with("second", "later", "customer_id"))
        .await;
    assert_eq!(
        status, 200,
        "case \"the restating put\": expected 200, got {status} {second:?}"
    );
    assert_eq!(
        second.get("Uri").and_then(Value::as_str),
        Some(arn.as_str()),
        "case \"the restating put\": expected the same flow ARN {arn:?}, got {:?}",
        second.get("Uri")
    );
    assert_eq!(
        second.get("CreatedAt"),
        first.get("CreatedAt"),
        "case \"the restating put\": expected the integration to keep the instant it was \
         first attached ({:?}), got {:?}",
        first.get("CreatedAt"),
        second.get("CreatedAt")
    );

    let (status, flow) = emulator.describe_flow("sim-restated").await;
    assert_eq!(
        status, 200,
        "case \"the redefined flow\": expected DescribeFlow 200, got {status} {flow:?}"
    );
    for (member, expected) in [
        ("flowArn", json!(arn)),
        ("description", json!("second")),
        ("flowStatus", json!("Active")),
        (
            "sourceFlowConfig",
            json!({
                "connectorType": "S3",
                "sourceConnectorProperties": {
                    "S3": { "bucketName": "sim-restated", "bucketPrefix": "later" }
                }
            }),
        ),
        (
            "tasks",
            json!([{
                "sourceFields": ["customer_id"],
                "taskType": "Map",
                "destinationField": "_profile.AccountNumber",
                "taskProperties": {}
            }]),
        ),
        // The mapping changed, so the flow's data schema is at its second version.
        ("schemaVersion", json!(2)),
        // The instant the flow was created is not moved by a re-definition.
        ("createdAt", created.get("createdAt").cloned().unwrap_or(Value::Null)),
    ] {
        assert_eq!(
            flow.get(member),
            Some(&expected),
            "case \"the redefined flow\": expected {member} = {expected:?}, got {:?}",
            flow.get(member)
        );
    }

    // One integration and one flow, not two of either.
    assert_eq!(
        emulator.listed_flows().await,
        vec!["sim-restated".to_string()],
        "case \"the redefined flow\": expected the account to hold exactly one flow"
    );
}

/// RULE: a flow name identifies one flow of the account, whoever asked for it, so a put
/// naming a flow another integration already holds is refused `BadRequestException` (400)
/// and leaves that flow and its own integration untouched.
#[tokio::test]
async fn a_flow_name_another_integration_holds_is_refused() {
    let emulator = Emulator::new();
    emulator.create_domain("winnerdom").await;
    emulator.create_domain("loserdom").await;

    let definition = json!({
        "FlowName": "sim-shared-name",
        "KmsArn": KMS_ARN,
        "SourceFlowConfig": {
            "ConnectorType": "S3",
            "SourceConnectorProperties": { "S3": { "BucketName": "sim-shared" } }
        },
        "Tasks": [{ "SourceFields": ["order_id"], "TaskType": "Map" }],
        "TriggerConfig": { "TriggerType": "OnDemand" }
    });

    let (status, winner) = emulator
        .put_integration(
            "winnerdom",
            json!({ "ObjectTypeName": "sim_orders", "FlowDefinition": definition }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the first integration\": expected 200, got {status} {winner:?}"
    );

    let (status, refused) = emulator
        .put_integration(
            "loserdom",
            json!({ "ObjectTypeName": "sim_visits", "FlowDefinition": definition }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a second integration naming the same flow\": expected 400, got {status} \
         {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "BadRequestException",
        "case \"a second integration naming the same flow\": expected BadRequestException, \
         got {refused:?}"
    );
    assert_eq!(
        error_message(&refused),
        "Flow with name sim-shared-name already exists",
        "case \"a second integration naming the same flow\": got {:?}",
        error_message(&refused)
    );

    // The refused put changed nothing: the flow still feeds the first integration's
    // domain, and the second domain holds no integration for it.
    let arn = flow_arn("sim-shared-name");
    let (status, flow) = emulator.describe_flow("sim-shared-name").await;
    assert_eq!(
        status, 200,
        "case \"the untouched flow\": expected DescribeFlow 200, got {status} {flow:?}"
    );
    assert_eq!(
        flow.get("destinationFlowConfigList"),
        Some(&expected_destination("winnerdom", "sim_orders")),
        "case \"the untouched flow\": expected the first integration's destination, got {:?}",
        flow.get("destinationFlowConfigList")
    );
    let (status, read) = emulator.get_integration("loserdom", &arn).await;
    assert_eq!(
        status, 404,
        "case \"the refused integration\": expected it never attached, got {status} {read:?}"
    );
    let expected = format!("Integration URI ({arn}) not found for DomainName (loserdom)");
    assert_eq!(
        error_message(&read),
        expected,
        "case \"the refused integration\": expected {expected:?}, got {:?}",
        error_message(&read)
    );
    assert_eq!(
        emulator.listed_flows().await,
        vec!["sim-shared-name".to_string()],
        "case \"the refused integration\": expected no second flow"
    );
}

/// RULE: a put the service cannot serve creates nothing — no integration, and no flow in
/// Amazon AppFlow — and says which of its requirements was not met: a domain that is not
/// stored is `ResourceNotFoundException` (404), and a request that names no source, no
/// object type, or a schedule-run flow with no schedule is `BadRequestException` (400).
#[tokio::test]
async fn a_put_the_service_cannot_serve_creates_no_flow() {
    let emulator = Emulator::new();
    emulator.create_domain("refusedom").await;

    let definition = |flow_name: &str, trigger: Value| {
        json!({
            "FlowName": flow_name,
            "KmsArn": KMS_ARN,
            "SourceFlowConfig": {
                "ConnectorType": "S3",
                "SourceConnectorProperties": { "S3": { "BucketName": "sim-refused" } }
            },
            "Tasks": [{ "SourceFields": ["order_id"], "TaskType": "Map" }],
            "TriggerConfig": trigger
        })
    };
    let on_demand = json!({ "TriggerType": "OnDemand" });

    // The rows differ along which requirement the put fails: the domain it addresses, the
    // source it names, the mapping it ingests through, and the schedule its trigger needs.
    let rows: Vec<(&str, &str, &str, u16, &str, String)> = vec![
        (
            "a domain that was never created",
            "nowheredom",
            "sim-absent-domain",
            404,
            "ResourceNotFoundException",
            "Domain nowheredom is not found".to_string(),
        ),
        (
            "a domain whose name differs in case",
            "Refusedom",
            "sim-wrong-case",
            404,
            "ResourceNotFoundException",
            "Domain Refusedom is not found".to_string(),
        ),
        (
            "a schedule-run flow stating no schedule",
            "refusedom",
            "sim-no-schedule",
            400,
            "BadRequestException",
            "TriggerProperties.Scheduled must be specified when TriggerType is Scheduled"
                .to_string(),
        ),
    ];

    for (case, domain, flow_name, expected_status, expected_code, expected_message) in &rows {
        let trigger = if *case == "a schedule-run flow stating no schedule" {
            json!({ "TriggerType": "Scheduled" })
        } else {
            on_demand.clone()
        };
        let (status, refused) = emulator
            .put_integration(
                domain,
                json!({
                    "ObjectTypeName": "sim_orders",
                    "FlowDefinition": definition(flow_name, trigger),
                }),
            )
            .await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            *expected_code,
            "case {case:?}: expected {expected_code}, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            expected_message.as_str(),
            "case {case:?}: expected {expected_message:?}, got {:?}",
            error_message(&refused)
        );

        // Nothing was created for a put that was refused.
        let (status, flow) = emulator.describe_flow(flow_name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected no flow to have been created, got {status} {flow:?}"
        );
    }

    // A put that names no source at all, and one that names no object type: neither says
    // what the integration would read or how it would be mapped.
    for (case, request, expected_message) in [
        (
            "no source at all",
            json!({ "ObjectTypeName": "sim_orders" }),
            "Either Uri or FlowDefinition must be specified to create an integration",
        ),
        (
            "no object type at all",
            json!({ "Uri": "s3://sim-refused/incoming" }),
            "Either ObjectTypeName or ObjectTypeNames must be specified to create an integration",
        ),
    ] {
        let (status, refused) = emulator.put_integration("refusedom", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {:?}",
            error_message(&refused)
        );
    }

    assert_eq!(
        emulator.listed_flows().await,
        Vec::<String>::new(),
        "expected a refused put to leave no flow behind"
    );
}

/// RULE: a put that names its source as a `Uri` has no flow created for it — nothing
/// describes what it would read — so the integration is addressed by the value the request
/// carried and Amazon AppFlow holds no flow.
#[tokio::test]
async fn a_uri_integration_has_no_flow() {
    let emulator = Emulator::new();
    emulator.create_domain("uridom").await;

    // The rows differ along the form of the source a caller names directly.
    for (case, uri, object_type_names) in [
        ("an Amazon S3 location", "s3://sim-uri/incoming", Value::Null),
        (
            "an Amazon Connect instance with per-event mappings",
            "arn:aws:connect:us-east-1:000000000000:instance/4f1b2c3d-5e6f-4071-8293-a4b5c6d7e8f9",
            json!({ "SegmentIdentify": "Segment-Identify" }),
        ),
    ] {
        let mut request = json!({ "Uri": uri });
        if object_type_names.is_null() {
            request["ObjectTypeName"] = json!("sim_orders");
        } else {
            request["ObjectTypeNames"] = object_type_names.clone();
        }
        let (status, put) = emulator.put_integration("uridom", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutIntegration 200, got {status} {put:?}"
        );
        assert_eq!(
            put.get("Uri").and_then(Value::as_str),
            Some(uri),
            "case {case:?}: expected the integration to be addressed by the Uri it named, \
             got {:?}",
            put.get("Uri")
        );

        let (status, read) = emulator.get_integration("uridom", uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetIntegration 200, got {status} {read:?}"
        );
        assert_eq!(
            read.get("ObjectTypeNames").cloned().unwrap_or(Value::Null),
            object_type_names,
            "case {case:?}: expected the per-event mappings the put carried, got {:?}",
            read.get("ObjectTypeNames")
        );
    }

    assert_eq!(
        emulator.listed_flows().await,
        Vec::<String>::new(),
        "expected an integration naming its source directly to have no flow created for it"
    );
}

/// RULE: a delete removes the integration it names and the flow that existed to feed it,
/// and nothing else — so neither the integration nor its flow is served afterwards, a
/// second delete of the same source has nothing left to remove, and every other
/// integration of the domain still reads back with its own flow.
#[tokio::test]
async fn deleting_an_integration_deletes_the_flow_that_fed_it() {
    let emulator = Emulator::new();
    emulator.create_domain("deldom").await;

    let flow_integration = |flow_name: &str, bucket: &str| {
        json!({
            "ObjectTypeName": "sim_orders",
            "FlowDefinition": {
                "FlowName": flow_name,
                "KmsArn": KMS_ARN,
                "SourceFlowConfig": {
                    "ConnectorType": "S3",
                    "SourceConnectorProperties": { "S3": { "BucketName": bucket } }
                },
                "Tasks": [{ "SourceFields": ["order_id"], "TaskType": "Map" }],
                "TriggerConfig": { "TriggerType": "OnDemand" }
            }
        })
    };

    // Two integrations read through a flow and one names its source directly, so what is
    // asserted is that a delete reaches exactly the one it named.
    let (status, body) = emulator
        .put_integration("deldom", flow_integration("sim-del-first", "sim-del-1"))
        .await;
    assert_eq!(status, 200, "expected the first put 200, got {status} {body:?}");
    let (status, body) = emulator
        .put_integration("deldom", flow_integration("sim-del-second", "sim-del-2"))
        .await;
    assert_eq!(status, 200, "expected the second put 200, got {status} {body:?}");
    let plain_uri = "s3://sim-del-plain/incoming";
    let (status, body) = emulator
        .put_integration(
            "deldom",
            json!({ "ObjectTypeName": "sim_orders", "Uri": plain_uri }),
        )
        .await;
    assert_eq!(status, 200, "expected the Uri put 200, got {status} {body:?}");

    let first = flow_arn("sim-del-first");
    let (status, deleted) = emulator.delete_integration("deldom", &first).await;
    assert_eq!(
        status, 200,
        "case \"the deleted integration\": expected DeleteIntegration 200, got {status} \
         {deleted:?}"
    );
    assert_eq!(
        deleted.get("Message").and_then(Value::as_str),
        Some("Deleted"),
        "case \"the deleted integration\": expected the service's delete acknowledgement, \
         got {:?}",
        deleted.get("Message")
    );

    // Neither the integration nor the flow that fed it is served any more.
    let (status, read) = emulator.get_integration("deldom", &first).await;
    assert_eq!(
        status, 404,
        "case \"the deleted integration\": expected it gone, got {status} {read:?}"
    );
    let (status, flow) = emulator.describe_flow("sim-del-first").await;
    assert_eq!(
        status, 404,
        "case \"the deleted integration\": expected its flow gone too, got {status} {flow:?}"
    );

    // Nothing is left to delete, so a second delete of the same source is refused.
    let (status, refused) = emulator.delete_integration("deldom", &first).await;
    assert_eq!(
        status, 404,
        "case \"a second delete\": expected 404, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case \"a second delete\": expected ResourceNotFoundException, got {refused:?}"
    );
    let expected = "Integration not found";
    assert_eq!(
        error_message(&refused),
        expected,
        "case \"a second delete\": expected {expected:?}, got {:?}",
        error_message(&refused)
    );

    // Every other integration of the domain is untouched, flow and all.
    let second = flow_arn("sim-del-second");
    for (case, uri) in [("the sibling flow integration", &second), ("the Uri integration", &plain_uri.to_string())] {
        let (status, read) = emulator.get_integration("deldom", uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected it untouched, got {status} {read:?}"
        );
    }
    assert_eq!(
        emulator.listed_flows().await,
        vec!["sim-del-second".to_string()],
        "case \"the sibling flow\": expected only the surviving integration's flow"
    );
}
