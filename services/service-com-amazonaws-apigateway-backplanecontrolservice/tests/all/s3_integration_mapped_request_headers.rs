// SPDX-License-Identifier: CC0-1.0

//! What the HEADERS an `AWS` integration maps onto its integration request do when the call
//! its `uri` names is an Amazon S3 object action, end to end over the wire.
//!
//! The rule under test, one level above the recorded case:
//!
//! > `Integration$requestParameters` is "a key-value map specifying request parameters that
//! > are passed from the method request to the back end", whose key "is an integration
//! > request parameter name … method.request.{location}.{name}, where location is
//! > querystring, path, or header" and whose value is "a method request parameter value or
//! > static value that must be enclosed within single quotes". So an entry keyed
//! > `integration.request.header.{name}` names a HEADER OF THE INTEGRATION REQUEST: API
//! > Gateway resolves it against the method request and sends it to the backend, and what the
//! > backend then does with it is whatever its own API binds to that header. Nothing about
//! > the mapping reads one header rather than another.
//!
//! For Amazon S3's object API that means, from the headers its own model binds
//! (`smithy_query(query="operation",operation="PutObject,CopyObject")`): an `x-amz-meta-{k}`
//! becomes one entry of the object's user metadata (`PutObjectRequest$Metadata`, bound as
//! `httpPrefixHeaders` `x-amz-meta-`), a `Content-Type` becomes the media type the object is
//! stored and served under, an `x-amz-copy-source` makes the write a SERVER-SIDE COPY
//! (`CopyObjectRequest$CopySource`, the header that separates that route from `PutObject` on
//! the same method and path) whose answer is the `CopyObjectResult` document, and an
//! `If-None-Match` of `*` makes the write conditional, which Amazon S3 refuses over an
//! existing key with `412 Precondition Failed`. The STATUS the service answered is what
//! selects the integration response (`IntegrationResponse$selectionPattern`: "for all other
//! HTTP and Amazon Web Services back ends, the HTTP status code is matched"), so a refusal the
//! method declares no pattern for is answered through the api's DEFAULT integration response
//! and leaves the stored object as it was.
//!
//! The rows span what the rule generalises over: the SOURCE each mapping resolves from (a
//! method request header, a method request query parameter, a static value in single quotes),
//! WHICH header is mapped (user metadata, the media type, the copy source, a precondition),
//! and what the backend makes of it (a write, a copy, a refusal of a missing source, a refusal
//! of an overwrite) — against the control row that maps no header at all, whose object
//! therefore carries no user metadata.
//!
//! Only a suite with the object store mounted beside this service can pin it: the object, its
//! metadata and its media type are Amazon S3's own records, read back through that service's
//! API, and the role the call is made under is IAM's.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::dynamodb_service_integration::given_role;
use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{
    create_api, create_resource, gateway_with_s3_and_iam, string_member, Gateway,
};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The bucket every object of this suite lives in.
const BUCKET: &str = "mapped-header-shelf";

/// The object a copy reads, staged through Amazon S3's own API.
const SOURCE_KEY: &str = "source.txt";

/// The bytes that object holds, which a copy must reproduce byte for byte.
const SOURCE_BYTES: &[u8] = b"the source object, as stored";

/// The bytes every write of this suite sends as the method request's payload.
const SENT_BYTES: &[u8] = b"written through the stage";

/// The role the integrations name as their `credentials`, which API Gateway may assume.
const ROLE: &str = "apigateway-mapped-headers";

/// The media type the invoke sends, which is the one an unmapped write stores the object
/// under.
const SENT_MEDIA_TYPE: &str = "text/plain";

/// The media type a row MAPS onto the integration request, which is the one Amazon S3 then
/// stores the object under instead.
const MAPPED_MEDIA_TYPE: &str = "text/csv";

/// The Amazon S3 client this suite stages and reads objects through, built by the one shared
/// constructor so a read reaches the very store the integration wrote to.
fn s3(gateway: &Gateway) -> aws_sdk_s3::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(gateway.router.clone());
    service_common::s3_client::s3_client(&callback, REGION)
}

/// What one row's method asks for: the resource it hangs off, the headers its integration maps
/// onto the integration request, and what the backend is expected to make of them.
struct Row {
    case: &'static str,
    /// The path part the method is reached at, which is also the object key its integration
    /// addresses, so each row writes its own object.
    path_part: &'static str,
    /// The `integration.request.header.*` mappings, by header name and mapping expression.
    mapped: &'static [(&'static str, &'static str)],
    /// The `X-Source` header the invoke sends, for the rows whose copy source is mapped from
    /// it.
    sent_source: Option<&'static str>,
    /// The status the caller is answered with.
    expected_status: u16,
    /// Fragments the answered body has to carry, in the service's own words.
    expected_body: &'static [&'static str],
}

