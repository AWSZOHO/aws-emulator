// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-wafv2-awswaf-20190729` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

//! ## This service's other edited seam: the DATA plane a web ACL decides
//!
//! A web ACL is a decision about web requests, and the requests it decides reach the
//! PROTECTED RESOURCE's own endpoint rather than this service's. [`edge`] is that
//! decision — the one evaluation of a web ACL against one request — called by the
//! service that owns the resource (an API Gateway stage, say) when it serves a
//! request. It lives here, with this service, because the semantics are WAFv2's:
//! the rule order, the actions, the labels, the rate counts and the samples.
//! [`sqli`] is the injection detection the SQL and cross-site-scripting statements
//! inspect with. [`metrics`] is what that evaluation REPORTS to CloudWatch about the
//! requests each dimension acted on, which is the other half of a `VisibilityConfig`.
//! [`logs`] is what it DELIVERS about each request to the destination the web ACL's
//! `LoggingConfiguration` names, which is the other channel a web ACL reports on itself
//! through. [`captcha_integration`] is the plane that serves the CAPTCHA and challenge
//! JavaScript integration at the path `ApplicationIntegrationURL` publishes, which is
//! what makes that published address one a client can load the integration from.

/// What WAF's API SECURITY analysis makes of the traffic a web ACL inspected: the
/// events and the event actors its own reports answer with.
pub mod api_security;
/// The ROUTE that answers at the account's published CAPTCHA application integration URL:
/// the address `ApplicationIntegrationURL` tells a client to load the integration from is
/// served here, so following it loads the integration.
pub mod captcha_integration;
/// The CloudFront distributions a web ACL is in front of, which — alone among the
/// protected resources — are bound in the DISTRIBUTION's own configuration rather than
/// here, so only CloudFront can report them.
pub mod cloudfront_distributions;
pub mod edge;
/// The log record a web ACL's `LoggingConfiguration` delivers about each request it
/// decided, and the write of that record into the destination it names.
pub mod logs;
/// The `AWS/WAFV2` series the data plane publishes: the per-dimension counters a
/// `VisibilityConfig$CloudWatchMetricsEnabled` asks WAF to send to CloudWatch.
pub mod metrics;
/// The resource of ANOTHER service a web ACL is put in front of, resolved with the
/// service that owns it — which is the only place its existence is known.
pub mod protected_resources;
/// Where the RESOURCE a request addresses is resolved: ahead of the request boundary's
/// own report of the member carrying it, which is the order WAF takes the two in.
pub mod reference_gate;
/// The judgement every operation makes about the request itself, before it resolves
/// anything the request names: the `Scope` against the endpoint it was signed for.
pub mod requests;
/// Where the `Scope` precondition is judged: ahead of the request boundary's own
/// refusals, which is the order WAF takes the two in.
pub mod scope_gate;
pub mod sqli;

use reference_gate::ReferenceGate;
use scope_gate::ScopeGate;
use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The wire error code a member-constraint failure carries, which is the code the
/// framework's own renderer picks for this class too: rewording the message leaves it
/// unchanged, so a client keeps branching on the code it already branches on.
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The `com-amazonaws-wafv2-awswaf-20190729` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Every operation WAF takes a precondition about ahead of the request boundary —
    /// the namespace its `Scope` RESOLVES in, and the resource its request ADDRESSES —
    /// each the same operation the generated table holds and built from the same shared
    /// engine, wrapped in [`ScopeGate`] and [`ReferenceGate`] so those preconditions are
    /// judged before the request boundary refuses anything else about the request. Keyed
    /// by the routing key the protocol resolves — the key the generated table uses — so a
    /// wrapped operation cannot be filed under a key no request resolves.
    gated: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`ScopeGate`] over its `Scope` member and keyed by its operation shape name — the
