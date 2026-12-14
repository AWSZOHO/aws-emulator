// SPDX-License-Identifier: CC0-1.0

//! `CreateQuickConnect` and the read behind it, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The rule under test: a member whose modelled `@pattern` the snapshot spells with a
//! SECOND escaping level asks for a literal backslash and admits no value of the documented
//! form, so this service withholds that expression from the request-boundary constraint walk
//! and applies the expression the model publishes itself, refusing a value outside it with
//! its own modelled `InvalidParameterException` naming the member. Here that member is
//! `com.amazonaws.connect#PhoneNumber` one structure DOWN, inside
//! `QuickConnectConfig.PhoneConfig`, which is why the whole nested chain is declared by hand
//! (`src/ops/types/quick_connect_boundary.rs`).
//!
//! Each rule is asserted over a TABLE of inputs rather than one recorded call:
//!
//! * every number the published E.164 expression admits is CREATED — whatever its length
//!   inside the published bound and whatever the length of its calling code — and reads back
//!   through `DescribeQuickConnect` exactly as it was sent, with its `LastModifiedTime` of
//!   the form the API expresses (epoch seconds, at most the millisecond);
//! * every value that expression does not admit is refused HTTP 400
//!   `InvalidParameterException` naming the member, for each way a value can fail that form,
//!   including both sides of the fourteen-digit bound;
//! * each `QuickConnectType` the model declares round-trips with its own destination member,
//!   and a type whose destination member is absent is refused naming that member;
//! * a `Name` already taken inside the instance is the modelled 409, and an instance this
//!   account does not hold is the service's one not-found sentence;
//! * a quick connect `DeleteQuickConnect` drops is gone from the read behind it — the
//!   delete is observable, a second delete is the same missing resource, and the name the
//!   record held is free for another create;
//! * the hand-written boundary declarations carry exactly the members the snapshot declares
//!   for their shapes, so a refreshed model that adds a member fails here rather than
//!   silently dropping it.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::service::types_local::{
    BOUNDARY_CREATE_QUICK_CONNECT_INPUT_SCHEMA, BOUNDARY_PHONE_NUMBER_QUICK_CONNECT_CONFIG_SCHEMA,
    BOUNDARY_QUICK_CONNECT_CONFIG_SCHEMA,
};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    PHONE_NUMBER_PARAMETER, QUICK_CONNECT_DESTINATIONS, TRANSFER_DESTINATION_SEGMENT,
};

use super::harness::{connect_managed, looks_like_a_uuid, Answer, Connect, ABSENT_ID};

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the declarations are checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-connect-amazonconnectservice.json"
));

/// The quick-connect calls this suite drives, on the shared fixture.
impl Connect {
    /// `CreateQuickConnect`: `PUT /quick-connects/{InstanceId}`.
    async fn create_quick_connect(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer("PUT", &format!("/quick-connects/{instance_id}"), Some(body))
            .await
    }

    /// `DescribeQuickConnect`: `GET /quick-connects/{InstanceId}/{QuickConnectId}`.
    async fn describe_quick_connect(&self, instance_id: &str, quick_connect_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/quick-connects/{instance_id}/{quick_connect_id}"),
            None,
        )
        .await
    }

    /// `DeleteQuickConnect`: `DELETE /quick-connects/{InstanceId}/{QuickConnectId}`.
    async fn delete_quick_connect(&self, instance_id: &str, quick_connect_id: &str) -> Answer {
        self.send_answer(
            "DELETE",
            &format!("/quick-connects/{instance_id}/{quick_connect_id}"),
            None,
        )
        .await
    }
}

