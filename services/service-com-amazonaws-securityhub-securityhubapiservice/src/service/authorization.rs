// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may use the Security Hub **V2** service at all — the decision taken
//! in front of every V2 operation, before the request's payload is read for anything.
//!
//! # The rule
//!
//! The V2 API family works inside one service resource: the subscription
//! `EnableSecurityHubV2` creates for an account and Region ("enables the service in account
//! for the current Amazon Web Services Region", `smithy_query(query="doc",
//! shape="EnableSecurityHubV2")`), which [`crate::state::HubV2`] holds. An account that has
//! not enabled the service holds nothing for those operations to work in, so a V2 call from
//! it is refused for WHO is asking rather than for what the request carries.
//!
//! The decision rests on a resource of the service, so it is reached only by a request the
//! service can read: a value outside a constraint the model declares is refused for THAT
//! value first ([`super::validation`], the layer in FRONT of this one, and
//! [`super::validation::breaks_a_modelled_constraint`], the question this gate asks before it
//! reads the store, for the classes that layer leaves to the framework's own wording),
//! whatever the account's subscription says. A caller that put a page size past a published
//! ceiling in a call it may not make at all learns about the page size; only a request whose
//! own parameters the model admits reaches this decision. The recordings show it: a
//! `ListExportJobsV2` carrying a page size past its published ceiling is answered with the
//! constraint refusal and not with the refusal below.
//!
//! The refusal is the modelled `AccessDeniedException` at HTTP 403 — "You don't have
//! permission to perform the action specified in the request" — which is the only refusal of
//! an unpermitted call the operations below declare: none of them declares a not-found shape
//! (`smithy_query(query="operation", operation="GetFindingsV2,GetFindingStatisticsV2")`), so
//! there is no absent-resource class for them to answer in, where the V2 operations that DO
//! declare one answer the absent subscription as the not-found refusal this crate already
//! states for that resource ([`crate::state::hub_v2_not_found_message`], which
//! `DescribeSecurityHubV2` and the feature opt-ins answer with).
//!
//! The sentence is the one IAM states for a call the caller may not perform: `User: ` the
//! principal, ` is not authorized to perform: ` the action
//! ([`not_authorized`]). The principal is the identity every request this emulator serves
//! speaks for, read from the shared definition of it, so the identity this service refuses
//! in the name of is the one every other service of this emulator names and the one
//! `sts:GetCallerIdentity` reports.
//!
//! # The action a refusal names
//!
//! The action is `<this service's ARN namespace>:<the action the operation authorizes
//! against>` — which is NOT always the operation's own name: the model documents
//! `GetFindingsV2` as using `securityhub:GetFindings` ("`GetFindings` and `GetFindingsV2`
//! both use `securityhub:GetFindings` in the `Action` element of an IAM policy statement"),
//! `GetFindingStatisticsV2` as using `securityhub:GetAdhocInsightResults`, and
//! `BatchUpdateFindingsV2` as using `securityhub:BatchUpdateFindings`. Those overrides are
//! read off the model's own documentation, and
//! `every_action_is_the_one_the_model_documents` holds [`AUTHORIZED_ACTION`] to it, so an
//! operation whose documentation names another action fails there rather than silently
//! blaming the wrong one.
//!
//! # Which operations stand behind it
//!
//! [`REQUIRING_THE_V2_SUBSCRIPTION`] — the V2 operations whose model declares
//! `AccessDeniedException` and no not-found shape, bar two that are not work INSIDE the
//! service: `EnableSecurityHubV2`, which is the call that CREATES the subscription, and
//! `DescribeProductsV2`, which reports the service's own published product catalog and so
//! answers every caller, subscribed or not, exactly as the other catalog reads of this
//! service do ([`crate::state::not_subscribed_message`] states that split).
//! `every_gated_operation_is_the_model_s_own` reads that set off the model rather than from
//! a second list written here.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::ops::types::shared_types::SCHEMA_ACCESS_DENIED_EXCEPTION;
use crate::ops::types::AccessDeniedException;

