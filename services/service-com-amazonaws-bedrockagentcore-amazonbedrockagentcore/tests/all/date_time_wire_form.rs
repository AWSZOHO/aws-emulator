// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM of this service's timestamp members.
//!
//! THE RULE: a timestamp member whose model declares `@timestampFormat("date-time")` — on
//! the member itself or on the timestamp shape it targets — is written to this service's
//! restJson1 wire as an RFC 3339 / ISO 8601 date-time STRING, never as the epoch-seconds
//! number the protocol defaults to; a timestamp member whose model declares no format keeps
//! that default. The form is a property of the MODEL, so it cannot depend on which of this
//! crate's response shapes someone hand-wrote a schema for: two members of one plane,
//! modelled alike, cannot go out in different forms.
//!
//! What this suite holds:
//!
//! * the catalog the shared correction is applied over
//!   (`crate::service::date_time_members::DATE_TIME_MEMBERS`) is re-derived from the shipped
//!   model file, so a model update that adds or drops such a member fails here rather than
//!   putting an instant on the wire in the wrong form;
//! * the payments plane answers end to end, over the shapes whose schema the DERIVE builds
//!   (`PaymentInstrument` on a create, `PaymentInstrumentSummary` in a listing) beside one
//!   whose schema is hand-written (`PaymentSession` on a create), so the rule is asserted
//!   across both renderings rather than only where it already held.
//!
//! Every instant this suite reads is parsed back with the same library an SDK's
//! deserializer uses, so what is asserted is that a date-time parser accepts the value —
//! not that it looks like one.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The shipped Smithy model, read from the crate's own directory rather than embedded, so
/// the catalog is checked against the model itself.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json"
);

/// The `roleArn` a payment manager is created with (source: smithy_query
/// query="operation" operation="CreatePaymentManager" on the control plane's model).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/AgentCorePayments";

/// The header the payments plane reads a caller's user id from.
const USER_ID_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Payments-User-Id";

/// A `paymentConnectorId` of the modelled form (length 12..211, pattern
/// `^([0-9a-z_][-]?){1,100}-[0-9a-z]{10}$`, source: smithy_query query="operation"
/// operation="CreatePaymentInstrument").
const CONNECTOR: &str = "connector-0123456789";

/// The only `PaymentInstrumentType` the model publishes (source: smithy_query query="shape"
/// shape="PaymentInstrumentType").
const INSTRUMENT_TYPE: &str = "EMBEDDED_CRYPTO_WALLET";

/// Every timestamp member this model declares, as `(member id, the format it declares or
/// `None`)` — derived from the model file itself, member by member: a member may declare the
/// format, otherwise it inherits whatever the timestamp shape it targets declares.
///
/// A list's `member` and a map's `value` are read as well as a structure's and a union's
/// members, because the codec resolves the form from whatever member schema it is at: a
/// `list<DateTimestamp>` would carry the format on the id `<List>$member`.
fn modelled_timestamp_members() -> Vec<(String, Option<String>)> {
    let text = std::fs::read_to_string(MODEL_PATH).expect("the crate's Smithy model is readable");
    let model: Value = serde_json::from_str(&text).expect("the crate's Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes")
        .clone();
    let mut members = Vec::new();
    for (shape_id, shape) in &shapes {
        let mut declared: Vec<(&str, &Value)> = shape
            .get("members")
            .and_then(Value::as_object)
            .map(|members| {
                members
                    .iter()
                    .map(|(name, definition)| (name.as_str(), definition))
                    .collect()
            })
            .unwrap_or_default();
        for collection in ["member", "value"] {
            if let Some(definition) = shape.get(collection) {
                declared.push((collection, definition));
            }
        }
        for (member, definition) in declared {
            let target = definition["target"].as_str().unwrap_or_default();
            let targets_timestamp = target == "smithy.api#Timestamp"
                || shapes
                    .get(target)
                    .is_some_and(|target| target["type"] == "timestamp");
            if !targets_timestamp {
                continue;
            }
            let format = definition
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#timestampFormat"))
                .or_else(|| {
                    shapes
                        .get(target)
                        .and_then(|target| target.get("traits"))
                        .and_then(|traits| traits.get("smithy.api#timestampFormat"))
                })
                .and_then(Value::as_str)
                .map(str::to_string);
            members.push((format!("{shape_id}${member}"), format));
        }
    }
    members
}

