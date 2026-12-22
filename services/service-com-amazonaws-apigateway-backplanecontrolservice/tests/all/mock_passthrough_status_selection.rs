// SPDX-License-Identifier: CC0-1.0

//! What a `MOCK` integration answers when `passthroughBehavior` lets the method request BODY
//! through unmapped instead of selecting a request template for it.
//!
//! THE RULE UNDER TEST, one level above any one integration:
//!
//! > A `MOCK` integration has no back end, so what it answers IS its integration request, and
//! > the `statusCode` that text names is the result its integration responses are selected
//! > against. WHICH text that is follows the integration's own `requestTemplates` and
//! > `passthroughBehavior` — "the pass-through behavior for incoming requests based on the
//! > `Content-Type` header in the request, and the available mapping templates specified as
//! > the `requestTemplates` property": the template the request's content type keys, rendered
//! > against the call, where one keys it; otherwise the method request's own body under
//! > `WHEN_NO_MATCH`, the same body under `WHEN_NO_TEMPLATES` only while the integration
//! > declares no template at all, and a `415` refusal under `NEVER` and under
//! > `WHEN_NO_TEMPLATES` with a template declared. A text that names no `statusCode` names no
//! > result, and the call maps to the integration response no `selectionPattern` covers.
//!
//! Why it matters: `WHEN_NO_MATCH` is the behaviour a caller posting a content type no
//! template keys relies on — its bytes are what the integration is handed. A behaviour that
//! mapped the body anyway, or that passed it through and then ignored what it says, would make
//! `WHEN_NO_MATCH`, `WHEN_NO_TEMPLATES` and `NEVER` indistinguishable on the wire, so a
//! configuration change AWS honours would have no observable effect.
//!
//! The rows span what the rule generalises over: the integration's `passthroughBehavior` (each
//! of the three documented values and the omitted default) crossed with whether it declares a
//! request template at all, the CONTENT TYPE the request declares (the one a template keys, one
//! no template keys, and none at all), and the BODY the request carries (a `statusCode` a
//! pattern covers exactly, one its class pattern covers, one written as a JSON string, one the
//! api holds no response for, a JSON object naming none, text that is no JSON, bytes that are
//! no text, and no body at all).
//!
//! Every case drives the real wire path — the api's own invoke host through the multi-service
//! router, with the control plane driven through the same emulator — so what is asserted is
//! what a client of the published invoke URL sees.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::execute_api_data_plane::{deploy, integration_response, method_response, put_integration, put_method};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_edge_admission::{invoke_bytes, Answered};

/// The stage every method of this suite is deployed to; no row turns on the stage name.
const STAGE: &str = "pt";

/// The content type the declared request template is keyed by, and the one a row sends to
/// reach it.
const KEYED_TYPE: &str = "application/json";

/// A content type no request template of this suite keys, which is what `passthroughBehavior`
/// decides.
const UNMAPPED_TYPE: &str = "text/plain";

/// The request template the declaring forms carry under [`KEYED_TYPE`]: the documented `MOCK`
/// form, a literal object naming the status to return.
const KEYED_TEMPLATE: &str = "{\"statusCode\": 200}";

/// The integration responses every method of this suite declares: the catch-all no
/// `selectionPattern` covers, the one keyed by an exact result, and the one covering a class.
const CATCH_ALL_BRANCH: &str = "catch-all";
const CREATED_BRANCH: &str = "created";
const SERVER_BRANCH: &str = "server-class";

/// The body the branch for `branch` renders, which is what tells WHICH branch answered.
fn branch_body(branch: &str) -> String {
    format!("{{\"branch\":\"{branch}\"}}")
}

/// The sentence a refusal of an unmapped content type carries; see
/// `crate::served_refusal_body_terminator_by_class`, which owns that body's framing.
const UNSUPPORTED_MEDIA_TYPE: &str = "Unsupported Media Type";

/// What an integration does with a request of one content type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Disposition {
    /// A template keys the type, so the integration request is that template rendered — which
    /// here names `200` whatever the request carried.
    Mapped,
    /// No template keys the type and the behaviour passes the body through, so the BODY is the
    /// integration request and what it names decides the branch.
    Passed,
    /// No template keys the type and the behaviour forbids passing it through: `415`.
    Refused,
}