/// The wire name of the refusal this gate answers with — the `x-amzn-errortype` header, the
/// body's `Code` and the envelope's `Type` all report it — and the status its model declares
/// for it (`httpError 403`).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The V2 operations served behind this gate: a call from an account that has not enabled
/// the V2 service is refused before the request's payload decides anything.
///
/// Held to the model by `every_gated_operation_is_the_model_s_own` (see the module docs for
/// the rule and the two exclusions).
pub const REQUIRING_THE_V2_SUBSCRIPTION: &[&str] = &[
    "BatchUpdateFindingsV2",
    "CreateAutomationRuleV2",
    "DisableSecurityHubV2",
    "GetFindingStatisticsV2",
    "GetFindingsTrendsV2",
    "GetFindingsV2",
    "GetResourcesTrendsV2",
    "ListAutomationRulesV2",
    "ListExportJobsV2",
    "StartExportJobV2",
];

/// The operations whose IAM action is not their own name: the action the model's own
/// documentation says they authorize against.
///
/// Read off the model (see the module docs), never widened by hand: an operation absent from
/// this table authorizes against its own name.
const AUTHORIZED_ACTION: &[(&str, &str)] = &[
    ("BatchUpdateFindingsV2", "BatchUpdateFindings"),
    ("GetFindingStatisticsV2", "GetAdhocInsightResults"),
    ("GetFindingsV2", "GetFindings"),
];

/// The IAM action `operation` authorizes against, without this service's prefix.
#[must_use]
pub fn authorized_action(operation: &'static str) -> &'static str {
    AUTHORIZED_ACTION
        .iter()
        .find(|(named, _)| *named == operation)
        .map_or(operation, |(_, action)| *action)
}

/// The gate `operation` stands behind, or `None` for an operation this service serves
/// without one.
///
/// Read once, where the operation is served, so a request pays no lookup.
#[must_use]
pub fn gate_of(operation: &'static str) -> Option<&'static str> {
    REQUIRING_THE_V2_SUBSCRIPTION
        .contains(&operation)
        .then(|| authorized_action(operation))
}

/// The principal a refusal names: the identity the credential this emulator publishes speaks
/// for, as `sts:GetCallerIdentity` reports it.
///
/// Read from the shared definition of that identity rather than restated here, so the
/// principal this service refuses in the name of is the one every other service of this
/// emulator names.
#[must_use]
pub fn caller_principal() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// How IAM words the refusal of a call `principal` may not perform: the principal and the
/// action, both of them the request's own — the principal the credential it presented speaks
/// for, the action the operation it addressed authorizes against.
///
/// No resource clause: the operations behind this gate address no resource of their own,
/// and IAM's sentence names one only where the request did.
///
/// The wording itself is the shared one every gate of this emulator refuses with
/// ([`::service_common::iam_authorization`], which holds this family in one place so two
/// services cannot word one decision differently); what this service supplies is the action
/// namespace its own actions are published under.
#[must_use]
pub fn not_authorized(principal: &str, action: &str) -> String {
    ::service_common::iam_authorization::not_authorized_to_perform_action(
        principal,
        &::service_common::iam_authorization::iam_action(crate::state::ARN_NAMESPACE, action),
    )
}

/// One operation of this service, served behind the decision above.
///
/// A call the gate admits reaches the operation untouched, and the modelled auth schemes stay
/// the operation's own, so wrapping changes neither which requests are served nor which
/// schemes sign them.
pub struct Authorizing<I, Eng> {
    /// What is served once the gate admits the call — the operation itself, which the
    /// validation layer in front of this one has already read the request for.
    inner: I,
    /// The IAM action this operation authorizes against ([`authorized_action`]).
    action: &'static str,
    /// The shared engine, for the one thing the decision rests on: whether this account and
    /// Region hold a V2 subscription.
    engine: ::std::sync::Arc<Eng>,
    /// Whether the request breaks a constraint the operation's own model declares — the one
    /// check taken BEFORE this decision, read through the same collecting walk the boundary
    /// refuses with ([`super::validation::breaks_a_modelled_constraint`], instantiated for
    /// the operation served where it is registered).
    malformed: Malformed,
}

/// Whether a request breaks a constraint the served operation's own model declares, asked of
/// the collecting walk instantiated for that operation.
pub type Malformed = fn(&dyn Service, &RtRequest) -> bool;

impl<I, Eng> Authorizing<I, Eng> {
    /// Serve `inner` behind the V2 subscription decision, blaming `action` when it refuses,
    /// and yielding to the boundary's own refusal of a request `malformed` answers for.
    pub fn new(
        inner: I,
        action: &'static str,
        engine: ::std::sync::Arc<Eng>,
        malformed: Malformed,
    ) -> Self {
        Self {
            inner,
            action,
            engine,
            malformed,
        }
    }
}

impl<I: ErasedOperation, Eng: Send + Sync + 'static> ErasedOperation for Authorizing<I, Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The refusal is computed in one call that reads, uses and drops both the store
        // guard and the codec, before the future is built: `&dyn ErasedServiceDefinition`
        // is not `Sync`, so holding it across an await would make this future non-`Send`.
        // It is also what keeps this gate a branch rather than one state machine per
        // operation it serves (`service_common::served_future`): a call it admits is served
        // by the future the operation behind it built.
        match self.refused(svc, req, ctx) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.inner.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.inner.auth_schemes()
    }
}

