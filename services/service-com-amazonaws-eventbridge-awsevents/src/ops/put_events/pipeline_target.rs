// SPDX-License-Identifier: CC0-1.0

//! Starting the pipeline a rule's target names, AS THE RULE that matched the event.
//!
//! `Target$Arn` naming a CodePipeline pipeline is delivered to with
//! `codepipeline:StartPipelineExecution` — the action a target's role has to grant for it —
//! and what CodePipeline then records about the execution says WHO asked for it:
//! `ExecutionTrigger$triggerType` is `CloudWatchEvent` for an execution a rule started, with
//! `triggerDetail` naming that rule. So the call has to arrive carrying the rule it is made
//! for, or the execution it starts is indistinguishable from a client's own
//! `StartPipelineExecution`.
//!
//! That is what [`crate::state::service_principal_call`] carries: the call is signed with a
//! credential minted for it alone, recorded in the shared directory as this service's own
//! principal acting on behalf of the RULE's ARN, and CodePipeline reads the record back for
//! the access key id the request's signature was verified against. The credential and its
//! record live only while the call is in flight.
//!
//! A delivery with no credential store to mint in — one this service's own clock made, which
//! serves no request — makes the call with the credential the framework hands this emulator's
//! handlers, exactly as a session of the target's role that could not be opened does
//! ([`super::target_role_session`]): the execution is still started, because withholding one
//! AWS makes would be the larger error.
//!
//! Split out of the parent for length: it is the whole of one target kind's call.

use super::*;

/// Start the pipeline `arn` names for `handover`, and answer what came of the call.
pub(super) async fn start_pipeline_execution(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut Clients,
    stores: &Stores<'_>,
    region: &str,
    handover: &Handover<'_>,
    arn: &str,
) -> crate::state::InvocationOutcome {
    // The pipeline is named by the resource segment of its ARN, which is what
    // `StartPipelineExecution$name` takes.
    let name = ::service_common::arn::parse(arn).map(|parsed| parsed.resource);
    let Some(name) = name.filter(|name| !name.is_empty()) else {
        return crate::state::InvocationOutcome::NotAttempted(
            "the target ARN names no pipeline".to_string(),
        );
    };
    // The call is made as this service's own principal ON BEHALF OF the rule that matched
    // the event, which is what makes CodePipeline record the execution as rule-started.
    let acting = stores.engine.zip(stores.credentials).and_then(
        |(engine, credentials)| {
            crate::state::service_principal_call::ServicePrincipalCall::begin(
                engine,
                credentials,
                handover.rule_arn,
            )
        },
    );
    let client = match acting.as_ref() {
        Some(acting) => signed_as(callback, region, acting),
        None => clients.codepipeline(callback, region).clone(),
    };
    outcome(
        client
            .start_pipeline_execution()
            .name(name)
            // `clientRequestToken` is "the system-generated unique ID used to
            // identify a unique execution request" and is an idempotency
            // token, so the delivery carries the one identifier of this
            // handover that is unique already — the event's id. One event
            // delivered twice is then one execution rather than two, which is
            // what makes the delivery idempotent (the state-machine target's
            // rule, in the member that service takes it in).
            .client_request_token(handover.event_id)
            .send()
            .await,
        CODEPIPELINE_SERVICE_NAME,
    )
}

/// The CodePipeline client ONE delivery makes its call with, signed as `acting`.
///
/// Built per call rather than kept with the request's other clients ([`Clients`]): the
/// credential is minted for the one call and given up again with it, so there is nothing to
/// reuse. Everything a network client needs and this one cannot have is disabled, for the
/// reason the shared builder gives: the transport is the emulator's own in-process callback.
fn signed_as<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    acting: &crate::state::service_principal_call::ServicePrincipalCall<'_, Eng>,
) -> ::aws_sdk_codepipeline::Client {
    let (access_key_id, secret) = acting.signing_pair();
    let config = ::aws_sdk_codepipeline::Config::builder()
        .behavior_version(::aws_sdk_codepipeline::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(::aws_sdk_codepipeline::config::Credentials::new(
            access_key_id.to_string(),
            secret.to_string(),
            None,
            None,
            crate::state::service_principal_call::CALL_PROVIDER_NAME,
        ))
        .region(::aws_sdk_codepipeline::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://codepipeline.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_codepipeline::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_codepipeline::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_codepipeline::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_codepipeline::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_codepipeline::Client::from_conf(config)
}
