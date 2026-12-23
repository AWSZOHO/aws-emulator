// SPDX-License-Identifier: CC0-1.0

//! A private integration whose `IntegrationUri` names an AWS CLOUD MAP SERVICE: WHICH of that
//! service's registered instances the delivery is made to, and what answers it.
//!
//! # The rule this module implements
//!
//! `CreateIntegration$IntegrationUri` states it: "for an HTTP API private integration, specify
//! the ARN of an Application Load Balancer listener, Network Load Balancer listener, or AWS
//! Cloud Map service. If you specify the ARN of an AWS Cloud Map service, API Gateway uses
//! DiscoverInstances to identify resources". So such a URI names no address at all: it names a
//! REGISTRY, and where the call goes is whatever that registry reports right now.
//!
//! The question is therefore ASKED where it is owned — of Cloud Map, over the in-process
//! callback ([`smithy_server_runtime::OperationContext::callback`]), with the client below — and
//! never answered out of a copy kept here: an instance registered a moment ago receives the next
//! request and one deregistered receives none.
//!
//! Three readings make up one delivery:
//!
//! 1. the SERVICE the ARN names, and the NAMESPACE it belongs to (`GetService`,
//!    `GetNamespace`), because the discovery API addresses a service by the pair of NAMES rather
//!    than by id (`DiscoverInstancesRequest$NamespaceName`, `$ServiceName`);
//! 2. the INSTANCES registered under that pair, asked for with the health filter "HEALTHY:
//!    Returns healthy instances" (`DiscoverInstancesRequest$HealthStatus`) — so an instance that
//!    service's own health checking reports unhealthy receives nothing, which is the whole point
//!    of registering behind a health-checked service;
//! 3. the ADDRESS one of them is reached at, which the registration itself states
//!    ([`ATTRIBUTE_IPV4`], [`ATTRIBUTE_PORT`]).
//!
//! WHICH of the reported instances is taken needs no choice of this gateway's own: Cloud Map
//! "returns a randomized list of instances allowing customers to distribute traffic evenly
//! across instances" (`DiscoverInstances`), so the FIRST instance of one answer is a different
//! instance per call and the requests of a route spread across every healthy registration. This
//! plane therefore keeps no rotation, no counter and no cached reply — a delivery reads the
//! registry and goes where that read points.
//!
//! # What answers at that address
//!
//! The address a registration states is an address of this ACCOUNT's own network, which is not
//! an endpoint this emulator publishes any service at: what listens there is the server the
//! workload holding that address RUNS. So it is read where that workload lives, with no socket
//! opened and no name resolved:
//!
//! * a workload another service's scheduler started records its own server under the address and
//!   port it listens at ([`::service_common::served_http_addresses`]) — a container an Amazon ECS
//!   task runs, whose own service registers that task in Cloud Map;
//! * an instance of this account runs what its own user data installed and started, which its
//!   guest serves out of its own storage
//!   (`service_com_amazonaws_ec2_amazonec2::state::guest_services`) — the same reading an Elastic
//!   Load Balancing target of that instance is answered by.
//!
//! The status, the media type and the bytes the caller reads are that server's own. An address
//! nothing of this emulator is listening at, and a registration naming no address or no port,
//! are all the same thing to the caller: the integration produced no response, which is the
//! class [`super::super::dispatch`] answers for a delivery that was not made — never a status
//! invented for a backend that never ran.
//!
//! Nothing here writes to any store: it only reads what a register and a launch persisted.

use std::collections::HashMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::OperationContext;

use super::ProxyRequest;

/// The AWS service a Cloud Map registration is discovered from, and the vendor field its ARNs
/// carry: both are `servicediscovery` (`smithy_query(query="service_info")` on that service's
/// model reports `endpointPrefix`, `arnNamespace` and the sigv4 name alike).
const CLOUD_MAP_VENDOR: &str = "servicediscovery";