/// The service names EXACTLY the members its model gives the `date-time` form, and names
/// none of the timestamp members the model leaves on the protocol's own form. Derived from
/// the model file, so a model that gains or loses such a member fails this rather than
/// silently answering an instant in the wrong form.
#[test]
fn the_service_names_exactly_the_date_time_members_its_model_declares() {
    let members = modelled_timestamp_members();
    assert!(
        !members.is_empty(),
        "case \"the model\": this model declares timestamp members, so the derivation must \
         find some"
    );

    let named: BTreeSet<&str> = agentcore::service::date_time_members::DATE_TIME_MEMBERS
        .iter()
        .copied()
        .collect();
    let declared_date_time: BTreeSet<&str> = members
        .iter()
        .filter(|(_, format)| format.as_deref() == Some("date-time"))
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(
        named, declared_date_time,
        "case \"date-time members\": the service must name exactly the members the model \
         gives the date-time form; it names {named:?} and the model gives it to \
         {declared_date_time:?}"
    );

    // This model declares both forms, so the catalog has to be selective: every other
    // timestamp member keeps the protocol's own epoch-seconds form.
    let other_form: BTreeSet<&str> = members
        .iter()
        .filter(|(_, format)| format.as_deref() != Some("date-time"))
        .map(|(id, _)| id.as_str())
        .collect();
    assert!(
        !other_form.is_empty(),
        "case \"other members\": this model declares timestamp members with no date-time \
         format too, so the catalog must be selective"
    );
    let overlap: Vec<&&str> = other_form.intersection(&named).collect();
    assert!(
        overlap.is_empty(),
        "case \"other members\": a member the model does not give the date-time form must \
         not be named by the service, found {overlap:?}"
    );
}

/// The emulator, with request authentication off so a test signs nothing. The AgentCore
/// CONTROL plane is mounted beside this service because it owns payment managers.
async fn emulator() -> (MultiServiceRouter, String) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(engine));
    let manager = create_payment_manager(&router, "instants").await;
    (router, manager)
}

/// Send one request of the payments plane, with the user header when a case carries one.
async fn send(
    router: &MultiServiceRouter,
    path: &str,
    body: Value,
    user_id: Option<&str>,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json");
    if let Some(user_id) = user_id {
        request = request.header(USER_ID_HEADER, user_id);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Create one payment manager through the control plane and return the `paymentManagerArn`
/// it minted: `CreatePaymentManager` is `POST /payments/managers`, answering 202.
async fn create_payment_manager(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "/payments/managers",
        json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN}),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "the fixture payment manager must be created, got {status} with {created:?}"
    );
    created["paymentManagerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePaymentManager reported no ARN: {created:?}"))
        .to_string()
}

/// The details of an embedded crypto wallet, as `PaymentInstrumentDetails` models them
/// (source: smithy_query query="closure" operation="CreatePaymentInstrument").
fn wallet(network: &str, account: Value) -> Value {
    json!({"embeddedCryptoWallet": {"network": network, "linkedAccounts": [account]}})
}

/// The instant `value` names, read the way an SDK's deserializer reads a
/// `@timestampFormat("date-time")` member: the value must be a JSON STRING an RFC 3339
/// parser accepts. `case` and `member` name the row in the failure.
fn date_time(case: &str, member: &str, value: &Value) -> aws_smithy_types::DateTime {
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {member} as an RFC 3339 date-time string \
             (@timestampFormat(\"date-time\")), got {value:?}"
        )
    });
    aws_smithy_types::DateTime::from_str(text, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {member} to parse as a date-time, got {text:?}: {error}")
        })
}

