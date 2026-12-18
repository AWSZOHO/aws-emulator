// SPDX-License-Identifier: CC0-1.0

//! What a resolver step whose data source is of the `AMAZON_BEDROCK_RUNTIME` type DOES: it
//! RUNS the inference its request half asked for against the Amazon Bedrock Runtime, and the
//! result its response half is handed is what the model answered.
//!
//! The request half of such a step returns the data source's own request object: an
//! `operation` naming the call to make — `InvokeModel` and `Converse` are the two calls this
//! data source serves — the model to run it on, and the `body` that call carries. The model
//! is named by `modelId`, the identifier or ARN of "the model to invoke to run inference"
//! (`InvokeModelRequest$modelId` / `ConverseRequest$modelId`), which this endpoint also
//! accepts under `resourceArn`, the ARN spelling of the same resource. The `body` is the
//! call's own payload: the native prompt and inference parameters of the invoked model's
//! family for `InvokeModel` ("the prompt and inference parameters in the format specified in
//! the contentType"), and the members of a conversation — `messages`, `system`,
//! `inferenceConfig`, `toolConfig`, `guardrailConfig` and the rest — for `Converse`. The
//! other members the call takes outside that payload travel beside it in the request object
//! under their own modelled names (`contentType`, `accept`, `guardrailIdentifier`,
//! `guardrailVersion`, `trace`), which is how a step turns a guardrail on for an invocation.
//!
//! Two things make this a real inference rather than a reported one:
//!
//! * the call reaches the Bedrock Runtime ITSELF — the in-process hop into this same
//!   emulator, signed by the tree's one in-process signer — so the model inventory, the
//!   request rules of the invoked family, the token accounting and the guardrail this
//!   account enforces are that service's own, and what the field resolves to is the body it
//!   answered, including the blocked messaging a guardrail that intervened replaced the
//!   model's output with;
//! * the call is made AS the role the data source names (`DataSource$serviceRoleArn`: "The
//!   system assumes this role when accessing the data source"), so it presents a session of
//!   that role and the service it reaches resolves that session as its caller
//!   ([`super::role_session`]) — and a role whose trust policy withholds the assume from this
//!   service runs no inference at all ([`super::data_source_role::unassumable`]).
//!
//! A request object this data source cannot act on is refused BEFORE the hop, in AppSync's
//! own wording for a request-object fault: a field the named operation needs and the object
//! leaves out is "Value for field '$[…]' not found."
//! ([`super::data_source_role::value_not_found`]), and an `operation` naming a call this data
//! source does not serve is "Unsupported operation '…'."
//! ([`super::data_source_role::unsupported_operation`]) — the same two sentences every other
//! calling data source of this endpoint refuses those two faults with.
//!
//! Nothing of the stored record is changed here: this module reads the data source's
//! configuration and makes the call the request names.

use ::serde_json::{Map as JsonMap, Value as Json};

use super::data_source_role::{unsupported_operation, value_not_found};
use super::PlaneContext;

/// The `AMAZON_BEDROCK_RUNTIME` data source a step resolves against, as the step's own record
/// carries it.
///
/// The type is configured by no member of `CreateDataSource` / `UpdateDataSource` at all
/// (`crate::state::data_source_config`), so what a call of it reads off the record is the name
/// an error of the step names it by and the role the call is made under.
#[derive(Debug, Clone, Copy)]
pub struct Configured<'a> {
    /// The data source's name, which an error of the step names it by.
    pub name: &'a str,
    /// `serviceRoleArn`, the role AppSync runs the inference under, or `None` for a data
    /// source that names none.
    pub service_role_arn: Option<&'a str>,
}

/// Run the inference `requested` asks for and answer the result the step's response half is
/// handed, or what the step did not resolve with — a [`Refused`], whose type is what the
/// step's own `ctx.error.type` carries.
pub async fn answered(
    context: &PlaneContext,
    source: &Configured<'_>,
    requested: &Json,
) -> Result<Json, Refused> {
    let call = Call::read(requested)?;
    // The inference is made AS the data source's role, so it presents a session of that role and
    // the service it reaches decides what that session may do — the reading every data-source
    // call this endpoint SIGNS takes of its own role ([`super::role_session`]). A role AppSync
    // may not TAKE ON runs nothing at all: the assume comes before the call, so a trust policy
    // that withholds it from this service leaves the inference unmade rather than made under
    // this emulator's own credential ([`super::data_source_role::unassumable`]).
    let role_arn = source
        .service_role_arn
        .map(str::trim)
        .filter(|role_arn| !role_arn.is_empty());
    if let Some(role_arn) = role_arn {
        if let Some(refusal) = super::data_source_role::unassumable(context, role_arn).await {
            return Err(Refused {
                message: refusal,
                error_type: super::data_source_role::UNAUTHORIZED_ERROR_TYPE.to_string(),
            });
        }
    }
    let session = role_arn.and_then(|role_arn| super::role_session::minted(context, role_arn));
    let answered = call.made(context, session.as_ref()).await;
    // The session was minted for THIS call: it is forgotten on every path out of it, so a
    // credential nothing presents any more is valid nowhere.
    if let Some(session) = &session {
        super::role_session::forget(context, &session.access_key_id);
    }
    answered
}

