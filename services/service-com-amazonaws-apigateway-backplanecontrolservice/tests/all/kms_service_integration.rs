// SPDX-License-Identifier: CC0-1.0

//! What a deployed method whose `AWS` integration names an AWS KMS key action answers, end to
//! end over the wire.
//!
//! RULE: an `AWS` integration "integrat[es] the API method request with an AWS service action"
//! (`IntegrationType`), named by its `uri`
//! (`arn:aws:apigateway:{region}:{subdomain}:action/{service_api}`, `Integration$uri`), so a
//! method whose `uri` names an action of a JSON-RPC api this emulator serves is served by MAKING
//! that call against the service that owns the resource — the rendered request template as the
//! operation's input document, its operation in the `X-Amz-Target` header — and the method
//! response carries what that service answered, mapped by the integration response the answer's
//! status selects. Nothing of the answer is invented and nothing is held open: a call the service
//! serves is answered with what it computed, and one it refuses with its own refusal.
//!
//! The rows differ along what the rule generalises over: the ENCRYPTION CONTEXT the decrypting
//! call presents (the one the ciphertext was sealed under, the same entries in another order,
//! one entry's value changed, a subset, a superset, none at all), the ACTION the `uri` names
//! (the sealing call as well as the opening one), and the role the call is made under (one the
//! account's policies allow the action for, and one they do not). The encryption-context rule
//! itself is the key service's — a ciphertext opens only under the context it was sealed with —
//! and this suite's subject is that a method fronting it ANSWERS, both ways, within the request.
//!
//! Every success is backed by the owning service: the ciphertext the sealing method answers with
//! is opened by that service's own `Decrypt` afterwards, so what the stage reported is a real
//! call and not an answer shaped like one.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::custom_domain_certificate_decrypt_grant::kms_call;
use crate::dynamodb_service_integration::given_role;
use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{
    create_api, create_resource, gateway_with_kms_and_iam, string_member, Gateway,
};

/// The region every request of this suite is addressed in.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// A role the integrations name as their `credentials`, which API Gateway may assume and whose
/// policies allow the two key actions on the key the suite creates.
const ROLE: &str = "apigateway-kms";

/// A role that may be assumed but holds no grant for those actions, so the call is refused.
const UNGRANTED_ROLE: &str = "apigateway-kms-ungranted";

/// The value the api seals and opens, in the form the wire carries a blob member of this api:
/// base64. It is sent to the sealing call and expected back from the opening one, so the suite
/// asserts the round trip over the bytes the service was really given.
const PLAINTEXT_BASE64: &str = "dGhlLWludm9pY2UtdG90YWw=";

/// The encryption context the suite's ciphertext is sealed under, as the sealing template writes
/// it — "the encryption context ... a set of non-secret key-value pairs"
/// (`smithy_query(query="doc",shape="EncryptRequest",member="EncryptionContext",
/// model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
const SEALED_CONTEXT: &str = r#"{"purpose":"invoice","tenant":"acme"}"#;

/// The error class the key service refuses a ciphertext that does not open under the context
/// presented with, which the method response carries through its 4xx branch.
const INVALID_CIPHERTEXT: &str = "InvalidCiphertextException";

/// The error class a call the integration's role may not make is refused with.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// Call one AWS KMS operation on the same router, as a client's SDK sends it: through the
/// sibling suite's caller for that api, so this target spells its wire facts once.
async fn kms(gateway: &Gateway, operation: &str, body: Value) -> (u16, Value) {
    kms_call(gateway, operation, body).await
}

