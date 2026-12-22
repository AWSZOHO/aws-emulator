// SPDX-License-Identifier: CC0-1.0

//! The request this service answers BEFORE its routing table can name an operation: one whose
//! method and path address an operation of this API but which omits a parameter that operation
//! requires in the QUERY STRING.
//!
//! RULE: a request whose method and path are the ones an operation of this service binds IS that
//! operation's request. A parameter that operation requires in the query string and the request
//! does not carry is a statement about the REQUEST — the gateway in front of this service
//! refuses it with HTTP 400 under that gateway's own error shape
//! ([`::service_common::front_door::BAD_REQUEST_EXCEPTION`]), naming every absent parameter by
//! the name the request would carry it under — and never a report that the operation is not
//! implemented.
//!
//! WHY it has to be answered here: every `@required` `@httpQuery` member is part of the ROUTE
//! the framework matches, so a candidate route whose required query binding the request does not
//! carry is not selected at all (`route_lookup`, `vendor/smithy-schema-server/src/rest_xml.rs`,
//! which this model's `restJson1` protocol routes through). That rule exists to tell several
//! operations apart on ONE method + URI template by the shape of the request; it picks BETWEEN
//! operations and cannot un-name the only operation a route has. With no route selected the
//! request falls to the unknown-operation tail, which for a REST envelope is HTTP 501
//! `NotImplemented` — the claim that nobody has written the operation yet
//! ([`crate::scaffolded`], whose doc says that claim must not answer a bad request), and a class
//! an SDK retry policy keeps retrying. That tail is the framework's, so the only seam this
//! service has for such a request is
//! [`smithy_server_runtime::Service::override_routing_error`], which is where this module is
//! asked.
//!
//! WHICH words that refusal carries are the GATEWAY's rather than this service's, exactly as the
//! body it could not read is ([`crate::service::unreadable_body`], the other half of what that
//! same gateway does to a request it will not pass on): the shape it names lives in
//! [`::service_common::front_door`], the document carries the sentence alone with no body
//! discriminator, and the sentence is [`MISSING_PARAMETERS_PREFIX`] with the absent parameters
//! between its brackets.
//!
//! NOTHING about a route is written down here, and neither is which of its parameters are
//! required. Which requests an operation addresses is read off that operation's own generated
//! input schema — which carries its `@http` method and URI pattern — by the shared reader every
//! service with such a route uses ([`::service_common::addresses_modeled_http_route`]); the
//! parameter names come off that same schema's query-bound members; and WHICH of them the route
//! is withheld for is asked of the framework's own route lookup, by offering it the same request
//! with those parameters standing in ([`absent_required_parameters`]). So this layer cannot
//! disagree with the table about which requests that table already resolves, nor with the model
//! about what a route requires.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{Refused, ServerHttpProtocol, Service};

