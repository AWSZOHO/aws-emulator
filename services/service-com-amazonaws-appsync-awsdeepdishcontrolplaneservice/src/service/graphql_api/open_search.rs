// SPDX-License-Identifier: CC0-1.0

//! What a resolver step whose data source is of the `AMAZON_OPENSEARCH_SERVICE` type DOES: it
//! SENDS the search-engine request its request half described to the domain the data source was
//! configured with (`OpenSearchServiceDataSourceConfig$endpoint`, "The endpoint"), and the
//! document that domain answered is the result the step's response half is handed.
//!
//! The request half of such a step returns AppSync's own OpenSearch request object: the
//! `operation` the call is made with, the `path` it is made at, and `params` carrying the
//! `headers`, the `queryString` and the `body` it carries. What is bound into `$ctx.result` is
//! the domain's own answer DOCUMENT — a search answers `hits`, a write answers `_id` and
//! `result` — rather than an HTTP envelope, because that is the shape a response half of such a
//! step reads.
//!
//! Three things make this a real call rather than a reported one:
//!
//! * the request is SENT, over the emulator's own in-process transport (the callback handle this
//!   plane holds), so the Amazon OpenSearch Service this emulator mounts answers it at the
//!   address that service PUBLISHED for the domain, with no connection opened and nothing
//!   invented: the operation, the path, the query string, the fields and the body are the ones
//!   the step's definition rendered, forwarded as they stand;
//! * the request is SIGV4-SIGNED for the search service in the Region the data source configures
//!   (`OpenSearchServiceDataSourceConfig$awsRegion`), which is both what admits the call at a
//!   domain and what ROUTES it to one, since a signed AWS request names the service it is for in
//!   its own credential scope;
//! * such a call is made AS the role the data source names (`DataSource$serviceRoleArn`: "The
//!   system assumes this role when accessing the data source"): the request is signed with a
//!   SESSION of that role ([`super::role_session`]), so the domain resolves that session as its
//!   caller and ITS OWN authorization — the domain's access policy, and the fine-grained access
//!   control of a domain that has it — decides the call. A refusal is the domain's own, in its
//!   own words, and the step is handed it exactly as it is handed any other answer.
//!
//! A request object the data source CANNOT act on is never sent at all: the step reports it as a
//! fault of the definition that produced it, locating the member at fault. Those rules are the
//! request object's own, so they are applied to the object a REQUEST half returned and to
//! nothing else — the object a RESPONSE half returns is the field's value, and judging it by
//! them would refuse a perfectly good answer.
//!
//! Nothing of the stored record is changed here: this module reads the data source's
//! configuration and places one call.

use ::serde_json::Value as Json;

use super::PlaneContext;

/// The `AMAZON_OPENSEARCH_SERVICE` data source a step resolves against, as the step's own record
/// carries it.
#[derive(Debug, Clone, Copy)]
pub struct Configured<'a> {
    /// The data source's name, which an error of the step names it by.
    pub name: &'a str,
    /// `openSearchServiceConfig.endpoint` — "The endpoint" every request of this data source is
    /// sent to, which is the address the control plane published for the domain.
    pub endpoint: Option<&'a str>,
    /// `openSearchServiceConfig.awsRegion` — "The Amazon Web Services Region", which such a
    /// request is signed for; `None` for a configuration naming none, where the API's own Region
    /// is signed for.
    pub aws_region: Option<&'a str>,
    /// `serviceRoleArn`, the role AppSync makes the call under, or `None` for a data source that
    /// names none.
    pub service_role_arn: Option<&'a str>,
}