/// Every instant the payments plane reports for a member this model gives the `date-time`
/// form is an RFC 3339 string — on the shapes whose schema the derive builds
/// (`PaymentInstrument`, `PaymentInstrumentSummary`) exactly as on the one whose schema is
/// hand-written (`PaymentSession`) — and the listing reports the very instants the create
/// did.
#[tokio::test]
async fn every_date_time_member_of_the_payments_plane_is_an_rfc_3339_string() {
    let (router, manager) = emulator().await;

    // One row per shape of linked account the wallet union admits, with and without the
    // user the instrument belongs to: the rule is about the MEMBER, so the row's content is
    // what varies.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "an email-linked wallet belonging to no user",
            wallet(
                "ETHEREUM",
                json!({"email": {"emailAddress": "wallet.owner@example.com"}}),
            ),
            None,
        ),
        (
            "an sms-linked wallet belonging to a user",
            wallet("SOLANA", json!({"sms": {"phoneNumber": "+14155550123"}})),
            Some("user-with-a-phone"),
        ),
        (
            "a jwt-linked wallet belonging to a user",
            wallet(
                "ETHEREUM",
                json!({"developerJwt": {"kid": "key-1", "sub": "subject-1"}}),
            ),
            Some("jwt-user"),
        ),
    ];

    for (case, details, user_id) in cases {
        let (status, created) = send(
            &router,
            "/payments/createPaymentInstrument",
            json!({
                "paymentManagerArn": manager,
                "paymentConnectorId": CONNECTOR,
                "paymentInstrumentType": INSTRUMENT_TYPE,
                "paymentInstrumentDetails": details,
            }),
            user_id,
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreatePaymentInstrument must answer 201, got {status} with \
             {created:?}"
        );
        let instrument = &created["paymentInstrument"];
        // `PaymentInstrument$createdAt` / `$updatedAt` target `DateTimestamp`, which carries
        // `@timestampFormat("date-time")` (source: smithy_query query="shape"
        // shape="PaymentInstrument").
        let created_at = date_time(case, "paymentInstrument.createdAt", &instrument["createdAt"]);
        let updated_at = date_time(case, "paymentInstrument.updatedAt", &instrument["updatedAt"]);
        assert_eq!(
            created_at, updated_at,
            "case {case:?}: nothing has changed the instrument, so the two instants agree; \
             got {created_at:?} and {updated_at:?}"
        );

        let instrument_id = instrument["paymentInstrumentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reported no id: {created:?}"))
            .to_string();

        // The listing reports the SAME record through `PaymentInstrumentSummary`, whose two
        // instants target the same timestamp shape.
        let (list_status, listed) = send(
            &router,
            "/payments/listPaymentInstruments",
            json!({"paymentManagerArn": manager, "paymentConnectorId": CONNECTOR}),
            user_id,
        )
        .await;
        assert_eq!(
            list_status, 200,
            "case {case:?}: ListPaymentInstruments must answer 200, got {list_status} with \
             {listed:?}"
        );
        let summary = listed["paymentInstruments"]
            .as_array()
            .and_then(|page| {
                page.iter().find(|summary| {
                    summary["paymentInstrumentId"].as_str() == Some(instrument_id.as_str())
                })
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: the created instrument must be listed, got {listed:?}")
            });
        let listed_created = date_time(
            case,
            "paymentInstrumentSummary.createdAt",
            &summary["createdAt"],
        );
        let _ = date_time(
            case,
            "paymentInstrumentSummary.updatedAt",
            &summary["updatedAt"],
        );
        assert_eq!(
            listed_created, created_at,
            "case {case:?}: the listing must report the instant the create did, got \
             {listed_created:?} for {created_at:?}"
        );
    }

    // The same rule on the shape whose schema this crate writes by hand: a payment session's
    // `createdAt` / `updatedAt` target the same `DateTimestamp`, so the two renderings agree
    // about the form.
    let case = "a payment session";
    let (status, session) = send(
        &router,
        "/payments/createPaymentSession",
        json!({
            "paymentManagerArn": manager,
            "expiryTimeInMinutes": 15,
            "limits": {"maxSpendAmount": {"value": "10.00", "currency": "USD"}},
        }),
        Some("session-user"),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreatePaymentSession must answer 201, got {status} with {session:?}"
    );
    let session = &session["paymentSession"];
    let created_at = date_time(case, "paymentSession.createdAt", &session["createdAt"]);
    let updated_at = date_time(case, "paymentSession.updatedAt", &session["updatedAt"]);
    assert_eq!(
        created_at, updated_at,
        "case {case:?}: nothing has changed the session, so the two instants agree; got \
         {created_at:?} and {updated_at:?}"
    );
}