/// The operations of this service whose model binds a `@required` member to the QUERY STRING, as
/// `(the operation's name, its generated input schema)`.
///
/// Source: the model itself — every operation shape whose input declares a member carrying both
/// `smithy.api#required` and `smithy.api#httpQuery`, which
/// `tests/all/absent_required_query_parameter.rs` walks the model for and asserts these rows are
/// exactly. Every other operation of this model requires only members bound to the path or
/// carried in the body, so its route matches without this layer, and an operation the model adds
/// to this class fails that suite rather than answering a client "not implemented".
///
/// A row holds the schema, so the method, the URI pattern and the parameter names stay the
/// model's and an entry cannot fall out of step with it.
const ROUTES_WITH_REQUIRED_QUERY: &[(&str, &Schema)] = &[
    (
        "BatchGetAttachedFileMetadata",
        crate::ops::types::BATCH_GET_ATTACHED_FILE_METADATA_INPUT_SCHEMA,
    ),
    (
        "CompleteAttachedFileUpload",
        crate::ops::types::COMPLETE_ATTACHED_FILE_UPLOAD_INPUT_SCHEMA,
    ),
    (
        "CreateAttachedFile",
        crate::ops::types::CREATE_ATTACHED_FILE_INPUT_SCHEMA,
    ),
    (
        "DeleteAttachedFile",
        crate::ops::types::DELETE_ATTACHED_FILE_INPUT_SCHEMA,
    ),
    (
        "DeletePushNotificationRegistration",
        crate::ops::types::DELETE_PUSH_NOTIFICATION_REGISTRATION_INPUT_SCHEMA,
    ),
    (
        "DeleteWorkspaceMedia",
        crate::ops::types::DELETE_WORKSPACE_MEDIA_INPUT_SCHEMA,
    ),
    (
        "DescribeInstanceStorageConfig",
        crate::ops::types::DESCRIBE_INSTANCE_STORAGE_CONFIG_INPUT_SCHEMA,
    ),
    (
        "DisassociateApprovedOrigin",
        crate::ops::types::DISASSOCIATE_APPROVED_ORIGIN_INPUT_SCHEMA,
    ),
    (
        "DisassociateInstanceStorageConfig",
        crate::ops::types::DISASSOCIATE_INSTANCE_STORAGE_CONFIG_INPUT_SCHEMA,
    ),
    (
        "DisassociateLambdaFunction",
        crate::ops::types::DISASSOCIATE_LAMBDA_FUNCTION_INPUT_SCHEMA,
    ),
    (
        "DisassociateLexBot",
        crate::ops::types::DISASSOCIATE_LEX_BOT_INPUT_SCHEMA,
    ),
    (
        "DisassociatePhoneNumberContactFlow",
        crate::ops::types::DISASSOCIATE_PHONE_NUMBER_CONTACT_FLOW_INPUT_SCHEMA,
    ),
    (
        "DisassociateTrafficDistributionGroupUser",
        crate::ops::types::DISASSOCIATE_TRAFFIC_DISTRIBUTION_GROUP_USER_INPUT_SCHEMA,
    ),
    (
        "GetAttachedFile",
        crate::ops::types::GET_ATTACHED_FILE_INPUT_SCHEMA,
    ),
    (
        "GetEffectiveHoursOfOperations",
        crate::ops::types::GET_EFFECTIVE_HOURS_OF_OPERATIONS_INPUT_SCHEMA,
    ),
    (
        "ListAssociatedContacts",
        crate::ops::types::LIST_ASSOCIATED_CONTACTS_INPUT_SCHEMA,
    ),
    ("ListBots", crate::ops::types::LIST_BOTS_INPUT_SCHEMA),
    (
        "ListContactEvaluations",
        crate::ops::types::LIST_CONTACT_EVALUATIONS_INPUT_SCHEMA,
    ),
    (
        "ListContactReferences",
        crate::ops::types::LIST_CONTACT_REFERENCES_INPUT_SCHEMA,
    ),
    (
        "ListEvaluationFormAIVersions",
        crate::ops::types::LIST_EVALUATION_FORM_AI_VERSIONS_INPUT_SCHEMA,
    ),
    (
        "ListInstanceStorageConfigs",
        crate::ops::types::LIST_INSTANCE_STORAGE_CONFIGS_INPUT_SCHEMA,
    ),
    (
        "ListReplicationFindings",
        crate::ops::types::LIST_REPLICATION_FINDINGS_INPUT_SCHEMA,
    ),
    (
        "StartAttachedFileUpload",
        crate::ops::types::START_ATTACHED_FILE_UPLOAD_INPUT_SCHEMA,
    ),
    ("UntagContact", crate::ops::types::UNTAG_CONTACT_INPUT_SCHEMA),
    (
        "UntagResource",
        crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ),
    (
        "UpdateInstanceStorageConfig",
        crate::ops::types::UPDATE_INSTANCE_STORAGE_CONFIG_INPUT_SCHEMA,
    ),
];

