// SPDX-License-Identifier: CC0-1.0

//! What a deployment group's create and update answer BEFORE a refusal of the
//! request body: the SERVICE ROLE the group is to run as.
//!
//! CodeDeploy judges the role first. A `serviceRoleArn` that is no IAM role ARN,
//! and one naming a role of this account that does not let CodeDeploy assume it,
//! are both refused with the modelled `InvalidRoleException` — before the request's
//! other member VALUES are judged, as the recorded service does for a request that
//! carries an out-of-enum tag-filter type beside such a role.
//!
//! The handlers in `crate::ops` already keep that order among the checks they make
//! ([`crate::state::check_service_role_arn`] needs no state, and the trust verdict
//! is read before the store is touched). The framework's own walk does not, which
//! is what [`super::precedence`] is for: this layer runs in the one seam a service
//! has BEFORE dispatch (`smithy_server_runtime::Service::override_operation`), and
//! it claims a request only when ALL of:
//!
//! * the operation it was sent to SETS a deployment group's service role —
//!   `CreateDeploymentGroup` or `UpdateDeploymentGroup`, the two operations that
//!   take a `serviceRoleArn` and model `InvalidRoleException` for it;
//! * the framework's validating walk would refuse the body
//!   ([`super::precedence::refused_input`]). A request whose body the walk accepts
//!   is NOT claimed: its handler already judges the role in the right order, and
//!   nothing here may change what it reports;
//! * the role actually earns a refusal. Otherwise the request falls through to the
//!   modelled operation, which refuses the body exactly as before.
//!
//! A `serviceRoleArn` the request never SENT is not this layer's question: an
//! absent required member is the boundary's own required-member refusal
//! (`RoleRequiredException`, worded in `crate::service`), decided while the request
//! is read rather than from the value it carried. Every value that DID arrive —
//! an empty string included — is read as an ARN
//! ([`crate::state::check_service_role_arn`]), so it is `InvalidRoleException` that
//! answers it.
//!
//! WHICH resource the trust verdict is given about: a role the account's IAM holds
//! and whose trust policy withholds the assume is refused only once everything the
//! request names AHEAD of the role has resolved — the deployment configuration it
//! names, the application a group is created under, the group an update names —
//! because the recorded service answers an application it does not hold first, and
//! the handler answers a configuration it does not hold before that. A request this
//! layer cannot resolve those for falls through to the handler, which answers the
//! missing one.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

use super::precedence::{refused_input, serve, Answer};
use crate::ops::types::{
    CreateDeploymentGroupInput, InvalidRoleException, UpdateDeploymentGroupInput,
    CREATE_DEPLOYMENT_GROUP_INPUT_SCHEMA, SCHEMA_INVALID_ROLE_EXCEPTION,
    UPDATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
};

/// The operation that creates a deployment group, as its routing key names it.
const CREATE_DEPLOYMENT_GROUP: &str = "CreateDeploymentGroup";
/// The operation that updates one.
const UPDATE_DEPLOYMENT_GROUP: &str = "UpdateDeploymentGroup";

/// The error code a request whose service role CodeDeploy will not take is refused
/// with.
const INVALID_ROLE_EXCEPTION: &str = "InvalidRoleException";

/// The role question one claimed request carries: the value it named, and the
/// resource the trust verdict is given about once that resource resolves.
#[derive(Debug)]
struct Addressed {
    /// The `serviceRoleArn` the request carries, or `None` where the request named
    /// none (`UpdateDeploymentGroup` leaves the group's role unchanged then, so
    /// there is nothing to judge).
    role_arn: Option<String>,
    /// The application the request is addressed to.
    application_name: String,
    /// The deployment group the request is addressed to, for an update; `None` for a
    /// create, which is what brings the group into being.
    deployment_group_name: Option<String>,
    /// The deployment configuration the request NAMES, if any: the handler resolves
    /// it ahead of the application, so a request naming one the account does not
    /// hold is answered for the configuration and not for the role.
    deployment_config_name: Option<String>,
}

/// The modelled `InvalidRoleException`, worded as `message`.
fn role_invalid(message: String) -> Answer {
    Answer::new(
        InvalidRoleException {
            message: Some(message.clone()),
        },
        &SCHEMA_INVALID_ROLE_EXCEPTION,
        INVALID_ROLE_EXCEPTION,
        message,
    )
}

/// Read one claimed operation's request and name the role question it carries, or
/// `None` when the walk accepts the body (so there is no question) or the body cannot
/// be read at all.
fn addressed_with<T: DeserializableStruct + ::aws_smithy_schema::serde::SerializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    schema: &'static Schema,
    req: &RtRequest,
    members: impl FnOnce(&T) -> Addressed,
) -> Option<Addressed> {
    let (input, _violations) = refused_input::<T>(protocol, schema, req)?;
    Some(members(&input))
}

