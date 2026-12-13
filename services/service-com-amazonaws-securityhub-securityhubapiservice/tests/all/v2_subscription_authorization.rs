// SPDX-License-Identifier: CC0-1.0

//! Whether a caller may use the Security Hub **V2** service at all, and when that is
//! decided.
//!
//! RULE: a V2 operation addressed to an account that has not enabled the V2 service in the
//! request's Region is refused with the modelled `AccessDeniedException` (HTTP 403) — the
//! only refusal of an unpermitted call those operations declare — worded as IAM words one:
//! `User: <principal> is not authorized to perform: securityhub:<action>`, where the action
//! is the one the operation's own documentation says it authorizes against. The decision
//! rests on a resource of the service, so it is reached only by a request whose own
//! parameters the model admits: a value outside a constraint the model declares is refused
//! for THAT value first (HTTP 400), whatever the account's subscription says.
//!
//! The rule is about the V2 SURFACE and about the ORDER, not about one operation or one
//! member: the rows below span the operations behind that decision, both bindings a
//! parameter travels in, and the payload classes on either side of that order — a value past
//! a published ceiling, one below a published floor, a list shorter than its published
//! minimum and an absent required member, which the model's own checks refuse first, and a
//! payload they admit: a timestamp nothing can parse, which is a reading failure rather than
//! a value outside a declared constraint, and a payload with nothing wrong with it at all.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter`, so a status,
//! a header or a serialized member that is wrong on the wire fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The operations behind that decision, read from the crate rather than restated here, so the
// table below cannot cover fewer operations than the service gates.
use service_com_amazonaws_securityhub_securityhubapiservice::service::authorization::REQUIRING_THE_V2_SUBSCRIPTION;

/// The Region every case signs for unless it says otherwise.
const REGION: &str = "us-east-1";

/// A second Region, so a case can show the subscription — and therefore the decision — is
/// per account AND Region.
const OTHER_REGION: &str = "eu-west-2";

/// The exception the refusal names, and the status its model declares for it.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The principal every emulated caller speaks for, as `sts:GetCallerIdentity` reports it.
fn caller_principal() -> String {
    service_common::caller_principal::ambient_user_arn()
}

/// One emulator with the Security Hub service mounted, driven over HTTP.
struct Harness {
    router: MultiServiceRouter,
}

