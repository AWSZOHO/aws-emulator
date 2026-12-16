// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon MSK CLUSTER an event source mapping would consume is a cluster the
//! service that owns clusters answers for — asked of that service itself.
//!
//! A mapping onto an Amazon MSK cluster is consumed by connecting to the cluster's BOOTSTRAP
//! BROKERS, which Lambda reads off the cluster before it can reach a broker at all, so a
//! mapping onto a cluster that does not exist is a trigger nothing could ever connect to: the
//! condition is the ABSENCE of the resource the request named, which is what the modelled
//! `ResourceNotFoundException` states, rather than a bad parameter or a conflict with another
//! mapping. It is settled AFTER what the invoked function's execution role may read on that
//! source ([`super::event_source_authorization`]), because the grant is judged over the
//! documents in force and needs no lookup of the resource at all — so a caller short of the
//! grant is told about the grant rather than about the cluster.
//!
//! The question is put to that service over the in-process callback into this same emulator,
//! exactly as the queue behind a mapping is ([`super::event_source_queue_probe`]) and as the
//! mapping's own poller reaches the services it reads ([`super::event_source_poller`]): the
//! cluster is DESCRIBED, which is the read Lambda's own documentation names as the grant such
//! a mapping takes, and a describe takes nothing out of the cluster. Two answers therefore
//! show nothing and refuse nothing: an emulator that serves no cluster service at all, where
//! the call never reaches a handler, and any other failure of the call (a read this caller may
//! not make, a throttle), which is not the cluster's absence.
//!
//! A READ: it decides, and changes nothing in either service's store.

/// Why the Amazon MSK cluster `event_source_arn` names cannot be consumed because it is not
/// there — `None` for a value that names no cluster, for a cluster the service that owns
/// clusters holds, and for every answer that shows nothing about the cluster.
///
/// `event_source_arn` is the source the mapping would poll, `None` for the self-managed
/// cluster, which is no Amazon MSK cluster. The other form the member admits for this vendor —
/// a VPC CONNECTION of a cluster — names no cluster of that service either, so nothing is
/// asked about it here.
pub async fn absent_cluster_event_source_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    event_source_arn: Option<&str>,
) -> Option<String> {
    let addressed = event_source_arn?;
    let arn = ::service_common::arn::parse(addressed)?;
    if arn.vendor != super::EVENT_SOURCE_VENDOR_KAFKA
        || arn.resource_type() != super::EVENT_SOURCE_RESOURCE_CLUSTER
    {
        return None;
    }
    let refused = cluster_client(ctx, arn.region)
        .describe_cluster_v2()
        .cluster_arn(addressed)
        .send()
        .await
        .err()?;
    // A failure that is no answer from the cluster service — no service of this emulator
    // served the call at all — shows nothing about the cluster, so it refuses nothing.
    refused
        .as_service_error()?
        .is_not_found_exception()
        .then(|| absent_cluster_message(addressed))
}

/// How Lambda states that the Amazon MSK cluster the request named does not exist.
///
/// The cluster's own ARN is the one variable part, echoed from the request — a caller wiring
/// several mappings learns WHICH cluster is missing — and the rest is fixed text. The sentence
/// a BROKER that does not exist gets names the request MEMBER instead
/// ([`super::ABSENT_BROKER_MESSAGE`]); the two sources word this one error class differently,
/// as each was observed.
#[must_use]
pub fn absent_cluster_message(event_source_arn: &str) -> String {
    format!("The cluster resource: {event_source_arn} you requested does not exist.")
}

/// The Amazon MSK client this question is put through: the in-process callback into this same
/// emulator, against that service's endpoint in `region` — the Region the cluster's own ARN
/// names, since a cluster belongs to one Region's namespace.
///
/// Built the way every client this service reaches another service of this emulator through is
/// built ([`super::event_source_queue_probe`]): the endpoint url names the called service's
/// public host so the request is signed and routed as that service's, while the transport is
/// the emulator's own connector, so no socket is opened and no name is resolved. Everything a
/// network client needs and this one cannot have — retries, timeouts, identity caching and
/// stalled-stream protection, each of which needs a sleep implementation the callback
/// transport is not given — is switched off.
fn cluster_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_kafka::Client {
    let config = ::aws_sdk_kafka::Config::builder()
        .behavior_version(::aws_sdk_kafka::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_kafka::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://kafka.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_kafka::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_kafka::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_kafka::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_kafka::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_kafka::Client::from_conf(config)
}
