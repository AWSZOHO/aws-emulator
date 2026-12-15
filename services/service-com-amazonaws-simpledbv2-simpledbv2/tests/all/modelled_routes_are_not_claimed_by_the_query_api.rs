// SPDX-License-Identifier: CC0-1.0

//! Which of the two APIs on the `sdb` endpoint answers a request is decided by the PATH it
//! was addressed to.
//!
//! RULE: the Amazon SimpleDB 2009-04-15 AWS Query API is addressed on the endpoint's ROOT
//! path, and every modelled operation of this service is addressed on the route its own
//! `@http` trait binds
//! (`smithy_query(query="digest",model_path="services/service-com-amazonaws-simpledbv2-simpledbv2/smithy-model/com-amazonaws-simpledbv2-simpledbv2.json")`
//! reports `POST /v2/GetExport`, `POST /v2/ListExports` and `POST /v2/StartDomainExport`),
//! so a request addressed to one of those routes is answered by the operation bound to it
//! and NOTHING among the request's parameters moves it onto the unmodelled surface — not an
//! `Action` in a form-encoded body, and not one in the query string of a request with no
//! body, which is the other place that API's parameters are read from.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, the
//! service's request-claiming seam and `override_operation` — so what is asserted is which
//! surface a client's request really reaches, and what it did to this service's store.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;

use crate::domain_export_lifecycle::{call, emulator, error_code, REGION};
use crate::simpledb_query_api::{served, texts_of, SDB_NAMESPACE};

/// The domain every case below names: created on the 2009-04-15 wire, and the thing a
/// request smuggled onto a modelled route would destroy.
const DOMAIN: &str = "orders";

/// A bucket name the modelled `S3BucketName` pattern admits, so the round-trip export
/// below is not refused on it.
const BUCKET: &str = "sdb-route-separation-bucket";

/// The media type every AWS Query API request declares its form-encoded body in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded; charset=utf-8";

/// How one row writes the parameters that would name a 2009-04-15 action.
#[derive(Clone, Copy, Debug)]
enum Carried {
    /// In a form-encoded body, as a client of that API posts them.
    FormBody,
    /// In the query string, with NO body at all — the other form the parameter reader
    /// falls back to.
    QueryString,
}

/// Which surface a request must be answered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answered {
    /// The unmodelled 2009-04-15 API: its own XML document, in its own namespace.
    QueryApi,
    /// The modelled restJson1 surface: never a document of that API.
    ModelledSurface,
}

/// One row: a request, and the surface that owes it an answer.
#[derive(Debug)]
struct Row<'a> {
    case: &'a str,
    method: &'a str,
    path: &'a str,
    carried: Carried,
    /// The parameters the request states, `Action` first.
    parameters: Vec<(&'a str, &'a str)>,
    answered: Answered,
}