/// The operations [`ROUTES_WITH_REQUIRED_QUERY`] holds, in the same order, for the suite that
/// walks the model for that class and asserts this layer covers the whole of it.
pub const COVERED_OPERATIONS: &[&str] = &[
    "BatchGetAttachedFileMetadata",
    "CompleteAttachedFileUpload",
    "CreateAttachedFile",
    "DeleteAttachedFile",
    "DeletePushNotificationRegistration",
    "DeleteWorkspaceMedia",
    "DescribeInstanceStorageConfig",
    "DisassociateApprovedOrigin",
    "DisassociateInstanceStorageConfig",
    "DisassociateLambdaFunction",
    "DisassociateLexBot",
    "DisassociatePhoneNumberContactFlow",
    "DisassociateTrafficDistributionGroupUser",
    "GetAttachedFile",
    "GetEffectiveHoursOfOperations",
    "ListAssociatedContacts",
    "ListBots",
    "ListContactEvaluations",
    "ListContactReferences",
    "ListEvaluationFormAIVersions",
    "ListInstanceStorageConfigs",
    "ListReplicationFindings",
    "StartAttachedFileUpload",
    "UntagContact",
    "UntagResource",
    "UpdateInstanceStorageConfig",
];

/// The fixed lead-in of the sentence the gateway in front of this service refuses a request that
/// omits a required request parameter with, and what closes it: the parameters it names sit
/// between them, separated by [`MISSING_PARAMETERS_SEPARATOR`].
///
/// Fixed text with one variable part — the list of parameters the request had to carry and did
/// not, each named as the model binds it — so nothing a caller SENT is reflected back: a
/// parameter it did send is not named, and no value of any kind travels in the sentence.
const MISSING_PARAMETERS_PREFIX: &str = "Missing required request parameters: [";
/// See [`MISSING_PARAMETERS_PREFIX`].
const MISSING_PARAMETERS_SUFFIX: &str = "]";
/// See [`MISSING_PARAMETERS_PREFIX`].
const MISSING_PARAMETERS_SEPARATOR: &str = ", ";

/// What a probe request carries for a parameter it is standing in for. The framework's route
/// lookup reads a required query binding by its PRESENCE and never by its value
/// (`route_lookup`), so the value decides nothing; a probe is answered by nothing and serialized
/// nowhere.
const PROBE_VALUE: &str = "1";

/// The sentence that gateway states for `parameters`.
#[must_use]
pub fn missing_parameters_message(parameters: &[&str]) -> String {
    format!(
        "{MISSING_PARAMETERS_PREFIX}{}{MISSING_PARAMETERS_SUFFIX}",
        parameters.join(MISSING_PARAMETERS_SEPARATOR)
    )
}

/// The candidate operation this request addresses, as its input schema.
///
/// This model binds a few method + URI templates to more than one operation (it suppresses
/// `HttpUriConflict`), and the parameters a route requires are a property of the ROUTE rather
/// than of which of those operations the table would pick, so the first row matching the
/// request's own method and path answers for it.
fn addressed(req: &RtRequest) -> Option<&'static Schema> {
    ROUTES_WITH_REQUIRED_QUERY
        .iter()
        .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))
        .map(|(_, schema)| *schema)
}

/// The `@httpQuery` names of `schema`'s query-bound members, in the order the model declares
/// them.
fn query_parameters(schema: &Schema) -> Vec<&str> {
    schema
        .members()
        .iter()
        .filter_map(|member| member.http_query().map(|query| query.value()))
        .collect()
}