/// routing key `ServerProtocol::routing_key` resolves and the generated table is keyed
/// by.
///
/// For the operations whose model marks `Scope` `@required`, so the input carries it
/// outright.
macro_rules! gate_required_scope {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(ScopeGate::over(
                    crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                    |input| Some(input.scope.as_str()),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// Wire one operation per line into `table`, each wrapped in [`ReferenceGate`] over what
/// WAF judges about its request ahead of the boundary, keyed by its operation shape name —
/// the routing key `ServerProtocol::routing_key` resolves and the generated table is keyed
/// by.
///
/// Each line pairs the operation with the judgement its own input takes
/// (`crate::state::judge_resource_arn` and its siblings), because only this wiring can
/// name that input's members. Used directly for the operations that name no `Scope` at all,
/// or whose handler orders the scope itself, and through the macros below — which compose
/// the scope precondition onto the same judgement — for the rest, so no operation is
/// wrapped twice.
macro_rules! gate_reference {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $reference:expr),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(ReferenceGate::over(
                    crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                    $reference,
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// [`gate_reference`] for an operation that also RESOLVES something in the namespace its
/// `Scope` names, so both preconditions apply. ONE gate judges both, in the order WAF takes
/// them: the scope first — it is about the endpoint the request reached rather than about
/// anything the request names — and the reference second, both before the request boundary
/// reports anything else.
///
/// For the operations whose model marks `Scope` `@required`, so the input carries it
/// outright.
macro_rules! gate_required_scope_and_reference {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $reference:expr),+ $(,)?) => {
        $(
            gate_reference!($table, $engine, $module::$operation => |input, ctx| {
                crate::service::requests::scope_served_here(&input.scope, ctx.parts())?;
                let reference: reference_gate::ReferenceOf<
                    <crate::ops::$module::$operation<Eng> as Operation>::Input,
                > = $reference;
                reference(input, ctx)
            });
        )+
    };
}

/// [`gate_required_scope_and_reference`] for an operation whose `Scope` is optional
/// because the request may address its target by ARN instead
/// ([`gate_optional_scope`]): a request that names no scope names no namespace to judge.
macro_rules! gate_optional_scope_and_reference {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $reference:expr),+ $(,)?) => {
        $(
            gate_reference!($table, $engine, $module::$operation => |input, ctx| {
                if let Some(scope) = input.scope.as_deref() {
                    crate::service::requests::scope_served_here(scope, ctx.parts())?;
                }
                let reference: reference_gate::ReferenceOf<
                    <crate::ops::$module::$operation<Eng> as Operation>::Input,
                > = $reference;
                reference(input, ctx)
            });
        )+
    };
}

/// [`gate_required_scope_and_reference`] for an operation whose handler judges the scope
/// VALUE itself — the refusal for the global namespace's own token is WAF's bad-parameter
/// one rather than the request validator's value-set clause
/// ([`crate::service::requests::judge_scope`]), while a token WAF's scope vocabulary does
/// not carry at all is left to the boundary, which states it in the validator's own
/// envelope.
///
/// It is the gate rather than the operation's input declaration that makes this judgement,
/// because the input declaration is rendered from the model and is rewritten by every
/// model update, while this wiring is this file's own.
macro_rules! gate_judged_scope_and_reference {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $reference:expr),+ $(,)?) => {
        $(
            gate_reference!($table, $engine, $module::$operation => |input, ctx| {
                match crate::service::requests::judge_scope(&input.scope, ctx.parts()) {
                    Err(crate::service::requests::ScopeRefusal::Parameter(refusal)) => {
                        return Err(refusal);
                    }
                    Err(crate::service::requests::ScopeRefusal::Constraint(_)) | Ok(()) => {}
                }
                let reference: reference_gate::ReferenceOf<
                    <crate::ops::$module::$operation<Eng> as Operation>::Input,
                > = $reference;
                reference(input, ctx)
            });
        )+
    };
}

