// SPDX-License-Identifier: CC0-1.0

//! What a request naming a deployment the operation cannot continue AT ALL answers
//! before a refusal of the request's own members: the deployment itself.
//!
//! `ContinueDeployment` asks a deployment to move on from a wait, and two
//! deployments can never do that: one whose TYPE reroutes no traffic between two
//! environments, and one that has already reached a terminal status and so holds no
//! wait and has no move left. Both are facts about the DEPLOYMENT rather than about
//! the request, so the recorded service answers them whatever else the request got
//! wrong, the value of `deploymentWaitType` included — which is also the order the
//! handler applies them in. The framework's validating walk refuses a modelled
//! constraint before any handler runs
//! (`vendor/smithy-server-runtime/src/operation.rs`), so without this layer the
//! member refusal pre-empts the deployment the handler would have resolved. This
//! layer restores that order in the one seam a service has before
//! dispatch (`smithy_server_runtime::Service::override_operation`, through
//! [`super::precedence`]), and it claims a request only when ALL of:
//!
//! * it was sent to `ContinueDeployment`, the operation that asks a deployment to
//!   move on from a wait and models both errors this layer answers
//!   (`smithy_query(query="operation",operation="ContinueDeployment")`);
//! * the framework's walk would refuse the body, and the member it would name is
//!   the wait type, for stating a value outside its set. Every other refusal is
//!   answered exactly as it is today — a deployment id the request never stated, or
//!   one of no recognisable form, is read before the deployment is looked up and
//!   so is answered ahead of this;
//! * this service's store HOLDS the deployment the request names, and that
//!   deployment earns one of the two refusals above. A deployment that could be
//!   continued, and an id the account holds no deployment under, both fall through
//!   to the modelled operation, which answers them exactly as before.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service, Violation,
    ViolationKind,
};

use super::precedence::{refused_input, serve, Answer};
use crate::ops::types::{
    ContinueDeploymentInput, DeploymentAlreadyCompletedException,
    UnsupportedActionForDeploymentTypeException, CONTINUE_DEPLOYMENT_INPUT_SCHEMA,
    SCHEMA_DEPLOYMENT_ALREADY_COMPLETED_EXCEPTION,
    SCHEMA_UNSUPPORTED_ACTION_FOR_DEPLOYMENT_TYPE_EXCEPTION,
};

/// The operation this layer is about, as its routing key names it. On every wire
/// format this service declares a routing key is the operation's own shape name, so
/// one key serves them all.
const CONTINUE_DEPLOYMENT: &str = "ContinueDeployment";

/// The error code a deployment that has already settled is refused with.
const DEPLOYMENT_ALREADY_COMPLETED_EXCEPTION: &str = "DeploymentAlreadyCompletedException";

/// The error code a deployment whose type reroutes no traffic is refused with.
const UNSUPPORTED_ACTION_FOR_DEPLOYMENT_TYPE_EXCEPTION: &str =
    "UnsupportedActionForDeploymentTypeException";

/// The member carrying the wait a deployment is to be continued past, as the walk
/// roots a path at it.
const DEPLOYMENT_WAIT_TYPE_MEMBER: &str = "deploymentWaitType";

/// What the deployment a claimed request names earns for ITSELF, in the order the
/// handler applies the two (`crate::ops::continue_deployment`): a deployment's type
/// is fixed when it is created, so it is read before how far the deployment has
/// got.
#[derive(Debug)]
enum DeploymentRefusal {
    /// The deployment's `DeploymentType` reroutes no traffic between two
    /// environments, so this call never applied to it.
    UnsupportedType(String),
    /// The deployment has already reached a terminal status, reported here by the
    /// `DeploymentStatus` it settled in.
    AlreadyCompleted(String),
}

/// Whether the refusal the service would name for this body is the wait type
/// stating a value outside its set.
fn wait_type_outside_its_value_set(violation: &Violation) -> bool {
    violation.path == DEPLOYMENT_WAIT_TYPE_MEMBER
        && matches!(violation.kind, ViolationKind::EnumValue(_))
}

/// The operation this service serves for such a request.
///
/// An [`ErasedOperation`] rather than a response built in
/// `Service::override_operation`, because that seam hands the router a BORROWED
/// operation. It holds the shared engine, because the state the answer reports is
/// read from this service's own store.
pub struct DeploymentPrecedence<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> DeploymentPrecedence<Eng> {
    /// Hold the shared engine, the same one every operation of this service is
    /// constructed from — never a store of its own.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> std::fmt::Debug for DeploymentPrecedence<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeploymentPrecedence").finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> DeploymentPrecedence<Eng> {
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
        if key != CONTINUE_DEPLOYMENT {
            return None;
        }
        let (input, violations) = refused_input::<ContinueDeploymentInput>(
            protocol,
            CONTINUE_DEPLOYMENT_INPUT_SCHEMA,
            req,
        )?;
        // The FIRST violation is the one the service names, so it is the only one
        // this layer is about.
        if !wait_type_outside_its_value_set(violations.first()?) {
            return None;
        }
        let deployment_id = input.deployment_id?;
        match self.refusal_of(&deployment_id)? {
            DeploymentRefusal::UnsupportedType(deployment_type) => {
                let message = crate::state::unsupported_action_for_deployment_type(
                    &deployment_id,
                    &deployment_type,
                );
                Some(Answer::new(
                    UnsupportedActionForDeploymentTypeException {
                        message: Some(message.clone()),
                    },
                    &SCHEMA_UNSUPPORTED_ACTION_FOR_DEPLOYMENT_TYPE_EXCEPTION,
                    UNSUPPORTED_ACTION_FOR_DEPLOYMENT_TYPE_EXCEPTION,
                    message,
                ))
            }
            DeploymentRefusal::AlreadyCompleted(status) => {
                let message =
                    crate::state::continue_deployment_already_completed(&deployment_id, &status);
                Some(Answer::new(
                    DeploymentAlreadyCompletedException {
                        message: Some(message.clone()),
                    },
                    &SCHEMA_DEPLOYMENT_ALREADY_COMPLETED_EXCEPTION,
                    DEPLOYMENT_ALREADY_COMPLETED_EXCEPTION,
                    message,
                ))
            }
        }
    }

    /// What the deployment `deployment_id` earns for itself, or `None` for one that
    /// could be continued and for an id this store holds no deployment under.
    ///
    /// Read through [`crate::state::with_state`] — the one way this service reads
    /// its store, which also materialises the transitions the clock already owed,
    /// so this layer resolves exactly the deployment a handler would. Nothing here
    /// writes anything a later caller could not have read anyway.
    fn refusal_of(&self, deployment_id: &str) -> Option<DeploymentRefusal> {
        crate::state::with_state(&*self.engine, |state| {
            let deployment = state.deployments.get(deployment_id)?;
            if !deployment.is_blue_green() {
                return Some(DeploymentRefusal::UnsupportedType(
                    deployment.deployment_type().to_string(),
                ));
            }
            deployment
                .is_complete()
                .then(|| DeploymentRefusal::AlreadyCompleted(deployment.status.clone()))
        })
        .flatten()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for DeploymentPrecedence<Eng> {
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
