// SPDX-License-Identifier: CC0-1.0

//! How an inference router's DATA PLANE reaches the destinations this control plane created it
//! with.
//!
//! # The rule
//!
//! A routing target's destination names "the endpoint or inference component that served the
//! request" (`InvokeInferenceRouterOutput$InvokedRoutedResourceArn`), and those are THIS
//! service's resources. So an invocation the router sends to such a destination is served by the
//! model deployed behind it, from the payload the request carried — the same inference
//! `InvokeEndpoint` answers for an invocation addressed straight at that endpoint, read through
//! the same serving path ([`load_served_artifact`] and [`serve_inference_off_worker`]) so the two
//! surfaces cannot disagree about what one deployment answers. Whether the destination can serve
//! at all is read from the endpoint's and the component's own state AT INVOCATION TIME, so a
//! destination that is serving now serves now whatever it was doing when the router was created.
//!
//! # Where this lives
//!
//! The data plane keeps the routing configuration and no endpoint: an endpoint is this service's
//! resource and is resolved here and nowhere else, so what that crate is handed is this dispatch
//! ([`super::register_with_data_plane`]) — the one thing it cannot write itself, since it is the
//! control plane that depends on the data plane and not the other way round.
//!
//! Nothing is synthesised: a destination whose model has nothing to compute from is reported as
//! the model failure it is, never as a body this dispatch invented.

use ::std::time::SystemTime;

use crate::state::{
    arn_resource, capture_invocation, endpoint_capture_settings, endpoint_component_deployment,
    endpoint_serving_variants, load_served_artifact, model_failure, record_state_change,
    request_region, serve_inference_off_worker, CapturedInvocation, CapturedPayload,
    ComAmazonawsSagemakerSagemakerState, ComponentDeployment, ComponentDeploymentLookup,
    ServingRefusal, ServingVariant, INTERNAL_FAILURE_REASON, STATUS_IN_SERVICE, STATUS_UPDATING,
};

/// The inference router's data plane, which names the types it hands this dispatch.
use ::service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::state as router_runtime;

/// What reaches a destination naming an ENDPOINT or an INFERENCE COMPONENT of this account.
///
/// Stateless: every answer is read out of this control plane's own store through the shared
/// engine the data plane hands it, so one registered value of this type serves every router.
#[derive(Debug, Clone, Copy, Default)]
pub struct HostedDestinations;

impl router_runtime::DestinationDispatch for HostedDestinations {
    fn serve<'call>(
        &'call self,
        engine: &'call ::engine::InMemoryEngine,
        ctx: &'call ::smithy_server_runtime::OperationContext<'_>,
        invocation: router_runtime::DestinationInvocation<'call>,
    ) -> router_runtime::DestinationAnswer<'call> {
        Box::pin(serve_hosted_destination(engine, ctx, invocation))
    }
}

