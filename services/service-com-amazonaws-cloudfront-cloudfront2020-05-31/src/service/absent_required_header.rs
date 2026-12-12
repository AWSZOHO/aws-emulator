// SPDX-License-Identifier: CC0-1.0

//! The request whose method and path name an operation of this model, but which carries no
//! value for a member that operation REQUIRES in a HEADER.
//!
//! # The rule
//!
//! A `@required` member bound to a header is a member of the REQUEST, not part of the
//! address: the method and the URI pattern name the operation on their own, so a request
//! that omits such a member still reaches that operation and is refused for the absent
//! member — the counted validation report naming it, HTTP 400 — exactly as a request omitting
//! a required member of the body is. It is never the report that this API serves no such
//! action.
//!
//! # Why it has to be answered here
//!
//! The vendored router scores a candidate route by its `@required` header and query
//! bindings, which is how the REST protocols tell apart operations that share one method and
//! URI template and differ only in the shape of the request. A route whose required header
//! binding is absent from the request is therefore rejected as a candidate, and since every
//! route of this model is bound to exactly one operation the request then resolves to NO
//! operation at all: this service's front door answers its "no such action" refusal
//! (`404 InvalidAction`, [`super::envelope::unknown_action`]), which tells a caller the API
//! has no such action rather than that its request was missing a header.
//! [`smithy_server_runtime::Service::override_operation`] is the one seam that sees such a
//! request, which is why the routes are named here.
//!
//! NOTHING about a route is written down here, and no refusal is worded here. Which requests
//! an operation addresses is read off that operation's own generated input schema — which
//! carries its `@http` method and URI pattern — by the shared reader every service with such
//! a route uses ([`::service_common::addresses_modeled_http_route`]), and the operation run
//! is the one the generated routing table holds under that operation's own `Operation::NAME`
//! ([`super::envelope::ErrorEnvelope`]), so the framework still owns deserialize -> validate
//! -> handle -> serialize and every status, code and message it answers with: the absent
//! member is reported by the same input-validation layer that reports an absent body member,
//! through the one place this service restates such a refusal
//! ([`super::envelope`]).

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::smithy_server_runtime::Operation;

/// The WIRED operations of this model whose route binds a `@required` member to a HEADER, as
/// `(the operation's name, its generated input schema)`.
///
/// These are the only routes the required-binding score can withhold, so they are the only
/// ones this layer has to name: every other operation of this model requires only members
/// bound to the path or carried in the body, and the route of such a request matches without
/// this layer. None of them binds a query literal in its pattern either, so no row here
/// depends on how the shared reader treats one.
///
/// Source: the model. Each of these operations binds `IfMatch` as a `@required`
/// `@httpHeader("If-Match")` — the version token a conditional call of this service states
/// (`smithy_query(query="operation",operation="UpdateKeyValueStore,UpdateAnycastIpList,PublishConnectionFunction,UpdateDistributionTenant",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")`
/// reports `IfMatch` `required: true` with `httpHeader: "If-Match"`, and each operation file's
/// own modelled contract states the same for the rest). The crate's
/// `absent_required_header` suite walks the model for this class and fails if an operation
/// of it is missing from this list, so a model that adds one is caught rather than silently
/// answered as an unknown action.
///
/// A row holds no method, no URI pattern and no header name: those come off the schema and
/// out of the routing table, so an entry cannot fall out of step with the model.
fn routes_with_required_header_bindings() -> [(&'static str, &'static Schema); 20] {
    [
        (
            <crate::ops::delete_anycast_ip_list::DeleteAnycastIpList<()> as Operation>::NAME,
            crate::ops::types::DELETE_ANYCAST_IP_LIST_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_connection_function::DeleteConnectionFunction<()> as Operation>::NAME,
            crate::ops::types::DELETE_CONNECTION_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_connection_group::DeleteConnectionGroup<()> as Operation>::NAME,
            crate::ops::types::DELETE_CONNECTION_GROUP_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_distribution_tenant::DeleteDistributionTenant<()> as Operation>::NAME,
            crate::ops::types::DELETE_DISTRIBUTION_TENANT_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_function::DeleteFunction<()> as Operation>::NAME,
            crate::ops::types::DELETE_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_key_value_store::DeleteKeyValueStore<()> as Operation>::NAME,
            crate::ops::types::DELETE_KEY_VALUE_STORE_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_trust_store::DeleteTrustStore<()> as Operation>::NAME,
            crate::ops::types::DELETE_TRUST_STORE_INPUT_SCHEMA,
        ),
        (
            <crate::ops::delete_vpc_origin::DeleteVpcOrigin<()> as Operation>::NAME,
            crate::ops::types::DELETE_VPC_ORIGIN_INPUT_SCHEMA,
        ),
        (
            <crate::ops::publish_connection_function::PublishConnectionFunction<()> as Operation>::NAME,
            crate::ops::types::PUBLISH_CONNECTION_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::publish_function::PublishFunction<()> as Operation>::NAME,
            crate::ops::types::PUBLISH_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::test_connection_function::TestConnectionFunction<()> as Operation>::NAME,
            crate::ops::types::TEST_CONNECTION_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::test_function::TestFunction<()> as Operation>::NAME,
            crate::ops::types::TEST_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_anycast_ip_list::UpdateAnycastIpList<()> as Operation>::NAME,
            crate::ops::types::UPDATE_ANYCAST_IP_LIST_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_connection_function::UpdateConnectionFunction<()> as Operation>::NAME,
            crate::ops::types::UPDATE_CONNECTION_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_connection_group::UpdateConnectionGroup<()> as Operation>::NAME,
            crate::ops::types::UPDATE_CONNECTION_GROUP_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_distribution_tenant::UpdateDistributionTenant<()> as Operation>::NAME,
            crate::ops::types::UPDATE_DISTRIBUTION_TENANT_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_function::UpdateFunction<()> as Operation>::NAME,
            crate::ops::types::UPDATE_FUNCTION_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_key_value_store::UpdateKeyValueStore<()> as Operation>::NAME,
            crate::ops::types::UPDATE_KEY_VALUE_STORE_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_trust_store::UpdateTrustStore<()> as Operation>::NAME,
            crate::ops::types::UPDATE_TRUST_STORE_INPUT_SCHEMA,
        ),
        (
            <crate::ops::update_vpc_origin::UpdateVpcOrigin<()> as Operation>::NAME,
            crate::ops::types::UPDATE_VPC_ORIGIN_INPUT_SCHEMA,
        ),
    ]
}

/// The names of the operations [`routes_with_required_header_bindings`] covers, so the
/// crate's own suite can hold this list against the model and fail when the model declares a
/// route of this class that is not named here.
pub fn covered_operations() -> Vec<&'static str> {
    routes_with_required_header_bindings()
        .into_iter()
        .map(|(operation, _)| operation)
        .collect()
}

/// The routing-table name of the operation `req` addressed, when that operation is one of the
/// above, or `None` when the request's method and path address none of their routes.
///
/// Asked only for a request the generated routing table did not resolve, so a `Some` here
/// means exactly one thing: the route's required header binding is absent from the request.
pub(super) fn route_requiring_a_header_binding(req: &RtRequest) -> Option<&'static str> {
    routes_with_required_header_bindings()
        .into_iter()
        .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))
        .map(|(operation, _)| operation)
}