/// The method request headers and query parameters the rows map FROM, which a method has to
/// declare for a mapping to name one ("name must be a valid and unique method request
/// parameter name", `Integration$requestParameters`).
const CALLER_HEADER: &str = "method.request.header.X-Caller";

/// See [`CALLER_HEADER`]: the copy source a row maps from.
const SOURCE_HEADER: &str = "method.request.header.X-Source";

/// See [`CALLER_HEADER`]: the query parameter a row maps user metadata from.
const NOTE_QUERY: &str = "method.request.querystring.note";

/// The value the invoke sends under `X-Caller`.
const CALLER: &str = "mapped-caller";

/// The value the invoke sends as the `note` query parameter.
const NOTE: &str = "note-7";

/// The static value a row maps, in the single quotes the member documents.
const STATIC_SOURCE: &str = "gateway-mapped";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no mapping at all: the write carries the payload and nothing else",
            path_part: "plain",
            mapped: &[],
            sent_source: None,
            expected_status: 200,
            expected_body: &[],
        },
        Row {
            case: "user metadata from a header, from a query parameter and from a static \
                   value, beside a mapped media type",
            path_part: "meta",
            mapped: &[
                ("x-amz-meta-caller", CALLER_HEADER),
                ("x-amz-meta-note", NOTE_QUERY),
                ("x-amz-meta-source", "'gateway-mapped'"),
                ("Content-Type", "'text/csv'"),
            ],
            sent_source: None,
            expected_status: 200,
            expected_body: &[],
        },
        Row {
            case: "a mapped copy source turns the write into a server-side copy",
            path_part: "copied",
            mapped: &[("x-amz-copy-source", SOURCE_HEADER)],
            sent_source: Some("mapped-header-shelf/source.txt"),
            expected_status: 200,
            expected_body: &["<CopyObjectResult", "<ETag>"],
        },
        Row {
            case: "a copy from a key the bucket holds nothing under is refused through the \
                   default response",
            path_part: "copy-missing",
            mapped: &[("x-amz-copy-source", SOURCE_HEADER)],
            sent_source: Some("mapped-header-shelf/absent.txt"),
            expected_status: 500,
            expected_body: &[
                "<Code>NoSuchKey</Code>",
                "<Message>The specified key does not exist.</Message>",
            ],
        },
        Row {
            case: "a mapped If-None-Match refuses an overwrite through the default response",
            path_part: "guarded",
            mapped: &[("If-None-Match", "'*'")],
            sent_source: None,
            expected_status: 500,
            expected_body: &["<Code>PreconditionFailed</Code>"],
        },
    ]
}

/// Stand one row's method up: the method declaring the request parameters its mappings name,
/// the `AWS` integration that writes the row's object, and the two integration responses the
/// backend's status selects between — the 2xx branch and the api's DEFAULT, which every other
/// status is answered through.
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
        "PUT",
        json!({
            "authorizationType": "NONE",
            "requestParameters": {
                CALLER_HEADER: false,
                SOURCE_HEADER: false,
                NOTE_QUERY: false,
            },
        }),
    )
    .await;
    let mapped: serde_json::Map<String, Value> = row
        .mapped
        .iter()
        .map(|(name, source)| {
            (
                format!("integration.request.header.{name}"),
                json!(source),
            )
        })
        .collect();
    put_integration(
        gateway,
        api,
        &resource,
        "PUT",
        json!({
            "type": "AWS",
            "httpMethod": "PUT",
            "uri": format!(
                "arn:aws:apigateway:{REGION}:s3:path/{BUCKET}/{}", row.path_part
            ),
            "credentials": role,
            "requestParameters": Value::Object(mapped),
        }),
    )
    .await;
    for (status, pattern) in [("200", Some(r"2\d{2}")), ("500", None)] {
        method_response(gateway, api, &resource, "PUT", status, json!({})).await;
        let mut response = json!({ "statusCode": status });
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        integration_response(gateway, api, &resource, "PUT", status, response).await;
    }
}