/// Why a step resolving against an `AMAZON_BEDROCK_RUNTIME` data source did not resolve: the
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
    /// A request this data source cannot act on: the step's own definition produced it, so it
    /// is an error of that CODE rather than anything the runtime answered.
    fn request(message: String) -> Self {
        Self {
            message,
            error_type: REQUEST_ERROR_TYPE.to_string(),
        }
    }

    /// A call that was never MADE: there is no answer from the runtime to report, so the step
    /// carries the class a client raises for a call to that service it could not complete.
    fn unmade(reason: &str) -> Self {
        Self {
            message: reason.to_string(),
            error_type: BASE_EXCEPTION.to_string(),
        }
    }
}

/// The `errorType` of what the OWNING service answered about the inference: AppSync reports a
/// downstream refusal as the service it came from and that service's own error class.
fn answered_error_type(code: &str) -> String {
    format!("{ANSWERED_ERROR_TYPE_PREFIX}{code}")
}

/// The two calls an `AMAZON_BEDROCK_RUNTIME` data source serves, as the request object's own
/// `operation` member names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operation {
    /// `InvokeModel` — the native inference call, whose body is the invoked family's own
    /// request document and whose answer is that family's own response document.
    InvokeModel,
    /// `Converse` — the model-independent conversation call, whose body carries the members
    /// of `ConverseRequest` beside the model and whose answer is `ConverseResponse`.
    Converse,
}

impl Operation {
    /// The call `named` names, or `None` for a value outside the two.
    fn named(named: &str) -> Option<Self> {
        match named {
            INVOKE_MODEL_OPERATION => Some(Self::InvokeModel),
            CONVERSE_OPERATION => Some(Self::Converse),
            _ => None,
        }
    }

    /// The route the call is made on: `modelId` is the one `@httpLabel` of both operations
    /// (`POST /model/{modelId}/invoke` and `POST /model/{modelId}/converse`), so the model is
    /// written into the path exactly as a client writes a label — percent-encoded, since an
    /// ARN carries characters no single path segment may carry unescaped.
    fn path(self, model_id: &str) -> String {
        let label = ::percent_encoding::utf8_percent_encode(model_id, PATH_LABEL_ENCODE_SET);
        match self {
            Self::InvokeModel => format!("{MODEL_PATH_PREFIX}{label}{INVOKE_PATH_SUFFIX}"),
            Self::Converse => format!("{MODEL_PATH_PREFIX}{label}{CONVERSE_PATH_SUFFIX}"),
        }
    }

    /// Whether this call carries members OUTSIDE its payload: `InvokeModel` carries the body
    /// as its whole payload and everything else in headers, while every member of a `Converse`
    /// request but the model travels in the payload itself.
    fn carries_headers(self) -> bool {
        self == Self::InvokeModel
    }

    /// The result the step's response half is handed, read off the bytes the runtime answered
    /// with.
    ///
    /// `InvokeModel` answers the model's own body, "the inference response from the model in
    /// the format specified in the contentType header", which is JSON ("you must provide the
    /// body in JSON format"), so the field's result is that document; a payload that is not a
    /// document at all is handed over as the text it is, which is the whole of what the model
    /// answered. `Converse` answers the modelled `ConverseResponse`, which is the result as it
    /// stands.
    fn result(self, payload: &[u8]) -> Json {
        match ::serde_json::from_slice::<Json>(payload) {
            Ok(document) => document,
            Err(_) => Json::String(String::from_utf8_lossy(payload).into_owned()),
        }
    }
}