/// The sentence this service states for a member whose value it cannot read
/// (`crate::state::invalid_parameter`).
fn invalid_parameter_message(member: &str) -> String {
    format!("Invalid parameter: {member}")
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// A `CreateQuickConnect` body for an External (PHONE_NUMBER) destination.
fn phone_destination(name: &str, number: &str) -> Value {
    json!({
        "Name": name,
        "QuickConnectConfig": {
            "QuickConnectType": "PHONE_NUMBER",
            "PhoneConfig": { "PhoneNumber": number },
        },
    })
}

/// The member names the snapshot declares for `shape`.
fn snapshot_members(shape: &str) -> Vec<String> {
    let model: Value = serde_json::from_str(SNAPSHOT).expect("the model snapshot parses");
    model["shapes"][shape]["members"]
        .as_object()
        .unwrap_or_else(|| panic!("the snapshot declares members on {shape}"))
        .keys()
        .cloned()
        .collect()
}

#[test]
fn the_hand_written_boundary_declarations_cover_the_snapshot_member_lists() {
    let cases: [(&str, &str, Vec<String>); 3] = [
        (
            "CreateQuickConnectRequest",
            "com.amazonaws.connect#CreateQuickConnectRequest",
            BOUNDARY_CREATE_QUICK_CONNECT_INPUT_SCHEMA
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .map(str::to_string)
                .collect(),
        ),
        (
            "QuickConnectConfig",
            "com.amazonaws.connect#QuickConnectConfig",
            BOUNDARY_QUICK_CONNECT_CONFIG_SCHEMA
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .map(str::to_string)
                .collect(),
        ),
        (
            "PhoneNumberQuickConnectConfig",
            "com.amazonaws.connect#PhoneNumberQuickConnectConfig",
            BOUNDARY_PHONE_NUMBER_QUICK_CONNECT_CONFIG_SCHEMA
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .map(str::to_string)
                .collect(),
        ),
    ];
    for (case, shape, mut declared) in cases {
        let mut modelled = snapshot_members(shape);
        declared.sort();
        modelled.sort();
        assert_eq!(
            declared, modelled,
            "case {case:?}: the hand-written declaration must carry exactly the members \
             {shape} declares; declared {declared:?}, modelled {modelled:?}"
        );
    }
}

#[tokio::test]
async fn every_number_the_published_expression_admits_is_created_and_read_back() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("quick-connect-phone"))
        .await;

    // The rows differ along what the published expression generalises over: the length of
    // the calling code and the digit count, at both ends of its one-to-fourteen bound.
    let numbers: Vec<(&str, String)> = vec![
        ("the shortest published number", "+12".to_string()),
        ("a north-american number", "+12065550177".to_string()),
        ("a two-digit calling code", "+442071838750".to_string()),
        ("a three-digit calling code", "+35311234567".to_string()),
        ("the longest published number", format!("+9{}", "8".repeat(14))),
    ];
    let mut minted: Vec<String> = Vec::new();
    for (index, (case, number)) in numbers.iter().enumerate() {
        let name = format!("external-{index}");
        let created = connect
            .create_quick_connect(&instance_id, phone_destination(&name, number))
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?} ({number:?}): expected HTTP 200, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["QuickConnectId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a QuickConnectId, got {}", created.body)
            })
            .to_string();
        let arn = created.body["QuickConnectARN"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a QuickConnectARN, got {}",
                    created.body
                )
            })
            .to_string();
        assert!(
            looks_like_a_uuid(&id),
            "case {case:?}: expected an identifier of the minted form, got {id:?}"
        );
        assert_eq!(
            arn,
            format!("{instance_arn}/{TRANSFER_DESTINATION_SEGMENT}/{id}"),
            "case {case:?}: expected the instance's ARN plus the transfer destination, \
             got {arn:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: expected a fresh identifier, got {id:?} again"
        );
        minted.push(id.clone());

        // The round trip: what the create persisted is what the read reports, the number
        // included, and reading it twice reports the same thing.
        for pass in ["first read", "second read"] {
            let read = connect.describe_quick_connect(&instance_id, &id).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} ({pass}): expected HTTP 200, got {} {}",
                read.status,
                message_of(&read)
            );
            let quick_connect = &read.body["QuickConnect"];
            assert_eq!(
                quick_connect["QuickConnectId"].as_str(),
                Some(id.as_str()),
                "case {case:?} ({pass}): expected the created id, got {quick_connect}"
            );
            assert_eq!(
                quick_connect["QuickConnectARN"].as_str(),
                Some(arn.as_str()),
                "case {case:?} ({pass}): expected the created ARN, got {quick_connect}"
            );
            assert_eq!(
                quick_connect["Name"].as_str(),
                Some(name.as_str()),
                "case {case:?} ({pass}): expected the created name, got {quick_connect}"
            );
            assert_eq!(
                quick_connect["QuickConnectConfig"]["QuickConnectType"].as_str(),
                Some("PHONE_NUMBER"),
                "case {case:?} ({pass}): expected the created type, got {quick_connect}"
            );
            assert_eq!(
                quick_connect["QuickConnectConfig"]["PhoneConfig"]["PhoneNumber"].as_str(),
                Some(number.as_str()),
                "case {case:?} ({pass}): expected the number as sent, got {quick_connect}"
            );
            // The instant the read reports is of the form the API expresses: epoch
            // seconds carrying at most the millisecond, never the host clock's finer
            // reading. The instant ITSELF is whenever the create ran; only its form is
            // asserted here.
            let last_modified = &quick_connect["LastModifiedTime"];
            let rendered = last_modified.to_string();
            let fractional_digits = rendered
                .split_once('.')
                .map_or(0, |(_, digits)| digits.len());
            assert!(
                last_modified.is_number() && fractional_digits <= 3,
                "case {case:?} ({pass}): expected an epoch-seconds timestamp of at most \
                 millisecond precision, got {rendered}"
            );
        }
    }
}