/// Issue one `PUT` of the api's deployed stage, answering the status and the body text.
async fn invoke(gateway: &Gateway, api: &str, row: &Row) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("PUT")
        .uri(format!(
            "https://{host}/{STAGE}/{}?note={NOTE}",
            row.path_part
        ))
        .header("host", &host)
        .header("content-type", SENT_MEDIA_TYPE)
        .header("x-caller", CALLER);
    if let Some(source) = row.sent_source {
        request = request.header("x-source", source);
    }
    let response = gateway
        .send(
            request
                .body(Bytes::from(SENT_BYTES.to_vec()))
                .expect("the invoke request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).into_owned();
    (status, body)
}

/// The object at `key`, as Amazon S3 itself reports it: its bytes, its media type and its user
/// metadata — or `None` where the store holds nothing under that key.
async fn stored(
    gateway: &Gateway,
    key: &str,
) -> Option<(Vec<u8>, Option<String>, std::collections::BTreeMap<String, String>)> {
    let read = s3(gateway)
        .get_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .ok()?;
    let media_type = read.content_type().map(str::to_string);
    let metadata = read
        .metadata()
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let bytes = read
        .body
        .collect()
        .await
        .expect("the object's bytes are readable")
        .to_vec();
    Some((bytes, media_type, metadata))
}

/// One object written through Amazon S3's own API, so what a row reads or copies is what that
/// service holds.
async fn stage(gateway: &Gateway, key: &str, bytes: &[u8]) {
    s3(gateway)
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(aws_sdk_s3::primitives::ByteStream::from(bytes.to_vec()))
        .content_type(SENT_MEDIA_TYPE)
        .send()
        .await
        .unwrap_or_else(|error| panic!("staging {key} must succeed: {error:?}"));
}

#[tokio::test]
async fn mapped_integration_request_headers_reach_the_object_store() {
    let gateway = gateway_with_s3_and_iam();
    s3(&gateway)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("creating {BUCKET} must succeed: {error:?}"));
    stage(&gateway, SOURCE_KEY, SOURCE_BYTES).await;

    let role = given_role(
        &gateway,
        ROLE,
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": ["s3:PutObject", "s3:GetObject"],
                "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            }],
        }),
    )
    .await;

    let rows = rows();
    let (api, root) = create_api(&gateway, "mapped-integration-headers").await;
    for row in &rows {
        given_method(&gateway, &api, &root, row, &role).await;
    }
    deploy(&gateway, &api, STAGE).await;

    // The guarded row's object has to EXIST for a conditional write to be refused over it, and
    // it is staged with bytes of its own so a refused overwrite can be seen to have kept them.
    stage(&gateway, "guarded", SOURCE_BYTES).await;

    for row in &rows {
        let case = row.case;
        let (status, body) = invoke(&gateway, &api, row).await;
        assert_eq!(
            status, row.expected_status,
            "case {case:?}: expected HTTP {}, got {status} with {body:?}",
            row.expected_status
        );
        for fragment in row.expected_body {
            assert!(
                body.contains(fragment),
                "case {case:?}: expected the answer to carry {fragment:?}, got {body:?}"
            );
        }
    }

    // What the OBJECT STORE holds for each row, which is where a mapped header took effect or
    // did not.
    let plain = stored(&gateway, "plain").await;
    assert_eq!(
        plain
            .as_ref()
            .map(|(bytes, media_type, metadata)| (
                bytes.clone(),
                media_type.clone(),
                metadata.clone()
            )),
        Some((
            SENT_BYTES.to_vec(),
            Some(SENT_MEDIA_TYPE.to_string()),
            std::collections::BTreeMap::new()
        )),
        "case \"no mapping at all\": expected the sent payload under the sent media type with \
         no user metadata, got {plain:?}"
    );

    let meta = stored(&gateway, "meta").await;
    let (meta_bytes, meta_type, meta_metadata) = meta
        .clone()
        .unwrap_or_else(|| panic!("case \"mapped metadata\": expected an object, got {meta:?}"));
    assert_eq!(
        meta_bytes,
        SENT_BYTES.to_vec(),
        "case \"mapped metadata\": expected the sent payload, got {meta_bytes:?}"
    );
    assert_eq!(
        meta_type.as_deref(),
        Some(MAPPED_MEDIA_TYPE),
        "case \"mapped metadata\": expected the MAPPED media type, got {meta_type:?}"
    );
    let expected_metadata: std::collections::BTreeMap<String, String> = [
        ("caller", CALLER),
        ("note", NOTE),
        ("source", STATIC_SOURCE),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .collect();
    assert_eq!(
        meta_metadata, expected_metadata,
        "case \"mapped metadata\": expected the mapped user metadata {expected_metadata:?}, got \
         {meta_metadata:?}"
    );

    let copied = stored(&gateway, "copied").await;
    assert_eq!(
        copied.as_ref().map(|(bytes, _, _)| bytes.clone()),
        Some(SOURCE_BYTES.to_vec()),
        "case \"a mapped copy source\": expected the SOURCE bytes at the target, got {copied:?}"
    );

    let missing = stored(&gateway, "copy-missing").await;
    assert!(
        missing.is_none(),
        "case \"a copy from a key the bucket holds nothing under\": expected no object at all, \
         got {missing:?}"
    );

    let guarded = stored(&gateway, "guarded").await;
    assert_eq!(
        guarded.as_ref().map(|(bytes, _, _)| bytes.clone()),
        Some(SOURCE_BYTES.to_vec()),
        "case \"a mapped If-None-Match\": expected the refused overwrite to have kept the \
         stored bytes, got {guarded:?}"
    );
}