/// The ONE call a step of this data source makes, as its request half described it.
#[derive(Debug, Clone)]
struct Call {
    operation: Operation,
    /// The model the inference runs on, as the request object named it.
    model_id: String,
    /// The payload the call carries, as the bytes it is sent as.
    body: Vec<u8>,
    /// The media type the payload is declared as, which the call carries whatever the request
    /// object states ("you must specify application/json").
    content_type: String,
    /// The members the call carries outside its payload, in the order they are read.
    headers: Vec<(&'static str, String)>,
}

impl Call {
    /// The call `requested` describes, or the sentence the step is refused with — which names
    /// the field of the request object the step's own definition produced, because that is the
    /// value a client has to correct.
    fn read(requested: &Json) -> Result<Self, Refused> {
        let Some(members) = requested.as_object() else {
            return Err(Refused::request(format!(
                "{A_REQUEST_IS_AN_OBJECT} {requested}."
            )));
        };
        let named = members
            .get(OPERATION_MEMBER)
            .and_then(Json::as_str)
            .map(str::trim)
            .unwrap_or_default();
        let Some(operation) = Operation::named(named) else {
            // A request object stating no operation at all has left that field out; one naming
            // a value this data source does not serve has named a call it cannot make. The two
            // are different faults of the request object, so each is refused as the one it is.
            return Err(Refused::request(match named.is_empty() {
                true => value_not_found(&[OPERATION_MEMBER]),
                false => unsupported_operation(named),
            }));
        };
        // The model, under either of the two names the request object addresses one by: the
        // modelled `modelId`, and the `resourceArn` spelling of the same resource.
        let model_id = [MODEL_ID_MEMBER, RESOURCE_ARN_MEMBER]
            .iter()
            .find_map(|member| {
                members
                    .get(*member)
                    .and_then(Json::as_str)
                    .map(str::trim)
                    .filter(|named| !named.is_empty())
            })
            .ok_or_else(|| Refused::request(value_not_found(&[MODEL_ID_MEMBER])))?
            .to_string();
        let body = read_body(members)?;
        let content_type = text_member(members, CONTENT_TYPE_MEMBER)
            .unwrap_or(WIRE_MEDIA_TYPE)
            .to_string();
        let headers = match operation.carries_headers() {
            true => {
                let mut headers: Vec<(&'static str, String)> = HEADER_MEMBERS
                    .iter()
                    .filter_map(|(member, field)| {
                        text_member(members, member).map(|value| (*field, value.to_string()))
                    })
                    .collect();
                // WHAT A GUARDED FIELD RESOLVES TO, from the recorded behavior of a field whose
                // resolver turns a guardrail on: the answer carries the guardrail's own
                // assessments beside the model's body, under the member `InvokeModel` reports
                // them in (`amazon-bedrock-trace`). That member is on the answer only for a call
                // that asked for the trace, so AppSync asks for it on behalf of a request object
                // that turns a guardrail on and states no trace of its own — a guardrail's
                // verdict is what resolver code bound to such a field branches on, and a field
                // that could not read it would leave that code undecidable. A request object
                // that DOES state a `trace` is passed through as it states it, this value
                // included, so nothing here overrides what the resolver asked for; and a field
                // that turns no guardrail on asks for no trace at all.
                let guarded = text_member(members, GUARDRAIL_IDENTIFIER_MEMBER).is_some();
                let traced = headers.iter().any(|(field, _)| *field == TRACE_FIELD);
                if guarded && !traced {
                    headers.push((TRACE_FIELD, TRACE_ENABLED.to_string()));
                }
                headers
            }
            false => Vec::new(),
        };
        Ok(Self {
            operation,
            model_id,
            body,
            content_type,
            headers,
        })
    }

    /// Make the call against the Amazon Bedrock Runtime, in process, and answer the result it
    /// answered with.
    ///
    /// The hop is the emulator's own in-process transport, signed for the called service by the
    /// tree's one in-process signer as `session` where the data source's role vended one and
    /// otherwise with the credential this endpoint holds — neither of which is ever reported or
    /// logged — so the call is served by the Bedrock Runtime this emulator mounts and no
    /// connection is opened. A refusal that service ANSWERED is read off the answer and reported
    /// as the class and the sentence it carried; an answer from no service at all (an emulator
    /// with no Bedrock Runtime mounted) is reported as a call that could not be made.
    async fn made(
        &self,
        context: &PlaneContext,
        session: Option<&super::role_session::RoleSession>,
    ) -> Result<Json, Refused> {
        let region = context.region.clone();
        let host = format!("{ENDPOINT_PREFIX}.{region}.amazonaws.com");
        let mut builder = ::http::Request::builder()
            .method(::http::Method::POST)
            .uri(format!("https://{host}{}", self.operation.path(&self.model_id)))
            .header(::http::header::HOST, host.clone())
            .header(::http::header::CONTENT_TYPE, self.content_type.clone());
        for (field, value) in &self.headers {
            builder = builder.header(*field, value.clone());
        }
        let mut request = builder
            .body(self.body.clone())
            .map_err(|error| Refused::unmade(&format!("{NOT_CALLED} {error}")))?;
        super::role_session::signed(&mut request, SIGNING_NAME, &region, context, session)
            .await
            .map_err(|error| Refused::unmade(&format!("{NOT_SIGNED} {error}")))?;
        let (parts, payload) = request.into_parts();
        let request = ::aws_smithy_runtime_api::http::Request::try_from(
            ::http::Request::from_parts(
                parts,
                ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(payload)),
            ),
        )
        .map_err(|error| Refused::unmade(&format!("{NOT_CALLED} {error}")))?;
        let answer = ::aws_smithy_runtime_api::client::http::HttpConnector::call(
            &context.callback.http_connector(),
            request,
        )
        .await
        .map_err(|error| {
            Refused::unmade(&format!(
                "{NOT_CALLED} {}",
                ::aws_smithy_types::error::display::DisplayErrorContext(&error)
            ))
        })?;
        let status = answer.status();
        let named_shape = answer
            .headers()
            .get(::service_common::error_type_locator::ERROR_TYPE_HEADER)
            .map(str::to_string);
        let payload = answer.body().bytes().unwrap_or_default().to_vec();
        if ::service_common::in_process_refusal::is_transport_refusal(&payload) {
            return Err(Refused::unmade(NO_SUCH_SERVICE));
        }
        if status.as_u16() == SERVED_STATUS {
            return Ok(self.operation.result(&payload));
        }
        // What the OWNING service answered about the inference, which is what a client of this
        // field has to act on: the error class it named the refusal by and the sentence it
        // stated.
        let document: Json = ::serde_json::from_slice(&payload).unwrap_or(Json::Null);
        Err(Refused {
            message: answered_message(&document),
            error_type: answered_error_type(&answered_code(named_shape.as_deref(), &document)),
        })
    }
}

/// The payload the call carries, read off the request object.
///
/// A `body` stated as a JSON object is the document it is, and one stated as TEXT is the
/// document that text spells — "you must provide the body in JSON format", and both spellings
/// state one. Anything else is no payload of such a call, and an object carrying none at all
/// has left out a field the call needs.
fn read_body(members: &JsonMap<String, Json>) -> Result<Vec<u8>, Refused> {
    match members.get(BODY_MEMBER) {
        None | Some(Json::Null) => Err(Refused::request(value_not_found(&[BODY_MEMBER]))),
        Some(Json::String(text)) => Ok(text.clone().into_bytes()),
        Some(document @ Json::Object(_)) => Ok(document.to_string().into_bytes()),
        Some(other) => Err(Refused::request(format!(
            "{A_BODY_IS_A_DOCUMENT} {}, and this request carries {other}.",
            super::data_source_role::field_path(&[BODY_MEMBER])
        ))),
    }
}

/// One member of the request object stated as text, trimmed, or `None` for a member it states
/// no text at.
fn text_member<'a>(members: &'a JsonMap<String, Json>, member: &str) -> Option<&'a str> {
    members
        .get(member)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|stated| !stated.is_empty())
}