/// [`gate_required_scope`] for the operations whose `Scope` is optional because the
/// request may address its target by ARN instead, which carries the namespace itself:
/// a request that names no scope names no namespace for the gate to judge.
macro_rules! gate_optional_scope {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(ScopeGate::over(
                    crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                    |input| input.scope.as_deref(),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        let mut gated = OperationRoutingTable::new();
        // Every operation that RESOLVES something in the namespace its `Scope` names —
        // the whole set, not a family of it, because the precondition is the same
        // judgement about the same member whichever operation was called. The two
        // operations that take a `Scope` and are NOT here are named in
        // [`scope_gate`]'s own docs: `CreateWebACL`, which mints into a namespace
        // rather than resolving in one, and `GetTopPathStatisticsByTraffic`, whose
        // target is an ARN judged against the scope ahead of this precondition.
        //
        // The ones that also address their target by a reference WAF resolves ahead of
        // the request boundary are wired with that judgement beside the scope, below.
        gate_required_scope!(
            gated,
            engine,
            check_capacity::CheckCapacity,
            create_api_key::CreateAPIKey,
            create_ip_set::CreateIPSet,
            create_regex_pattern_set::CreateRegexPatternSet,
            create_rule_group::CreateRuleGroup,
            delete_api_key::DeleteAPIKey,
            describe_all_managed_products::DescribeAllManagedProducts,
            describe_managed_products_by_vendor::DescribeManagedProductsByVendor,
            describe_managed_rule_group::DescribeManagedRuleGroup,
            get_decrypted_api_key::GetDecryptedAPIKey,
            get_event_actor::GetEventActor,
            get_revenue_statistics_summary::GetRevenueStatisticsSummary,
            get_revenue_statistics_time_series::GetRevenueStatisticsTimeSeries,
            list_api_keys::ListAPIKeys,
            list_available_managed_rule_group_versions::ListAvailableManagedRuleGroupVersions,
            list_available_managed_rule_groups::ListAvailableManagedRuleGroups,
            list_event_actors::ListEventActors,
            list_events::ListEvents,
            list_ip_sets::ListIPSets,
            list_logging_configurations::ListLoggingConfigurations,
            list_managed_rule_sets::ListManagedRuleSets,
            list_regex_pattern_sets::ListRegexPatternSets,
            list_rule_groups::ListRuleGroups,
            list_settlement_records::ListSettlementRecords,
        );
        // Every scoped operation that ADDRESSES one stored resource: by the ARN member
        // its request carries, or by the name and id its ARN is composed from. Both are
        // the one judgement WAF makes before the request boundary reports the member
        // carrying the reference ([`reference_gate`]).
        gate_required_scope_and_reference!(
            gated,
            engine,
            delete_ip_set::DeleteIPSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            delete_regex_pattern_set::DeleteRegexPatternSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            delete_rule_group::DeleteRuleGroup =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            delete_web_acl::DeleteWebACL =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_event::GetEvent =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            get_ip_set::GetIPSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_managed_rule_set::GetManagedRuleSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_rate_based_statement_managed_keys::GetRateBasedStatementManagedKeys =>
                |input, _ctx| crate::state::judge_composed_reference(
                    &input.web_acl_name,
                    &input.web_acl_id,
                ),
            get_regex_pattern_set::GetRegexPatternSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_sampled_requests::GetSampledRequests =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            list_events_by_web_acl::ListEventsByWebACL =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            put_managed_rule_set_versions::PutManagedRuleSetVersions =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_ip_set::UpdateIPSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_managed_rule_set_version_expiry_date::UpdateManagedRuleSetVersionExpiryDate =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_regex_pattern_set::UpdateRegexPatternSet =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_rule_group::UpdateRuleGroup =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
        );
        // `UpdateWebACL` judges the scope VALUE as well: the global namespace's own token
        // is WAF's own bad-parameter refusal there, which the handler words from
        // `Field`/`Parameter`/`Reason`, so it must be answered ahead of the boundary's
        // generic enum clause. The two sibling web ACL operations that answer the same
        // way (`GetWebACL`, `ListWebACLs`) take the scope optionally and are wired below.
        gate_judged_scope_and_reference!(
            gated,
            engine,
            update_web_acl::UpdateWebACL =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
        );
        // The operations that address a resource with NO namespace to judge beside it:
        // an ARN carries its own namespace, so the reference is the whole precondition.
        // `GetTopPathStatisticsByTraffic` is here although it names a `Scope`, because
        // its handler judges the ARN against that scope itself and then the scope
        // against the endpoint — an order this gate leaves untouched by taking only the
        // ARN's form.
        gate_reference!(
            gated,
            engine,
            associate_web_acl::AssociateWebACL => |input, _ctx| {
                // The web ACL first, as the handler judges the pair: the ARN of the web
                // ACL being put in front of the resource, then the PROTECTED resource's
                // own ARN, which names a resource of another service and so is judged
                // against the forms a web ACL can front.
                crate::state::judge_resource_arn(&input.web_acl_arn)?;
                crate::state::judge_protected_resource_arn(&input.resource_arn)
            },
            delete_firewall_manager_rule_groups::DeleteFirewallManagerRuleGroups =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            delete_logging_configuration::DeleteLoggingConfiguration =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            delete_permission_policy::DeletePermissionPolicy =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            disassociate_web_acl::DisassociateWebACL =>
                |input, _ctx| crate::state::judge_protected_resource_arn(&input.resource_arn),
            get_logging_configuration::GetLoggingConfiguration =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            get_permission_policy::GetPermissionPolicy =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            get_top_path_statistics_by_traffic::GetTopPathStatisticsByTraffic =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            get_web_acl_for_resource::GetWebACLForResource =>
                |input, _ctx| crate::state::judge_protected_resource_arn(&input.resource_arn),
            list_resources_for_web_acl::ListResourcesForWebACL =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            list_tags_for_resource::ListTagsForResource =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            put_logging_configuration::PutLoggingConfiguration =>
                |input, _ctx| crate::state::judge_resource_arn(
                    &input.logging_configuration.resource_arn,
                ),
            put_permission_policy::PutPermissionPolicy =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            tag_resource::TagResource =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            untag_resource::UntagResource =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
        );
        // `ListWebACLs` is gated here rather than above although its model marks `Scope`
        // `@required`: it reads its input through `ListWebACLsWireInput`, which keeps an
        // absent scope as the absence it is so the handler can report the omission against
        // the request itself (`crate::state::critical_information_missing`) instead of the
        // request validator's member envelope. A request that names no scope names no
        // namespace for this gate to judge, which is exactly what the optional form says.
        gate_optional_scope!(gated, engine, list_web_ac_ls::ListWebACLs);
        // The two operations that address their target EITHER by ARN or by the triple,
        // so both the namespace and the reference are optional: a request carrying no ARN
        // carries nothing for this gate to judge, and an incomplete triple is reported
        // against the request itself by the handler.
        gate_optional_scope_and_reference!(
            gated,
            engine,
            get_rule_group::GetRuleGroup =>
                |input, _ctx| crate::state::judge_optional_resource_arn(input.arn.as_deref()),
            get_web_acl::GetWebACL =>
                |input, _ctx| crate::state::judge_optional_resource_arn(input.arn.as_deref()),
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            gated,
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        let routed_here = match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        };
        if routed_here {
            return true;
        }
        // A fetch of the account's CAPTCHA application integration is this service's too:
        // that path is the one `ApplicationIntegrationURL` told a client to load the
        // integration from, it carries no credential and names no modelled operation, so
        // nothing else would claim it. The path is the one this service publishes, under a
        // segment that is the ACCOUNT's own integration id, claimed at whatever authority
        // the fetch arrived at — the address the published URL was composed on, or any
        // other address this emulator answers on — and only a read of it is claimed. See
        // [`captcha_integration`].
        captcha_integration::claimed(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol
        // resolves, and the operation it names is the one served — wrapped in
        // [`ScopeGate`] and [`ReferenceGate`], so the namespace the request asks about
        // and the resource it addresses are judged before the request boundary refuses
        // anything else about it. An operation the model names
        // and that table does not resolves to `None` here and is served by the
        // generated table unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.gated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // A value outside a declared bound is stated in WAF's own clause order and
        // with its `@pattern` reported as the full-match expression WAF advertises
        // (`crate::state::constraint_envelope`) — the SAME reporter a handler's
        // self-applied check goes through, so a member refused at the boundary reads
        // exactly like one refused by an operation. The code stays the one the
        // protocol chose for this class: `ValidationException` is what WAF answers a
        // member-constraint failure with, which is why only the message is reworded.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION_CODE.to_string(),
                message: crate::state::constraint_envelope(violations),
            }),
            // An authentication refusal is the framework's: this service neither
            // signs nor verifies a request.
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        //
        // A fetch of the account's CAPTCHA application integration is exactly that case by
        // construction — the model binds no operation to that path — so this is where the
        // integration `ApplicationIntegrationURL` publishes is served. Anything else keeps
        // the framework's default.
        captcha_integration::answer(req)
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