/// The attributes a registration states the address it is REACHED at in
/// (`RegisterInstance$Attributes`): `AWS_INSTANCE_IPV4`, "the IPv4 address", and
/// `AWS_INSTANCE_PORT`, "the port on which the endpoint is listening", which the same
/// documentation requires "if the service includes an SRV record" and which an integration
/// delivering to the endpoint has to have either way — an address alone names no listener.
const ATTRIBUTE_IPV4: &str = "AWS_INSTANCE_IPV4";
/// See [`ATTRIBUTE_IPV4`].
const ATTRIBUTE_PORT: &str = "AWS_INSTANCE_PORT";

/// The ports a registration may state: the TCP port range, outside which a value names no
/// listening socket at all.
const PORTS: ::std::ops::RangeInclusive<i32> = 1..=65535;

/// The scheme a delivery to a registered instance is addressed over. What a registration
/// publishes is an address and a port and nothing about transport security, so the message is
/// addressed at the endpoint in the clear — the address is of this account's own network, which
/// is what a private integration reaches.
const INSTANCE_SCHEME: &str = "http";

/// WHERE one registered instance of a Cloud Map service is reached: the address it published and
/// the port it is listening on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ListeningAt {
    /// The instance's own address (`AWS_INSTANCE_IPV4`).
    pub(super) address: String,
    /// The port it is listening on (`AWS_INSTANCE_PORT`).
    pub(super) port: i32,
}

impl ListeningAt {
    /// The URL this delivery is addressed at: the instance's own endpoint carrying `path`, the
    /// path the client addressed within the stage — a private integration's URI "is not used for
    /// routing", it names the endpoint the delivery is made to, so what the backend is asked for
    /// is the path the client asked for.
    pub(super) fn addressed_at(&self, path: &str) -> String {
        format!(
            "{INSTANCE_SCHEME}://{}{path}",
            ::service_common::data_plane_addressing::host_port_authority(
                &self.address,
                u16::try_from(self.port).unwrap_or_default(),
            )
        )
    }
}

/// The instance one delivery of this integration goes to — the first instance Cloud Map reports
/// for the service `service_arn` names, which is a different healthy registration per call (see
/// the module docs) — or `None` when the delivery cannot be addressed at all, with the reason
/// said at `warn` and never told to the caller.
///
/// `service_arn` is the integration's own URI as this request resolved it
/// (`super::super::dispatch`), so a Cloud Map service ARN written with a stage variable names the
/// service that variable's value names.
pub(super) async fn discovered(
    ctx: &OperationContext<'_>,
    request: &ProxyRequest,
    service_arn: &str,
) -> Option<ListeningAt> {
    let service_id = crate::state::private_integration_uri::cloud_map_service_id(service_arn)?;
    let region = ::service_common::arn::region_of(service_arn, CLOUD_MAP_VENDOR)
        .unwrap_or(request.region.as_str());
    let Some(client) = cloud_map(ctx, region) else {
        ::tracing::warn!(
            api_id = %request.api_id,
            "neither this integration's Cloud Map service nor the request names a Region label, \
             so cloud map cannot be asked which instances are registered"
        );
        return None;
    };
    let (service_name, namespace_id) = named_service(&client, service_id).await?;
    let namespace_name = discovery_name(&client, &namespace_id).await?;
    let answered = match client
        .discover_instances()
        .namespace_name(&namespace_name)
        .service_name(&service_name)
        // "HEALTHY: Returns healthy instances", which is the whole set a route behind a
        // health-checked service may be served by.
        .health_status(::aws_sdk_servicediscovery::types::HealthStatusFilter::Healthy)
        .send()
        .await
    {
        Ok(answered) => answered,
        Err(error) => {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the instances of the Cloud Map service this route's private integration names \
                 could not be discovered"
            );
            return None;
        }
    };
    let reached = answered
        .instances()
        .iter()
        .find_map(|instance| listening_at(instance.attributes()));
    if reached.is_none() {
        ::tracing::warn!(
            api_id = %request.api_id,
            route_key = %request.route_key,
            "the Cloud Map service this route's private integration names reports no healthy \
             instance stating the address and port it is reached at, so there is nowhere to \
             deliver the call"
        );
    }
    reached
}