/// Send the request `requested` describes to `source`'s domain and answer the document the step's
/// response half is handed, or what the step did not resolve with — a [`Refused`], whose type is
/// what the step's own `ctx.error.type` carries.
pub async fn answered(
    context: &PlaneContext,
    source: &Configured<'_>,
    requested: &Json,
) -> Result<Json, Refused> {
    let Some(endpoint) = source
        .endpoint
        .map(str::trim)
        .filter(|endpoint| !endpoint.is_empty())
    else {
        return Err(Refused::request(format!("{NO_ENDPOINT} {}.", source.name)));
    };
    let call = Call::read(requested).map_err(Refused::request)?;
    let addressed = call.addressed(endpoint).map_err(Refused::request)?;
    let mut request = call.http_request(&addressed).map_err(Refused::request)?;
    let region = source
        .aws_region
        .map(str::trim)
        .filter(|region| !region.is_empty())
        .unwrap_or(&context.region);
    // The call is made AS the data source's role, so it presents a session of that role and the
    // domain decides it. A role nothing can be shown about leaves the call signed with the
    // credential the in-process transport hands this endpoint, which is what every other call
    // between two services of this emulator presents ([`super::role_session`]).
    let role_arn = source
        .service_role_arn
        .map(str::trim)
        .filter(|role_arn| !role_arn.is_empty());
    // A role AppSync may not take on signs nothing: the assume comes before the call, so a trust
    // policy that withholds it from this service leaves the request UNSENT rather than sent under
    // this emulator's own credential.
    if let Some(role_arn) = role_arn {
        if let Some(refusal) = super::data_source_role::unassumable(context, role_arn).await {
            return Err(Refused {
                message: refusal,
                error_type: super::data_source_role::UNAUTHORIZED_ERROR_TYPE.to_string(),
            });
        }
    }
    let session = role_arn.and_then(|role_arn| super::role_session::minted(context, role_arn));
    let signed = super::role_session::signed(
        &mut request,
        SEARCH_SIGNING_NAME,
        region,
        context,
        session.as_ref(),
    )
    .await;
    let answered = match signed {
        Ok(()) => sent(context, request).await,
        Err(error) => Err(Refused::unmade(&format!("{NOT_SIGNED} {error}"))),
    };
    // The session was minted for THIS call: it is forgotten on every path out of it, so a
    // credential nothing presents any more is valid nowhere.
    if let Some(session) = &session {
        super::role_session::forget(context, &session.access_key_id);
    }
    answered
}

/// Why a step resolving against an `AMAZON_OPENSEARCH_SERVICE` data source did not resolve: the
/// sentence it states, and the `errorType` it is of.
///
/// AppSync reports both to the step's own `ctx.error` (`message` and `type`), which is what a
/// definition reads to decide the field — and what it re-raises with where it calls
/// `util.error(ctx.error.message, ctx.error.type)`.
#[derive(Debug, Clone)]
pub struct Refused {
    pub message: String,
    pub error_type: String,
}

impl Refused {
    /// A request this data source cannot send: the step's own definition produced it, so it is an
    /// error of that CODE rather than anything the domain answered.
    fn request(message: String) -> Self {
        Self {
            message,
            error_type: REQUEST_ERROR_TYPE.to_string(),
        }
    }

    /// A call that was never SENT, or whose answer this endpoint could not carry: there is no
    /// response to bind, so the step is reported as one whose request could not be placed.
    fn unmade(reason: &str) -> Self {
        Self {
            message: reason.to_string(),
            error_type: UNSENT_ERROR_TYPE.to_string(),
        }
    }
}

/// The ONE request a step of this data source sends, as its request half described it.
#[derive(Debug, Clone)]
struct Call {
    /// The HTTP method, as the request object's `operation` names it.
    operation: String,
    /// `path`, the path the call is made at, relative to the endpoint's own.
    path: String,
    /// `params.queryString`, one pair per value the request states for a parameter.
    query: Vec<(String, String)>,
    /// `params.headers`, one pair per field the request states.
    headers: Vec<(String, String)>,
    /// `params.body`, the JSON document the request carries, and `None` for a request carrying
    /// none.
    body: Option<Json>,
}

impl Call {
    /// The request `requested` describes, or the sentence the step is refused with — which
    /// LOCATES the offending value by its field path in the request the step's own definition
    /// produced, because that is the value a client has to correct.
    fn read(requested: &Json) -> Result<Self, String> {
        let Some(members) = requested.as_object() else {
            return Err(format!("{A_REQUEST_IS_AN_OBJECT} {requested}."));
        };
        let stated = match members.get(OPERATION_MEMBER) {
            None | Some(Json::Null) => {
                return Err(super::data_source_role::value_not_found(&[OPERATION_MEMBER]))
            }
            Some(Json::String(named)) => named.trim().to_string(),
            Some(other) => other.to_string(),
        };
        // The operations are the HTTP methods the request object documents, so a value is read
        // as one of them whatever case it is written in — and a value outside the set is quoted
        // back AS STATED, because what a client has to correct is the value it wrote.
        let operation = stated.to_ascii_uppercase();
        if !OPERATIONS.contains(&operation.as_str()) {
            return Err(super::data_source_role::unsupported_operation(&stated));
        }
        let path = match members.get(PATH_MEMBER).and_then(Json::as_str).map(str::trim) {
            Some(path) if !path.is_empty() => path.to_string(),
            _ => return Err(super::data_source_role::value_not_found(&[PATH_MEMBER])),
        };
        let params = members.get(PARAMS_MEMBER).filter(|params| !params.is_null());
        if let Some(params) = params {
            if !params.is_object() {
                return Err(format!(
                    "{PARAMS_ARE_AN_OBJECT} {}.",
                    field_path(&[PARAMS_MEMBER])
                ));
            }
        }
        let headers = read_pairs(params, HEADERS_MEMBER)?;
        content_type_refusal(&headers)?;
        let query = read_pairs(params, QUERY_STRING_MEMBER)?;
        let body = read_body(params)?;
        Ok(Self {
            operation,
            path,
            query,
            headers,
            body,
        })
    }

