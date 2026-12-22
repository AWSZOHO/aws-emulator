// SPDX-License-Identifier: CC0-1.0

//! `DescribeConnectorEntity`: the data model AppFlow reports for an entity of a connector,
//! driven over the wire.
//!
//! **The rule under test.** An entity is queried AT the connector, so AppFlow retrieves its data
//! model from the connector itself, acting as its own service principal rather than as the
//! caller. For the one connector whose data lives in this process — the object store — an entity
//! is a location in it, named by the bucket and the object key or prefix under it, and its fields
//! are the fields the records at that location carry: the header row of a tabular file names
//! them, a document file names them on its records, and each field reports the kind of value it
//! holds. A location the bucket policy does not admit that service principal is NOT described:
//! AppFlow reports the object store's own answer — its status and its error code — as the
//! connector-endpoint failure (`ConnectorServerException`, HTTP 400) it is. A name that addresses
//! no location of the store AT ALL — a bucket it does not hold, a path under one that nothing is
//! stored at — is a different class: the request itself names an unusable path, so it is refused
//! (`ValidationException`, HTTP 400) naming that path. An entity of a connector whose endpoint is
//! outside this process is not described either, and nothing about it is invented.
//!
//! The rows differ along what the rule generalises over: WHAT the bucket policy grants and to
//! whom, the file type and shape of the objects at the location, the kinds of value their records
//! carry, how many files there are, how the entity NAMES its location, which part of the location
//! the store is missing, and which connector the entity belongs to.
//!
//! Both services are mounted on the ONE shared engine the router mounts them on: the AppFlow
//! calls go in as the `restJson1` requests a client sends, and the objects are written as the
//! path-style Amazon S3 requests a client sends.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow_bucket_policy, appflow_with_engine, call, Answer, FIXTURE_ACCESS_KEY_ID, REGION,
    SOURCE_POLICY_ACTIONS,
};

/// The URI `DescribeConnectorEntity` is bound to
/// (`smithy_query(query="operation", operation="DescribeConnectorEntity")`).
const DESCRIBE: &str = "/describe-connector-entity";

/// The connector type whose entities are locations of this emulator's own object store, and one
/// whose endpoint is an application outside it.
const S3: &str = "S3";
const SALESFORCE: &str = "Salesforce";

/// The error class a connector's own failure is reported under and the status that shape carries
/// (`smithy_query(query="shape", shape="ConnectorServerException")`: @httpError 400).
const CONNECTOR_SERVER_EXCEPTION: &str = "ConnectorServerException";
const CONNECTOR_FAILURE_STATUS: u16 = 400;

/// The class and status an absent resource is reported under
/// (`smithy_query(query="shape", shape="ResourceNotFoundException")`: @httpError 404).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// The class a request missing a parameter is refused under
/// (`smithy_query(query="shape", shape="ValidationException")`: @httpError 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The sentence AppFlow words for the answer the object store gave an ask it could not serve:
/// the connector it asked and the status and error code of that answer. The code and status
/// are Amazon S3's own, from its published list of error responses.
const DENIED: &str = "Error while communicating to connector: Failed to retrieve data from s3. \
                      Status Code: 403, Error Code: AccessDenied";

/// The bucket these cases read, and the object they put in it by default.
const BUCKET: &str = "entity-source";
const CSV_KEY: &str = "inbound/orders.csv";
const CSV_BODY: &str = "orderId,customer,total\n1,ada,9.50\n";

/// AppFlow and Amazon S3 on ONE engine.
fn emulator() -> MultiServiceRouter {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One request addressed to the object store, path-style.
async fn s3_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the request builds");
    let (parts, answered) = router.dispatch(request).await.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&answered).to_string(),
    )
}

/// `PUT /<bucket>` — Amazon S3's `CreateBucket`.
async fn create_bucket(case: &str, router: &MultiServiceRouter, bucket: &str) {
    let (status, body) = s3_request(router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBucket of {bucket} to succeed, got {status} {body:?}"
    );
}