/// The error CLASS the runtime named the refusal by: the shape its answer named, in the header
/// a REST client resolves one from or in the body's own discriminator, and
/// [`UNKNOWN_ERROR_CODE`] for an answer that named none.
fn answered_code(named_shape: Option<&str>, document: &Json) -> String {
    named_shape
        .or_else(|| {
            document
                .get(::service_common::error_type_locator::SHAPE_DISCRIMINATOR)
                .and_then(Json::as_str)
        })
        .map(::service_common::error_type_locator::shape_named)
        .map(str::trim)
        .filter(|shape| !shape.is_empty())
        .unwrap_or(UNKNOWN_ERROR_CODE)
        .to_string()
}

/// The sentence it answered with, under either spelling a JSON refusal carries it in.
fn answered_message(document: &Json) -> String {
    [ERROR_MESSAGE_MEMBER, ERROR_MESSAGE_MEMBER_CAPITALISED]
        .iter()
        .filter_map(|member| document.get(*member).and_then(Json::as_str))
        .find(|message| !message.is_empty())
        .unwrap_or(NOT_ANSWERED)
        .to_string()
}

/// The `errorType` a step reports for a request its own data source cannot act on, whatever
/// the data source's type ([`super::data_source_role::REQUEST_FAULT_ERROR_TYPE`]).
const REQUEST_ERROR_TYPE: &str = super::data_source_role::REQUEST_FAULT_ERROR_TYPE;