    /// The whole URL this call is sent to: the domain's endpoint, the `path` under its own path,
    /// and the query string the request states.
    ///
    /// Read with the maintained URL parser this crate already reads a URL with, so the endpoint is
    /// resolved rather than concatenated: a `path` is a path under the endpoint's own, and one
    /// carrying a query string of its own keeps it, with the request's `params.queryString`
    /// appended after it. An endpoint stated as a bare host — which is what the control plane
    /// publishes for a domain — is reached over the scheme a client of a domain dials it on.
    fn addressed(&self, endpoint: &str) -> Result<String, String> {
        let mut url = ::url::Url::parse(endpoint)
            .ok()
            .filter(::url::Url::has_host)
            .or_else(|| {
                ::url::Url::parse(&format!("{DOMAIN_SCHEME}{endpoint}"))
                    .ok()
                    .filter(::url::Url::has_host)
            })
            .ok_or_else(|| format!("{NOT_AN_ENDPOINT} {endpoint:?}."))?;
        let (path, inline) = match self.path.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (self.path.as_str(), None),
        };
        let base = url.path().trim_end_matches('/').to_string();
        let joined = match path.starts_with('/') {
            true => format!("{base}{path}"),
            false => format!("{base}/{path}"),
        };
        url.set_path(&joined);
        url.set_query(inline.filter(|query| !query.is_empty()));
        if !self.query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (name, value) in &self.query {
                pairs.append_pair(name, value);
            }
        }
        Ok(url.to_string())
    }

    /// This call as the HTTP request that is sent: the method its `operation` names, the whole
    /// URL, the fields the request states and its body, rendered as the JSON document a search
    /// engine's API takes.
    ///
    /// The fields the TRANSPORT owns are not a request object's to set ([`RESERVED_FIELDS`]): the
    /// endpoint's own host, the signature the data source's role decides, and the framing of the
    /// body.
    fn http_request(&self, addressed: &str) -> Result<::http::Request<Vec<u8>>, String> {
        let uri: ::http::Uri = addressed
            .parse()
            .map_err(|_| format!("{NOT_AN_ENDPOINT} {addressed:?}."))?;
        let host = uri
            .authority()
            .map(|authority| authority.as_str().to_string())
            .ok_or_else(|| format!("{NOT_AN_ENDPOINT} {addressed:?}."))?;
        let method = ::http::Method::from_bytes(self.operation.as_bytes())
            .map_err(|_| super::data_source_role::unsupported_operation(&self.operation))?;
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(::http::header::HOST, host)
            .header(::http::header::CONTENT_TYPE, JSON_MEDIA_TYPE);
        for (name, value) in &self.headers {
            let field = name.to_ascii_lowercase();
            if RESERVED_FIELDS.contains(&field.as_str()) || field == CONTENT_TYPE_FIELD {
                continue;
            }
            let field = ::http::header::HeaderName::try_from(name.as_str())
                .map_err(|_| header_refusal(name))?;
            let carried = ::http::header::HeaderValue::try_from(value.as_str())
                .map_err(|_| header_refusal(name))?;
            request = request.header(field, carried);
        }
        let payload = match &self.body {
            None => Vec::new(),
            Some(document) => document.to_string().into_bytes(),
        };
        request
            .body(payload)
            .map_err(|error| format!("{NOT_A_REQUEST} {error}"))
    }
}

