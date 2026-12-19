// SPDX-License-Identifier: CC0-1.0

//! What the `execute-api` EDGE does to a request and to the response it answers with,
//! independently of which integration serves it: the payload it ADMITS, and the content
//! coding it serves the answer under.
//!
//! Both are the endpoint's own rules rather than a method's, so every case here drives the
//! real wire path — an HTTP request through the multi-service router onto the api's own
//! `{rest-api-id}.execute-api.{region}.amazonaws.com` host — and asserts the rule over a
//! table of inputs:
//!
//! * a request whose payload is over the documented, non-adjustable REST API payload limit
//!   is refused `413` with the integration never performed, over a table of body sizes
//!   spanning the limit (well under, one byte under, exactly at it, one byte over, well
//!   over);
//! * a response at least `minimumCompressionSize` bytes long is served under the content
//!   coding the client accepted, and the bytes it carries really are that coding's, over a
//!   table spanning the threshold, the `Accept-Encoding` value and an api that enables no
//!   compression at all.

use std::collections::HashMap;
use std::io::Read;

use bytes::Bytes;
use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{resource_under, string_member, Gateway};

/// The region the invoke host is addressed in; the host's region label is not matched
/// against a list, so one region drives the data plane.
const REGION: &str = "us-east-1";

/// The stage every case deploys to.
const STAGE: &str = "edge";

/// The documented payload limit of a request to a REST API: the "Payload size" quota, which
/// API Gateway lists among the quotas that cannot be increased. Written here rather than
/// read off the crate so the test states the published number independently of the code.
const PAYLOAD_LIMIT: usize = 10_485_760;

/// One answered invoke: the status, every response header, and the body as BYTES — bytes
/// because a compressed body is not text.
pub(crate) struct Answered {
    pub(crate) status: u16,
    headers: HashMap<String, String>,
    pub(crate) body: Vec<u8>,
}