/// One response, as a client sees it: the status, the `x-amzn-errortype` header and the
/// parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// A body member as a string, or the empty string when it is absent.
    fn member(&self, name: &str) -> String {
        self.body[name].as_str().unwrap_or_default().to_string()
    }

    /// The refusal's message, under either casing: this service's own envelope spells it
    /// `Message`, the framework's counted constraint envelope spells it `message`.
    fn message(&self) -> String {
        let stated = self.member("Message");
        if stated.is_empty() {
            self.member("message")
        } else {
            stated
        }
    }
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    async fn call_in(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Answer {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/{region}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// Enable the V2 service for the account in `region` — the one call that creates the
    /// subscription every operation below requires.
    async fn enable_v2_in(&self, region: &str) {
        let answer = self.call_in(region, "POST", "/hubv2", Some(json!({}))).await;
        assert_eq!(
            answer.status, 200,
            "case enabling the V2 service in {region}: expected 200, got {} with {}",
            answer.status, answer.body
        );
    }
}

/// One V2 call: the operation it addresses, the action the refusal blames, the request it
/// sends, and what the operation itself says about that request once the call is admitted.
struct Addressed {
    /// The operation, for the case label.
    operation: &'static str,
    /// The IAM action the operation authorizes against, which the refusal names.
    action: &'static str,
    /// What is wrong with the payload, for the case label — the axis the rule generalises
    /// over.
    payload: &'static str,
    method: &'static str,
    /// The `@http` path, with the query string a parameter bound to one travels in.
    path: &'static str,
    body: Option<Value>,
    /// The sentence the operation's OWN input checks state for this request, where the
    /// payload breaks a constraint the model declares — which is what such a request is
    /// refused with, subscribed or not, because those checks precede this decision. `None`
    /// for a payload they admit, which is the call the authorization decision answers.
    refused_for_its_payload: Option<&'static str>,
}

/// The calls the cases below make: every operation served behind the decision, each with a
/// payload that spans what the rule generalises over.
///
/// The paths, the bindings and the bounds are the model's own
/// (`smithy_query(query="operation", operation="GetFindingsV2,GetFindingStatisticsV2,\
/// GetFindingsTrendsV2,GetResourcesTrendsV2,ListExportJobsV2,ListAutomationRulesV2,\
/// BatchUpdateFindingsV2,CreateAutomationRuleV2,StartExportJobV2,DisableSecurityHubV2")`).
fn addressed() -> Vec<Addressed> {
    vec![
        Addressed {
            operation: "GetFindingStatisticsV2",
            action: "GetAdhocInsightResults",
            payload: "a page size past the published ceiling",
            method: "POST",
            path: "/findingsv2/statistics",
            body: Some(json!({
                "GroupByRules": [{ "GroupByField": "severity" }],
                "MaxStatisticResults": 401,
            })),
            refused_for_its_payload: Some(
                "Invalid parameter 'MaxStatisticResults'. '401' is greater than maximum \
                 value: 400.",
            ),
        },
        Addressed {
            operation: "GetFindingStatisticsV2",
            action: "GetAdhocInsightResults",
            payload: "nothing wrong with it at all",
            method: "POST",
            path: "/findingsv2/statistics",
            body: Some(json!({
                "GroupByRules": [{ "GroupByField": "severity" }],
                "MaxStatisticResults": 400,
            })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "GetFindingsV2",
            action: "GetFindings",
            payload: "a page size past the published ceiling",
            method: "POST",
            path: "/findingsv2",
            body: Some(json!({ "MaxResults": 101 })),
            refused_for_its_payload: Some(
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
        },
        Addressed {
            operation: "GetFindingsV2",
            action: "GetFindings",
            payload: "an empty body",
            method: "POST",
            path: "/findingsv2",
            body: Some(json!({})),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "GetFindingsTrendsV2",
            action: "GetFindingsTrendsV2",
            payload: "a timestamp nothing can parse",
            method: "POST",
            path: "/findingsTrendsv2",
            body: Some(json!({ "StartTime": "the day before", "EndTime": "today" })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "GetFindingsTrendsV2",
            action: "GetFindingsTrendsV2",
            payload: "both required members absent",
            method: "POST",
            path: "/findingsTrendsv2",
            body: Some(json!({})),
            refused_for_its_payload: Some(
                "1 validation error detected: Value null at 'startTime' failed to satisfy \
                 constraint: Member must not be null",
            ),
        },
        Addressed {
            operation: "GetFindingsTrendsV2",
            action: "GetFindingsTrendsV2",
            payload: "a window and a page size with nothing wrong with them",
            method: "POST",
            path: "/findingsTrendsv2",
            body: Some(json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 10,
            })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "GetResourcesTrendsV2",
            action: "GetResourcesTrendsV2",
            payload: "a page size below the published floor",
            method: "POST",
            path: "/resourcesTrendsv2",
            body: Some(json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 0,
            })),
            refused_for_its_payload: Some(
                "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.",
            ),
        },
        Addressed {
            operation: "GetResourcesTrendsV2",
            action: "GetResourcesTrendsV2",
            payload: "a window and a page size with nothing wrong with them",
            method: "POST",
            path: "/resourcesTrendsv2",
            body: Some(json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 10,
            })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "ListExportJobsV2",
            action: "ListExportJobsV2",
            payload: "a page size past its own ceiling, in the query string",
            method: "GET",
            path: "/exportjobsv2?MaxResults=21",
            body: None,
            refused_for_its_payload: Some(
                "1 validation error detected: Value '21' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 20",
            ),
        },
        Addressed {
            operation: "ListExportJobsV2",
            action: "ListExportJobsV2",
            payload: "no parameter at all",
            method: "GET",
            path: "/exportjobsv2",
            body: None,
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "ListAutomationRulesV2",
            action: "ListAutomationRulesV2",
            payload: "a page size past its own ceiling, in the query string",
            method: "GET",
            path: "/automationrulesv2/list?MaxResults=101",
            body: None,
            refused_for_its_payload: Some(
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
        },
        Addressed {
            operation: "ListAutomationRulesV2",
            action: "ListAutomationRulesV2",
            payload: "no parameter at all",
            method: "GET",
            path: "/automationrulesv2/list",
            body: None,
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "BatchUpdateFindingsV2",
            action: "BatchUpdateFindings",
            payload: "a comment and a severity",
            method: "PATCH",
            path: "/findingsv2/batchupdatev2",
            body: Some(json!({ "Comment": "triaged", "SeverityId": 3 })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "CreateAutomationRuleV2",
            action: "CreateAutomationRuleV2",
            payload: "a rule order past the published ceiling",
            method: "POST",
            path: "/automationrulesv2/create",
            body: Some(json!({
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1001,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [],
            })),
            refused_for_its_payload: Some(
                "2 validation errors detected: Value '1001' at 'ruleOrder' failed to satisfy \
                 constraint: Member must have value less than or equal to 1000; Value at \
                 'actions' failed to satisfy constraint: Member must have length greater than \
                 or equal to 1",
            ),
        },
        Addressed {
            operation: "CreateAutomationRuleV2",
            action: "CreateAutomationRuleV2",
            payload: "a rule the model admits",
            method: "POST",
            path: "/automationrulesv2/create",
            body: Some(json!({
                "RuleName": "probed",
                "Description": "probed",
                "RuleOrder": 1,
                "Criteria": { "OcsfFindingCriteria": {} },
                "Actions": [{
                    "Type": "FINDING_FIELDS_UPDATE",
                    "FindingFieldsUpdate": { "Comment": "triaged" },
                }],
            })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "StartExportJobV2",
            action: "StartExportJobV2",
            payload: "both required members absent",
            method: "POST",
            path: "/exportjobsv2",
            body: Some(json!({})),
            refused_for_its_payload: Some(
                "1 validation error detected: Value null at 'destination' failed to satisfy \
                 constraint: Member must not be null",
            ),
        },
        Addressed {
            operation: "StartExportJobV2",
            action: "StartExportJobV2",
            payload: "an export the model admits",
            method: "POST",
            path: "/exportjobsv2",
            body: Some(json!({
                "Destination": {
                    "S3": {
                        "BucketArn": "arn:aws:s3:::findings-export",
                        "KmsKeyArn": "arn:aws:kms:us-east-1:000000000000:key/export",
                    },
                },
                "OutputConfiguration": { "Findings": { "Format": "CSV" } },
            })),
            refused_for_its_payload: None,
        },
        Addressed {
            operation: "DisableSecurityHubV2",
            action: "DisableSecurityHubV2",
            payload: "no body",
            method: "DELETE",
            path: "/hubv2",
            body: None,
            refused_for_its_payload: None,
        },
    ]
}

/// Assert one answer is the authorization refusal naming `action`: the status, the exception
/// through all three channels, IAM's sentence, and a request id of its own.
fn assert_refused_as_unauthorized(case: &str, answer: &Answer, action: &str) {
    assert_eq!(
        answer.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {ACCESS_DENIED_STATUS}, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        (
            answer.error_type.as_str(),
            answer.member("Code").as_str(),
            answer.member("Type").as_str(),
        ),
        (
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION
        ),
        "case {case:?}: expected {ACCESS_DENIED_EXCEPTION} in the x-amzn-errortype header, in \
         Code and in Type, got {:?} with {}",
        answer.error_type,
        answer.body
    );
    let expected = format!(
        "User: {} is not authorized to perform: securityhub:{action}",
        caller_principal()
    );
    let actual = answer.member("Message");
    assert_eq!(
        actual, expected,
        "case {case:?}: expected IAM's sentence {expected:?}, got {actual:?} in {}",
        answer.body
    );
    let request_id = answer.member("RequestId");
    assert!(
        !request_id.is_empty(),
        "case {case:?}: every failure of this service reports its own RequestId, got {}",
        answer.body
    );
}

/// Assert one answer is the payload refusal the model's own checks state: HTTP 400 carrying
/// `expected`.
fn assert_refused_for_its_payload(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the payload refusal at 400, got {} with {}",
        answer.status, answer.body
    );
    let actual = answer.message();
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the parameter refusal {expected:?}, got {actual:?} in {}",
        answer.body
    );
}

/// The calls whose payload the model's own checks refuse before the authorization decision is
/// reached, and the calls they admit — the two halves of the order every case below rests on.
fn refused_for_their_payload() -> Vec<Addressed> {
    addressed()
        .into_iter()
        .filter(|call| call.refused_for_its_payload.is_some())
        .collect()
}

fn admitted_by_the_boundary() -> Vec<Addressed> {
    addressed()
        .into_iter()
        .filter(|call| call.refused_for_its_payload.is_none())
        .collect()
}

/// RULE: every V2 call whose payload the model's own checks admit, made from an account that
/// has not enabled the V2 service, is refused with the modelled access-denied exception naming
/// the principal and the operation's own IAM action — whatever the payload carries.
#[tokio::test]
async fn a_v2_call_from_an_account_that_never_enabled_the_service_is_refused_as_unauthorized() {
    let admitted = admitted_by_the_boundary();
    assert!(
        admitted.len() > 3,
        "case the calls the boundary admits: expected the rows whose payload breaks no \
         modelled constraint, got {}",
        admitted.len()
    );

    let harness = Harness::new();
    for call in admitted {
        let case = format!("{} with {}", call.operation, call.payload);
        let answer = harness
            .call_in(REGION, call.method, call.path, call.body.clone())
            .await;
        assert_refused_as_unauthorized(&case, &answer, call.action);
    }
}

/// RULE (the ORDER): the request's own parameters decide first — a payload that breaks a
/// constraint the model declares is refused for THAT, whether or not the account ever enabled
/// the service, because the authorization decision rests on a resource of the service and is
/// reached only by a request the model admits.
///
/// The rows are every call above whose payload breaks such a constraint: it reads the same
/// parameter refusal unsubscribed and subscribed. Nothing else about the request changes
/// between the two halves.
#[tokio::test]
async fn a_payload_refusal_precedes_the_authorization_decision() {
    let refusable = refused_for_their_payload();
    assert!(
        refusable.len() > 3,
        "case the payload-refusable calls: expected the rows whose payload breaks a modelled \
         constraint, got {}",
        refusable.len()
    );

    let harness = Harness::new();
    for subscribed in [false, true] {
        if subscribed {
            harness.enable_v2_in(REGION).await;
        }
        for call in &refusable {
            let case = format!(
                "{} with {} ({}subscribed)",
                call.operation,
                call.payload,
                if subscribed { "" } else { "not " }
            );
            let expected = call
                .refused_for_its_payload
                .expect("every row here breaks a modelled constraint");
            let answer = harness
                .call_in(REGION, call.method, call.path, call.body.clone())
                .await;
            assert_refused_for_its_payload(&case, &answer, expected);
        }
    }
}

/// RULE: a call the decision admits is never answered as unauthorized — the refusal rests on
/// the account's subscription and on nothing else, so enabling the service lifts it for
/// every operation behind it.
#[tokio::test]
async fn enabling_the_service_admits_every_call_behind_the_decision() {
    let harness = Harness::new();
    harness.enable_v2_in(REGION).await;
    for call in addressed() {
        let case = format!("{} with {}", call.operation, call.payload);
        let answer = harness
            .call_in(REGION, call.method, call.path, call.body.clone())
            .await;
        assert_ne!(
            answer.status, ACCESS_DENIED_STATUS,
            "case {case:?}: a subscribed account is not refused as unauthorized, got {}",
            answer.body
        );
        assert!(
            !answer.member("Message").contains("is not authorized to perform"),
            "case {case:?}: a subscribed account is not refused as unauthorized, got {}",
            answer.body
        );
    }
}

/// RULE: the subscription the decision rests on is per account AND Region, exactly as the
/// resource the enable creates is — so a call signed for a Region that holds no subscription
/// is refused even when another Region holds one.
#[tokio::test]
async fn the_decision_is_taken_per_region() {
    let harness = Harness::new();
    harness.enable_v2_in(REGION).await;
    for call in admitted_by_the_boundary() {
        let case = format!(
            "{} with {} signed for {OTHER_REGION}",
            call.operation, call.payload
        );
        let answer = harness
            .call_in(OTHER_REGION, call.method, call.path, call.body.clone())
            .await;
        assert_refused_as_unauthorized(&case, &answer, call.action);
    }
}

/// RULE: the decision is the V2 service's own — an operation that is not work inside it is
/// not refused by it.
///
/// The rows are the reads this service answers to every caller, subscribed or not: its
/// published catalogs (the standards, the products of both surfaces, the security-control
/// definitions), the CSPM surface's own hub read, and the V2 subscription read itself, which
/// is how a caller LEARNS whether the service is enabled.
#[tokio::test]
async fn an_operation_outside_the_v2_service_is_not_refused_by_the_decision() {
    let harness = Harness::new();
    // (case, method, path)
    for (case, method, path) in [
        ("DescribeStandards", "GET", "/standards"),
        ("DescribeProducts", "GET", "/products"),
        ("DescribeProductsV2", "GET", "/productsV2"),
        (
            "ListSecurityControlDefinitions",
            "GET",
            "/securityControls/definitions",
        ),
        ("DescribeHub", "GET", "/accounts"),
        ("DescribeSecurityHubV2", "GET", "/hubv2"),
    ] {
        let answer = harness.call_in(REGION, method, path, None).await;
        assert_ne!(
            answer.status, ACCESS_DENIED_STATUS,
            "case {case:?}: this operation stands behind no V2 authorization decision, got {}",
            answer.body
        );
        assert!(
            !answer.member("Message").contains("is not authorized to perform"),
            "case {case:?}: this operation stands behind no V2 authorization decision, got {}",
            answer.body
        );
    }
}

/// Every operation the service gates is covered by a case above, with a payload the model
/// admits so the authorization decision is what answers it: the table is held to the crate's
/// own set, so an operation added to it without such a case fails here.
#[test]
fn every_gated_operation_is_addressed_by_a_case() {
    for operation in REQUIRING_THE_V2_SUBSCRIPTION {
        assert!(
            admitted_by_the_boundary()
                .iter()
                .any(|call| call.operation == *operation),
            "case {operation}: every operation behind the decision is addressed by a case \
             whose payload the model admits, and this one is not"
        );
    }
}
