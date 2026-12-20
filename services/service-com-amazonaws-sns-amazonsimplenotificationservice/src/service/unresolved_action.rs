// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a call whose `Action` names no operation it has.
//!
//! An AWS Query call states the operation it is for in its `Action` field and the API version
//! that operation is asked for in its `Version` field, and the service resolves the PAIR: a
//! request naming an action this model declares no operation for is refused `400`
//! `InvalidAction`, naming the action it could not find and the version it looked for it in.
//! That sentence is one rule for every Query front door and is stated once
//! ([`::service_common::query_unresolved_action`]); what this module owns is the part only
//! this service knows — WHERE the pair is read from, and which version a call that names none
//! is looked up at.
//!
//! Both halves of the pair are read from wherever the request carries its CALL: the
//! form-encoded body, which is where this protocol puts it, and the query string for a call
//! that travels as a `GET` instead — the form the links this service hands a subscriber are
//! followed in, and the form SigV4's query-parameter scheme puts the whole call in. Reading
//! the body alone would answer a `GET` whose query string plainly carries `Action=…` that its
//! request named no action at all.
//!
//! A request that names NO action anywhere is left to the framework's own diagnostic: there is
//! no action to report as not found, and the absence of the field is a different thing to tell
//! the caller about than an action that does not resolve.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};

/// The one API version this service's model declares
/// (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json")`
/// gives `version: 2010-03-31`).
///
/// It is the version a call that states none is looked up at: the version is the client's
/// statement of which API it compiled against, and with none stated there is nothing to
/// disagree with, so the front door's own API is the one the action was not found in.
pub(super) const API_VERSION: &str = "2010-03-31";

/// The field naming the action a call is for.
const ACTION_FIELD: &str = "Action";

/// The field naming the API version a call is made against.
const VERSION_FIELD: &str = "Version";

/// The refusal for `req`, or `None` when the request names no action at all (see the
/// [module docs](self)), which leaves it on the framework's own rendering.
///
/// The envelope is the shared one; the `<RequestId>` every error document of this service
/// carries is added by the caller, which is the one writer every response of this service
/// passes through ([`super::with_request_id`]).
pub(super) fn unresolved_action_response(req: &RtRequest) -> Option<RtResponse> {
    let call = call(req);
    let action = field(call.as_bytes(), ACTION_FIELD)?;
    let version = field(call.as_bytes(), VERSION_FIELD).unwrap_or_else(|| API_VERSION.to_string());
    Some(
        ::service_common::query_unresolved_action::unresolved_pair_response(&action, &version),
    )
}

/// The `name=value&…` text `req` carries its CALL in: the form-encoded body where that body
/// names an action, which is where this protocol puts the call, and the URI's query string
/// otherwise — the form a `GET` carries the same call in.
///
/// Both halves of the pair are read from the ONE text, so a request cannot be reported as
/// naming one call's action at another call's version.
fn call(req: &RtRequest) -> String {
    let body = req
        .body()
        .bytes()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default();
    if field(body.as_bytes(), ACTION_FIELD).is_some() {
        return body;
    }
    req.uri()
        .split_once('?')
        .map(|(_path, query)| query.to_string())
        .unwrap_or_default()
}

/// One field of a `name=value&…` text, decoded as the form encoding both the body and a query
/// string are written in — the framework's own reader, so a value a client percent-encoded is
/// reported as the client spelled it.
fn field(encoded: &[u8], name: &str) -> Option<String> {
    ::aws_smithy_schema_server::parse_form_urlencoded(encoded)
        .into_iter()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// One request as the router hands it to this seam: a method, a URI and a body.
    fn request(method: &str, uri: &str, body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.set_method(method)
            .expect("the method is a valid HTTP method");
        req.set_uri(uri).expect("the URI is valid");
        req
    }

    /// The text of the one `<name>…</name>` element of the refusal.
    fn element(body: &str, name: &str) -> Option<String> {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = body.find(&open)? + open.len();
        let end = body[start..].find(&close)? + start;
        Some(body[start..end].to_string())
    }

    /// The whole body of the refusal for `req`, or `None` where this seam declines.
    fn refusal(req: &RtRequest) -> Option<String> {
        let resp = unresolved_action_response(req)?;
        Some(
            String::from_utf8(resp.body().bytes().expect("an in-memory body").to_vec())
                .expect("a UTF-8 body"),
        )
    }

    /// RULE: the pair is read from wherever the request carries its call, and a request
    /// carrying no action anywhere is left to the framework.
    ///
    /// The rows differ along where the call is (a form body, a query string, both), whether
    /// the call states a version at all, and how the action is spelled.
    #[test]
    fn the_pair_is_read_from_the_call_wherever_it_is_carried() {
        let rows: &[(&str, RtRequest, Option<&str>)] = &[
            (
                "a form-encoded body",
                request("POST", "/", "Action=BogusAction&Version=2010-03-31"),
                Some("Could not find operation BogusAction for version 2010-03-31"),
            ),
            (
                "a query string, with no body at all",
                request("GET", "/?Action=BogusAction&Version=2010-03-31", ""),
                Some("Could not find operation BogusAction for version 2010-03-31"),
            ),
            (
                "a query string naming another version",
                request("GET", "/?Action=BogusAction&Version=2099-01-01", ""),
                Some("Could not find operation BogusAction for version 2099-01-01"),
            ),
            (
                "a call stating no version",
                request("POST", "/", "Action=BogusAction"),
                Some("Could not find operation BogusAction for version 2010-03-31"),
            ),
            (
                "an action of another API, at this one's version",
                request("POST", "/", "Action=SendMessage&Version=2010-03-31"),
                Some("Could not find operation SendMessage for version 2010-03-31"),
            ),
            (
                "a body-carried call, with a query string beside it",
                request(
                    "POST",
                    "/?Action=FromTheQuery&Version=2099-01-01",
                    "Action=FromTheBody&Version=2010-03-31",
                ),
                Some("Could not find operation FromTheBody for version 2010-03-31"),
            ),
            (
                "a percent-encoded action",
                request("GET", "/?Action=Bogus%20Action&Version=2010-03-31", ""),
                Some("Could not find operation Bogus Action for version 2010-03-31"),
            ),
            (
                "a request naming no action anywhere",
                request("POST", "/", "Version=2010-03-31"),
                None,
            ),
            ("an empty request", request("POST", "/", ""), None),
        ];
        for (case, req, expected) in rows {
            let actual = refusal(req).and_then(|body| element(&body, "Message"));
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal is the `awsQuery` error envelope under HTTP 400 — a `Sender` fault,
    /// since the caller named the action — with the `InvalidAction` code.
    #[test]
    fn the_refusal_is_a_four_hundred_invalid_action_envelope() {
        let req = request("POST", "/", "Action=BogusAction&Version=2010-03-31");
        let resp =
            unresolved_action_response(&req).expect("an action that resolves to no operation");
        let status = resp.status().as_u16();
        let body = String::from_utf8(resp.body().bytes().expect("an in-memory body").to_vec())
            .expect("a UTF-8 body");
        let stated = (
            status,
            element(&body, "Type"),
            element(&body, "Code"),
            resp.headers().get("content-type").map(str::to_string),
        );
        let expected = (
            400,
            Some("Sender".to_string()),
            Some("InvalidAction".to_string()),
            Some("text/xml".to_string()),
        );
        assert_eq!(
            stated, expected,
            "expected {expected:?}, got {stated:?} for {body}"
        );
    }
}