impl Answered {
    /// One response header, lowercased as HTTP names compare.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    /// The body as text, for the cases whose answer is a JSON document.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Issue one unsigned request to `api`'s invoke endpoint at `path`, carrying `headers` and
/// `body` — what a client of a published invoke URL sends.
///
/// `pub(crate)` for the sibling `gateway_response_wire_rendering` suite, which asserts what
/// the edge answers a REFUSED request with and needs the same raw reading of the response.
pub(crate) async fn invoke_bytes(
    gateway: &Gateway,
    api: &str,
    verb: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answered {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(verb)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(body)
        .expect("the invoke request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect();
    Answered {
        status,
        headers,
        body: response.into_body().to_vec(),
    }
}

/// `CreateRestApi` with `members` beside the name, answering the api id and its root
/// resource id — the one create here, so a case that enables compression and one that does
/// not stand their api up the same way.
async fn create_api_with(gateway: &Gateway, name: &str, members: Value) -> (String, String) {
    let mut body = json!({ "name": name });
    for (member, value) in members.as_object().into_iter().flatten() {
        body[member] = value.clone();
    }
    let answer = gateway.call("POST", "/restapis", Some(body)).await;
    assert_eq!(
        answer.status, 201,
        "case CreateRestApi({name}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    let api = string_member(&answer.body, "id", "CreateRestApi");
    let root = string_member(&answer.body, "rootResourceId", "CreateRestApi");
    (api, root)
}

/// A `POST` method on a child of the root whose `MOCK` integration answers 200 with
/// `served`, which is the one integration type that needs no backend.
async fn mock_route(gateway: &Gateway, api: &str, root: &str, route: &str, served: &str) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, api, &resource, "POST", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "POST",
        "200",
        json!({ "responseTemplates": { "application/json": served } }),
    )
    .await;
}

#[tokio::test]
async fn a_payload_over_the_documented_limit_is_refused_before_the_integration() {
    let gateway = Gateway::new();
    let (api, root) = create_api_with(&gateway, "payload-limit", json!({})).await;
    let served = r#"{"integration":"ran"}"#;
    mock_route(&gateway, &api, &root, "orders", served).await;
    // A customization of the whole 4xx class, so the case can assert that the refusal the
    // EDGE answers — taken before the api's own records are read — carries none of it.
    let answer = gateway
        .call(
            "PUT",
            &format!("/restapis/{api}/gatewayresponses/DEFAULT_4XX"),
            Some(json!({
                "responseTemplates": { "application/json": r#"{"gw":"customized"}"# },
                "responseParameters": { "gatewayresponse.header.X-Gw": "'customized'" },
            })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case PutGatewayResponse(DEFAULT_4XX): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    deploy(&gateway, &api, STAGE).await;

    // Rows differ along the one thing the rule generalises over: how large the payload is
    // relative to the published limit — well under it, one byte under, exactly at it, one
    // byte over, and well over.
    let cases: [(&str, usize, u16); 6] = [
        ("an empty payload", 0, 200),
        ("a small payload", 1_024, 200),
        ("one byte under the limit", PAYLOAD_LIMIT - 1, 200),
        ("exactly the limit", PAYLOAD_LIMIT, 200),
        ("one byte over the limit", PAYLOAD_LIMIT + 1, 413),
        ("well over the limit", PAYLOAD_LIMIT + 65_536, 413),
    ];
    for (case, size, expected) in cases {
        let answered = invoke_bytes(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/orders"),
            &[("content-type", "application/json")],
            Bytes::from(vec![b'a'; size]),
        )
        .await;
        assert_eq!(
            answered.status, expected,
            "case {case:?} ({size} bytes against the {PAYLOAD_LIMIT}-byte limit): expected \
             {expected}, got {} with {:?}",
            answered.status,
            answered.text()
        );
        if expected == 413 {
            // Refused at the edge: the integration never ran, so none of its body is in the
            // answer, and the answer is the endpoint's own — stated with a text media type,
            // which the api's own customization of the 4xx class does not reach.
            // The sentence API Gateway answers an over-sized payload with: fixed text that
            // names the LIMIT it enforced, which is the one variable part of it (the
            // published REST API payload quota, written out here independently of the crate).
            assert_eq!(
                answered.text(),
                format!("HTTP content length exceeded {PAYLOAD_LIMIT} bytes."),
                "case {case:?}: expected the over-sized-payload sentence naming the enforced \
                 limit, as text under the media type the refusal declares, got {:?}",
                answered.text()
            );
            assert_eq!(
                answered.header("x-gw"),
                None,
                "case {case:?}: expected the api's gateway-response customization not to \
                 reach a refusal taken before its records were read, got {:?}",
                answered.header("x-gw")
            );
            // The media type the endpoint states for the refusal it takes at the edge.
            assert_eq!(
                answered.header("content-type"),
                Some("text; charset=utf-8"),
                "case {case:?}: expected the edge refusal's own media type, got {:?}",
                answered.header("content-type")
            );
        } else {
            assert_eq!(
                answered.text(),
                served,
                "case {case:?}: expected the integration's body, got {:?}",
                answered.text()
            );
        }
    }
}

#[tokio::test]
async fn a_response_past_the_minimum_compression_size_is_served_under_the_accepted_coding() {
    // The body the integration answers: long enough to be over the threshold the api sets,
    // and compressible text.
    let large = format!(r#"{{"filler":"{}"}}"#, "compress-me ".repeat(300));
    let small = r#"{"filler":"short"}"#.to_string();
    /// The threshold every compressing api in this suite is created with — inside the
    /// documented `0`..=`10485760` range of `RestApi$minimumCompressionSize`.
    const THRESHOLD: usize = 1_024;

    struct Case {
        name: &'static str,
        /// `minimumCompressionSize`, or `None` for an api that enables no compression.
        threshold: Option<usize>,
        /// Whether the route answers the large body or the small one.
        large_body: bool,
        accept_encoding: Option<&'static str>,
        /// The `Content-Encoding` the answer is expected to carry.
        expected_encoding: Option<&'static str>,
    }

    // Rows differ along what the rule generalises over: the body's size against the
    // threshold, the coding the client accepts, and whether the api enables compression at
    // all.
    let cases = [
        Case {
            name: "a body over the threshold, gzip accepted",
            threshold: Some(THRESHOLD),
            large_body: true,
            accept_encoding: Some("gzip, deflate"),
            expected_encoding: Some("gzip"),
        },
        Case {
            name: "a body over the threshold, only deflate accepted",
            threshold: Some(THRESHOLD),
            large_body: true,
            accept_encoding: Some("deflate"),
            expected_encoding: Some("deflate"),
        },
        Case {
            name: "a body under the threshold is served uncompressed",
            threshold: Some(THRESHOLD),
            large_body: false,
            accept_encoding: Some("gzip, deflate"),
            expected_encoding: None,
        },
        Case {
            name: "a threshold of zero compresses a small body too",
            threshold: Some(0),
            large_body: false,
            accept_encoding: Some("gzip"),
            expected_encoding: Some("gzip"),
        },
        Case {
            name: "identity is the bytes as they are",
            threshold: Some(THRESHOLD),
            large_body: true,
            accept_encoding: Some("identity"),
            expected_encoding: None,
        },
        Case {
            name: "a client that accepts no coding gets none",
            threshold: Some(THRESHOLD),
            large_body: true,
            accept_encoding: None,
            expected_encoding: None,
        },
        Case {
            name: "an api that enables no compression never compresses",
            threshold: None,
            large_body: true,
            accept_encoding: Some("gzip, deflate"),
            expected_encoding: None,
        },
    ];

    for case in cases {
        let gateway = Gateway::new();
        let members = match case.threshold {
            Some(threshold) => json!({ "minimumCompressionSize": threshold }),
            None => json!({}),
        };
        let (api, root) = create_api_with(&gateway, "compression", members).await;
        let served = if case.large_body {
            large.clone()
        } else {
            small.clone()
        };
        mock_route(&gateway, &api, &root, "report", &served).await;
        deploy(&gateway, &api, STAGE).await;

        let mut headers: Vec<(&str, &str)> = vec![("content-type", "application/json")];
        if let Some(accepted) = case.accept_encoding {
            headers.push(("accept-encoding", accepted));
        }
        let answered = invoke_bytes(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/report"),
            &headers,
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: expected 200, got {} with {:?}",
            case.name,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.header("content-encoding"),
            case.expected_encoding,
            "case {:?}: expected Content-Encoding {:?}, got {:?}",
            case.name,
            case.expected_encoding,
            answered.header("content-encoding")
        );
        // Whatever the coding, the bytes the client receives decode to the body the
        // integration answered: nothing is relabelled.
        let decoded = match case.expected_encoding {
            None => answered.body.clone(),
            Some("gzip") => {
                let mut decoded = Vec::new();
                flate2::read::GzDecoder::new(&answered.body[..])
                    .read_to_end(&mut decoded)
                    .unwrap_or_else(|error| {
                        panic!("case {:?}: the body does not decode as gzip: {error}", case.name)
                    });
                decoded
            }
            Some(_) => {
                let mut decoded = Vec::new();
                flate2::read::ZlibDecoder::new(&answered.body[..])
                    .read_to_end(&mut decoded)
                    .unwrap_or_else(|error| {
                        panic!(
                            "case {:?}: the body does not decode as deflate: {error}",
                            case.name
                        )
                    });
                decoded
            }
        };
        assert_eq!(
            String::from_utf8_lossy(&decoded),
            served,
            "case {:?}: expected the body to decode to the integration's {} bytes, got {} \
             bytes",
            case.name,
            served.len(),
            decoded.len()
        );
        // A compressed answer states the length of what it sent, which is the compressed
        // body rather than the one the integration produced.
        assert_eq!(
            answered.header("content-length").map(str::to_owned),
            Some(answered.body.len().to_string()),
            "case {:?}: expected Content-Length to be the {} bytes sent, got {:?}",
            case.name,
            answered.body.len(),
            answered.header("content-length")
        );
    }
}

/// `UpdateRestApi` replacing one api-level member, which is how a developer changes a setting
/// on an api that already has a deployed stage.
async fn replace_member(gateway: &Gateway, api: &str, path: &str, value: Option<&str>) {
    let operation = match value {
        Some(value) => json!({ "op": "replace", "path": path, "value": value }),
        None => json!({ "op": "remove", "path": path }),
    };
    let answer = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}"),
            Some(json!({ "patchOperations": [operation] })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case UpdateRestApi({path} = {value:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
}

#[tokio::test]
async fn an_api_level_setting_reaches_a_deployed_stage_only_at_the_next_deployment() {
    // "A Deployment resource is a snapshot of your REST API configuration" (`Deployment`), so
    // every api-level member a stage serves by is the one the deployment it points at
    // captured: a change to one is served only once the api is deployed again. The member
    // this case drives is `minimumCompressionSize`, whose effect a client can read straight
    // off the answer.
    let gateway = Gateway::new();
    let (api, root) = create_api_with(&gateway, "redeploy-settings", json!({})).await;
    // Long enough to be over every threshold a row sets, and compressible.
    let served = format!(r#"{{"filler":"{}"}}"#, "compress-me ".repeat(300));
    mock_route(&gateway, &api, &root, "report", &served).await;
    deploy(&gateway, &api, STAGE).await;

    /// What one step does to the api's own records before it reads the stage again.
    enum Change {
        /// Nothing: the step only deploys and reads.
        None,
        /// `minimumCompressionSize` replaced with this value.
        Set(&'static str),
        /// `minimumCompressionSize` removed, which disables compression.
        Removed,
    }

    /// One step of the walk: what the api-level member is changed to, whether the api is
    /// deployed again after the change, and the coding the stage then serves under.
    struct Step {
        name: &'static str,
        change: Change,
        redeploy: bool,
        expected_encoding: Option<&'static str>,
    }

    // The rows walk the rule in both directions — a setting ENABLED and a setting REMOVED —
    // each read before and after the deployment that captures it, so what the stage serves
    // changes at the deployment and never at the change.
    let steps = [
        Step {
            name: "compression enabled, before any new deployment",
            change: Change::Set("0"),
            redeploy: false,
            expected_encoding: None,
        },
        Step {
            name: "the same setting, after the api is deployed again",
            change: Change::None,
            redeploy: true,
            expected_encoding: Some("gzip"),
        },
        Step {
            name: "compression removed, before any new deployment",
            change: Change::Removed,
            redeploy: false,
            expected_encoding: Some("gzip"),
        },
        Step {
            name: "the removal, after the api is deployed again",
            change: Change::None,
            redeploy: true,
            expected_encoding: None,
        },
    ];
    for step in steps {
        match step.change {
            Change::None => {}
            Change::Set(threshold) => {
                replace_member(&gateway, &api, "/minimumCompressionSize", Some(threshold)).await;
            }
            Change::Removed => {
                replace_member(&gateway, &api, "/minimumCompressionSize", None).await;
            }
        }
        if step.redeploy {
            deploy(&gateway, &api, STAGE).await;
        }
        let answered = invoke_bytes(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/report"),
            &[
                ("content-type", "application/json"),
                ("accept-encoding", "gzip, deflate"),
            ],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: expected 200, got {} with {:?}",
            step.name,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.header("content-encoding"),
            step.expected_encoding,
            "case {:?}: expected Content-Encoding {:?}, got {:?}",
            step.name,
            step.expected_encoding,
            answered.header("content-encoding")
        );
    }
}

#[tokio::test]
async fn a_payload_that_does_not_decode_under_its_declared_coding_is_refused() {
    // The endpoint decodes a request payload under the content codings it also serves an
    // answer under — `gzip`, `deflate` and `identity`, the encodings API Gateway's own
    // payload-compression documentation names — so a payload that declares one of them and
    // is not encoded under it cannot be decoded at all and is refused `415` with an EMPTY
    // body, before anything of the api is read — and so is a request declaring a coding the
    // endpoint does not decode at all. A payload that DOES decode reaches the
    // integration decoded, which is what this route echoes back.
    let gateway = Gateway::new();
    let (api, root) = create_api_with(&gateway, "request-decoding", json!({})).await;
    let resource = resource_under(&gateway, &api, &root, "report").await;
    put_method(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    // The MOCK's request template reads a member OF THE METHOD REQUEST's own payload, so
    // what the integration was given is readable off the answer: a payload the endpoint did
    // not decode renders no member at all.
    put_integration(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": {
                "application/json": r#"{"statusCode": 200, "echo": $input.json('$.order')}"#,
            },
        }),
    )
    .await;
    method_response(&gateway, &api, &resource, "POST", "200", json!({})).await;
    integration_response(
        &gateway,
        &api,
        &resource,
        "POST",
        "200",
        json!({ "responseTemplates": { "application/json": "$input.body" } }),
    )
    .await;
    deploy(&gateway, &api, STAGE).await;

    /// `plain` as the gzip framing writes it.
    fn gzipped(plain: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, plain).expect("the encoder takes bytes");
        encoder.finish().expect("the encoder finishes")
    }

    /// `plain` as the zlib framing of `deflate` writes it.
    fn deflated(plain: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, plain).expect("the encoder takes bytes");
        encoder.finish().expect("the encoder finishes")
    }

    let plain = br#"{"order":"1"}"#.to_vec();
    /// What the integration echoes for a payload the endpoint handed it decoded.
    const ECHOED: &str = r#"{"statusCode": 200, "echo": "1"}"#;
    // Rows differ along what the rule generalises over: WHICH coding the request declares,
    // and whether the payload really is that coding — encoded under the declared coding,
    // encoded under the other one, not encoded at all, truncated, and a coding this endpoint
    // decodes nothing for.
    let cases: [(&str, Option<&str>, Vec<u8>, u16); 9] = [
        ("no coding declared", None, plain.clone(), 200),
        ("identity over plain bytes", Some("identity"), plain.clone(), 200),
        ("gzip over gzip bytes", Some("gzip"), gzipped(&plain), 200),
        ("deflate over zlib bytes", Some("deflate"), deflated(&plain), 200),
        ("gzip over plain bytes", Some("gzip"), plain.clone(), 415),
        ("deflate over plain bytes", Some("deflate"), plain.clone(), 415),
        ("gzip over deflate bytes", Some("gzip"), deflated(&plain), 415),
        (
            "gzip over a truncated gzip stream",
            Some("gzip"),
            gzipped(&plain)[..gzipped(&plain).len() - 4].to_vec(),
            415,
        ),
        // A coding the endpoint does not decode at all: there is no payload under it the
        // endpoint can process, so it is refused like one that does not decode.
        ("a coding the endpoint does not decode", Some("br"), plain.clone(), 415),
    ];
    for (case, declared, payload, expected) in cases {
        let mut headers: Vec<(&str, &str)> = vec![("content-type", "application/json")];
        if let Some(declared) = declared {
            headers.push(("content-encoding", declared));
        }
        let answered = invoke_bytes(
            &gateway,
            &api,
            "POST",
            &format!("/{STAGE}/report"),
            &headers,
            Bytes::from(payload),
        )
        .await;
        assert_eq!(
            answered.status, expected,
            "case {case:?}: expected {expected}, got {} with {:?}",
            answered.status,
            answered.text()
        );
        if expected == 415 {
            // Refused at the edge: the integration never ran, and the refusal carries no
            // body at all — there is none for the api's own gateway responses to word.
            assert!(
                answered.body.is_empty(),
                "case {case:?}: expected an empty body, got {:?}",
                answered.text()
            );
        } else {
            // Served: the integration was given the payload the coding stood for, which is
            // what the member it echoes was read out of.
            assert_eq!(
                answered.text(),
                ECHOED,
                "case {case:?}: expected the integration to be given the decoded payload, got \
                 {:?}",
                answered.text()
            );
        }
    }
}