/// The NAME of the Cloud Map service `service_id` and the id of the namespace it belongs to, as
/// Cloud Map reports them (`Service$Name`, `Service$NamespaceId`) — the pair the discovery API
/// addresses a service by.
///
/// `None` for a service that registry does not hold and for one it reports no name or no
/// namespace for: neither names a service instances can be discovered in.
async fn named_service(
    client: &::aws_sdk_servicediscovery::Client,
    service_id: &str,
) -> Option<(String, String)> {
    let answered = match client.get_service().id(service_id).send().await {
        Ok(answered) => answered,
        Err(error) => {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the Cloud Map service this route's private integration names could not be \
                 resolved"
            );
            return None;
        }
    };
    let service = answered.service()?;
    let name = service.name().filter(|name| !name.is_empty())?.to_string();
    let namespace = service
        .namespace_id()
        .filter(|id| !id.is_empty())?
        .to_string();
    Some((name, namespace))
}

/// The name the namespace `namespace_id` is DISCOVERED by: its own `HttpName` — "the name of an
/// HTTP namespace", which is what `DiscoverInstances` matches a namespace by — and its
/// `Namespace$Name` where it publishes no separate one.
///
/// `None` for a namespace Cloud Map does not hold and one it reports no name for.
async fn discovery_name(
    client: &::aws_sdk_servicediscovery::Client,
    namespace_id: &str,
) -> Option<String> {
    let answered = match client.get_namespace().id(namespace_id).send().await {
        Ok(answered) => answered,
        Err(error) => {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the namespace of the Cloud Map service this route's private integration names \
                 could not be resolved"
            );
            return None;
        }
    };
    let namespace = answered.namespace()?;
    namespace
        .properties()
        .and_then(|properties| properties.http_properties())
        .and_then(|properties| properties.http_name())
        .or_else(|| namespace.name())
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
}

/// Where the instance carrying `attributes` is reached, or `None` for a registration that states
/// no address a request can be made at: one naming no [`ATTRIBUTE_IPV4`], one naming no
/// [`ATTRIBUTE_PORT`], and one whose port is no port at all ([`PORTS`]).
///
/// Both values are the REGISTRAR's, read exactly as it wrote them.
fn listening_at(attributes: Option<&HashMap<String, String>>) -> Option<ListeningAt> {
    let attributes = attributes?;
    let address = attributes
        .get(ATTRIBUTE_IPV4)
        .map(|address| address.trim())
        .filter(|address| !address.is_empty())?
        .to_string();
    let port = attributes
        .get(ATTRIBUTE_PORT)
        .and_then(|port| port.trim().parse::<i32>().ok())
        .filter(|port| PORTS.contains(port))?;
    Some(ListeningAt { address, port })
}

/// Deliver `forwarded` to the server listening at `listening` and answer what it answered, or
/// `None` when nothing of this emulator is listening there — which the caller answers as the
/// integration that produced no response.
///
/// The message is delivered as the gateway built it: its own verb and the request target it
/// carries ([`request_target`]), so a backend serving more than one path, or reading its own
/// query, is asked what the client really asked for. A READ of the workload behind the address:
/// serving a request moves no status of it, consumes no quota and bumps no counter.
pub(super) fn answered<Eng: Send + Sync + 'static>(
    engine: &Eng,
    listening: &ListeningAt,
    forwarded: &RtRequest,
) -> Option<RtResponse> {
    let method = forwarded.method().to_string();
    let target = request_target(forwarded.uri());
    let answer = published_workload(engine, listening, &method, &target)
        .or_else(|| instance_guest(engine, listening, &method, &target));
    let Some(answer) = answer else {
        ::tracing::warn!(
            port = listening.port,
            "nothing of this emulator is listening at the address the Cloud Map instance this \
             route's private integration reached is registered at, so the delivery could not be \
             made"
        );
        return None;
    };
    let status = StatusCode::try_from(answer.status).ok()?;
    let mut response = RtResponse::new(status, SdkBody::from(answer.body.clone()));
    if let Some(content_type) = answer.content_type {
        // The media type the SERVER stated, carried as it stated it: a value the wire cannot
        // hold is left off the response rather than failing the delivery that produced it.
        if let Err(refused) = response
            .headers_mut()
            .try_insert("content-type", content_type)
        {
            ::tracing::debug!(
                error = %refused,
                "the media type the private backend stated cannot be sent on the wire and is \
                 left off the response"
            );
        }
    }
    let _ = response
        .headers_mut()
        .try_insert("content-length", answer.body.len().to_string());
    Some(response)
}