/// Send `request` over the emulator's own in-process transport and answer what came back, as the
/// result a step of this data source is handed: the domain's own answer document.
///
/// An answer the domain REFUSED is reported as the failure the step's `ctx.error` carries, under
/// the class that domain stated for it — so a definition reading `ctx.error.type` sees what the
/// search engine said rather than a class invented here. A refusal the TRANSPORT itself answered
/// — no endpoint of this emulator serves the address — is not an answer from anything, so it is
/// reported as a call that reached nothing.
async fn sent(context: &PlaneContext, request: ::http::Request<Vec<u8>>) -> Result<Json, Refused> {
    let (parts, payload) = request.into_parts();
    let request = ::aws_smithy_runtime_api::http::Request::try_from(::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(payload)),
    ))
    .map_err(|error| Refused::unmade(&format!("{NOT_SENT} {error}")))?;
    let answer = ::aws_smithy_runtime_api::client::http::HttpConnector::call(
        &context.callback.http_connector(),
        request,
    )
    .await
    .map_err(|error| {
        Refused::unmade(&format!(
            "{NOT_SENT} {}",
            ::aws_smithy_types::error::display::DisplayErrorContext(&error)
        ))
    })?;
    let status = answer.status().as_u16();
    let payload = answer.body().bytes().unwrap_or_default();
    if ::service_common::in_process_refusal::is_transport_refusal(payload) {
        return Err(Refused::unmade(NOTHING_SERVES_THE_ENDPOINT));
    }
    if payload.len() > MAX_ANSWER_BYTES {
        return Err(Refused::unmade(&format!(
            "{ANSWER_TOO_LARGE} {MAX_ANSWER_BYTES} bytes."
        )));
    }
    let document: Json = match payload.is_empty() {
        true => Json::Null,
        false => ::serde_json::from_slice(payload)
            .unwrap_or_else(|_| Json::String(String::from_utf8_lossy(payload).to_string())),
    };
    if (200..300).contains(&status) {
        return Ok(document);
    }
    Err(refused_by_the_domain(status, &document))
}

/// The failure a step is handed for an answer the DOMAIN refused: the sentence that domain
/// stated and the class it stated it under.
///
/// A search engine words a refusal as `error.reason` under `error.type` ("the error type and the
/// reason for it"), so both are read off the answer; one worded any other way is carried as it
/// stands, under the status the domain answered, because the class a client branches on has to
/// come from the refusal rather than from a guess.
fn refused_by_the_domain(status: u16, document: &Json) -> Refused {
    let error = document.get(ERROR_MEMBER);
    let message = error
        .and_then(|error| error.get(REASON_MEMBER))
        .and_then(Json::as_str)
        .map(str::to_string)
        .or_else(|| error.and_then(Json::as_str).map(str::to_string))
        .unwrap_or_else(|| document.to_string());
    let class = error
        .and_then(|error| error.get(TYPE_MEMBER))
        .and_then(Json::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| status.to_string());
    Refused {
        message,
        error_type: format!("{ANSWERED_ERROR_TYPE_PREFIX}{class}"),
    }
}

/// The pairs `params`'s `member` states: one per field or parameter, in the order the request
/// states them.
///
/// A value a field or a query-string parameter carries is TEXT: the request object states what one
/// HTTP field and one query-string parameter carry, and a number, a flag, a list or an object is
/// not a value either of them can carry — so such a request is refused rather than rendered by
/// writing that value out as text, which would send something the definition never stated.
fn read_pairs(params: Option<&Json>, member: &str) -> Result<Vec<(String, String)>, String> {
    let Some(carried) = params
        .and_then(|params| params.get(member))
        .filter(|carried| !carried.is_null())
    else {
        return Ok(Vec::new());
    };
    let Some(members) = carried.as_object() else {
        return Err(format!(
            "{PAIRS_ARE_AN_OBJECT} {}.",
            field_path(&[PARAMS_MEMBER, member])
        ));
    };
    let mut pairs = Vec::new();
    for (name, value) in members {
        let Json::String(text) = value else {
            return Err(super::data_source_role::value_must_be_text(&[
                PARAMS_MEMBER,
                member,
                name,
            ]));
        };
        pairs.push((name.clone(), text.clone()));
    }
    Ok(pairs)
}

/// How a request stating a content type that is not JSON is refused, and `Ok` for one that states
/// a JSON content type or none at all.
///
/// "AWS AppSync only supports JSON" as the content type of an OpenSearch request, so a request
/// stating any other media type asks for a body this data source does not send. The field is
/// matched case-insensitively, as an HTTP field name is, and the media type is read off the value
/// ahead of its parameters, so a charset travels with it.
///
/// The refusal is stated in AppSync's OWN sentence for a field of a request object carrying
/// something the data source cannot act on ([`super::data_source_role::value_must_be`]), over the
/// field path taken from the request: the value the field has to carry is the one content type the
/// documented rule names, and nothing of a recorded request is written into it.
fn content_type_refusal(headers: &[(String, String)]) -> Result<(), String> {
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case(CONTENT_TYPE_FIELD) {
            continue;
        }
        let stated = value.split(';').next().unwrap_or_default().trim();
        if !stated.eq_ignore_ascii_case(JSON_MEDIA_TYPE) {
            return Err(super::data_source_role::value_must_be(
                &[PARAMS_MEMBER, HEADERS_MEMBER, name],
                BODY_CONTENT_TYPE,
            ));
        }
    }
    Ok(())
}