/// What the resource `invocation.routed_resource_arn` names answers that invocation.
///
/// `Err(Unreachable)` for every destination this account's state cannot speak for — another
/// Region, another account, an identifier naming no endpoint or inference component here — which
/// is what the router reports from its own registry instead.
async fn serve_hosted_destination(
    engine: &::engine::InMemoryEngine,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    invocation: router_runtime::DestinationInvocation<'_>,
) -> Result<router_runtime::DestinationServed, router_runtime::DestinationRefusal> {
    let region = request_region(ctx);
    let now = SystemTime::now();
    let Some(control_plane) = crate::state::service_state(engine) else {
        return Err(router_runtime::DestinationRefusal::Unreachable);
    };
    // The lookup is taken out OWNED and the guard released before the inference runs: loading an
    // artifact and applying a model are awaited calls, and no store guard is held across one.
    let reached = {
        let mut store = control_plane.lock();
        reach_destination(&mut store, now, &region, invocation.routed_resource_arn)
    };
    // The transitions the clock already owed the resources behind the destination were due
    // whether or not anybody invoked the router, so they are recorded whichever way this ends.
    for resource_arn in reached.settled() {
        record_state_change(invocation.operation, resource_arn, ctx);
    }
    let serving = match reached {
        Reached::Unreachable => return Err(router_runtime::DestinationRefusal::Unreachable),
        Reached::NotServing { detail, .. } => {
            return Err(router_runtime::DestinationRefusal::NotReady(detail))
        }
        Reached::Serving {
            endpoint_name,
            variant,
            ..
        } => (endpoint_name, variant),
    };
    let (endpoint_name, variant) = serving;

    // The endpoint hosts no variant with a model behind it, so there is nothing deployed for the
    // destination to serve from.
    let Some(variant) = variant else {
        return Err(model_refusal(
            &ServingRefusal::NoModelArtifact {
                model_name: endpoint_name.clone(),
            },
            &endpoint_name,
            &region,
        ));
    };
    // The inference itself, through the serving path every surface that applies a deployed model
    // takes. A load or a run that could not be PERFORMED at all is a fault of this process rather
    // than an answer about the artifact, so it is reported as one.
    let loaded = load_served_artifact(ctx, &region, &variant)
        .await
        .ok_or_else(fault)?;
    let artifact = match loaded {
        Ok(artifact) => artifact,
        Err(refusal) => return Err(model_refusal(&refusal, &endpoint_name, &region)),
    };
    let answered = serve_inference_off_worker(
        &artifact,
        invocation.body,
        invocation.content_type,
        invocation.accept,
    )
    .await
    .ok_or_else(fault)?;
    let answer = match answered {
        Ok(answer) => answer,
        Err(refusal) => return Err(model_refusal(&refusal, &endpoint_name, &region)),
    };

    // The deployment's `DataCaptureConfig` records what the endpoint was asked and what it
    // answered, whichever surface the request arrived through. A BY-PRODUCT of serving and best
    // effort: a destination that cannot be written leaves the invocation answered exactly as it
    // is.
    let capture = {
        let store = control_plane.lock();
        endpoint_capture_settings(&store, &endpoint_name, &variant.variant_name)
    };
    if let Some(settings) = capture {
        capture_invocation(
            ctx,
            &region,
            &settings,
            &CapturedInvocation {
                endpoint_name: &endpoint_name,
                variant_name: &variant.variant_name,
                inference_id: invocation.inference_id,
                input: CapturedPayload {
                    data: invocation.body,
                    content_type: invocation.content_type,
                },
                output: CapturedPayload {
                    data: &answer.body,
                    content_type: Some(answer.content_type.as_str()),
                },
                at: now,
            },
        )
        .await;
    }

    Ok(router_runtime::DestinationServed {
        response: router_runtime::DestinationResponse {
            body: answer.body,
            content_type: Some(answer.content_type),
            // A model container sets `CustomAttributes`; the model here is a set of fitted
            // parameters or the artifact's own inference code rather than a container that could
            // set one, so none is claimed.
            custom_attributes: None,
        },
        production_variant: Some(variant.variant_name.clone()),
    })
}

/// What one destination of a routing target resolves to in this control plane's own store.
enum Reached {
    /// Nothing here holds the resource the destination names.
    Unreachable,
    /// The resource is here and cannot take a request yet, with the clause saying why.
    NotServing {
        /// The resources whose clock-owed transition this reaching materialised.
        settled: Vec<String>,
        detail: String,
    },
    /// The resource is serving, and this is the endpoint an invocation reaches and the variant
    /// it is served from.
    Serving {
        endpoint_name: String,
        variant: Option<ServingVariant>,
        /// See [`Reached::NotServing::settled`].
        settled: Vec<String>,
    },
}

impl Reached {
    /// The resources whose clock-owed transition this reaching materialised, for the caller to
    /// record the state change against.
    fn settled(&self) -> &[String] {
        match self {
            Self::Unreachable => &[],
            Self::NotServing { settled, .. } | Self::Serving { settled, .. } => settled,
        }
    }

    /// The reaching of a destination naming an INFERENCE COMPONENT: it serves once its copies are
    /// placed, and until then nothing of it is loaded to hand the payload to.
    fn component(
        deployment: ComponentDeployment,
        endpoint_name: String,
        mut settled: Vec<String>,
    ) -> Self {
        if deployment.settled {
            settled.push(deployment.arn);
        }
        if deployment.status != STATUS_IN_SERVICE {
            return Self::NotServing {
                settled,
                detail: format!(
                    "its inference component on endpoint {endpoint_name} is in status {}",
                    deployment.status
                ),
            };
        }
        Self::Serving {
            endpoint_name,
            variant: Some(deployment.variant),
            settled,
        }
    }
}