/// What a workload ANOTHER service started a server for answers — the server recorded at the
/// address the registration names, on the port it published
/// ([`::service_common::served_http_addresses`]).
///
/// `None` when nothing is recorded there, which leaves the instance of this account holding the
/// address to answer instead.
fn published_workload<Eng: Send + Sync + 'static>(
    engine: &Eng,
    listening: &ListeningAt,
    method: &str,
    target: &str,
) -> Option<::service_common::served_http_addresses::AddressAnswer> {
    ::service_common::served_http_addresses::ServedAddresses::of(engine)?
        .serve(&listening.address, listening.port, method, target)
}

/// What the GUEST of the instance holding that address answers, read out of Amazon EC2's own
/// store under its own guard.
///
/// `None` for an address no instance of this account holds, for an instance whose guest is not
/// up, and for one listening on no such port.
///
/// The server is RESOLVED under that guard and ASKED without it, the way every other reader of
/// one is (`ec2::state::ComAmazonawsEc2Amazonec2State::instance_guest_server_at`): what such a
/// server answers may be one of the guest's own programs, which answers by running, and no other
/// caller of Amazon EC2 waits behind one machine's workload while it does.
fn instance_guest<Eng: Send + Sync + 'static>(
    engine: &Eng,
    listening: &ListeningAt,
    method: &str,
    target: &str,
) -> Option<::service_common::served_http_addresses::AddressAnswer> {
    let state = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine)?;
    let store = state.lock();
    let instance_id = store.instance_id_at_address(&listening.address)?;
    let reached = store.instance_guest_server_at(&instance_id, listening.port)?;
    drop(store);
    let answered = reached.answered(method, target);
    Some(::service_common::served_http_addresses::AddressAnswer {
        status: answered.status,
        content_type: answered.content_type,
        body: answered.body,
    })
}

/// The REQUEST TARGET of a message addressed at `url`: the path it names with the query it
/// carries, which is what a server behind the address is asked for.
///
/// The URL is the one this module composed ([`ListeningAt::addressed_at`]) with the integration's
/// own mapping written onto it, so it is read by the maintained parser this crate already reads
/// its URLs with; a value that parser cannot read is passed on as it stands, which is the only
/// target there is to ask for.
fn request_target(url: &str) -> String {
    let Ok(parsed) = ::url::Url::parse(url) else {
        return url.to_string();
    };
    match parsed.query() {
        Some(query) if !query.is_empty() => format!("{}?{query}", parsed.path()),
        _ => parsed.path().to_string(),
    }
}