/// `PUT /<bucket>?policy` — Amazon S3's `PutBucketPolicy`.
async fn put_policy(case: &str, router: &MultiServiceRouter, bucket: &str, policy: &Value) {
    let (status, body) = s3_request(
        router,
        "PUT",
        &format!("/{bucket}?policy"),
        policy.to_string().as_bytes(),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected PutBucketPolicy on {bucket} to succeed, got {status} {body:?}"
    );
}

/// `PUT /<bucket>/<key>` — Amazon S3's `PutObject`.
async fn put_object(case: &str, router: &MultiServiceRouter, bucket: &str, key: &str, body: &str) {
    let (status, answered) =
        s3_request(router, "PUT", &format!("/{bucket}/{key}"), body.as_bytes()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {bucket}/{key} to be stored, got {status} {answered:?}"
    );
}

/// One `DescribeConnectorEntity` of `entity_name` at the connector type `connector_type`.
async fn describe(router: &MultiServiceRouter, entity_name: &str, connector_type: &str) -> Answer {
    call(
        router,
        DESCRIBE,
        &json!({ "connectorEntityName": entity_name, "connectorType": connector_type }),
    )
    .await
}

/// The identifiers of the fields an answer reports, in the order it reports them.
fn identifiers(answer: &Answer) -> Vec<String> {
    answer
        .get("connectorEntityFields")
        .as_array()
        .map(|fields| {
            fields
                .iter()
                .map(|field| {
                    field
                        .get("identifier")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The field type each reported field carries, `None` for a field whose values establish no
/// kind at all.
fn field_types(answer: &Answer) -> Vec<Option<String>> {
    answer
        .get("connectorEntityFields")
        .as_array()
        .map(|fields| {
            fields
                .iter()
                .map(|field| {
                    field
                        .pointer("/supportedFieldTypeDetails/v1/fieldType")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What an answer is expected to be: the fields it reports, or the connector failure it carries.
#[derive(Debug)]
enum Expected {
    Fields(&'static [&'static str]),
    Failure(&'static str),
}

/// Assert one answer against what the row expects of it.
fn assert_answer(case: &str, answer: &Answer, expected: &Expected) {
    match expected {
        Expected::Fields(fields) => {
            assert!(
                answer.is_ok(),
                "case {case:?}: expected the entity to be described, got {} {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                identifiers(answer),
                fields
                    .iter()
                    .map(|field| (*field).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the fields the location holds, got {:?}",
                answer.body
            );
        }
        Expected::Failure(sentence) => {
            assert_eq!(
                (answer.status, answer.error.as_str()),
                (CONNECTOR_FAILURE_STATUS, CONNECTOR_SERVER_EXCEPTION),
                "case {case:?}: expected the connector-endpoint error, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.string("message"),
                *sentence,
                "case {case:?}: expected the sentence AppFlow words for the connector's answer, \
                 got {:?}",
                answer.body
            );
        }
    }
}

/// A bucket policy granting `actions` to `principal` on the bucket and every object in it.
fn policy_for(bucket: &str, principal: &str, actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "Grant",
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": actions,
            "Resource": [
                format!("arn:aws:s3:::{bucket}"),
                format!("arn:aws:s3:::{bucket}/*"),
            ],
        }]
    })
}

/// One row of the grant table: what the bucket's policy says, and what the read of the entity in
/// it is then answered with.
struct GrantRow {
    case: &'static str,
    /// The policy document to place on the bucket, or `None` for a bucket carrying none.
    policy: Option<fn(&str) -> Value>,
    expected: Expected,
}

/// The grant table. The rows differ along what the policy grants, to whom, and whether anything
/// in it takes the grant away again.
fn grant_rows() -> Vec<GrantRow> {
    vec![
        GrantRow {
            case: "a bucket that grants AppFlow nothing",
            policy: None,
            expected: Expected::Failure(DENIED),
        },
        GrantRow {
            case: "a policy granting the object read alone",
            policy: Some(|bucket| {
                appflow_bucket_policy(bucket, &["s3:GetObject"])
            }),
            expected: Expected::Failure(DENIED),
        },
        GrantRow {
            case: "a policy granting the listing alone",
            policy: Some(|bucket| {
                appflow_bucket_policy(bucket, &["s3:ListBucket"])
            }),
            expected: Expected::Failure(DENIED),
        },
        GrantRow {
            case: "a policy granting another service everything a read takes",
            policy: Some(|bucket| {
                policy_for(bucket, "lambda.amazonaws.com", &SOURCE_POLICY_ACTIONS)
            }),
            expected: Expected::Failure(DENIED),
        },
        GrantRow {
            case: "a policy granting the read and then denying the object",
            policy: Some(|bucket| {
                let mut document = appflow_bucket_policy(bucket, &SOURCE_POLICY_ACTIONS);
                document["Statement"]
                    .as_array_mut()
                    .expect("the statements are a list")
                    .push(json!({
                        "Sid": "DenyObject",
                        "Effect": "Deny",
                        "Principal": { "Service": "appflow.amazonaws.com" },
                        "Action": ["s3:GetObject"],
                        "Resource": [format!("arn:aws:s3:::{bucket}/*")],
                    }));
                document
            }),
            expected: Expected::Failure(DENIED),
        },
        GrantRow {
            case: "the policy AppFlow publishes for a location it reads",
            policy: Some(|bucket| appflow_bucket_policy(bucket, &SOURCE_POLICY_ACTIONS)),
            expected: Expected::Fields(&["orderId", "customer", "total"]),
        },
        GrantRow {
            case: "a policy granting the read without confining it to this account",
            policy: Some(|bucket| policy_for(bucket, "appflow.amazonaws.com", &SOURCE_POLICY_ACTIONS)),
            expected: Expected::Fields(&["orderId", "customer", "total"]),
        },
    ]
}

/// What the bucket policy grants the AppFlow service principal is what decides whether the
/// entity is described at all.
#[tokio::test]
async fn the_bucket_policy_decides_whether_the_entity_is_described() {
    for row in grant_rows() {
        let router = emulator();
        create_bucket(row.case, &router, BUCKET).await;
        if let Some(policy) = row.policy {
            put_policy(row.case, &router, BUCKET, &policy(BUCKET)).await;
        }
        put_object(row.case, &router, BUCKET, CSV_KEY, CSV_BODY).await;
        let answer = describe(&router, &format!("{BUCKET}/{CSV_KEY}"), S3).await;
        assert_answer(row.case, &answer, &row.expected);
    }
}

/// A bucket that grants AppFlow nothing is refused whether it holds the object or not: the grant
/// is asked before anything the read found is reported.
#[tokio::test]
async fn an_ungranted_bucket_is_refused_before_its_contents_are_reported() {
    let case = "an ungranted bucket holding nothing";
    let router = emulator();
    create_bucket(case, &router, BUCKET).await;
    let answer = describe(&router, &format!("{BUCKET}/{CSV_KEY}"), S3).await;
    assert_answer(case, &answer, &Expected::Failure(DENIED));
}

/// One row of the content table: the objects at the location, the entity that names it, and the
/// fields and kinds the records establish.
struct ContentRow {
    case: &'static str,
    /// The objects to write, as (key, body).
    objects: &'static [(&'static str, &'static str)],
    /// The path, under the bucket, the entity names.
    path: &'static str,
    fields: &'static [&'static str],
    /// The kind each field holds, in the same order; `None` for a field nothing establishes one
    /// for.
    kinds: &'static [Option<&'static str>],
}

/// The content table. The rows differ along the file type, the shape of the document, the kinds
/// of value the records carry, how many files the location holds and which part of the location
/// the entity names.
fn content_rows() -> Vec<ContentRow> {
    vec![
        ContentRow {
            case: "a tabular file, whose header row names its fields",
            objects: &[(CSV_KEY, CSV_BODY)],
            path: CSV_KEY,
            fields: &["orderId", "customer", "total"],
            kinds: &[Some("string"), Some("string"), Some("string")],
        },
        ContentRow {
            case: "a tabular file holding its header row alone",
            objects: &[("inbound/empty.csv", "sku,quantity\n")],
            path: "inbound/empty.csv",
            fields: &["sku", "quantity"],
            kinds: &[Some("string"), Some("string")],
        },
        ContentRow {
            case: "a document file, whose record carries a value of every kind",
            objects: &[(
                "inbound/record.json",
                r#"{"id":7,"name":"ada","paid":true,"total":9.5,"tags":["a"],"address":{"city":"x"}}"#,
            )],
            path: "inbound/record.json",
            fields: &["id", "name", "paid", "total", "tags", "address"],
            kinds: &[
                Some("integer"),
                Some("string"),
                Some("boolean"),
                Some("double"),
                Some("list"),
                Some("struct"),
            ],
        },
        ContentRow {
            case: "a document file whose records differ in the fields they carry",
            objects: &[(
                "inbound/lines.json",
                "{\"id\":1,\"name\":\"ada\"}\n{\"id\":2,\"region\":\"eu\"}\n",
            )],
            path: "inbound/lines.json",
            fields: &["id", "name", "region"],
            kinds: &[Some("integer"), Some("string"), Some("string")],
        },
        ContentRow {
            case: "a field whose every value is null establishes no kind",
            objects: &[("inbound/sparse.json", r#"[{"id":1,"note":null}]"#)],
            path: "inbound/sparse.json",
            fields: &["id", "note"],
            kinds: &[Some("integer"), None],
        },
        ContentRow {
            case: "a prefix, whose files are read in key order",
            objects: &[
                ("inbound/b.json", r#"{"second":"x"}"#),
                ("inbound/a.csv", "first\n1\n"),
            ],
            path: "inbound/",
            fields: &["first", "second"],
            kinds: &[Some("string"), Some("string")],
        },
        ContentRow {
            case: "the bucket alone, whose every object is the entity",
            objects: &[("only.csv", "alpha,beta\n1,2\n")],
            path: "",
            fields: &["alpha", "beta"],
            kinds: &[Some("string"), Some("string")],
        },
    ]
}

/// The fields reported are the fields the records at the location carry, each with the kind of
/// value it holds.
#[tokio::test]
async fn the_fields_are_the_ones_the_records_at_the_location_carry() {
    for row in content_rows() {
        let router = emulator();
        create_bucket(row.case, &router, BUCKET).await;
        put_policy(
            row.case,
            &router,
            BUCKET,
            &appflow_bucket_policy(BUCKET, &SOURCE_POLICY_ACTIONS),
        )
        .await;
        for (key, body) in row.objects {
            put_object(row.case, &router, BUCKET, key, body).await;
        }
        let entity = if row.path.is_empty() {
            BUCKET.to_string()
        } else {
            format!("{BUCKET}/{}", row.path)
        };
        let answer = describe(&router, &entity, S3).await;
        assert!(
            answer.is_ok(),
            "case {:?}: expected {entity} to be described, got {} {:?}",
            row.case,
            answer.status,
            answer.body
        );
        assert_eq!(
            identifiers(&answer),
            row.fields
                .iter()
                .map(|field| (*field).to_string())
                .collect::<Vec<String>>(),
            "case {:?}: expected the fields the records carry, got {:?}",
            row.case,
            answer.body
        );
        assert_eq!(
            field_types(&answer),
            row.kinds
                .iter()
                .map(|kind| kind.map(str::to_string))
                .collect::<Vec<Option<String>>>(),
            "case {:?}: expected the kinds the values carry, got {:?}",
            row.case,
            answer.body
        );
    }
}

/// Every field reports the operators a flow task may apply to it at this connector, and the label
/// it is named by: the name the records carry it under.
#[tokio::test]
async fn each_field_reports_the_operators_this_connector_accepts() {
    let case = "the operators a task may name for this connector";
    let router = emulator();
    create_bucket(case, &router, BUCKET).await;
    put_policy(
        case,
        &router,
        BUCKET,
        &appflow_bucket_policy(BUCKET, &SOURCE_POLICY_ACTIONS),
    )
    .await;
    put_object(case, &router, BUCKET, CSV_KEY, CSV_BODY).await;
    let answer = describe(&router, &format!("{BUCKET}/{CSV_KEY}"), S3).await;
    let fields = answer
        .get("connectorEntityFields")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !fields.is_empty(),
        "case {case:?}: expected the fields of the location, got {:?}",
        answer.body
    );
    // The operators the model declares a task may name for this connector
    // (`smithy_query(query="shape", shape="S3ConnectorOperator")`), which is what this service's
    // generated enumeration of them holds.
    let expected: Vec<Value> = service_com_amazonaws_appflow_sandstoneconfigurationservicelambda
        ::ops::types::S3_CONNECTOR_OPERATOR_VALUES
        .iter()
        .map(|operator| json!(operator))
        .collect();
    for field in &fields {
        assert_eq!(
            field
                .pointer("/supportedFieldTypeDetails/v1/filterOperators")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            expected,
            "case {case:?}: expected this connector's operators, got {field:?}"
        );
        assert_eq!(
            field.get("label").and_then(Value::as_str),
            field.get("identifier").and_then(Value::as_str),
            "case {case:?}: expected the field to be labelled by its own name, got {field:?}"
        );
    }
}

/// The same location named several ways is the same entity, and naming it twice answers the same
/// thing — a describe reports the store and changes nothing in it.
#[tokio::test]
async fn one_location_named_several_ways_is_one_entity() {
    let case = "one location named several ways";
    let router = emulator();
    create_bucket(case, &router, BUCKET).await;
    put_policy(
        case,
        &router,
        BUCKET,
        &appflow_bucket_policy(BUCKET, &SOURCE_POLICY_ACTIONS),
    )
    .await;
    put_object(case, &router, BUCKET, CSV_KEY, CSV_BODY).await;
    let named = [
        format!("{BUCKET}/{CSV_KEY}"),
        format!("/{BUCKET}/{CSV_KEY}"),
        format!("s3://{BUCKET}/{CSV_KEY}"),
    ];
    let first = describe(&router, &named[0], S3).await;
    for entity in &named {
        let answer = describe(&router, entity, S3).await;
        assert_eq!(
            answer.body, first.body,
            "case {case:?}: expected {entity} to describe the same entity, got {:?}",
            answer.body
        );
    }
    // And the object itself is untouched by having been described.
    let (status, body) = s3_request(&router, "GET", &format!("/{BUCKET}/{CSV_KEY}"), b"").await;
    assert_eq!(
        (status, body.as_str()),
        (200, CSV_BODY),
        "case {case:?}: expected the described object to be unchanged"
    );
}

/// One row of the absence table: a location the object store holds no data at.
struct AbsenceRow {
    case: &'static str,
    /// The bucket the entity names — the one stood up, or a name nothing holds.
    bucket: &'static str,
    path: &'static str,
}

/// A name that addresses no location of the object store is a path the REQUEST got wrong: it is
/// refused as the request failure it is, naming the path it carried, rather than reported as
/// something the connector endpoint answered.
#[tokio::test]
async fn a_location_the_store_holds_nothing_at_is_an_unusable_path() {
    let rows = [
        AbsenceRow {
            case: "a bucket the store does not hold",
            bucket: "no-such-entity-bucket",
            path: CSV_KEY,
        },
        AbsenceRow {
            case: "a key the bucket holds no object at",
            bucket: BUCKET,
            path: "inbound/missing.csv",
        },
        AbsenceRow {
            case: "a prefix no object of the bucket is under",
            bucket: BUCKET,
            path: "elsewhere/",
        },
        AbsenceRow {
            case: "a bucket the store does not hold, named with no path at all",
            bucket: "no-such-entity-bucket",
            path: "",
        },
    ];
    for row in rows {
        let router = emulator();
        create_bucket(row.case, &router, BUCKET).await;
        put_policy(
            row.case,
            &router,
            BUCKET,
            &appflow_bucket_policy(BUCKET, &SOURCE_POLICY_ACTIONS),
        )
        .await;
        put_object(row.case, &router, BUCKET, CSV_KEY, CSV_BODY).await;
        let entity = format!("{}/{}", row.bucket, row.path);
        let answer = describe(&router, &entity, S3).await;
        assert_eq!(
            (answer.status, answer.error.as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {:?}: expected the unusable path to be refused, got {:?}",
            row.case,
            answer.body
        );
        assert_eq!(
            answer.string("message"),
            unusable_path_sentence(&entity),
            "case {:?}: expected the sentence AppFlow words for an unusable path, got {:?}",
            row.case,
            answer.body
        );
    }
}

/// The sentence AppFlow words for an entity name that addresses no location of the object store:
/// the operation that was asked and, bracketed, the path the request named — the only variable
/// part, quoted back exactly as it was sent.
fn unusable_path_sentence(entity_name: &str) -> String {
    format!("DescribeConnectorEntity request failed due to [Invalid S3 bucket path {entity_name}]")
}

/// An entity of a connector whose endpoint is outside this process is not described: nothing is
/// retrieved, and nothing is invented.
#[tokio::test]
async fn a_connector_whose_endpoint_is_outside_this_process_describes_nothing() {
    let case = "an application endpoint this emulator does not connect to";
    let router = emulator();
    let answer = describe(&router, "Account", SALESFORCE).await;
    assert_eq!(
        (answer.status, answer.error.as_str()),
        (CONNECTOR_FAILURE_STATUS, CONNECTOR_SERVER_EXCEPTION),
        "case {case:?}: expected the connector-endpoint error, got {:?}",
        answer.body
    );
    assert!(
        answer.string("message").starts_with(
            "Error while communicating to connector: This emulator does not connect to connector \
             endpoints"
        ),
        "case {case:?}: expected the sentence for an endpoint nothing reached, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.get("connectorEntityFields"),
        &Value::Null,
        "case {case:?}: expected no fields at all, got {:?}",
        answer.body
    );
}

/// A connector profile the account does not hold is the absence `ResourceNotFoundException` is
/// for, and a request naming neither a connector type nor a profile names no connector at all.
#[tokio::test]
async fn a_request_naming_no_connector_of_this_account_is_refused() {
    let router = emulator();

    let answer = call(
        &router,
        DESCRIBE,
        &json!({ "connectorEntityName": "Account", "connectorProfileName": "absent-profile" }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error.as_str()),
        (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
        "case {:?}: expected the absent profile to be reported, got {:?}",
        "a profile the account does not hold",
        answer.body
    );

    let answer = call(
        &router,
        DESCRIBE,
        &json!({ "connectorEntityName": "Account" }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error.as_str()),
        (VALIDATION_STATUS, VALIDATION_EXCEPTION),
        "case {:?}: expected the missing parameter to be refused, got {:?}",
        "a request naming no connector at all",
        answer.body
    );
}

/// A profile the account DOES hold names the connector the entity belongs to, so a request
/// carrying only the profile is answered for that connector.
#[tokio::test]
async fn the_profile_names_the_connector_the_entity_belongs_to() {
    let case = "a request naming only a profile this account holds";
    let router = emulator();
    let answer = call(
        &router,
        DESCRIBE,
        &json!({
            "connectorEntityName": "Account",
            // One of the fixture profiles this account holds, an instance of a connector whose
            // endpoint is outside this process.
            "connectorProfileName": "salesforce-profile",
        }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error.as_str()),
        (CONNECTOR_FAILURE_STATUS, CONNECTOR_SERVER_EXCEPTION),
        "case {case:?}: expected the connector-endpoint error for the profile's connector, got \
         {:?}",
        answer.body
    );
}