/// The role question the operation `key` names carries, for this request.
///
/// The two operations here are this layer's whole scope: they are the ones that SET
/// a deployment group's service role and model the refusals of it. `None` for every
/// other operation, which keeps the generated routing table as its only source. On
/// every wire format this service declares a routing key is the operation's own
/// shape name, so one table of keys serves them all.
fn addressed(key: &str, protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Option<Addressed> {
    match key {
        CREATE_DEPLOYMENT_GROUP => addressed_with(
            protocol,
            CREATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &CreateDeploymentGroupInput| Addressed {
                role_arn: Some(input.service_role_arn.clone()),
                application_name: input.application_name.clone(),
                deployment_group_name: None,
                deployment_config_name: input.deployment_config_name.clone(),
            },
        ),
        UPDATE_DEPLOYMENT_GROUP => addressed_with(
            protocol,
            UPDATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &UpdateDeploymentGroupInput| Addressed {
                role_arn: input.service_role_arn.clone(),
                application_name: input.application_name.clone(),
                deployment_group_name: Some(input.current_deployment_group_name.clone()),
                deployment_config_name: input.deployment_config_name.clone(),
            },
        ),
        _ => None,
    }
}

/// The operation this service serves for a request whose body the walk refuses and
/// whose operation judges the service role first.
///
/// An [`ErasedOperation`] rather than a response built in
/// `Service::override_operation`, because that seam hands the router a BORROWED
/// operation. It holds the shared engine, because the trust half of the question is
/// answered from the account's IAM records and this service's own store.
pub struct RolePrecedence<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> RolePrecedence<Eng> {
    /// Hold the shared engine, the same one every operation of this service is
    /// constructed from — never a store of its own.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> std::fmt::Debug for RolePrecedence<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RolePrecedence").finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> RolePrecedence<Eng> {
    /// Whether this layer has a question about the request `key` names — the
    /// decision `crate::service::EmulatedService::override_operation` makes.
    ///
    /// It is the WHOLE decision: the layer claims a request only when it has an
    /// answer for it, so a request it claims is never handed back to the modelled
    /// operation. [`super::precedence::serve`] re-derives the answer from the same
    /// request and falls through to that operation if there is none after all.
    pub fn has_a_question(
        &self,
        key: &str,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> bool {
        self.answer_for(key, protocol, req).is_some()
    }

    /// The answer this layer owes the request `key` names, or `None` when it owes
    /// none and the modelled operation serves it as it always did.
    fn answer_for(
        &self,
        key: &str,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> Option<Answer> {
        self.answer(&addressed(key, protocol, req)?)
    }

    /// The answer this layer owes `addressed`, or `None` when the role earns no
    /// refusal and the modelled operation should serve the request after all.
    fn answer(&self, addressed: &Addressed) -> Option<Answer> {
        let role_arn = addressed.role_arn.as_deref()?;
        // THE VALUE FIRST, decided from the request alone through the crate's one
        // gate for a service role ARN. A role the request did not give where the
        // operation does not require one is still a REPLACEMENT the group cannot
        // run under — a group always has a service role — so a blank one is the
        // invalid value its handler words it as, and not a member left unset.
        if let Err(refusal) = crate::state::check_service_role_arn(role_arn) {
            return Some(role_invalid(crate::state::invalid_role_message(
                refusal, role_arn,
            )));
        }
        // THE TRUST POLICY NEXT, and only for a request whose addressed resource
        // this emulator holds: an application — or, for an update, a group — the
        // account does not hold is the earlier answer, and it is the HANDLER that
        // gives it.
        if !self.holds_addressed_resource(addressed) {
            return None;
        }
        let message =
            crate::state::service_role::unassumable_role_message(&*self.engine, role_arn.trim())?;
        Some(role_invalid(message))
    }

    /// Whether this service's store holds everything `addressed` names ahead of the
    /// role: the deployment configuration where the request names one, the
    /// application, and the deployment group too where the request addresses one.
    ///
    /// These are the refusals the HANDLER answers before the role, so a request
    /// earning one of them is left to the handler — this layer answers only what
    /// comes after them and before the body. The store is read through
    /// [`crate::state::with_state`], the one way this service reads it, so the
    /// built-in deployment configurations are seeded exactly as they are for the
    /// handler; nothing here writes.
    fn holds_addressed_resource(&self, addressed: &Addressed) -> bool {
        crate::state::with_state(&*self.engine, |state| {
            if addressed
                .deployment_config_name
                .as_deref()
                .is_some_and(|name| !state.deployment_configs.contains_key(name))
            {
                return false;
            }
            let Some(application) = state.applications.get(&addressed.application_name) else {
                return false;
            };
            match addressed.deployment_group_name.as_deref() {
                Some(group) => application.deployment_groups.contains_key(group),
                None => true,
            }
        })
        .unwrap_or(false)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for RolePrecedence<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        serve(svc, req, ctx, |key, protocol, req| {
            self.answer_for(key, protocol, req)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so this
        // layer cannot weaken the schemes the model declares for it.
        None
    }
}