/// One method of the api: the action its integration names, the template that renders the input
/// document, the role it is made under, and what the row expects of the answer.
struct Row {
    case: &'static str,
    path_part: &'static str,
    action: &'static str,
    /// The `requestTemplates` entry that renders the action's input document, out of the one
    /// body every invoke of this suite sends: the ciphertext the opening rows present, and the
    /// key and the value the sealing row encrypts. Each row's template reads the members it
    /// needs and ignores the rest, so the rows differ in their TEMPLATE and not in what the
    /// client sent.
    request_template: &'static str,
    /// The `responseTemplates` entry of the SUCCESS branch, which renders the document this api
    /// publishes out of what the key service answered.
    response_template: &'static str,
    /// Whether the integration names the role that may make the call, or the one that may not.
    granted: bool,
    /// The status the caller is answered with.
    expected_status: u16,
    /// A fragment the answered body carries.
    expected_body: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the context the ciphertext was sealed under, which opens it",
        path_part: "open",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')","EncryptionContext":{"purpose":"invoice","tenant":"acme"}}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: true,
        expected_status: 200,
        expected_body: PLAINTEXT_BASE64,
    },
    Row {
        case: "the same entries in the other order, which is the same context: a context is a \
               set of pairs, not a sequence",
        path_part: "open-reordered",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')","EncryptionContext":{"tenant":"acme","purpose":"invoice"}}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: true,
        expected_status: 200,
        expected_body: PLAINTEXT_BASE64,
    },
    Row {
        case: "another value for one of the sealed entries",
        path_part: "open-other-value",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')","EncryptionContext":{"purpose":"refund","tenant":"acme"}}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: true,
        expected_status: 400,
        expected_body: INVALID_CIPHERTEXT,
    },
    Row {
        case: "one of the sealed entries and not the other",
        path_part: "open-subset",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')","EncryptionContext":{"purpose":"invoice"}}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: true,
        expected_status: 400,
        expected_body: INVALID_CIPHERTEXT,
    },
    Row {
        case: "the sealed entries and one more beside them",
        path_part: "open-superset",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')","EncryptionContext":{"purpose":"invoice","tenant":"acme","region":"eu"}}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: true,
        expected_status: 400,
        expected_body: INVALID_CIPHERTEXT,
    },
    Row {
        case: "no encryption context at all",
        path_part: "open-no-context",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')"}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: true,
        expected_status: 400,
        expected_body: INVALID_CIPHERTEXT,
    },
    Row {
        case: "the sealing action of the same api, which names its key in the document",
        path_part: "seal",
        action: "Encrypt",
        request_template: r#"{"KeyId":"$input.path('$.keyId')","Plaintext":"$input.path('$.plaintext')","EncryptionContext":{"purpose":"invoice","tenant":"acme"}}"#,
        response_template: r#"{"ciphertext":"$input.path('$.CiphertextBlob')"}"#,
        granted: true,
        expected_status: 200,
        expected_body: "ciphertext",
    },
    Row {
        case: "the context that opens the ciphertext, through a role whose policies allow the \
               action on nothing",
        path_part: "open-ungranted",
        action: "Decrypt",
        request_template: r#"{"CiphertextBlob":"$input.path('$.ciphertext')","EncryptionContext":{"purpose":"invoice","tenant":"acme"}}"#,
        response_template: r#"{"plaintext":"$input.path('$.Plaintext')"}"#,
        granted: false,
        expected_status: 400,
        expected_body: ACCESS_DENIED,
    },
];

/// Stand one row's method up: the method, its `AWS` integration, and the two integration
/// responses that map what the service answers — the success branch, which renders the document
/// this api publishes, and the 4xx branch, which carries the service's own refusal.
async fn given_method(gateway: &Gateway, api: &str, root: &str, row: &Row, role: &str) {
    let resource = string_member(
        &create_resource(gateway, api, root, row.path_part).await,
        "id",
        row.case,
    );
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({"authorizationType": "NONE"}),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "type": "AWS",
            "httpMethod": "POST",
            "uri": format!("arn:aws:apigateway:{REGION}:kms:action/{}", row.action),
            "credentials": role,
            "requestTemplates": {"application/json": row.request_template},
        }),
    )
    .await;
    for (status, pattern, template) in [
        ("200", None, row.response_template),
        ("400", Some(r"4\d{2}"), r#"$input.body"#),
    ] {
        method_response(gateway, api, &resource, "POST", status, json!({})).await;
        let mut response = json!({"responseTemplates": {"application/json": template}});
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        integration_response(gateway, api, &resource, "POST", status, response).await;
    }
}