#[tokio::test]
async fn a_number_the_published_expression_refuses_names_the_member() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("quick-connect-malformed"))
        .await;

    // Every way a value can fail the published form, including one digit past its bound:
    // each is the modelled client-input refusal NAMING the member, never the framework's
    // constraint envelope and never a 501.
    let malformed: Vec<(&str, String)> = vec![
        ("no leading plus", "12065550177".to_string()),
        ("a zero leading digit", "+02065550177".to_string()),
        ("the plus alone", "+".to_string()),
        ("one digit", "+1".to_string()),
        (
            "one digit past the published bound",
            format!("+9{}", "8".repeat(15)),
        ),
        ("grouped with hyphens", "+1-206-555-0177".to_string()),
        ("grouped with spaces", "+1 206 555 0177".to_string()),
        ("a letter among the digits", "+1206555017x".to_string()),
        ("empty", String::new()),
        ("trailing text", "+12065550177 ext 9".to_string()),
    ];
    for (index, (case, number)) in malformed.iter().enumerate() {
        let answer = connect
            .create_quick_connect(
                &instance_id,
                phone_destination(&format!("refused-{index}"), number),
            )
            .await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?} ({number:?}): expected HTTP 400, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "InvalidParameterException",
            "case {case:?} ({number:?}): expected the modelled InvalidParameterException, \
             got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            invalid_parameter_message(PHONE_NUMBER_PARAMETER),
            "case {case:?} ({number:?}): expected the refusal to name the member"
        );
    }
}