impl<I, Eng: Send + Sync + 'static> Authorizing<I, Eng> {
    /// This gate's answer to `req`, or `None` when the call is admitted — in which case the
    /// operation behind it is served and decides the rest.
    ///
    /// A store this service cannot reach decides NOTHING here: the operation behind the gate
    /// answers that as the server failure it is, rather than having an authorization refusal
    /// invented for it. A refusal the request's own codec could not RENDER is still a refusal
    /// ([`unrendered_refusal`]): a rendering failure must never turn a call the gate refused
    /// into one it served.
    fn refused(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        // The request's own modelled constraints are checked where the request is READ: the
        // layer in FRONT of this gate words the classes it states, and this is the same
        // question for the classes it leaves to the framework's own wording, so a request
        // carrying a value outside one is refused as invalid input whatever the account's
        // subscription state.
        if (self.malformed)(svc, req) {
            return None;
        }
        let state = crate::state::service_state(&*self.engine)?;
        let key = crate::state::hub_key(ctx);
        if state.lock().hubs_v2.contains_key(&key) {
            return None;
        }
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it, so the refusal renders in the envelope and media type every other
        // failure of this service carries.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        let rendered = protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &AccessDeniedException {
                    message: Some(not_authorized(&caller_principal(), self.action)),
                    // The shape declares `Code` beside `Message`, and this service fills
                    // it with the exception's own name, as every other failure of it
                    // does.
                    code: Some(ACCESS_DENIED_EXCEPTION.to_string()),
                },
                ACCESS_DENIED_EXCEPTION,
            ),
            &SCHEMA_ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_STATUS,
        );
        Some(rendered.unwrap_or_else(|_| unrendered_refusal()))
    }
}