/// Resolve `destination_arn` to the resource it names and to what serves an invocation sent to
/// it.
///
/// The only writes are the `Creating` -> `InService` transitions the clock already owed the
/// endpoint and the inference component behind the destination: each was due at its stored
/// instant whether or not anybody invoked the router, so what a later caller sees is unchanged.
/// The ARN is read the ONE way this service reads an ARN of its own ([`arn_resource`]), so a
/// destination of another partition, Region or account addresses no local record.
fn reach_destination(
    store: &mut ComAmazonawsSagemakerSagemakerState,
    now: SystemTime,
    region: &str,
    destination_arn: &str,
) -> Reached {
    let Some(resource) = arn_resource(destination_arn, region) else {
        return Reached::Unreachable;
    };
    // The two resource kinds a `DestinationResourceArn` may name
    // (`…:(endpoint|inference-component)/<name>`); anything else names no destination this
    // service serves.
    let (endpoint_name, component) = match resource.split_once('/') {
        Some(("endpoint", name)) => (name.to_string(), None),
        Some(("inference-component", name)) => {
            let Some(hosted) = store
                .inference_components
                .get(name)
                .filter(|component| component.arn == destination_arn)
            else {
                return Reached::Unreachable;
            };
            (hosted.endpoint_name.clone(), Some(name.to_string()))
        }
        _ => return Reached::Unreachable,
    };
    let Some(endpoint) = store.endpoints.get_mut(&endpoint_name) else {
        return Reached::Unreachable;
    };
    let settled: Vec<String> = endpoint
        .settle_status(now)
        .then(|| endpoint.arn.clone())
        .into_iter()
        .collect();
    let status = endpoint.status.clone();
    // An endpoint part-way through a deployment keeps serving on the fleet that is already up, so
    // both statuses are serving ones — the same reading
    // `ComAmazonawsSagemakerSagemakerState::destination_check` reports a destination's
    // `RoutingStatus` by.
    if status != STATUS_IN_SERVICE && status != STATUS_UPDATING {
        return Reached::NotServing {
            settled,
            detail: format!("its endpoint {endpoint_name} is in status {status}"),
        };
    }
    let Some(component) = component else {
        // The request names no hosting object within the endpoint — the route binds no member for
        // one — so it routes to the first variant the endpoint's configuration listed, the same
        // variant an `InvokeEndpoint` naming no `TargetVariant` routes to.
        let variant = endpoint_serving_variants(store, &endpoint_name)
            .into_iter()
            .next();
        return Reached::Serving {
            endpoint_name,
            variant,
            settled,
        };
    };
    // An inference component is what DEPLOYS a model to such an endpoint, so a destination naming
    // one is served from the model THAT component deploys and the invocation is attributed to the
    // production variant the component is hosted on.
    match endpoint_component_deployment(store, &endpoint_name, &component, now) {
        ComponentDeploymentLookup::NotHosted | ComponentDeploymentLookup::NoHostingVariant => {
            Reached::Unreachable
        }
        ComponentDeploymentLookup::Found(deployment) => {
            Reached::component(deployment, endpoint_name, settled)
        }
    }
}

/// What the destination's model REPORTED for an invocation it did not answer, as the data plane's
/// modelled failure for such an invocation carries it: the service's own sentence, and the
/// container's status and sentence unwrapped where a container answered at all.
fn model_refusal(
    refusal: &ServingRefusal,
    endpoint_name: &str,
    region: &str,
) -> router_runtime::DestinationRefusal {
    let reported = model_failure(
        refusal,
        endpoint_name,
        region,
        ::emulator_server::EMULATOR_ACCOUNT_ID,
    );
    router_runtime::DestinationRefusal::ModelFailed {
        message: reported.message,
        original_status_code: reported.original_status_code,
        original_message: reported.original_message,
    }
}

/// The work could not be PERFORMED at all — a fault of this process rather than an answer about
/// the destination.
fn fault() -> router_runtime::DestinationRefusal {
    router_runtime::DestinationRefusal::Fault(INTERNAL_FAILURE_REASON.to_string())
}