#[tokio::test]
async fn each_modelled_type_round_trips_with_its_own_destination_member() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("quick-connect-types"))
        .await;

    // One row per `QuickConnectType` the model declares, each carrying the destination
    // member the model documents as required for it.
    let destinations: Vec<(&str, Value)> = vec![
        (
            "USER",
            json!({ "UserId": ABSENT_ID, "ContactFlowId": ABSENT_ID }),
        ),
        (
            "QUEUE",
            json!({ "QueueId": ABSENT_ID, "ContactFlowId": ABSENT_ID }),
        ),
        ("PHONE_NUMBER", json!({ "PhoneNumber": "+12065550177" })),
        ("FLOW", json!({ "ContactFlowId": ABSENT_ID })),
    ];
    for (quick_connect_type, destination) in &destinations {
        let member = QUICK_CONNECT_DESTINATIONS
            .iter()
            .find(|(declared, _)| declared == quick_connect_type)
            .map(|(_, member)| *member)
            .unwrap_or_else(|| panic!("case {quick_connect_type:?}: a destination member"));
        let config = {
            let mut members = serde_json::Map::new();
            members.insert(
                "QuickConnectType".to_string(),
                json!(quick_connect_type),
            );
            members.insert(member.to_string(), destination.clone());
            Value::Object(members)
        };
        let created = connect
            .create_quick_connect(
                &instance_id,
                json!({
                    "Name": format!("destination-{quick_connect_type}"),
                    "Description": "a transfer destination",
                    "QuickConnectConfig": config,
                }),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "case {quick_connect_type:?}: expected HTTP 200, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["QuickConnectId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {quick_connect_type:?}: expected a QuickConnectId, got {}",
                    created.body
                )
            })
            .to_string();
        let read = connect.describe_quick_connect(&instance_id, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {quick_connect_type:?}: expected HTTP 200 reading it back, got {} {}",
            read.status,
            message_of(&read)
        );
        assert_eq!(
            read.body["QuickConnect"]["QuickConnectConfig"],
            config,
            "case {quick_connect_type:?}: expected the configuration as created, got {}",
            read.body["QuickConnect"]
        );
        assert_eq!(
            read.body["QuickConnect"]["Description"].as_str(),
            Some("a transfer destination"),
            "case {quick_connect_type:?}: expected the description as created, got {}",
            read.body["QuickConnect"]
        );
    }

    // A type whose own destination member is absent describes nothing to transfer to, and
    // is refused naming that member — one row per modelled type.
    for (quick_connect_type, member) in QUICK_CONNECT_DESTINATIONS {
        let answer = connect
            .create_quick_connect(
                &instance_id,
                json!({
                    "Name": format!("no-destination-{quick_connect_type}"),
                    "QuickConnectConfig": { "QuickConnectType": quick_connect_type },
                }),
            )
            .await;
        assert_eq!(
            answer.status,
            400,
            "case {quick_connect_type:?}: expected HTTP 400, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "InvalidParameterException",
            "case {quick_connect_type:?}: expected the modelled InvalidParameterException, \
             got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            invalid_parameter_message(member),
            "case {quick_connect_type:?}: expected the refusal to name {member}"
        );
    }
}

#[tokio::test]
async fn a_name_already_taken_is_the_modelled_conflict() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("quick-connect-conflict"))
        .await;

    // The rule holds for the name whatever the destination the second create names, so the
    // rows differ in the configuration while keeping the name.
    let name = "the-taken-name";
    let first = connect
        .create_quick_connect(&instance_id, phone_destination(name, "+12065550177"))
        .await;
    assert_eq!(
        first.status,
        200,
        "case \"the first create\": expected HTTP 200, got {} {}",
        first.status,
        message_of(&first)
    );
    let repeats: Vec<(&str, Value)> = vec![
        (
            "the same destination",
            phone_destination(name, "+12065550177"),
        ),
        (
            "another number",
            phone_destination(name, "+442071838750"),
        ),
        (
            "another type",
            json!({
                "Name": name,
                "QuickConnectConfig": {
                    "QuickConnectType": "FLOW",
                    "FlowConfig": { "ContactFlowId": ABSENT_ID },
                },
            }),
        ),
    ];
    for (case, body) in repeats {
        let answer = connect.create_quick_connect(&instance_id, body).await;
        assert_eq!(
            answer.status,
            409,
            "case {case:?}: expected HTTP 409, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "DuplicateResourceException",
            "case {case:?}: expected the modelled DuplicateResourceException, got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            format!("A quick connect with name {name} already exists in Amazon Connect"),
            "case {case:?}: expected the conflict to name the taken name"
        );
    }

    // The name is taken inside ITS instance only: another instance takes the same name.
    let (other_instance, _other_arn) = connect
        .create_instance(connect_managed("quick-connect-conflict-other"))
        .await;
    let elsewhere = connect
        .create_quick_connect(&other_instance, phone_destination(name, "+12065550177"))
        .await;
    assert_eq!(
        elsewhere.status,
        200,
        "case \"the same name in another instance\": expected HTTP 200, got {} {}",
        elsewhere.status,
        message_of(&elsewhere)
    );
}