/// Dispatch one request written exactly as `row` says, and hand back `(status, body)`.
///
/// The request carries a SigV4 credential scope naming this endpoint, which is the routing
/// signal an SDK request carries, so every row reaches this service and the only question
/// left is which of its two surfaces answers.
async fn dispatch(router: &MultiServiceRouter, row: &Row<'_>) -> (u16, String) {
    let mut form = ::form_urlencoded::Serializer::new(String::new());
    for (name, value) in &row.parameters {
        form.append_pair(name, value);
    }
    let encoded = form.finish();
    let (uri, body) = match row.carried {
        Carried::FormBody => (row.path.to_string(), encoded),
        Carried::QueryString => (format!("{}?{}", row.path, encoded), String::new()),
    };
    let mut request = http::Request::builder()
        .method(row.method)
        .uri(uri)
        .header("host", format!("sdb.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDSDBTEST/20260101/{REGION}/sdb/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    if matches!(row.carried, Carried::FormBody) {
        request = request.header("content-type", FORM_MEDIA_TYPE);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// The domain names this account holds, read on the 2009-04-15 wire.
async fn held_domains(router: &MultiServiceRouter) -> Vec<String> {
    texts_of(&served(router, "ListDomains", &[]).await, "DomainName")
}

/// RULE: a request addressed to a route this service's model binds is answered by the
/// operation bound to it, whatever `Action` and `Version` the request's parameters name;
/// only a request on the endpoint's root path is the unmodelled 2009-04-15 API's.
///
/// The rows differ along what the rule generalises over: WHICH modelled route is addressed
/// (each of the three the model binds), WHERE the parameters that name an action are
/// carried (a form-encoded body, and the query string of a request with no body), WHETHER
/// the request states that API's own `Version`, which action it names (a destructive one,
/// a reporting one, one no API publishes) and the METHOD it is sent with — beside the root
/// path itself, in both parameter forms, which is where that API really lives.
#[tokio::test]
async fn a_modelled_route_is_answered_by_its_own_operation_whatever_action_a_request_names() {
    let router = emulator();
    served(&router, "CreateDomain", &[("DomainName", DOMAIN)]).await;

    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "a destructive action in a form body on the GetExport route",
            method: "POST",
            path: "/v2/GetExport",
            carried: Carried::FormBody,
            parameters: vec![
                ("Action", "DeleteDomain"),
                ("Version", API_VERSION),
                ("DomainName", DOMAIN),
            ],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a destructive action in the query string of a bodiless GetExport request",
            method: "POST",
            path: "/v2/GetExport",
            carried: Carried::QueryString,
            parameters: vec![
                ("Action", "DeleteDomain"),
                ("Version", API_VERSION),
                ("DomainName", DOMAIN),
            ],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a destructive action in a form body on the ListExports route",
            method: "POST",
            path: "/v2/ListExports",
            carried: Carried::FormBody,
            parameters: vec![
                ("Action", "DeleteDomain"),
                ("Version", API_VERSION),
                ("DomainName", DOMAIN),
            ],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a destructive action in a form body on the StartDomainExport route",
            method: "POST",
            path: "/v2/StartDomainExport",
            carried: Carried::FormBody,
            parameters: vec![
                ("Action", "DeleteDomain"),
                ("Version", API_VERSION),
                ("DomainName", DOMAIN),
            ],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a reporting action of that API on a modelled route",
            method: "POST",
            path: "/v2/ListExports",
            carried: Carried::FormBody,
            parameters: vec![("Action", "ListDomains"), ("Version", API_VERSION)],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "an action no API on this endpoint publishes, on a modelled route",
            method: "POST",
            path: "/v2/GetExport",
            carried: Carried::FormBody,
            parameters: vec![("Action", "ConjureDomain"), ("Version", API_VERSION)],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a destructive action naming no version at all, on a modelled route",
            method: "POST",
            path: "/v2/GetExport",
            carried: Carried::FormBody,
            parameters: vec![("Action", "DeleteDomain"), ("DomainName", DOMAIN)],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a destructive action sent with a method no modelled route binds",
            method: "GET",
            path: "/v2/GetExport",
            carried: Carried::QueryString,
            parameters: vec![
                ("Action", "DeleteDomain"),
                ("Version", API_VERSION),
                ("DomainName", DOMAIN),
            ],
            answered: Answered::ModelledSurface,
        },
        Row {
            case: "a reporting action in a form body on the root path, where that API lives",
            method: "POST",
            path: "/",
            carried: Carried::FormBody,
            parameters: vec![("Action", "ListDomains"), ("Version", API_VERSION)],
            answered: Answered::QueryApi,
        },
        Row {
            case: "a reporting action in the query string of a bodiless root-path request",
            method: "POST",
            path: "/",
            carried: Carried::QueryString,
            parameters: vec![("Action", "ListDomains"), ("Version", API_VERSION)],
            answered: Answered::QueryApi,
        },
    ];

    for row in &rows {
        let (status, body) = dispatch(&router, row).await;
        let answered = if body.contains(SDB_NAMESPACE) || body.contains("<Response><Errors>") {
            Answered::QueryApi
        } else {
            Answered::ModelledSurface
        };
        assert_eq!(
            answered, row.answered,
            "case {:?}: expected {:?} to answer, got {answered:?} — {status} with {body}",
            row.case, row.answered
        );
        assert_eq!(
            held_domains(&router).await,
            vec![DOMAIN.to_string()],
            "case {:?}: the domain this account holds must survive the request, which \
             named no action the modelled surface performs — {status} with {body}",
            row.case
        );
    }
}

/// RULE (the same one, read from the modelled side): a request addressed to a modelled
/// route is answered by that operation, so what it gets back is that operation's own
/// restJson1 answer — the framework's `ValidationException` for an absent `@required`
/// member — and the resources the request would have destroyed are still there to export.
#[tokio::test]
async fn a_modelled_route_answers_in_its_own_envelope_and_its_resources_survive() {
    let router = emulator();
    served(&router, "CreateDomain", &[("DomainName", DOMAIN)]).await;

    // `GetExport` on its own route, with a form body naming a destructive action of the
    // other API: the modelled operation answers, and its `@required` `exportArn` is absent.
    let row = Row {
        case: "GetExport reached on its own route",
        method: "POST",
        path: "/v2/GetExport",
        carried: Carried::FormBody,
        parameters: vec![
            ("Action", "DeleteDomain"),
            ("Version", API_VERSION),
            ("DomainName", DOMAIN),
        ],
        answered: Answered::ModelledSurface,
    };
    let (status, body) = dispatch(&router, &row).await;
    assert_eq!(
        status, 400,
        "case {:?}: the modelled operation must refuse a request naming no export, got \
         {status} with {body}",
        row.case
    );
    assert!(
        !body.contains(SDB_NAMESPACE),
        "case {:?}: the answer must be the modelled surface's, never a 2009-04-15 \
         document, got {body}",
        row.case
    );

    // The domain and its items really are still there: the modelled export of it is
    // accepted rather than refused as a domain this account does not hold.
    let (status, accepted) = call(
        &router,
        "StartDomainExport",
        &::serde_json::json!({ "domainName": DOMAIN, "s3Bucket": BUCKET }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the domain after the request: it must still be exportable, got {status} with \
         {accepted:?} ({})",
        error_code(&accepted)
    );
    assert_eq!(
        held_domains(&router).await,
        vec![DOMAIN.to_string()],
        "case the domain after the request: the account must still hold it"
    );
}
