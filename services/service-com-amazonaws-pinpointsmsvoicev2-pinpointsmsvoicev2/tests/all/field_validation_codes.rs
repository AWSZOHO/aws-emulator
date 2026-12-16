// SPDX-License-Identifier: CC0-1.0

//! What this service puts in `ValidationExceptionField$Message`, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, the handler and serialization exactly as a real SDK client reaches them.
//!
//! The rule under test: a field-level validation failure one of this service's HANDLERS
//! raises reports the fixed code [`MEMBER_IS_INVALID`] in its `Fields[].Message` — the
//! value a client switches on — while WHICH member is at fault is the sibling `Name` and
//! WHY is the exception's own `Message` and `Reason`. The code has no variable part: it is
//! the same text whatever operation refused the request, whatever member it names and
//! whatever the request carried. A request that breaks a rule the MODEL declares is refused
//! at the boundary instead, where the framework states the constraint the value failed;
//! that path is the sibling suite `modelled_validation_refusals`.
//!
//! The table spans the refusal kinds a handler of this service raises — a member absent
//! while another setting requires it, two members that cannot be used together, a member
//! that must name a resource, an unreadable document, a cursor, a key no country answers
//! for and a value set that is too large — across the operations that raise them, with one
//! and with several members named.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::ops::types::EVENT_TYPE_VALUES;
use sms_voice::state::{INVENTORY_ISO_COUNTRY_CODE, INVENTORY_NUMBER_TYPE, MEMBER_IS_INVALID};
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests sign for.
const REGION: &str = "us-west-2";

/// The `MessageType` the numbers these tests lease carry.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Open a pool around a freshly leased number and answer `(PoolId, PoolArn)`.
    ///
    /// The refusals under test weigh the request against the stored record, not against the
    /// pool's status, so nothing here waits for the clock-owed transition.
    async fn pool(&self) -> (String, String) {
        let leased = self
            .ok(
                "RequestPhoneNumber",
                serde_json::json!({
                    "IsoCountryCode": "US",
                    "MessageType": MESSAGE_TYPE,
                    "NumberCapabilities": ["SMS"],
                    "NumberType": "SIMULATOR",
                }),
            )
            .await;
        let created = self
            .ok(
                "CreatePool",
                serde_json::json!({
                    "OriginationIdentity": member(&leased, "PhoneNumberId"),
                    "MessageType": MESSAGE_TYPE,
                }),
            )
            .await;
        (member(&created, "PoolId"), member(&created, "PoolArn"))
    }
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// `Fields` as `(Name, Message)` pairs, in the order the body lists them.
fn fields(body: &serde_json::Value) -> Vec<(String, String)> {
    body.get("Fields")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a Fields list in {body}"))
        .iter()
        .map(|field| (member(field, "Name"), member(field, "Message")))
        .collect()
}

/// One refused request: the operation, the body to send and the members its `Fields` must
/// name, in order.
struct Refused<'case> {
    case: &'case str,
    operation: &'case str,
    body: serde_json::Value,
    named: Vec<&'case str>,
}