/// One integration configuration, and what it does with each of the three content types the
/// rows send.
struct Form {
    /// What a failing row is reported as.
    name: &'static str,
    /// The resource this form's method is put on.
    path_part: &'static str,
    /// Whether the integration declares the [`KEYED_TYPE`] request template.
    declares_template: bool,
    /// The `passthroughBehavior` the integration carries, or `None` to leave it out — which
    /// leaves the documented default, `WHEN_NO_MATCH`.
    passthrough: Option<&'static str>,
    /// What a request declaring [`KEYED_TYPE`] gets.
    keyed: Disposition,
    /// What a request declaring [`UNMAPPED_TYPE`] gets.
    unmapped: Disposition,
    /// What a request declaring NO content type gets: API Gateway selects a template for it by
    /// the JSON media type, so it is the keyed type's disposition.
    undeclared: Disposition,
}

const FORMS: &[Form] = &[
    Form {
        name: "a declared template under WHEN_NO_MATCH",
        path_part: "lenient",
        declares_template: true,
        passthrough: Some("WHEN_NO_MATCH"),
        keyed: Disposition::Mapped,
        unmapped: Disposition::Passed,
        undeclared: Disposition::Mapped,
    },
    Form {
        name: "a declared template under the omitted default behaviour",
        path_part: "default",
        declares_template: true,
        passthrough: None,
        keyed: Disposition::Mapped,
        unmapped: Disposition::Passed,
        undeclared: Disposition::Mapped,
    },
    Form {
        name: "a declared template under WHEN_NO_TEMPLATES",
        path_part: "strict",
        declares_template: true,
        passthrough: Some("WHEN_NO_TEMPLATES"),
        keyed: Disposition::Mapped,
        unmapped: Disposition::Refused,
        undeclared: Disposition::Mapped,
    },
    Form {
        name: "a declared template under NEVER",
        path_part: "never",
        declares_template: true,
        passthrough: Some("NEVER"),
        keyed: Disposition::Mapped,
        unmapped: Disposition::Refused,
        undeclared: Disposition::Mapped,
    },
    Form {
        name: "no template at all under WHEN_NO_TEMPLATES",
        path_part: "templateless-strict",
        declares_template: false,
        passthrough: Some("WHEN_NO_TEMPLATES"),
        keyed: Disposition::Passed,
        unmapped: Disposition::Passed,
        undeclared: Disposition::Passed,
    },
    Form {
        name: "no template at all under WHEN_NO_MATCH",
        path_part: "templateless-lenient",
        declares_template: false,
        passthrough: Some("WHEN_NO_MATCH"),
        keyed: Disposition::Passed,
        unmapped: Disposition::Passed,
        undeclared: Disposition::Passed,
    },
    Form {
        name: "no template at all under NEVER",
        path_part: "templateless-never",
        declares_template: false,
        passthrough: Some("NEVER"),
        keyed: Disposition::Refused,
        unmapped: Disposition::Refused,
        undeclared: Disposition::Refused,
    },
];

/// One body a row sends, and the branch the `MOCK` answers from when that body IS the
/// integration request.
struct Body {
    /// What a failing row is reported as.
    name: &'static str,
    bytes: &'static [u8],
    /// The status the answer carries when this body is passed through.
    passed_status: u16,
    /// The branch the answer is rendered from when this body is passed through.
    passed_branch: &'static str,
}

const BODIES: &[Body] = &[
    Body {
        name: "a statusCode an exact pattern covers",
        bytes: b"{\"statusCode\": 201}",
        passed_status: 201,
        passed_branch: CREATED_BRANCH,
    },
    Body {
        name: "the same statusCode written as a JSON string",
        bytes: b"{\"statusCode\": \"201\"}",
        passed_status: 201,
        passed_branch: CREATED_BRANCH,
    },
    Body {
        name: "a statusCode a class pattern covers",
        bytes: b"{\"statusCode\": 503}",
        passed_status: 500,
        passed_branch: SERVER_BRANCH,
    },
    Body {
        name: "a statusCode no pattern covers and no response is keyed by",
        bytes: b"{\"statusCode\": 404}",
        passed_status: 200,
        passed_branch: CATCH_ALL_BRANCH,
    },
    Body {
        name: "a JSON object naming no statusCode",
        bytes: b"{\"sent\":true}",
        passed_status: 200,
        passed_branch: CATCH_ALL_BRANCH,
    },
    Body {
        name: "text that is no JSON at all",
        bytes: b"statusCode=201",
        passed_status: 200,
        passed_branch: CATCH_ALL_BRANCH,
    },
    Body {
        name: "bytes that are no text at all",
        bytes: &[0xff, 0xfe, 0x00, 0x01],
        passed_status: 200,
        passed_branch: CATCH_ALL_BRANCH,
    },
    Body {
        name: "no body at all",
        bytes: b"",
        passed_status: 200,
        passed_branch: CATCH_ALL_BRANCH,
    },
];