/// The document `params.body` carries, or how a body that is not one is refused.
///
/// "The body is always an object": a search engine's APIs take one JSON document per request, so a
/// body stated as text, a number, a flag or a list is not a body this data source can send, and
/// one stated as neither is a request carrying none.
///
/// Refused in the same sentence the rest of this request object's faults are
/// ([`super::data_source_role::value_must_be`]), over the field path taken from the request.
fn read_body(params: Option<&Json>) -> Result<Option<Json>, String> {
    match params.and_then(|params| params.get(BODY_MEMBER)) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Object(members)) => Ok(Some(Json::Object(members.clone()))),
        Some(_) => Err(super::data_source_role::value_must_be(
            &[PARAMS_MEMBER, BODY_MEMBER],
            BODY_TYPE,
        )),
    }
}

/// Where one value of the request the step's definition produced sits, as a refusal locates it —
/// the one path syntax every calling data source of this endpoint states a field by
/// ([`super::data_source_role::field_path`]).
fn field_path(segments: &[&str]) -> String {
    super::data_source_role::field_path(segments)
}

/// The sentence a field this endpoint cannot carry is refused with, locating that field.
fn header_refusal(name: &str) -> String {
    format!(
        "{A_FIELD_IS_A_HEADER} {}.",
        field_path(&[PARAMS_MEMBER, HEADERS_MEMBER, name])
    )
}

/// The service a request to a domain is signed for: Amazon OpenSearch Service's own signing name
/// (`smithy_query(query="service_info")` of that service: `sigv4Name: es`), which is what admits
/// such a call at a domain and what routes it to one.
const SEARCH_SIGNING_NAME: &str = "es";

/// The scheme a domain's endpoint is dialled on where the configured value states none — the
/// control plane publishes a bare `host:port` for a domain, and a client reaches it over HTTPS.
const DOMAIN_SCHEME: &str = "https://";

/// The operations a request object may state. Source: AppSync's OpenSearch request object, whose
/// `operation` is one of `GET`, `POST`, `PUT`, `HEAD` and `DELETE`.
const OPERATIONS: &[&str] = &["GET", "POST", "PUT", "HEAD", "DELETE"];

/// The members of the request object this data source is handed.
const OPERATION_MEMBER: &str = "operation";
const PATH_MEMBER: &str = "path";
const PARAMS_MEMBER: &str = "params";
const QUERY_STRING_MEMBER: &str = "queryString";
const HEADERS_MEMBER: &str = "headers";
const BODY_MEMBER: &str = "body";

/// The members a search engine words a refusal in.
const ERROR_MEMBER: &str = "error";
const REASON_MEMBER: &str = "reason";
const TYPE_MEMBER: &str = "type";

/// The one content type such a request is sent with, and the field it travels in.
const JSON_MEDIA_TYPE: &str = "application/json";
const CONTENT_TYPE_FIELD: &str = "content-type";

/// What a refusal of a body that is not a JSON object states the body has to carry ("the body of
/// your request", which "is always an object"), and what a refusal of a content type that is not
/// JSON states such a request is sent as ("AWS AppSync only supports JSON as the content type").
const BODY_TYPE: &str = "a JSON object";
const BODY_CONTENT_TYPE: &str = "application/json";

/// The HTTP fields a request object does not set, because the transport owns them: the endpoint's
/// own host, the signature the data source's role decides, and the framing of the body.
const RESERVED_FIELDS: &[&str] = &[
    "host",
    "authorization",
    "content-length",
    "connection",
    "transfer-encoding",
];

/// The `errorType` a step reports for a request its own data source cannot send: the failure is
/// the resolver's own definition rather than anything the domain answered, so it is reported as
/// one of that CODE — the one spelling every calling data source of this endpoint states it in.
const REQUEST_ERROR_TYPE: &str = super::data_source_role::REQUEST_FAULT_ERROR_TYPE;

/// The `errorType` a step reports for a request that was never sent at all. AppSync publishes no
/// wording for it, so this is this emulator's own class, chosen for the one thing a client
/// branches on: that no domain answered.
const UNSENT_ERROR_TYPE: &str = "OpenSearch:RequestNotSent";

/// The prefix a refusal the DOMAIN answered is reported under — the `<service>:<class>` form a
/// downstream refusal is read by, the same form every other calling data source of this endpoint
/// reports one in.
const ANSWERED_ERROR_TYPE_PREFIX: &str = "OpenSearch:";