/// An AWS SDK client for Cloud Map over the in-process callback into this same emulator, built
/// the way this crate's other peer-service clients are (`crate::state::network`), which is where
/// the convention and the reading of the Region are stated.
///
/// `region` is the Region the service's own ARN names, so the question is asked where the
/// registrations live. A Region read off a caller-supplied ARN ends up in an endpoint URL's
/// authority, so it is read as a Region LABEL (`::service_common::arn::region_label`, the one
/// place this tree states that grammar) instead of being interpolated as given: `None` for a
/// value that would name an authority the caller chose rather than the peer service this
/// emulator asks.
fn cloud_map(
    ctx: &OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_servicediscovery::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_servicediscovery::Config::builder()
        .behavior_version(::aws_sdk_servicediscovery::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_servicediscovery::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://{CLOUD_MAP_VENDOR}.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given. The same goes for caching the identity: the credentials the callback
        // hands over are used directly.
        .retry_config(::aws_sdk_servicediscovery::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_servicediscovery::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_servicediscovery::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_servicediscovery::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Some(::aws_sdk_servicediscovery::Client::from_conf(config))
}

#[cfg(test)]
mod tests {
    //! The pure half of this module: where a registration says it is reached, and the target a
    //! delivery asks the server behind it for. What a Cloud Map private integration really
    //! delivers, over the three services that own its records, is pinned in
    //! `core/router/tests/all/apigatewayv2_cloud_map_private_integration.rs`.

    use super::*;

    /// The attributes of one registration, as a row spells them.
    fn attributes(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: an instance is reached at the address and the port its own registration states, and
    /// a registration that states no address a request can be made at is reached nowhere.
    ///
    /// The rows span what the rule generalises over: a registration carrying both attributes
    /// beside custom ones, each published bound of the port range and one value past either end,
    /// a port that is no number, and each attribute left out.
    #[test]
    fn a_registration_is_reached_where_its_own_attributes_say() {
        /// One row: the attributes the registration carries and where it is reached.
        struct Row {
            case: &'static str,
            attributes: &'static [(&'static str, &'static str)],
            reached: Option<(&'static str, i32)>,
        }
        let rows: &[Row] = &[
            Row {
                case: "an address and a port",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.1.7"), ("AWS_INSTANCE_PORT", "8080")],
                reached: Some(("10.0.1.7", 8080)),
            },
            Row {
                case: "the same beside a custom attribute",
                attributes: &[
                    ("AWS_INSTANCE_IPV4", "10.0.2.9"),
                    ("AWS_INSTANCE_PORT", "8081"),
                    ("stage", "prod"),
                ],
                reached: Some(("10.0.2.9", 8081)),
            },
            Row {
                case: "the lowest port a socket has",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.0.1"), ("AWS_INSTANCE_PORT", "1")],
                reached: Some(("10.0.0.1", 1)),
            },
            Row {
                case: "the highest port a socket has",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.0.2"), ("AWS_INSTANCE_PORT", "65535")],
                reached: Some(("10.0.0.2", 65535)),
            },
            Row {
                case: "a port below the range",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.0.3"), ("AWS_INSTANCE_PORT", "0")],
                reached: None,
            },
            Row {
                case: "a port above the range",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.0.4"), ("AWS_INSTANCE_PORT", "65536")],
                reached: None,
            },
            Row {
                case: "a port that is no number",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.0.5"), ("AWS_INSTANCE_PORT", "eighty")],
                reached: None,
            },
            Row {
                case: "no port at all",
                attributes: &[("AWS_INSTANCE_IPV4", "10.0.0.6")],
                reached: None,
            },
            Row {
                case: "no address at all",
                attributes: &[("AWS_INSTANCE_PORT", "8080")],
                reached: None,
            },
            Row {
                case: "an empty address",
                attributes: &[("AWS_INSTANCE_IPV4", "  "), ("AWS_INSTANCE_PORT", "8080")],
                reached: None,
            },
            Row {
                case: "no attribute at all",
                attributes: &[],
                reached: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let expected = row.reached.map(|(address, port)| ListeningAt {
                address: address.to_string(),
                port,
            });
            let answered = listening_at(Some(&attributes(row.attributes)));
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
        let none = listening_at(None);
        assert_eq!(
            none, None,
            "case \"a registration with no attributes reported at all\": expected None, got \
             {none:?}"
        );
    }

    /// RULE: a delivery asks the server behind the address for the path the message names with
    /// the query it carries, and nothing of the endpoint it was addressed at.
    #[test]
    fn the_delivery_asks_for_the_target_the_message_carries() {
        let listening = ListeningAt {
            address: "10.0.1.7".to_string(),
            port: 8080,
        };
        let rows: &[(&str, &str, &str)] = &[
            ("a path", "/whoami", "/whoami"),
            ("the root", "/", "/"),
            ("a deeper path", "/orders/42", "/orders/42"),
        ];
        for (case, path, expected) in rows {
            let addressed = listening.addressed_at(path);
            assert_eq!(
                addressed,
                format!("http://10.0.1.7:8080{path}"),
                "case {case:?}: expected the instance's own endpoint, got {addressed:?}"
            );
            let answered = request_target(&addressed);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
        let with_query = request_target("http://10.0.1.7:8080/whoami?who=client&n=2");
        assert_eq!(
            with_query, "/whoami?who=client&n=2",
            "case \"a path with a query\": expected the query to travel with the path, got \
             {with_query:?}"
        );
    }
}