/// The tag the `errorType` of a refusal the OWNING service answered carries, naming that
/// service, and the class a client raises for a call to it that could not be completed at all.
const ANSWERED_ERROR_TYPE_PREFIX: &str = "BedrockRuntime:";
const BASE_EXCEPTION: &str = "BedrockRuntimeException";

/// The endpoint prefix and the signing name of the called service
/// (`smithy_query(query="service_info")` of its model: the endpoint `bedrock-runtime` against
/// the signing name `bedrock`, which every Bedrock-family model shares —
/// `::service_common::bedrock`).
const ENDPOINT_PREFIX: &str = "bedrock-runtime";
const SIGNING_NAME: &str = ::service_common::bedrock::ARN_NAMESPACE;

/// The routes the two calls are bound to (`smithy_query(query="operation",
/// operation="InvokeModel,Converse")`: `POST /model/{modelId}/invoke` and
/// `POST /model/{modelId}/converse`).
const MODEL_PATH_PREFIX: &str = "/model/";
const INVOKE_PATH_SUFFIX: &str = "/invoke";
const CONVERSE_PATH_SUFFIX: &str = "/converse";

/// What a non-greedy `@httpLabel` may carry unescaped: RFC 3986's unreserved set, so every
/// other character — the `:` and `/` of an ARN among them — is percent-encoded, exactly as an
/// AWS SDK writes a label.
const PATH_LABEL_ENCODE_SET: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The media type the called service's protocol carries a request in (`restJson1`), and the
/// one value `InvokeModel`'s own `contentType` documents ("you must specify
/// application/json").
const WIRE_MEDIA_TYPE: &str = "application/json";

/// The status the runtime answers a call it SERVED with (both operations' `@http` code); every
/// other status carries a refusal.
const SERVED_STATUS: u16 = 200;

/// The two calls this data source serves, as the request object's `operation` names them.
const INVOKE_MODEL_OPERATION: &str = "InvokeModel";
const CONVERSE_OPERATION: &str = "Converse";

/// The members of the request object this data source is handed.
const OPERATION_MEMBER: &str = "operation";
const MODEL_ID_MEMBER: &str = "modelId";
const RESOURCE_ARN_MEMBER: &str = "resourceArn";
const BODY_MEMBER: &str = "body";
const CONTENT_TYPE_MEMBER: &str = "contentType";

/// The members an `InvokeModel` request carries OUTSIDE its payload, and the header each of
/// them travels in. Source: `InvokeModelRequest`'s own `@httpHeader` bindings
/// (`smithy_query(query="operation",operation="InvokeModel",
/// model_path="services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json")`).
/// `contentType` is not among them because the call carries it whether the request object
/// states one or not.
const HEADER_MEMBERS: &[(&str, &str)] = &[
    ("accept", "Accept"),
    (GUARDRAIL_IDENTIFIER_MEMBER, "X-Amzn-Bedrock-GuardrailIdentifier"),
    ("guardrailVersion", "X-Amzn-Bedrock-GuardrailVersion"),
    ("trace", TRACE_FIELD),
];

/// The member of the request object that turns a guardrail ON, and the header and the value the
/// call asks the guardrail's own assessment with (`InvokeModelRequest$trace` and `Trace`'s
/// `ENABLED`).
const GUARDRAIL_IDENTIFIER_MEMBER: &str = "guardrailIdentifier";
const TRACE_FIELD: &str = "X-Amzn-Bedrock-Trace";
const TRACE_ENABLED: &str = "ENABLED";

/// The members a JSON refusal carries its sentence in.
const ERROR_MESSAGE_MEMBER: &str = "message";
const ERROR_MESSAGE_MEMBER_CAPITALISED: &str = "Message";

/// The sentences a step that ran no inference states, for the faults AppSync publishes no
/// wording of (the two it does are read from [`super::data_source_role`]). Each names the rule
/// the request object broke and ends on the field path of the value a client has to correct;
/// nothing of one request's own values is written into the fixed text.
const A_REQUEST_IS_AN_OBJECT: &str =
    "An Amazon Bedrock Runtime request is an object stating the operation to perform, and this \
     request is";
