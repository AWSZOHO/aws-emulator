// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause can state
//! the values the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own: a value past its echo ceiling becomes a prefix plus a marker naming the whole
//! value's byte size, and a collection becomes a count of the items it held. Neither is wire
//! text AWS emits — an AWS clause that states a value states the one the request carried,
//! whole, and states a list as its bracketed elements — and neither can be recovered from the
//! violations alone, which is all
//! [`smithy_server_runtime::Service::override_refusal`] is handed. So both are read back
//! where the request still is, around the operation.
//!
//! Nothing here re-implements a check and nothing here re-words a clause. The violations come
//! from the framework's OWN machinery — the protocol's deserializer for an absent `@required`
//! member, `constraints::validate` over the built input — reached through the fleet's one
//! collecting walk (`::service_common::validation`), which also owns every bound on what one
//! clause may quote; the wording is [`super::stated_refusals`]'s. A request this layer does
//! not refuse is handed to the generated operation, which owns the whole deserialize ->
//! validate -> handle -> serialize sequence, its telemetry and every modelled error.
//!
//! The cost is DELIBERATE, and the one `::service_common::validation` records: a request that
//! IS refused is read twice, once here and once by the walk behind it, because the framework
//! hands no already-built input to an operation. Both reads are the framework's own, over
//! bytes its body limits already bound.

use std::collections::HashMap;
use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable,
    ServerHttpProtocol, Service, Violation,
};

/// How one operation's refusing violations and submitted collections are collected: the
/// framework's own walk over THAT operation's input schema, held as a function POINTER so the
/// body below is one copy for the whole service rather than one per operation (the test
/// binary of this workspace links every service crate unoptimised, where nothing is inlined
/// away).
type Collect = fn(&dyn ServerHttpProtocol, &RtRequest) -> (Vec<Violation>, HashMap<String, String>);

/// The violations that refuse one request against `O`'s input schema, with each value echo
/// restored to the bytes the caller sent, and every collection the request carried rendered
/// beside them.
///
/// The value of a member the model marks `@sensitive` stays WITHHELD, exactly as the
/// validating walk recorded it: that value is a secret the caller sent, so its clause names
/// the member and the requirement and states no value — and neither does the collection
/// holding it. That is what this collecting mode keeps and the plainer one undoes, which is
/// the whole reason this mode is the one asked for here.
///
/// The one generic body of this module, and deliberately a single call: everything it decides
/// — the renderings, the ceiling, the wording — is stated once in [`super::stated_refusals`].
/// The per-violation echoes it hands back beside those two are for a clause that states a
/// MEASUREMENT of the value rather than the value itself, which no clause of this service
/// does.
fn collected<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> (Vec<Violation>, HashMap<String, String>) {
    let (violations, lists, _echoes) =
        ::service_common::validation::refusing_violations_with_rendered_collections_and_echoes_up_to::<O>(
            protocol,
            req,
            super::stated_refusals::RENDERED_POSITIONS,
            super::stated_refusals::MAX_QUOTED_VALUE,
            super::stated_refusals::PRINTED_STRUCTURES,
            super::stated_refusals::PRINTED_INSTANTS,
            super::stated_refusals::PRINTED_FLOATS,
        );
    (violations, lists)
}

/// One modelled operation, served with every constraint clause of its refusals stating the
/// values the request carried.
///
/// Holds the operation ERASED and the walk that reads its input as a function pointer, so
/// this is ONE type rather than one per operation: nothing in the body below is about which
/// type carried the request.
pub(super) struct StatingRefusals {
    operation: Box<dyn ErasedOperation>,
    collect: Collect,
    /// The input shape of the operation behind this layer, which the element constraint sets
    /// a grouped clause nests are read off. The operation's OWN shape and no other: a member
    /// path two operations declare with different element sets would otherwise be stated from
    /// a set that is not known to be true of this request.
    input_schema: &'static Schema,
}

impl StatingRefusals {
    /// Wrap one operation, already constructed from the shared engine.
    fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            collect: collected::<O>,
            input_schema: <O as Operation>::INPUT_SCHEMA,
            operation: Box::new(operation),
        }
    }

    /// How this service refuses `req` — or `None` when `req` breaks no modelled constraint,
    /// which leaves it to the wrapped operation.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let (violations, lists) = (self.collect)(definition.wire_protocol(req).protocol(), req);
        let stated =
            super::stated_refusals::stated(&violations, &[self.input_schema], &lists)?;
        Some(definition.refusal_response(ProtocolError::Invalid(violations), Some(stated), req))
    }
}