/// How many bytes of a domain's answer one step binds into its result.
///
/// An EMULATOR ceiling, not an AWS quota: the answer is held in memory as the step's own
/// `ctx.result`, so the amount this endpoint will carry is declared rather than unbounded.
const MAX_ANSWER_BYTES: usize = 1024 * 1024;

/// The sentences a step that did not send, or could not carry what came back, states.
///
/// A request object this data source cannot act on is refused in AppSync's OWN wording for that
/// fault where there is one ([`super::data_source_role::value_not_found`] and
/// [`super::data_source_role::unsupported_operation`]); the sentences here are the faults those do
/// not word. Each names the rule the request broke, and every one that is about a VALUE of the
/// request ends in the field path of that value ([`field_path`]), so a client reads which value to
/// correct out of the sentence.
const NO_ENDPOINT: &str = "No endpoint is configured for the OpenSearch data source";
const NOT_AN_ENDPOINT: &str =
    "An OpenSearch data source is reached at a host, which is not what is addressed by";
const A_REQUEST_IS_AN_OBJECT: &str =
    "An OpenSearch request is a JSON object stating the operation, the path and the parameters of \
     one request, which is not what was returned:";
const PARAMS_ARE_AN_OBJECT: &str =
    "The parameters of an OpenSearch request are a JSON object, which is not what is carried at";
const PAIRS_ARE_AN_OBJECT: &str =
    "The headers and the query string of an OpenSearch request are each a JSON object, which is \
     not what is carried at";
const A_FIELD_IS_A_HEADER: &str =
    "A header of an OpenSearch request names an HTTP field and the text it carries, which is not \
     what is carried at";
const NOT_A_REQUEST: &str = "This OpenSearch request could not be built:";
const NOT_SIGNED: &str = "This OpenSearch request could not be signed:";
const NOT_SENT: &str = "This OpenSearch request was not sent:";
const NOTHING_SERVES_THE_ENDPOINT: &str =
    "No domain answered this OpenSearch request, so the data source produced no result.";