/// The refusal for a request whose codec could not write the error document: the status and
/// the exception this module answers with, carrying no body.
///
/// Reachable only for a codec that cannot write a structure of two strings, so it is the
/// unreachable arm rather than an answer this service expects to send — but it is what keeps
/// the decision from depending on the rendering: a caller the gate refused is refused
/// whatever the codec managed to write. Every value in it is a constant of this module, which
/// is why the status cannot be a value this emulator has to decide at runtime.
fn unrendered_refusal() -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(ACCESS_DENIED_STATUS).expect("the status is a constant of this module"),
        SdkBody::empty(),
    );
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_EXCEPTION);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-securityhub-securityhubapiservice.json";

    /// The marker the model's documentation names an operation's IAM action with.
    const ACTION_ELEMENT: &str = "</code> in the <code>Action</code> element";

    /// The V2 operation that CREATES the subscription, so it cannot require one.
    const CREATING_THE_V2_SUBSCRIPTION: &str = "EnableSecurityHubV2";

    /// The V2 operation that reports this service's own published product catalog, which
    /// every caller reads — subscribed or not — to discover what it can enable.
    const REPORTING_THE_PUBLISHED_CATALOG: &str = "DescribeProductsV2";

    /// How a documented action name opens, with this service's prefix.
    const ACTION_OPENS: &str = "<code>securityhub:";

    /// This model's shapes, as the JSON beside this crate declares them.
    fn modelled_shapes() -> ::serde_json::Map<String, ::serde_json::Value> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .clone()
    }

    /// The error shapes `shape` declares, by their own names.
    fn declared_errors(shape: &::serde_json::Value) -> Vec<String> {
        shape["errors"]
            .as_array()
            .map(|errors| {
                errors
                    .iter()
                    .filter_map(|error| error["target"].as_str())
                    .filter_map(|target| target.rsplit('#').next())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The IAM action `documentation` says the operation uses in the `Action` element of a
    /// policy statement, or `None` for documentation that names none.
    fn documented_action(documentation: &str) -> Option<String> {
        let stated = &documentation[..documentation.find(ACTION_ELEMENT)?];
        let opened = stated.rfind(ACTION_OPENS)? + ACTION_OPENS.len();
        Some(stated[opened..].to_string())
    }

    /// RULE: the set of operations behind this gate is the model's own — every V2 operation
    /// whose model declares `AccessDeniedException` and no not-found shape, bar the call that
    /// creates the subscription and the published-catalog read.
    ///
    /// Read off the MODEL rather than from a second list written here, so an operation the
    /// model adds to that class fails here instead of silently being served to an account
    /// that never enabled the service.
    #[test]
    fn every_gated_operation_is_the_model_s_own() {
        let mut expected: Vec<String> = Vec::new();
        for (id, shape) in modelled_shapes() {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = id.rsplit('#').next().unwrap_or_default().to_string();
            if !operation.ends_with("V2")
                || operation == CREATING_THE_V2_SUBSCRIPTION
                || operation == REPORTING_THE_PUBLISHED_CATALOG
            {
                continue;
            }
            let declared = declared_errors(&shape);
            if declared.iter().any(|error| error == ACCESS_DENIED_EXCEPTION)
                && !declared
                    .iter()
                    .any(|error| error == "ResourceNotFoundException")
            {
                expected.push(operation);
            }
        }
        expected.sort();
        let mut gated: Vec<String> = REQUIRING_THE_V2_SUBSCRIPTION
            .iter()
            .map(|operation| (*operation).to_string())
            .collect();
        gated.sort();
        assert_eq!(
            gated, expected,
            "case the model's V2 surface: expected the operations whose only refusal of an \
             unpermitted call is {ACCESS_DENIED_EXCEPTION}, got {gated:?}"
        );
    }

    /// RULE: the action a refusal blames is the one the operation's own documentation says it
    /// authorizes against, and the operation's own name where the documentation names none.
    ///
    /// Read off the MODEL's documentation rather than from a second table written here, so an
    /// operation documented against another action fails here instead of silently blaming the
    /// wrong one.
    #[test]
    fn every_action_is_the_one_the_model_documents() {
        let shapes = modelled_shapes();
        let mut documented = 0usize;
        for operation in REQUIRING_THE_V2_SUBSCRIPTION {
            let shape = &shapes[&format!("com.amazonaws.securityhub#{operation}")];
            let documentation = shape["traits"]["smithy.api#documentation"]
                .as_str()
                .unwrap_or_default();
            let expected = match documented_action(documentation) {
                Some(action) => {
                    documented += 1;
                    action
                }
                None => (*operation).to_string(),
            };
            let actual = authorized_action(operation);
            assert_eq!(
                actual, expected,
                "case {operation}: its documentation names {expected:?} as its IAM action, \
                 got {actual:?}"
            );
        }
        assert!(
            documented > 1,
            "case the documented overrides: expected the operations the model documents an \
             action for, got {documented}"
        );
    }

    /// RULE: the sentence is IAM's own — the principal, the action, and nothing about what
    /// the request carried.
    ///
    /// The rows differ along what the rule generalises over: the operation addressed (so the
    /// action, including the two spellings an override produces), and the principal refused.
    #[test]
    fn the_refusal_names_the_principal_and_the_action() {
        let ambient = caller_principal();
        let session = format!(
            "arn:aws:sts::{}:assumed-role/probed/session",
            ::engine::emulator_account_id()
        );
        for principal in [ambient.as_str(), session.as_str()] {
            for operation in REQUIRING_THE_V2_SUBSCRIPTION {
                let action = authorized_action(operation);
                let actual = not_authorized(principal, action);
                assert_eq!(
                    actual,
                    format!("User: {principal} is not authorized to perform: securityhub:{action}"),
                    "case {operation} as {principal}: expected IAM's wording, got {actual:?}"
                );
                assert!(
                    !actual.contains("on resource"),
                    "case {operation}: these operations address no resource, so the sentence \
                     names none, got {actual:?}"
                );
            }
        }
    }
}