#[tokio::test]
async fn a_label_or_a_resource_the_account_does_not_hold_is_refused_per_class() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("quick-connect-refusals"))
        .await;
    let created = connect
        .create_quick_connect(&instance_id, phone_destination("addressed", "+12065550177"))
        .await;
    let id = created.body["QuickConnectId"]
        .as_str()
        .unwrap_or_else(|| panic!("a QuickConnectId, got {}", created.body))
        .to_string();

    // A path label that is not an identifier of the minted form is a client-input fault
    // naming the label, whatever the store holds — never the framework's constraint
    // envelope for the label's `@length`.
    let labels: Vec<(&str, String, &str)> = vec![
        ("a one-character instance label", "-".to_string(), "InstanceId"),
        ("a non-identifier instance label", "not-an-id".to_string(), "InstanceId"),
        (
            "an instance label past the modelled maximum",
            "a".repeat(200),
            "InstanceId",
        ),
    ];
    for (case, label, member) in labels {
        let answer = connect.create_quick_connect(&label, phone_destination("x", "+12065550177")).await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "InvalidParameterException",
            "case {case:?}: expected the modelled InvalidParameterException, got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            invalid_parameter_message(member),
            "case {case:?}: expected the refusal to name {member}"
        );
    }

    // An identifier of the right FORM that names nothing is a missing resource, in this
    // service's one not-found sentence — the same words whether the instance or the quick
    // connect inside it is what resolved to nothing.
    let missing: Vec<(&str, String, String)> = vec![
        (
            "an unknown instance on the create",
            format!("/quick-connects/{ABSENT_ID}"),
            "PUT".to_string(),
        ),
        (
            "an unknown instance on the read",
            format!("/quick-connects/{ABSENT_ID}/{id}"),
            "GET".to_string(),
        ),
        (
            "an unknown quick connect on the read",
            format!("/quick-connects/{instance_id}/{ABSENT_ID}"),
            "GET".to_string(),
        ),
    ];
    for (case, uri, method) in missing {
        let body = (method == "PUT").then(|| phone_destination("x", "+12065550177"));
        let answer = connect.send_answer(&method, &uri, body).await;
        assert_eq!(
            answer.status,
            404,
            "case {case:?}: expected HTTP 404, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled ResourceNotFoundException, got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            super::harness::RESOURCE_NOT_FOUND,
            "case {case:?}: expected this service's one not-found sentence"
        );
    }

    // A read of a quick connect of ANOTHER instance resolves nothing: the identifier is
    // scoped to the instance that holds it.
    let (other_instance, _other_arn) = connect
        .create_instance(connect_managed("quick-connect-refusals-other"))
        .await;
    let crossed = connect.describe_quick_connect(&other_instance, &id).await;
    assert_eq!(
        crossed.status,
        404,
        "case \"a quick connect of another instance\": expected HTTP 404, got {} {}",
        crossed.status,
        message_of(&crossed)
    );
}