/// Issue one invoke of the api's deployed stage at `path_part`, with the one body every row is
/// sent.
async fn invoke(gateway: &Gateway, api: &str, path_part: &str, sent: &Value) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/{STAGE}/{path_part}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(Bytes::from(sent.to_string()))
        .expect("the invoke request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).into_owned();
    (status, body)
}

#[tokio::test]
async fn an_aws_integration_naming_a_key_action_is_answered_by_the_service_that_holds_the_key() {
    let gateway = gateway_with_kms_and_iam();

    // The key, created through the owning service's own API.
    let (status, created) = kms(
        &gateway,
        "CreateKey",
        json!({"Description": "the key this api's methods seal and open under"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateKey: expected 200, got {status} {created:?}"
    );
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !key_id.is_empty() && !key_arn.is_empty(),
        "setup CreateKey: expected a key id and ARN, got {created:?}"
    );

    // The ciphertext every opening row presents, sealed by that service under the context the
    // rows vary around.
    let (status, sealed) = kms(
        &gateway,
        "Encrypt",
        json!({
            "KeyId": key_id,
            "Plaintext": PLAINTEXT_BASE64,
            "EncryptionContext": serde_json::from_str::<Value>(SEALED_CONTEXT)
                .expect("the sealed context is a JSON object"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup Encrypt: expected 200, got {status} {sealed:?}"
    );
    let ciphertext = sealed["CiphertextBlob"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !ciphertext.is_empty(),
        "setup Encrypt: expected a ciphertext, got {sealed:?}"
    );

    let granted = given_role(
        &gateway,
        ROLE,
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": ["kms:Decrypt", "kms:Encrypt"],
                "Resource": key_arn,
            }],
        }),
    )
    .await;
    let ungranted = given_role(
        &gateway,
        UNGRANTED_ROLE,
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "kms:DescribeKey",
                "Resource": "*",
            }],
        }),
    )
    .await;

    let (api, root) = create_api(&gateway, "kms-integration").await;
    for row in ROWS {
        let role = if row.granted { &granted } else { &ungranted };
        given_method(&gateway, &api, &root, row, role).await;
    }
    deploy(&gateway, &api, STAGE).await;

    let sent = json!({
        "ciphertext": ciphertext,
        "keyId": key_id,
        "plaintext": PLAINTEXT_BASE64,
    });
    for row in ROWS {
        let case = row.case;
        let (status, body) = invoke(&gateway, &api, row.path_part, &sent).await;
        assert_eq!(
            status, row.expected_status,
            "case {case:?}: expected HTTP {}, got {status} with {body:?}",
            row.expected_status
        );
        assert!(
            body.contains(row.expected_body),
            "case {case:?}: expected a body carrying {:?}, got {body:?}",
            row.expected_body
        );
    }

    // The sealing method's answer came from the KEY: the owning service opens the ciphertext the
    // stage reported, under the context that method sealed it with, and answers the very bytes
    // the invoke sent it.
    let (_, answered) = invoke(&gateway, &api, "seal", &sent).await;
    let answered: Value = serde_json::from_str(&answered).unwrap_or(Value::Null);
    let minted = answered["ciphertext"].as_str().unwrap_or_default();
    assert!(
        !minted.is_empty(),
        "expected the sealing method to answer a ciphertext, got {answered:?}"
    );
    let (status, opened) = kms(
        &gateway,
        "Decrypt",
        json!({
            "CiphertextBlob": minted,
            "EncryptionContext": serde_json::from_str::<Value>(SEALED_CONTEXT)
                .expect("the sealed context is a JSON object"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the owning service to open what the method sealed, got {status} {opened:?}"
    );
    assert_eq!(
        opened["Plaintext"],
        json!(PLAINTEXT_BASE64),
        "expected the plaintext the invoke sent, got {opened:?}"
    );
    assert_eq!(
        opened["KeyId"],
        json!(key_arn),
        "expected the key the integration named, got {opened:?}"
    );
}