const A_BODY_IS_A_DOCUMENT: &str =
    "The body of an Amazon Bedrock Runtime request is a JSON document, which is not what is \
     carried at";
const NOT_CALLED: &str = "The Amazon Bedrock Runtime could not be called:";
const NOT_SIGNED: &str = "The call to the Amazon Bedrock Runtime could not be signed:";
const NO_SUCH_SERVICE: &str =
    "No Amazon Bedrock Runtime is mounted in this emulator, so no inference was run.";
const NOT_ANSWERED: &str = "The inference of this field was not run.";
const UNKNOWN_ERROR_CODE: &str = "Unknown";

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::*;

    /// RULE: the request object names the call to make in `operation`, and this data source
    /// serves exactly `InvokeModel` and `Converse`; an object that states no operation has left
    /// out a field the call needs, and one naming anything else names a call this data source
    /// cannot make.
    ///
    /// The rows differ along what the object states at `operation`: each served value, the
    /// member absent, stated empty, stated as a value outside the two (including one differing
    /// only in case) and stated as something other than text.
    #[test]
    fn the_request_object_names_one_of_the_two_calls_this_data_source_serves() {
        let body = json!({"messages": [{"role": "user", "content": [{"text": "hi"}]}]});
        // (case, the whole request object, what reading it comes to)
        let rows: [(&str, Json, Result<Operation, String>); 8] = [
            (
                "the native inference call",
                json!({"operation": "InvokeModel", "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Ok(Operation::InvokeModel),
            ),
            (
                "the conversation call",
                json!({"operation": "Converse", "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Ok(Operation::Converse),
            ),
            (
                "an object that states no operation at all",
                json!({"modelId": "amazon.nova-lite-v1:0", "body": body}),
                Err("Value for field '$[operation]' not found.".to_string()),
            ),
            (
                "an operation stated as the empty string",
                json!({"operation": "", "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Err("Value for field '$[operation]' not found.".to_string()),
            ),
            (
                "an operation stated as whitespace",
                json!({"operation": "   ", "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Err("Value for field '$[operation]' not found.".to_string()),
            ),
            (
                "a call of another data source's own set",
                json!({"operation": "PutItem", "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Err("Unsupported operation 'PutItem'.".to_string()),
            ),
            (
                "a served value in another casing",
                json!({"operation": "invokemodel", "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Err("Unsupported operation 'invokemodel'.".to_string()),
            ),
            (
                "an operation that is not text",
                json!({"operation": 7, "modelId": "amazon.nova-lite-v1:0", "body": body}),
                Err("Value for field '$[operation]' not found.".to_string()),
            ),
        ];
        for (case, requested, expected) in rows {
            let read = Call::read(&requested).map(|call| call.operation);
            match (&read, &expected) {
                (Ok(operation), Ok(served)) => assert_eq!(
                    operation, served,
                    "case {case:?}: expected {served:?}, got {operation:?}"
                ),
                (Err(refused), Err(sentence)) => {
                    assert_eq!(
                        &refused.message, sentence,
                        "case {case:?}: expected {sentence:?}, got {:?}",
                        refused.message
                    );
                    assert_eq!(
                        refused.error_type, REQUEST_ERROR_TYPE,
                        "case {case:?}: a request-object fault is of the code's own class, got \
                         {:?}",
                        refused.error_type
                    );
                }
                _ => panic!("case {case:?}: expected {expected:?}, got {read:?}"),
            }
        }
    }

    /// RULE: the model the inference runs on is named by `modelId` — or by the `resourceArn`
    /// spelling of the same resource — and the call carries the `body` that call's payload is;
    /// an object leaving either out has left out a field the call needs, named by its own field
    /// path.
    ///
    /// The rows differ along which field is missing and how the model and the body are stated:
    /// a bare identifier, an ARN under each of the two names, a body stated as a document and
    /// as the text spelling one, and a body of no document type at all.
    #[test]
    fn the_request_object_names_the_model_and_carries_the_calls_payload() {
        let profile = "arn:aws:bedrock:us-east-1:000000000000:inference-profile/us.amazon.nova-lite-v1:0";
        /// One row: what a failing assertion calls it, the whole request object, and either the
        /// model it names with the payload it carries or the text the refusal locates the fault
        /// at.
        type Row = (&'static str, Json, Result<(&'static str, &'static str), &'static str>);
        let rows: [Row; 7] = [
            (
                "a bare model identifier and a body document",
                json!({
                    "operation": "InvokeModel",
                    "modelId": "amazon.nova-lite-v1:0",
                    "body": {"messages": []},
                }),
                Ok(("amazon.nova-lite-v1:0", r#"{"messages":[]}"#)),
            ),
            (
                "an inference profile's ARN under modelId",
                json!({"operation": "Converse", "modelId": profile, "body": {"messages": []}}),
                Ok((profile, r#"{"messages":[]}"#)),
            ),
            (
                "the same resource under resourceArn",
                json!({"operation": "Converse", "resourceArn": profile, "body": {"messages": []}}),
                Ok((profile, r#"{"messages":[]}"#)),
            ),
            (
                "a body stated as the text of a document",
                json!({
                    "operation": "InvokeModel",
                    "modelId": "amazon.nova-lite-v1:0",
                    "body": "{\"messages\":[]}",
                }),
                Ok(("amazon.nova-lite-v1:0", r#"{"messages":[]}"#)),
            ),
            (
                "an object that names no model at all",
                json!({"operation": "InvokeModel", "body": {"messages": []}}),
                Err("Value for field '$[modelId]' not found."),
            ),
            (
                "an object that carries no body at all",
                json!({"operation": "InvokeModel", "modelId": "amazon.nova-lite-v1:0"}),
                Err("Value for field '$[body]' not found."),
            ),
            (
                "a body that is no document",
                json!({"operation": "InvokeModel", "modelId": "amazon.nova-lite-v1:0", "body": 7}),
                Err("[body]"),
            ),
        ];
        for (case, requested, expected) in rows {
            let read = Call::read(&requested);
            match (&read, expected) {
                (Ok(call), Ok((model_id, payload))) => {
                    assert_eq!(
                        call.model_id, model_id,
                        "case {case:?}: expected the model {model_id:?}, got {:?}",
                        call.model_id
                    );
                    let carried = String::from_utf8_lossy(&call.body).into_owned();
                    assert_eq!(
                        carried, payload,
                        "case {case:?}: expected the payload {payload:?}, got {carried:?}"
                    );
                }
                (Err(refused), Err(located)) => assert!(
                    refused.message.contains(located),
                    "case {case:?}: expected the refusal to state {located:?}, got {:?}",
                    refused.message
                ),
                _ => panic!("case {case:?}: expected {expected:?}, got {read:?}"),
            }
        }
    }

    /// RULE: the model is written into the one `@httpLabel` of the route the named call is
    /// bound to, percent-encoded as a single path segment — so an ARN reaches the same route a
    /// bare identifier does instead of splitting into further segments.
    ///
    /// The rows differ along the call named and the identifier form: a bare id (whose `.` and
    /// `:` are the unreserved dot and the reserved colon), a foundation-model ARN and an
    /// inference-profile ARN.
    #[test]
    fn the_model_travels_in_the_label_of_the_route_the_call_is_bound_to() {
        for (case, operation, model_id, expected) in [
            (
                "a bare identifier on the native call",
                Operation::InvokeModel,
                "amazon.nova-lite-v1:0",
                "/model/amazon.nova-lite-v1%3A0/invoke",
            ),
            (
                "a bare identifier on the conversation call",
                Operation::Converse,
                "amazon.nova-lite-v1:0",
                "/model/amazon.nova-lite-v1%3A0/converse",
            ),
            (
                "a foundation model's ARN",
                Operation::InvokeModel,
                "arn:aws:bedrock:us-east-1::foundation-model/amazon.nova-lite-v1:0",
                "/model/arn%3Aaws%3Abedrock%3Aus-east-1%3A%3Afoundation-model%2Famazon.nova-lite-v1%3A0/invoke",
            ),
            (
                "an inference profile's ARN",
                Operation::Converse,
                "arn:aws:bedrock:us-east-1:000000000000:inference-profile/us.amazon.nova-lite-v1:0",
                "/model/arn%3Aaws%3Abedrock%3Aus-east-1%3A000000000000%3Ainference-profile%2Fus.amazon.nova-lite-v1%3A0/converse",
            ),
        ] {
            let path = operation.path(model_id);
            assert_eq!(
                path, expected,
                "case {case:?}: expected {expected:?}, got {path:?}"
            );
        }
    }

    /// RULE: the members an `InvokeModel` call carries outside its payload travel in the
    /// headers its own model binds them to, and a `Converse` call carries none of them — every
    /// member of that request but the model is in the payload itself.
    #[test]
    fn the_members_outside_the_payload_travel_in_the_headers_the_model_binds() {
        let requested = |operation: &str| {
            json!({
                "operation": operation,
                "modelId": "amazon.nova-lite-v1:0",
                "body": {"messages": []},
                "contentType": "application/json",
                "accept": "application/json",
                "guardrailIdentifier": "gr1",
                "guardrailVersion": "DRAFT",
                "trace": "ENABLED",
            })
        };
        for (case, operation, expected) in [
            (
                "the native call, which binds them to headers",
                "InvokeModel",
                vec![
                    ("Accept", "application/json"),
                    ("X-Amzn-Bedrock-GuardrailIdentifier", "gr1"),
                    ("X-Amzn-Bedrock-GuardrailVersion", "DRAFT"),
                    ("X-Amzn-Bedrock-Trace", "ENABLED"),
                ],
            ),
            ("the conversation call, which binds none", "Converse", vec![]),
        ] {
            let call = Call::read(&requested(operation)).expect("a well-formed object is read");
            let carried: Vec<(&str, &str)> = call
                .headers
                .iter()
                .map(|(field, value)| (*field, value.as_str()))
                .collect();
            assert_eq!(
                carried, expected,
                "case {case:?}: expected {expected:?}, got {carried:?}"
            );
            assert_eq!(
                call.content_type, "application/json",
                "case {case:?}: expected the stated media type, got {:?}",
                call.content_type
            );
        }
        // A request object stating no media type carries the one the call declares, and one that
        // turns a guardrail on without stating a trace asks for the guardrail's own assessment.
        let call = Call::read(&json!({
            "operation": "InvokeModel",
            "modelId": "amazon.nova-lite-v1:0",
            "body": {"messages": []},
        }))
        .expect("a well-formed object is read");
        assert_eq!(
            call.content_type, WIRE_MEDIA_TYPE,
            "case {:?}: expected {WIRE_MEDIA_TYPE:?}, got {:?}",
            "an object stating no media type", call.content_type
        );
        for (case, guardrail, expected) in [
            ("an unguarded call states no trace", None, None),
            (
                "a guarded call asks for the guardrail's assessment",
                Some("gr1"),
                Some(TRACE_ENABLED),
            ),
        ] {
            let mut requested = json!({
                "operation": "InvokeModel",
                "modelId": "amazon.nova-lite-v1:0",
                "body": {"messages": []},
            });
            if let Some(identifier) = guardrail {
                requested[GUARDRAIL_IDENTIFIER_MEMBER] = json!(identifier);
                requested["guardrailVersion"] = json!("1");
            }
            let call = Call::read(&requested).expect("a well-formed object is read");
            let asked = call
                .headers
                .iter()
                .find(|(field, _)| *field == TRACE_FIELD)
                .map(|(_, value)| value.as_str());
            assert_eq!(
                asked, expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
        }
    }

    /// RULE: a refusal the runtime ANSWERED is reported as that service and the error class it
    /// named the refusal by, with the sentence it stated — whichever of the two places its
    /// answer names the class in.
    #[test]
    fn an_answered_refusal_is_reported_as_the_class_the_runtime_named() {
        for (case, named_shape, document, class, sentence) in [
            (
                "a class named in the header a REST client reads",
                Some("ValidationException"),
                json!({"message": "The provided model identifier is invalid."}),
                "BedrockRuntime:ValidationException",
                "The provided model identifier is invalid.",
            ),
            (
                "a namespaced shape in that header",
                Some("com.amazonaws.bedrockruntime#ResourceNotFoundException"),
                json!({"message": "The provided model identifier is invalid."}),
                "BedrockRuntime:ResourceNotFoundException",
                "The provided model identifier is invalid.",
            ),
            (
                "a class named only in the body's discriminator",
                None,
                json!({"__type": "ThrottlingException", "Message": "Too many requests."}),
                "BedrockRuntime:ThrottlingException",
                "Too many requests.",
            ),
            (
                "an answer that names no class and states no sentence",
                None,
                Json::Null,
                "BedrockRuntime:Unknown",
                NOT_ANSWERED,
            ),
        ] {
            let reported = answered_error_type(&answered_code(named_shape, &document));
            assert_eq!(
                reported, class,
                "case {case:?}: expected {class:?}, got {reported:?}"
            );
            let message = answered_message(&document);
            assert_eq!(
                message, sentence,
                "case {case:?}: expected {sentence:?}, got {message:?}"
            );
        }
    }
}