#[tokio::test]
async fn a_deleted_quick_connect_is_gone_from_the_read_and_frees_its_name() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("quick-connect-delete"))
        .await;

    // The rule holds for every quick connect the create admits, so the rows differ along
    // what the delete does not depend on: the destination the quick connect names.
    let destinations: Vec<(&str, Value)> = vec![
        ("PHONE_NUMBER", json!({ "PhoneNumber": "+12065550177" })),
        ("FLOW", json!({ "ContactFlowId": ABSENT_ID })),
        (
            "USER",
            json!({ "UserId": ABSENT_ID, "ContactFlowId": ABSENT_ID }),
        ),
        (
            "QUEUE",
            json!({ "QueueId": ABSENT_ID, "ContactFlowId": ABSENT_ID }),
        ),
    ];
    for (quick_connect_type, destination) in destinations {
        let member = QUICK_CONNECT_DESTINATIONS
            .iter()
            .find(|(declared, _)| *declared == quick_connect_type)
            .map(|(_, member)| *member)
            .unwrap_or_else(|| panic!("case {quick_connect_type:?}: a destination member"));
        let name = format!("deleted-{quick_connect_type}");
        let config = {
            let mut members = serde_json::Map::new();
            members.insert("QuickConnectType".to_string(), json!(quick_connect_type));
            members.insert(member.to_string(), destination);
            Value::Object(members)
        };
        let body = json!({
            "Name": name,
            "QuickConnectConfig": config,
        });
        let created = connect.create_quick_connect(&instance_id, body.clone()).await;
        assert_eq!(
            created.status,
            200,
            "case {quick_connect_type:?}: expected HTTP 200 creating it, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["QuickConnectId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {quick_connect_type:?}: expected a QuickConnectId, got {}",
                    created.body
                )
            })
            .to_string();
        let read = connect.describe_quick_connect(&instance_id, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {quick_connect_type:?}: expected HTTP 200 reading it before the delete, \
             got {} {}",
            read.status,
            message_of(&read)
        );

        let deleted = connect.delete_quick_connect(&instance_id, &id).await;
        assert_eq!(
            deleted.status,
            200,
            "case {quick_connect_type:?}: expected HTTP 200 deleting it, got {} {}",
            deleted.status,
            message_of(&deleted)
        );

        // The delete is OBSERVABLE: the read behind it resolves nothing, in this service's
        // one not-found sentence, and it answers the same way however often it is asked.
        for pass in ["first read", "second read"] {
            let gone = connect.describe_quick_connect(&instance_id, &id).await;
            assert_eq!(
                gone.status,
                404,
                "case {quick_connect_type:?} ({pass}): expected HTTP 404 after the delete, \
                 got {} {}",
                gone.status,
                message_of(&gone)
            );
            assert_eq!(
                gone.error_code, "ResourceNotFoundException",
                "case {quick_connect_type:?} ({pass}): expected the modelled \
                 ResourceNotFoundException, got {:?} {}",
                gone.error_code,
                message_of(&gone)
            );
            assert_eq!(
                message_of(&gone),
                super::harness::RESOURCE_NOT_FOUND,
                "case {quick_connect_type:?} ({pass}): expected this service's one \
                 not-found sentence"
            );
        }

        // A second delete addresses a quick connect the instance no longer holds, which is
        // the same missing resource the read reports.
        let again = connect.delete_quick_connect(&instance_id, &id).await;
        assert_eq!(
            again.status,
            404,
            "case {quick_connect_type:?}: expected HTTP 404 deleting it twice, got {} {}",
            again.status,
            message_of(&again)
        );
        assert_eq!(
            again.error_code, "ResourceNotFoundException",
            "case {quick_connect_type:?}: expected the modelled ResourceNotFoundException, \
             got {:?} {}",
            again.error_code,
            message_of(&again)
        );

        // The name the deleted quick connect held is free again: a create that was the
        // modelled conflict while it existed now mints a quick connect of its own.
        let remade = connect.create_quick_connect(&instance_id, body).await;
        assert_eq!(
            remade.status,
            200,
            "case {quick_connect_type:?}: expected HTTP 200 creating the name again, \
             got {} {}",
            remade.status,
            message_of(&remade)
        );
        let remade_id = remade.body["QuickConnectId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {quick_connect_type:?}: expected a QuickConnectId, got {}",
                    remade.body
                )
            })
            .to_string();
        assert_ne!(
            remade_id, id,
            "case {quick_connect_type:?}: expected a fresh identifier for the new quick \
             connect, got the deleted one again"
        );
        let reread = connect
            .describe_quick_connect(&instance_id, &remade_id)
            .await;
        assert_eq!(
            reread.body["QuickConnect"]["Name"].as_str(),
            Some(name.as_str()),
            "case {quick_connect_type:?}: expected the remade quick connect to carry the \
             name, got {}",
            reread.body["QuickConnect"]
        );
    }
}