/// Whether `req` carries `parameter` in its query string, by name: the framework's route lookup
/// reads a required binding by name alone, so a parameter present with no value at all is
/// carried.
fn carries(req: &RtRequest, parameter: &str) -> bool {
    let Some(query) = req.uri().split('?').nth(1) else {
        return false;
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .any(|pair| pair.split('=').next() == Some(parameter))
}

/// Every query parameter the route `schema` binds that the ROUTE LOOKUP is withholding this
/// request's route for: the ones `req` does not carry and that the framework's own lookup needs
/// before it names an operation for `req`'s method and path. In the order the model declares the
/// members they are bound to, and empty for a request whose route was withheld for anything else.
///
/// Asked of that lookup rather than re-derived: the model's `@required` is not carried on a
/// member's runtime `Schema`, and the lookup is the one place that decides a route, so each
/// answer here is its answer. Offering it the same request with every absent parameter standing
/// in says whether those parameters are the whole of what the route was withheld for; offering it
/// that request less one of them says whether THAT one is needed.
fn absent_required_parameters<'schema>(
    protocol: &dyn ServerHttpProtocol,
    schema: &'schema Schema,
    req: &RtRequest,
) -> Vec<&'schema str> {
    let candidates: Vec<&str> = query_parameters(schema)
        .into_iter()
        .filter(|parameter| !carries(req, parameter))
        .collect();
    if candidates.is_empty() || !routes(protocol, req, &candidates) {
        return Vec::new();
    }
    candidates
        .iter()
        .copied()
        .filter(|absent| {
            let offered: Vec<&str> = candidates
                .iter()
                .copied()
                .filter(|parameter| parameter != absent)
                .collect();
            !routes(protocol, req, &offered)
        })
        .collect()
}

/// Whether the framework's route lookup names an operation for `req` once `parameters` stand in
/// on its query string.
fn routes(protocol: &dyn ServerHttpProtocol, req: &RtRequest, parameters: &[&str]) -> bool {
    probe(req, parameters).is_some_and(|probe| protocol.routing_key(&probe).is_ok())
}

/// `req` with each of `parameters` standing in on its query string: the same method, path, body
/// and headers, so every other binding of the route reads exactly as it does from the request
/// itself.
fn probe(req: &RtRequest, parameters: &[&str]) -> Option<RtRequest> {
    let mut uri = req.uri().to_string();
    for parameter in parameters {
        uri.push(if uri.contains('?') { '&' } else { '?' });
        uri.push_str(parameter);
        uri.push('=');
        uri.push_str(PROBE_VALUE);
    }
    let mut probe = RtRequest::new(SdkBody::from(req.body().bytes().unwrap_or_default().to_vec()));
    probe.set_method(req.method()).ok()?;
    probe.set_uri(uri).ok()?;
    for (name, value) in req.headers().iter() {
        probe
            .headers_mut()
            .insert(name.to_string(), value.to_string());
    }
    Some(probe)
}