const ANSWER_TOO_LARGE: &str =
    "The answer to this OpenSearch request is larger than one result carries, which is";

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// A request object stating `operation` over `params`, which is the shape every row below
    /// varies one member of.
    fn requested(operation: &str, params: Json) -> Json {
        json!({"version": "2017-02-28", "operation": operation, "path": "/catalog/_search",
               "params": params})
    }

    /// RULE: a request object whose `params` state a value neither an HTTP field nor a
    /// query-string parameter nor a body can carry is one this data source cannot act on, so no
    /// call is made for it and the refusal LOCATES the value at fault.
    ///
    /// The rows differ along what that rule generalises over: which member carries the offending
    /// value (`headers`, `queryString`, `body`), what the value is (a number, a flag, a list, an
    /// object, text where an object is required), the operation the object states (one that
    /// carries a body and one that does not), and the container itself being of the wrong type.
    #[test]
    fn a_params_value_outside_what_a_request_carries_is_refused_and_located() {
        let rows: &[(&str, Json, &str)] = &[
            (
                "a header carrying a number",
                requested("GET", json!({"headers": {"x-count": 7}})),
                "$[params][headers][x-count]",
            ),
            (
                "a header carrying a flag on a write",
                requested("PUT", json!({"headers": {"x-live": true},
                                        "body": {"id": "1"}})),
                "$[params][headers][x-live]",
            ),
            (
                "a header carrying a list",
                requested("POST", json!({"headers": {"x-tag": ["a", "b"]}})),
                "$[params][headers][x-tag]",
            ),
            (
                "a query-string parameter carrying a number",
                requested("GET", json!({"queryString": {"size": 5}})),
                "$[params][queryString][size]",
            ),
            (
                "a query-string parameter carrying an object",
                requested("GET", json!({"queryString": {"filter": {"term": "a"}}})),
                "$[params][queryString][filter]",
            ),
            (
                "a body stated as text",
                requested("PUT", json!({"body": "{\"id\":\"1\"}"})),
                "$[params][body]",
            ),
            (
                "a body stated as a list",
                requested("POST", json!({"body": [{"id": "1"}]})),
                "$[params][body]",
            ),
            (
                "headers stated as a list",
                requested("GET", json!({"headers": [["x-tag", "a"]]})),
                "$[params][headers]",
            ),
            (
                "the whole params member stated as text",
                requested("GET", json!("headers")),
                "$[params]",
            ),
        ];
        for (case, request, located) in rows {
            let read = Call::read(request);
            let refusal = read
                .as_ref()
                .err()
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got {read:?}"));
            assert!(
                refusal.contains(located),
                "case {case:?}: expected a refusal locating {located}, got {refusal:?}"
            );
        }
    }

    /// RULE: a content type that is not JSON is refused, whatever the operation, and a JSON one —
    /// with or without its parameters, in whatever case the field name is written — is sent.
    ///
    /// The rows span the media types a definition states, the parameters carried after one, the
    /// case of the field name, and both a reading operation and a writing one.
    #[test]
    fn only_a_json_content_type_is_sent() {
        let rows: &[(&str, &str, &str, bool)] = &[
            ("the JSON media type", "GET", "application/json", true),
            (
                "JSON with a charset parameter",
                "GET",
                "application/json; charset=utf-8",
                true,
            ),
            ("JSON in capitals", "PUT", "APPLICATION/JSON", true),
            ("plain text", "GET", "text/plain", false),
            ("plain text on a write", "PUT", "text/plain", false),
            ("form encoding", "POST", "application/x-www-form-urlencoded", false),
            ("newline-delimited JSON", "POST", "application/x-ndjson", false),
            ("no media type at all", "GET", "", false),
        ];
        for (case, operation, media_type, sent) in rows {
            for field in ["Content-Type", "content-type"] {
                let request = requested(
                    operation,
                    json!({"headers": {field: media_type}, "body": {"id": "1"}}),
                );
                let read = Call::read(&request);
                assert_eq!(
                    read.is_ok(),
                    *sent,
                    "case {case:?} under {field:?}: expected sent={sent}, got {read:?}"
                );
            }
        }
    }

    /// RULE: the operation a request object states is one of the operations an OpenSearch request
    /// is made with, and a value outside that set — or none at all — is refused in AppSync's own
    /// wording for such a fault.
    ///
    /// The rows span every operation the set holds, the case it is written in, a verb outside the
    /// set, a value that is not text, and the member left out altogether.
    #[test]
    fn the_operation_is_one_of_the_operations_a_request_is_made_with() {
        for operation in OPERATIONS {
            let request = requested(operation, json!({}));
            let read = Call::read(&request);
            assert!(
                read.is_ok(),
                "case {operation:?}: expected the operation to be acted on, got {read:?}"
            );
        }
        let rows: &[(&str, Json, &str)] = &[
            (
                "an operation in lower case",
                requested("get", json!({})),
                "",
            ),
            (
                "a verb outside the set",
                requested("PATCH", json!({})),
                "Unsupported operation 'PATCH'.",
            ),
            (
                "an operation stated as a number",
                json!({"operation": 1, "path": "/catalog/_search"}),
                "Unsupported operation '1'.",
            ),
            (
                "no operation at all",
                json!({"path": "/catalog/_search"}),
                "Value for field '$[operation]' not found.",
            ),
            (
                "no path at all",
                json!({"operation": "GET"}),
                "Value for field '$[path]' not found.",
            ),
        ];
        for (case, request, expected) in rows {
            let read = Call::read(request);
            match expected.is_empty() {
                true => assert!(
                    read.is_ok(),
                    "case {case:?}: expected the request to be acted on, got {read:?}"
                ),
                false => assert_eq!(
                    read.as_ref().err().map(String::as_str),
                    Some(*expected),
                    "case {case:?}: expected {expected:?}, got {read:?}"
                ),
            }
        }
    }

    /// RULE: the request a step sends is the one its request object DESCRIBES — the operation, the
    /// path under the endpoint's own path, and the query string the request states — so the URL it
    /// is sent to is the endpoint resolved against that path rather than a concatenation of the
    /// two, and a bare host is dialled over the scheme a domain is reached on.
    ///
    /// The rows differ along the form the endpoint takes (a bare host, a host and port, a URL with
    /// a scheme, one with a path of its own), the path (nested, with its own query string, stated
    /// without a leading slash) and the query string the request states.
    #[test]
    fn the_request_is_sent_to_the_endpoint_resolved_against_its_path() {
        let rows: &[(&str, &str, Json, &str)] = &[
            (
                "a bare host",
                "search-catalog.us-east-1.es.amazonaws.com",
                requested("GET", json!({})),
                "https://search-catalog.us-east-1.es.amazonaws.com/catalog/_search",
            ),
            (
                "a host and a port, as the control plane publishes one",
                "127.0.0.1:41234",
                requested("GET", json!({})),
                "https://127.0.0.1:41234/catalog/_search",
            ),
            (
                "a URL with its own scheme",
                "https://search-catalog.us-east-1.es.amazonaws.com",
                requested("GET", json!({})),
                "https://search-catalog.us-east-1.es.amazonaws.com/catalog/_search",
            ),
            (
                "an endpoint with a path of its own",
                "https://127.0.0.1:41234/_aws/es/catalog",
                requested("GET", json!({})),
                "https://127.0.0.1:41234/_aws/es/catalog/catalog/_search",
            ),
            (
                "a query string the request states",
                "127.0.0.1:41234",
                requested("GET", json!({"queryString": {"size": "5", "from": "0"}})),
                "https://127.0.0.1:41234/catalog/_search?size=5&from=0",
            ),
            (
                "a path carrying a query string of its own",
                "127.0.0.1:41234",
                json!({"operation": "GET", "path": "/catalog/_search?pretty"}),
                "https://127.0.0.1:41234/catalog/_search?pretty",
            ),
            (
                "a path stated without a leading slash",
                "127.0.0.1:41234",
                json!({"operation": "GET", "path": "catalog/_doc/1"}),
                "https://127.0.0.1:41234/catalog/_doc/1",
            ),
        ];
        for (case, endpoint, request, expected) in rows {
            let call = Call::read(request)
                .unwrap_or_else(|error| panic!("case {case:?}: the request reads: {error}"));
            let addressed = call
                .addressed(endpoint)
                .unwrap_or_else(|error| panic!("case {case:?}: the endpoint resolves: {error}"));
            assert_eq!(
                addressed, *expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: the body this data source sends is the JSON document `params.body` states, and a
    /// request stating none sends none — so the bytes on the wire are the document the definition
    /// rendered, with the JSON content type the transport owns.
    #[test]
    fn the_body_sent_is_the_document_the_request_states() {
        let rows: &[(&str, Json, &str)] = &[
            (
                "a search body",
                requested("GET", json!({"body": {"from": 0, "size": 50}})),
                r#"{"from":0,"size":50}"#,
            ),
            (
                "a document written by a put",
                requested("PUT", json!({"body": {"id": "1"}})),
                r#"{"id":"1"}"#,
            ),
            ("no body at all", requested("DELETE", json!({})), ""),
            (
                "an empty body object",
                requested("POST", json!({"body": {}})),
                "{}",
            ),
        ];
        for (case, request, expected) in rows {
            let call = Call::read(request)
                .unwrap_or_else(|error| panic!("case {case:?}: the request reads: {error}"));
            let built = call
                .http_request("https://127.0.0.1:41234/catalog/_search")
                .unwrap_or_else(|error| panic!("case {case:?}: the request builds: {error}"));
            let payload = String::from_utf8_lossy(built.body()).to_string();
            assert_eq!(
                payload, *expected,
                "case {case:?}: expected the body {expected:?}, got {payload:?}"
            );
            assert_eq!(
                built
                    .headers()
                    .get(::http::header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok()),
                Some(JSON_MEDIA_TYPE),
                "case {case:?}: the request is sent as JSON"
            );
        }
    }

    /// RULE: a refusal the DOMAIN answered is reported with the sentence and the class that domain
    /// stated, so a definition reading `ctx.error.type` sees what the search engine said.
    #[test]
    fn a_refusal_the_domain_answered_is_reported_as_the_domain_worded_it() {
        let rows: &[(&str, u16, Json, &str, &str)] = &[
            (
                "an index the cluster holds nothing under",
                404,
                json!({"error": {"type": "index_not_found_exception",
                                 "reason": "no such index [catalog]"},
                       "status": 404}),
                "no such index [catalog]",
                "OpenSearch:index_not_found_exception",
            ),
            (
                "a request the security plugin refused",
                403,
                json!({"error": {"type": "security_exception", "reason": "no permissions"},
                       "status": 403}),
                "no permissions",
                "OpenSearch:security_exception",
            ),
            (
                "a refusal worded as text",
                400,
                json!({"error": "parse failure"}),
                "parse failure",
                "OpenSearch:400",
            ),
            (
                "a refusal carrying no error member at all",
                500,
                json!({"status": 500}),
                r#"{"status":500}"#,
                "OpenSearch:500",
            ),
        ];
        for (case, status, document, message, error_type) in rows {
            let refused = refused_by_the_domain(*status, document);
            assert_eq!(
                refused.message, *message,
                "case {case:?}: expected the message {message:?}, got {:?}",
                refused.message
            );
            assert_eq!(
                refused.error_type, *error_type,
                "case {case:?}: expected the class {error_type:?}, got {:?}",
                refused.error_type
            );
        }
    }
}