/// Every field-level refusal a handler of this service raises carries the one fixed code in
/// `Fields[].Message`, names the offending member in the sibling `Name`, and leaves the
/// human-readable account to the exception's own `Message`.
#[tokio::test]
async fn a_rejected_member_reports_the_fixed_validation_code() {
    let emulator = Emulator::new();
    let (pool_id, pool_arn) = emulator.pool().await;
    let configuration_set = member(
        &emulator
            .ok(
                "CreateConfigurationSet",
                serde_json::json!({"ConfigurationSetName": "field-code-probe-set"}),
            )
            .await,
        "ConfigurationSetName",
    );
    let protect_configuration = member(
        &emulator
            .ok("CreateProtectConfiguration", serde_json::json!({}))
            .await,
        "ProtectConfigurationId",
    );
    // A cursor this service DID issue, replayed once the lists it paged are gone, so its
    // offset is past the end of the result set it is replayed against.
    for name in ["field-code-probe-a", "field-code-probe-b"] {
        emulator
            .ok(
                "CreateOptOutList",
                serde_json::json!({"OptOutListName": name}),
            )
            .await;
    }
    let paged = emulator
        .ok("DescribeOptOutLists", serde_json::json!({"MaxResults": 1}))
        .await;
    let issued_cursor = member(&paged, "NextToken");
    for name in ["field-code-probe-a", "field-code-probe-b"] {
        emulator
            .ok(
                "DeleteOptOutList",
                serde_json::json!({"OptOutListName": name}),
            )
            .await;
    }

    let cases = vec![
        Refused {
            case: "a member absent while two-way messaging would be left on",
            operation: "UpdatePool",
            body: serde_json::json!({"PoolId": &pool_id, "TwoWayEnabled": true}),
            named: vec!["twoWayChannelArn"],
        },
        Refused {
            case: "the same member absent while self-managed opt-outs would be left on",
            operation: "UpdatePool",
            body: serde_json::json!({"PoolId": &pool_id, "SelfManagedOptOutsEnabled": true}),
            named: vec!["twoWayChannelArn"],
        },
        Refused {
            case: "two members that cannot be used together",
            operation: "DescribePools",
            body: serde_json::json!({"Owner": "SELF", "PoolIds": [&pool_id]}),
            named: vec!["Owner", "PoolIds"],
        },
        Refused {
            case: "a cursor this service never issued",
            operation: "DescribePools",
            body: serde_json::json!({"NextToken": "not-a-cursor-this-service-issued"}),
            named: vec!["NextToken"],
        },
        Refused {
            case: "a cursor past the end of the result set it is replayed against",
            operation: "DescribeOptOutLists",
            body: serde_json::json!({"NextToken": &issued_cursor}),
            named: vec!["NextToken"],
        },
        Refused {
            case: "an ARN that names no resource of this service",
            operation: "ListTagsForResource",
            body: serde_json::json!({"ResourceArn": "arn:aws:sms-voice:us-west-2:111111111111:"}),
            named: vec!["ResourceArn"],
        },
        Refused {
            case: "a document that is not a policy",
            operation: "PutResourcePolicy",
            body: serde_json::json!({"ResourceArn": &pool_arn, "Policy": "not a policy"}),
            named: vec!["Policy"],
        },
        Refused {
            case: "no member naming where events go",
            operation: "CreateEventDestination",
            body: serde_json::json!({
                "ConfigurationSetName": &configuration_set,
                "EventDestinationName": "field-code-probe-destination",
                "MatchingEventTypes": [EVENT_TYPE_VALUES[0]],
            }),
            named: vec![
                "CloudWatchLogsDestination",
                "KinesisFirehoseDestination",
                "SnsDestination",
            ],
        },
        Refused {
            case: "two members naming where events go",
            operation: "CreateEventDestination",
            body: serde_json::json!({
                "ConfigurationSetName": &configuration_set,
                "EventDestinationName": "field-code-probe-destination",
                "MatchingEventTypes": [EVENT_TYPE_VALUES[0]],
                "KinesisFirehoseDestination": {
                    "IamRoleArn": "arn:aws:iam::111111111111:role/field-code-probe",
                    "DeliveryStreamArn": "arn:aws:firehose:us-west-2:111111111111:deliverystream/probe",
                },
                "SnsDestination": {
                    "TopicArn": "arn:aws:sns:us-west-2:111111111111:field-code-probe",
                },
            }),
            named: vec!["KinesisFirehoseDestination", "SnsDestination"],
        },
        Refused {
            case: "a key no country answers for",
            operation: "UpdateProtectConfigurationCountryRuleSet",
            body: serde_json::json!({
                "ProtectConfigurationId": &protect_configuration,
                "NumberCapability": "SMS",
                "CountryRuleSetUpdates": {"ZZ": {"ProtectStatus": "BLOCK"}},
            }),
            named: vec!["countryRuleSetUpdates"],
        },
        Refused {
            case: "more filter values than a pattern preference takes",
            operation: "ListAvailablePhoneNumbers",
            body: serde_json::json!({
                "IsoCountryCode": INVENTORY_ISO_COUNTRY_CODE,
                "NumberType": INVENTORY_NUMBER_TYPE,
                "NumberCapabilities": ["SMS"],
                "NumberPreference": [{
                    "PreferenceType": ["Contains"],
                    "Filter": ["1206", "1207"],
                }],
            }),
            named: vec!["NumberPreference"],
        },
        Refused {
            case: "neither member carrying the document",
            operation: "CreateRegistrationAttachment",
            body: serde_json::json!({}),
            named: vec!["AttachmentBody", "AttachmentUrl"],
        },
    ];

    for refused in &cases {
        let case = refused.case;
        let (status, body) = emulator.call(refused.operation, refused.body.clone()).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled refusal, got {status} with {body}"
        );
        let expected: Vec<(String, String)> = refused
            .named
            .iter()
            .map(|name| ((*name).to_string(), MEMBER_IS_INVALID.to_string()))
            .collect();
        assert_eq!(
            fields(&body),
            expected,
            "case {case:?}: expected each rejected member to carry {MEMBER_IS_INVALID}, got {body}"
        );
        // The account of what happened travels in the exception's own members, so the
        // per-request detail is never what a client switching on the field code reads.
        let own_message = member(&body, "Message");
        assert!(
            own_message != MEMBER_IS_INVALID && !own_message.is_empty(),
            "case {case:?}: expected the exception's own Message to state the refusal, got \
             {own_message:?}"
        );
        assert!(
            !member(&body, "Reason").is_empty(),
            "case {case:?}: expected a ValidationExceptionReason, got {body}"
        );
    }
}