/// The refusal a request that omits a required query parameter earns, or `None` when it omits
/// none — which leaves it to the answer a request naming no operation earns.
///
/// The status and the envelope stay with the framework's refusal channel, which owns them: a
/// refused request is a 400 rendered in the envelope of the protocol `req` is served in. The
/// violation list is empty because nothing of the request was refused by the boundary — the route
/// was withheld before it ran — and the sentence names the parameters either way.
pub(crate) fn refusal_response(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let schema = addressed(req)?;
    let wire = svc.definition().wire_protocol(req);
    let absent = absent_required_parameters(wire.protocol(), schema, req);
    if absent.is_empty() {
        return None;
    }
    Some(
        ::service_common::error_type_locator::without_error_shape_in_body(
            ::service_common::front_door::worded_rejection(
                svc,
                req,
                Vec::new(),
                Refused {
                    code: ::service_common::front_door::BAD_REQUEST_EXCEPTION.to_string(),
                    message: missing_parameters_message(&absent),
                },
            ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// RULE: a route is read off the model, so exactly the method and the path shape an `@http`
    /// trait binds are addressed — the labels it carries, whatever the query string, and no other
    /// method, depth or path.
    #[test]
    fn only_the_modelled_method_and_path_of_a_route_are_addressed() {
        let instance = "11111111-2222-3333-4444-555555555555";
        let hours = "22222222-3333-4444-5555-666666666666";
        // (case, method, uri, whether a route of the rows above is addressed)
        for (case, method, uri, expected) in [
            (
                "the route with no query string",
                "GET",
                format!("/effective-hours-of-operations/{instance}/{hours}"),
                true,
            ),
            (
                "the route with one of its parameters",
                "GET",
                format!("/effective-hours-of-operations/{instance}/{hours}?fromDate=2027-03-01"),
                true,
            ),
            (
                "the route with both of them",
                "GET",
                format!(
                    "/effective-hours-of-operations/{instance}/{hours}\
                     ?fromDate=2027-03-01&toDate=2027-03-02"
                ),
                true,
            ),
            (
                "another operation's route of this class",
                "GET",
                format!("/instance/{instance}/storage-config/{hours}"),
                true,
            ),
            (
                "an absolute-form request target, which is the form an AWS SDK sends",
                "GET",
                format!("https://localhost:9297/effective-hours-of-operations/{instance}/{hours}"),
                true,
            ),
            (
                "one label short of the route",
                "GET",
                format!("/effective-hours-of-operations/{instance}"),
                false,
            ),
            (
                "a segment past the route",
                "GET",
                format!("/effective-hours-of-operations/{instance}/{hours}/extra"),
                false,
            ),
            (
                "another method on the route's path",
                "POST",
                format!("/effective-hours-of-operations/{instance}/{hours}"),
                false,
            ),
            (
                "a path no route of this model binds",
                "GET",
                "/nope".to_string(),
                false,
            ),
        ] {
            let addressed = addressed(&request(method, &uri)).is_some();
            assert_eq!(
                addressed, expected,
                "case {case:?} ({method} {uri}): expected addressed={expected}, got {addressed}"
            );
        }
    }

    /// RULE: the sentence is the gateway's fixed text with the absent parameters between its
    /// brackets, in the order the model declares the members they are bound to, and names nothing
    /// else.
    #[test]
    fn the_sentence_names_every_absent_parameter() {
        // (case, the absent parameters, the sentence)
        for (case, absent, expected) in [
            (
                "one parameter",
                vec!["toDate"],
                "Missing required request parameters: [toDate]",
            ),
            (
                "the other one",
                vec!["fromDate"],
                "Missing required request parameters: [fromDate]",
            ),
            (
                "both of them",
                vec!["fromDate", "toDate"],
                "Missing required request parameters: [fromDate, toDate]",
            ),
            (
                "a parameter of another route of this class",
                vec!["resourceType"],
                "Missing required request parameters: [resourceType]",
            ),
        ] {
            let stated = missing_parameters_message(&absent);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the parameters a route could be withheld for are its own query-bound members, named
    /// as the model binds them, and a request CARRIES one by name alone.
    #[test]
    fn a_routes_parameters_are_its_query_bound_members() {
        let schema = crate::ops::types::GET_EFFECTIVE_HOURS_OF_OPERATIONS_INPUT_SCHEMA;
        let parameters = query_parameters(schema);
        assert_eq!(
            parameters,
            vec!["fromDate", "toDate"],
            "expected the query-bound members the model declares, got {parameters:?}"
        );

        let instance = "11111111-2222-3333-4444-555555555555";
        // (case, the query string, whether `toDate` is carried)
        for (case, query, expected) in [
            ("no query string at all", String::new(), false),
            ("an empty query string", "?".to_string(), false),
            ("the parameter with a value", "?toDate=2027-03-01".to_string(), true),
            ("the parameter with no value", "?toDate=".to_string(), true),
            ("the bare parameter", "?toDate".to_string(), true),
            ("another parameter only", "?fromDate=2027-03-01".to_string(), false),
            (
                "a parameter whose name only starts with it",
                "?toDateTime=2027-03-01".to_string(),
                false,
            ),
            (
                "the parameter after another one",
                "?fromDate=2027-03-01&toDate=2027-03-02".to_string(),
                true,
            ),
        ] {
            let uri = format!("/effective-hours-of-operations/{instance}/h{query}");
            let carried = carries(&request("GET", &uri), "toDate");
            assert_eq!(
                carried, expected,
                "case {case:?} ({uri}): expected carried={expected}, got {carried}"
            );
        }
    }
}