impl ErasedOperation for StatingRefusals {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // No `async` block and no await of this layer's own: the refusal is decided
        // SYNCHRONOUSLY, before any future exists, and a request it does not refuse is served
        // by handing back the wrapped operation's OWN future unchanged. Two things follow.
        // `&dyn ErasedServiceDefinition` is not `Sync`, and here it is read, used and dropped
        // before anything is returned, so no future ever holds it. And an `async` block would
        // be a future type, a poll body and its drop glue per wrapped operation, for nothing
        // but forwarding a future that already exists.
        if let Some(response) = self.refusal(svc, req) {
            return Box::pin(std::future::ready(response));
        }
        self.operation.run(svc, req, ctx)
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind
/// [`StatingRefusals`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! stating_refusals {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(StatingRefusals::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`StatingRefusals`], keyed by the routing key the protocol resolves — the same key the
/// generated table is keyed by, so this resolves the operation that table would and never
/// re-routes a request.
///
/// EVERY modelled operation, because the rules [`super::stated_refusals`] states are about
/// every member of every operation: a value quoted whole, a collection quoted as a
/// collection, an element's constraint stated at the member it belongs to. An operation left
/// out would word one of them differently.
pub(super) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    stating_refusals!(
        table,
        engine,
        accept_fork_pull_request_deployment::AcceptForkPullRequestDeployment,
        cancel_gradual_rollout::CancelGradualRollout,
        create_app::CreateApp,
        create_deployment::CreateDeployment,
        create_domain_association::CreateDomainAssociation,
        create_environment::CreateEnvironment,
        create_integration_configuration::CreateIntegrationConfiguration,
        create_integration_connection::CreateIntegrationConnection,
        create_network_connector::CreateNetworkConnector,
        create_source_upload::CreateSourceUpload,
        delete_alias::DeleteAlias,
        delete_app::DeleteApp,
        delete_backend_from_app::DeleteBackendFromApp,
        delete_branch::DeleteBranch,
        delete_deployment::DeleteDeployment,
        delete_domain_association::DeleteDomainAssociation,
        delete_environment::DeleteEnvironment,
        delete_environment_variables::DeleteEnvironmentVariables,
        delete_git_connection::DeleteGitConnection,
        delete_identity_provider_config::DeleteIdentityProviderConfig,
        delete_integration_configuration::DeleteIntegrationConfiguration,
        delete_integration_connection::DeleteIntegrationConnection,
        delete_network_connector::DeleteNetworkConnector,
        delete_source_upload::DeleteSourceUpload,
        disable_access_control::DisableAccessControl,
        enable_access_control::EnableAccessControl,
        get_access_control::GetAccessControl,
        get_alias::GetAlias,
        get_api_key::GetApiKey,
        get_app::GetApp,
        get_branch::GetBranch,
        get_deployment::GetDeployment,
        get_domain_association::GetDomainAssociation,
        get_domain_connect_url::GetDomainConnectUrl,
        get_environment::GetEnvironment,
        get_environments_for_network_connector::GetEnvironmentsForNetworkConnector,
        get_file::GetFile,
        get_folder::GetFolder,
        get_identity_provider_config::GetIdentityProviderConfig,
        get_integration_configuration::GetIntegrationConfiguration,
        get_integration_connection::GetIntegrationConnection,
        get_network_connector::GetNetworkConnector,
        get_restore_window::GetRestoreWindow,
        get_source_upload::GetSourceUpload,
        list_access_controls::ListAccessControls,
        list_aliases::ListAliases,
        list_api_keys::ListApiKeys,
        list_apps::ListApps,
        list_branches::ListBranches,
        list_deployments_for_app::ListDeploymentsForApp,
        list_deployments_for_environment::ListDeploymentsForEnvironment,
        list_domain_associations_for_account::ListDomainAssociationsForAccount,
        list_domain_associations_for_app::ListDomainAssociationsForApp,
        list_environment_variables::ListEnvironmentVariables,
        list_environments::ListEnvironments,
        list_git_branches::ListGitBranches,
        list_git_connections::ListGitConnections,
        list_integration_configurations::ListIntegrationConfigurations,
        list_integration_connections::ListIntegrationConnections,
        list_integration_types::ListIntegrationTypes,
        list_network_connectors::ListNetworkConnectors,
        list_plan_violations::ListPlanViolations,
        list_repositories::ListRepositories,
        list_source_uploads::ListSourceUploads,
        list_tags_for_resource::ListTagsForResource,
        put_environment_variables::PutEnvironmentVariables,
        put_identity_provider_config::PutIdentityProviderConfig,
        reset_cache::ResetCache,
        restore_branch::RestoreBranch,
        resume_backend::ResumeBackend,
        revoke_api_key::RevokeApiKey,
        rotate_identity_provider_secret::RotateIdentityProviderSecret,
        start_authorization_flow::StartAuthorizationFlow,
        start_cache_revalidation::StartCacheRevalidation,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_access_control::UpdateAccessControl,
        update_alias_routing::UpdateAliasRouting,
        update_app::UpdateApp,
        update_domain_association::UpdateDomainAssociation,
        update_environment::UpdateEnvironment,
        update_integration_configuration::UpdateIntegrationConfiguration,
        update_network_connector::UpdateNetworkConnector,
    );
    table
}