/// The `MOCK` `POST` of `form`: the method, the integration the form configures, and the three
/// branches every form declares.
async fn mock_form(gateway: &Gateway, api: &str, root: &str, form: &Form) {
    let resource = resource_under(gateway, api, root, form.path_part).await;
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    let mut integration = json!({ "type": "MOCK" });
    if form.declares_template {
        integration["requestTemplates"] = json!({ KEYED_TYPE: KEYED_TEMPLATE });
    }
    if let Some(passthrough) = form.passthrough {
        integration["passthroughBehavior"] = json!(passthrough);
    }
    put_integration(gateway, api, &resource, "POST", integration).await;
    // The branches: the catch-all declares no `selectionPattern` at all, the `201` one is
    // selected by that exact result, and the `500` one covers the whole 5xx class.
    let branches: &[(&str, &str, Option<&str>)] = &[
        ("200", CATCH_ALL_BRANCH, None),
        ("201", CREATED_BRANCH, Some("201")),
        ("500", SERVER_BRANCH, Some(r"5\d{2}")),
    ];
    for (status, branch, pattern) in branches {
        method_response(gateway, api, &resource, "POST", status, json!({})).await;
        let mut response = json!({
            "responseTemplates": { KEYED_TYPE: branch_body(branch) },
        });
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        integration_response(gateway, api, &resource, "POST", status, response).await;
    }
}

/// What a row expects of the answer under `disposition`.
fn expected(disposition: Disposition, body: &Body) -> (u16, Option<String>) {
    match disposition {
        // The template this suite declares names `200` whatever the request carried, so a
        // mapped call answers the catch-all branch.
        Disposition::Mapped => (200, Some(branch_body(CATCH_ALL_BRANCH))),
        Disposition::Passed => (body.passed_status, Some(branch_body(body.passed_branch))),
        Disposition::Refused => (415, None),
    }
}

#[tokio::test]
async fn a_passed_through_body_is_the_mocks_integration_request() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "mock-passthrough-status").await;
    for form in FORMS {
        mock_form(&gateway, &api, &root, form).await;
    }
    deploy(&gateway, &api, STAGE).await;

    let declared: &[(&str, Option<&str>)] = &[
        ("the content type a template keys", Some(KEYED_TYPE)),
        ("a content type no template keys", Some(UNMAPPED_TYPE)),
        ("no content type at all", None),
    ];
    for form in FORMS {
        for (declared_case, content_type) in declared {
            let disposition = match content_type {
                Some(value) if *value == KEYED_TYPE => form.keyed,
                Some(_) => form.unmapped,
                None => form.undeclared,
            };
            for body in BODIES {
                let case = format!("{} / {declared_case} / {}", form.name, body.name);
                let headers: Vec<(&str, &str)> = content_type
                    .map(|value| vec![("content-type", value)])
                    .unwrap_or_default();
                let answered = invoke_bytes(
                    &gateway,
                    &api,
                    "POST",
                    &format!("/{STAGE}/{}", form.path_part),
                    &headers,
                    Bytes::from_static(body.bytes),
                )
                .await;
                let (status, expected_body) = expected(disposition, body);
                assert_answer(&case, &answered, status, expected_body.as_deref());
            }
        }
    }
}

/// Assert the status and the body of one answer: the branch's own rendering for a call the
/// integration answered, and the refusal's sentence for one it would not.
fn assert_answer(case: &str, answered: &Answered, status: u16, body: Option<&str>) {
    assert_eq!(
        answered.status,
        status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    let served = answered.text();
    match body {
        Some(expected) => assert_eq!(
            served, expected,
            "case {case:?}: expected the branch's body {expected:?}, got {served:?}"
        ),
        None => {
            let message = ::serde_json::from_str::<Value>(&served)
                .ok()
                .and_then(|document| {
                    document
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            assert_eq!(
                message.as_deref(),
                Some(UNSUPPORTED_MEDIA_TYPE),
                "case {case:?}: expected the refusal {UNSUPPORTED_MEDIA_TYPE:?}, got {served:?}"
            );
        }
    }
}