#[tokio::test]
async fn a_delete_of_a_label_or_a_resource_the_account_does_not_hold_is_refused_per_class() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("quick-connect-delete-refusals"))
        .await;
    let created = connect
        .create_quick_connect(&instance_id, phone_destination("addressed", "+12065550177"))
        .await;
    let id = created.body["QuickConnectId"]
        .as_str()
        .unwrap_or_else(|| panic!("a QuickConnectId, got {}", created.body))
        .to_string();

    // A path label that is not an identifier of the minted form is a client-input fault
    // naming the label, whatever the store holds.
    let labels: Vec<(&str, String, String, &str)> = vec![
        (
            "a non-identifier instance label",
            "not-an-id".to_string(),
            id.clone(),
            "InstanceId",
        ),
        (
            "a one-character instance label",
            "-".to_string(),
            id.clone(),
            "InstanceId",
        ),
        (
            "a non-identifier quick-connect label",
            instance_id.clone(),
            "not-an-id".to_string(),
            "QuickConnectId",
        ),
        (
            "a quick-connect label past the minted form",
            instance_id.clone(),
            format!("{id}-extra"),
            "QuickConnectId",
        ),
    ];
    for (case, instance_label, quick_connect_label, member) in labels {
        let answer = connect
            .delete_quick_connect(&instance_label, &quick_connect_label)
            .await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "InvalidParameterException",
            "case {case:?}: expected the modelled InvalidParameterException, got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            invalid_parameter_message(member),
            "case {case:?}: expected the refusal to name {member}"
        );
    }

    // An identifier of the right FORM that names nothing is a missing resource — including
    // a quick connect of ANOTHER instance, because the identifier is scoped to the instance
    // that holds it, and the resource it does not name is left where it is.
    let (other_instance, _other_arn) = connect
        .create_instance(connect_managed("quick-connect-delete-refusals-other"))
        .await;
    let missing: Vec<(&str, String, String)> = vec![
        (
            "an unknown instance",
            ABSENT_ID.to_string(),
            id.clone(),
        ),
        (
            "an unknown quick connect",
            instance_id.clone(),
            ABSENT_ID.to_string(),
        ),
        (
            "a quick connect of another instance",
            other_instance.clone(),
            id.clone(),
        ),
    ];
    for (case, instance_label, quick_connect_label) in missing {
        let answer = connect
            .delete_quick_connect(&instance_label, &quick_connect_label)
            .await;
        assert_eq!(
            answer.status,
            404,
            "case {case:?}: expected HTTP 404, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled ResourceNotFoundException, got {:?} {}",
            answer.error_code,
            message_of(&answer)
        );
        assert_eq!(
            message_of(&answer),
            super::harness::RESOURCE_NOT_FOUND,
            "case {case:?}: expected this service's one not-found sentence"
        );
    }

    // None of those refusals touched the quick connect they addressed.
    let read = connect.describe_quick_connect(&instance_id, &id).await;
    assert_eq!(
        read.status,
        200,
        "case \"the addressed quick connect\": expected it to survive every refused \
         delete, got {} {}",
        read.status,
        message_of(&read)
    );
}
