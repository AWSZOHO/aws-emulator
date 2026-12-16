// SPDX-License-Identifier: CC0-1.0

//! The ROUTE ANALYSES a global network holds: the Route Analyzer job one
//! `StartRouteAnalysis` records, the routing path it found at the instant it ran, and the
//! completion that path reached.
//!
//! A routing path runs between two attachments on transit gateways REGISTERED with the global
//! network, over the route tables of those gateways, so every fact the analysis needs about
//! them is read from the service that owns them, through the one inventory
//! `GetNetworkResources` reports ([`RegisteredGatewayInventory`]): the analysis and that
//! listing cannot disagree about what a global network reaches. Nothing here writes to that
//! service's store, and the paths an analysis found are computed ONCE, by the call that starts
//! it.

use super::*;

/// The status a route analysis of this service reports while it is still being analysed, and
/// the one it reports once it has finished.
///
/// The analysis starts `RUNNING` and reaches the finished status when the transition the clock
/// owes falls due ([`RouteAnalysisRecord::status_at`]). The third status is `FAILED` — the
/// analysis itself failing, rather than finding no route: a path that does not reach the
/// destination FINISHES, carrying [`ROUTE_ANALYSIS_NOT_CONNECTED`], so nothing here reports
/// `FAILED`.
///
/// The published `RouteAnalysisStatus` enumerates `RUNNING`, `COMPLETED` and `FAILED`
/// (`smithy_query shape=RouteAnalysisStatus`, mirrored in
/// `ops::types::ROUTE_ANALYSIS_STATUS_VALUES`), but the status the service answers for an
/// analysis that ran to completion is `SUCCEEDED` — the value a client of Route Analyzer
/// branches on beside `FAILED` — so that is the status a finished analysis reports here.
pub const ROUTE_ANALYSIS_RUNNING: &str = "RUNNING";
/// See [`ROUTE_ANALYSIS_RUNNING`].
pub const ROUTE_ANALYSIS_SUCCEEDED: &str = "SUCCEEDED";

/// The members of `RouteAnalysisCompletionResultCode` (`smithy_query
/// shape=RouteAnalysisCompletionResultCode`: CONNECTED, NOT_CONNECTED — mirrored in
/// `ops::types::ROUTE_ANALYSIS_COMPLETION_RESULT_CODE_VALUES`): whether the analysed path
/// reached its destination. A `NOT_CONNECTED` path also carries the reason code for where
/// it stopped ("The reason code. Available only if a connection is not found.",
/// `smithy_query query="doc" shape="RouteAnalysisCompletion" member="ReasonCode"`).
pub const ROUTE_ANALYSIS_CONNECTED: &str = "CONNECTED";
/// See [`ROUTE_ANALYSIS_CONNECTED`].
pub const ROUTE_ANALYSIS_NOT_CONNECTED: &str = "NOT_CONNECTED";

/// The members of `RouteAnalysisCompletionReasonCode` a path of this service completes
/// with, each documented on the member itself (`smithy_query query="doc"
/// shape="RouteAnalysisCompletion" member="ReasonCode"`, mirrored in
/// `ops::types::ROUTE_ANALYSIS_COMPLETION_REASON_CODE_VALUES`):
///
/// * this one — the request named no attachment ARN for the endpoint the path runs
///   TOWARDS, so there is no destination to analyse a path to;
/// * [`REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_FOUND`] — "Cannot find an attachment": the
///   ARN an endpoint named is not an attachment the global network holds;
/// * [`REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_IN_TRANSIT_GATEWAY`] — "Found an attachment,
///   but not to the correct transit gateway": the ARN names an attachment of the global
///   network that is not one on a transit gateway;
/// * [`REASON_ROUTE_NOT_FOUND`] — "Cannot find a route table with the destination CIDR
///   block": both endpoints are attachments on transit gateways of the global network, and
///   no route table of them carries the destination.
pub const REASON_NO_DESTINATION_ARN_PROVIDED: &str = "NO_DESTINATION_ARN_PROVIDED";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`].
pub const REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_FOUND: &str =
    "TRANSIT_GATEWAY_ATTACHMENT_NOT_FOUND";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`].
pub const REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_IN_TRANSIT_GATEWAY: &str =
    "TRANSIT_GATEWAY_ATTACHMENT_NOT_IN_TRANSIT_GATEWAY";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`].
pub const REASON_ROUTE_NOT_FOUND: &str = "ROUTE_NOT_FOUND";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`]: "The state of the route table association is
/// not associated" — the attachment the path starts from belongs to no route table that is in
/// force, so nothing decides where its traffic goes.
pub const REASON_TRANSIT_GATEWAY_ATTACHMENT_STABLE_ROUTE_TABLE_NOT_FOUND: &str =
    "TRANSIT_GATEWAY_ATTACHMENT_STABLE_ROUTE_TABLE_NOT_FOUND";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`]: "Found a black hole route with the destination
/// CIDR block" — the route that matches the destination drops the traffic.
pub const REASON_BLACKHOLE_ROUTE_FOR_DESTINATION_FOUND: &str =
    "BLACKHOLE_ROUTE_FOR_DESTINATION_FOUND";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`]: "Found an inactive route with the destination
/// CIDR block" — the route that matches the destination is not carrying traffic yet.
pub const REASON_INACTIVE_ROUTE_FOR_DESTINATION_FOUND: &str =
    "INACTIVE_ROUTE_FOR_DESTINATION_FOUND";
/// See [`REASON_NO_DESTINATION_ARN_PROVIDED`]: "Found an attachment, but not with the correct
/// destination ARN" — the route that matches the destination is carried over some OTHER
/// attachment than the one the request named.
pub const REASON_TRANSIT_GATEWAY_ATTACHMENT_ATTACH_ARN_NO_MATCH: &str =
    "TRANSIT_GATEWAY_ATTACHMENT_ATTACH_ARN_NO_MATCH";

/// The state a route of a transit gateway route table is CARRYING traffic in, as the service
/// that owns the table spells it (`TransitGatewayRouteState`: `active`, `blackhole`,
/// `deleted`) — the one state a path can be forwarded over.
pub const GATEWAY_ROUTE_STATE_ACTIVE: &str = "active";
/// See [`GATEWAY_ROUTE_STATE_ACTIVE`]: a route that DROPS the traffic matching it, which is
/// what [`REASON_BLACKHOLE_ROUTE_FOR_DESTINATION_FOUND`] reports.
pub const GATEWAY_ROUTE_STATE_BLACKHOLE: &str = "blackhole";

/// The request members a route analysis's two endpoints come from, which is how a reason
/// context names the endpoint whose attachment ARN a path could not get past
/// ([`RouteEndpoint::reason_context`]).
pub const ENDPOINT_SOURCE: &str = "Source";
/// See [`ENDPOINT_SOURCE`].
pub const ENDPOINT_DESTINATION: &str = "Destination";

/// The reason-context key naming the `TransitGatewayAttachmentArn` of the endpoint
/// [`ENDPOINT_SOURCE`] / [`ENDPOINT_DESTINATION`] names.
///
/// `ReasonContext` is "Additional information about the path. Available only if a
/// connection is not found." (`smithy_query query="doc" shape="RouteAnalysisCompletion"
/// member="ReasonContext"`) — an unconstrained map — so the key names the request member
/// whose value the analysis could not resolve, and the value is that ARN.
pub fn reason_context_key(endpoint_member: &str) -> String {
    format!("{endpoint_member}.TransitGatewayAttachmentArn")
}

/// What the global network's network-resource inventory holds for the
/// `TransitGatewayAttachmentArn` one endpoint of a route analysis names.
///
/// A routing path runs between two attachments on transit gateways registered with the
/// global network, so this is what decides whether the path can start at an endpoint at
/// all, and the reason code it completes with when it cannot.
#[derive(Debug, Clone)]
pub(super) enum RouteEndpointResolution {
    /// The endpoint named no attachment ARN at all.
    Unspecified,
    /// The ARN names no network resource of this global network.
    Unknown,
    /// The ARN names an attachment on a transit gateway registered with this global
    /// network ([`TRANSIT_GATEWAY_ATTACHMENT_TYPE`]), carrying the ARN of the gateway it
    /// was registered through where the inventory records one.
    TransitGatewayAttachment { transit_gateway_arn: Option<String> },
    /// The ARN names a network resource of this global network of some OTHER type,
    /// carrying that `NetworkResource$ResourceType`.
    OtherResource { resource_type: String },
}

/// One endpoint of a route analysis: the request member it came from, what it named, and
/// what the global network knows about the attachment ARN it named.
#[derive(Debug, Clone)]
pub(super) struct RouteEndpoint {
    /// [`ENDPOINT_SOURCE`] or [`ENDPOINT_DESTINATION`].
    pub(super) member: &'static str,
    /// The `TransitGatewayAttachmentArn` the endpoint named, if any.
    pub(super) attachment_arn: Option<String>,
    /// The `IpAddress` the endpoint named, if any. The analysis carries it through to the
    /// endpoint options it reports, and a path run TOWARDS this endpoint is forwarded over
    /// the route of the source's route table that holds this address (see
    /// [`RegisteredGatewayInventory::route_towards`]).
    pub(super) ip_address: Option<String>,
    /// See [`RouteEndpointResolution`].
    pub(super) resolution: RouteEndpointResolution,
    /// The network resource of the global network's inventory the ARN resolved to, or `None`
    /// for an endpoint whose ARN names none of them: the resource is what the path REPORTS
    /// this endpoint as ([`Self::summary`]) and what names the attachment the routing is
    /// traced over ([`Self::attachment_id`]), so it is held as the inventory answered it
    /// rather than copied member by member.
    pub(super) held: Option<NetworkResource>,
}

impl RouteEndpoint {
    /// The modelled endpoint options this endpoint reports: the ARN and the IP address the
    /// request named, plus the transit gateway the attachment belongs to — which is
    /// RESOLVED from the inventory, not supplied by the caller, and is therefore absent
    /// for an endpoint the global network holds no such attachment for.
    pub(super) fn options(&self) -> RouteAnalysisEndpointOptions {
        RouteAnalysisEndpointOptions {
            transit_gateway_attachment_arn: self.attachment_arn.clone(),
            transit_gateway_arn: match &self.resolution {
                RouteEndpointResolution::TransitGatewayAttachment {
                    transit_gateway_arn,
                } => transit_gateway_arn.clone(),
                _ => None,
            },
            ip_address: self.ip_address.clone(),
        }
    }

    /// The reason code a path stops with at this endpoint, or `None` for one a path can run
    /// through — an attachment on a transit gateway of this global network.
    pub(super) fn reason_code(&self) -> Option<&'static str> {
        match &self.resolution {
            RouteEndpointResolution::TransitGatewayAttachment { .. } => None,
            // An attachment of the global network that is not one on a transit gateway: a
            // Cloud WAN attachment ([`ATTACHMENT_KIND`]) is an attachment, so the reason is
            // the "found an attachment, but not to the correct transit gateway" one rather
            // than "cannot find an attachment".
            RouteEndpointResolution::OtherResource { resource_type }
                if resource_type == ATTACHMENT_KIND =>
            {
                Some(REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_IN_TRANSIT_GATEWAY)
            }
            _ => Some(REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_FOUND),
        }
    }

    /// The reason context a path carries when it stopped at this endpoint: the request
    /// member and the ARN the analysis could not resolve, or `None` for an endpoint that
    /// named no ARN at all — there is nothing further to report about it.
    pub(super) fn reason_context(&self) -> Option<std::collections::HashMap<String, String>> {
        let arn = self.attachment_arn.clone()?;
        Some(std::collections::HashMap::from([(
            reason_context_key(self.member),
            arn,
        )]))
    }

    /// The id of the attachment this endpoint names, or `None` for one that is no attachment
    /// on a transit gateway of this global network: the routing a path is traced over is the
    /// routing of THAT attachment, named as the service that owns it names it.
    pub(super) fn attachment_id(&self) -> Option<&str> {
        match &self.resolution {
            RouteEndpointResolution::TransitGatewayAttachment { .. } => self
                .held
                .as_ref()
                .and_then(|resource| resource.resource_id.as_deref()),
            _ => None,
        }
    }

    /// The resource a path component reports this endpoint as: the inventory's own record of
    /// it, narrowed to the members a `NetworkResourceSummary` carries
    /// ([`network_resource_summary`]).
    pub(super) fn summary(&self) -> Option<NetworkResourceSummary> {
        self.held.as_ref().map(network_resource_summary)
    }
}

/// The modelled `NetworkResourceSummary` for one resource of a global network's
/// network-resource inventory.
///
/// A summary is the resource itself minus the members a LISTING of the inventory adds — the
/// account, the Region, the core network, the id, the instant the definition was read, the
/// tags and the metadata — plus the one a PATH adds: whether the resource is a middlebox
/// appliance. The members it does carry are the ones the resource carries, so a component of a
/// path and a listed network resource cannot disagree about the resource they both report.
///
/// `NameTag` is "the value for the Name tag" (`smithy_query shape=NetworkResourceSummary`),
/// which is the tag the resource holds under that key and nothing else. `IsMiddlebox` is
/// "indicates whether this is a middlebox appliance": a middlebox is an appliance traffic is
/// steered THROUGH, which nothing reached through a transit gateway registration is, so it is
/// the modelled default.
pub fn network_resource_summary(resource: &NetworkResource) -> NetworkResourceSummary {
    NetworkResourceSummary {
        registered_gateway_arn: resource.registered_gateway_arn.clone(),
        resource_arn: resource.resource_arn.clone(),
        resource_type: resource.resource_type.clone(),
        definition: resource.definition.clone(),
        name_tag: resource
            .tags
            .iter()
            .flatten()
            .find(|tag| tag.key.as_deref() == Some(NAME_TAG_KEY))
            .and_then(|tag| tag.value.clone()),
        is_middlebox: false,
    }
}

/// What one `StartRouteAnalysis` asks for: the two endpoints the path runs between and the
/// two flags that decide what is analysed, as the request carries them.
///
/// One value rather than a list of parameters, so the store starts an analysis from the
/// request as a whole and no caller can pass the endpoints the wrong way round.
#[derive(Debug, Clone, Copy)]
pub struct RouteAnalysisRequest<'a> {
    /// "The source from which traffic originates" (`smithy_query
    /// shape="StartRouteAnalysisRequest" member="Source"`).
    pub source: &'a RouteAnalysisEndpointOptionsSpecification,
    /// "The destination" (`smithy_query shape="StartRouteAnalysisRequest"
    /// member="Destination"`).
    pub destination: &'a RouteAnalysisEndpointOptionsSpecification,
    /// "Indicates whether to analyze the return path. The default is false."
    pub include_return_path: bool,
    /// "Indicates whether to include the location of middlebox appliances in the route
    /// analysis. The default is false."
    pub use_middleboxes: bool,
}

/// A stored route analysis: the Route Analyzer job one `StartRouteAnalysis` records on its
/// global network, which `GetRouteAnalysis` reads back.
///
/// The paths are computed ONCE, by the call that starts the analysis, out of what the
/// global network held at that instant — an analysis is a snapshot of the routing it
/// found, so a resource created afterwards cannot change the answer a completed analysis
/// reports. What the CLOCK owes is the `RUNNING` -> `COMPLETED` transition
/// ([`Self::completed_at`]), so `Status` is a function of the clock rather than a stored
/// field and reading an analysis never writes.
#[derive(Debug, Clone)]
pub struct RouteAnalysisRecord {
    /// The minted `route-analysis-<hex>` id, this record's identity.
    pub id: String,
    /// The global network the analysis was started on: the only one it can be read back
    /// through.
    pub global_network_id: String,
    /// "The time that the analysis started" (`smithy_query query="doc"
    /// shape="RouteAnalysis" member="StartTimestamp"`).
    pub started_at: SystemTime,
    /// The instant the `RUNNING` -> `COMPLETED` transition the clock owes falls due:
    /// [`SETTLE_DELAY`] after the call that started the analysis, so a caller that reads
    /// straight afterwards still sees it `RUNNING`.
    pub completed_at: SystemTime,
    /// The source as the analysis ran it: the ARN and IP address the request named, plus
    /// the transit gateway resolved for that attachment.
    pub source: RouteAnalysisEndpointOptions,
    /// The destination as the analysis ran it; see [`Self::source`].
    pub destination: RouteAnalysisEndpointOptions,
    pub include_return_path: bool,
    pub use_middleboxes: bool,
    /// The forward path, as the analysis completed it.
    pub forward_path: RouteAnalysisPath,
    /// The return path, or `None` where none was analysed: "The return path is not
    /// analyzed if the forward path analysis does not succeed" (`smithy_query query="doc"
    /// shape="RouteAnalysis" member="IncludeReturnPath"`), and none is analysed at all
    /// unless the request asked for one.
    pub return_path: Option<RouteAnalysisPath>,
}

impl RouteAnalysisRecord {
    /// This analysis's status as of `now`: [`ROUTE_ANALYSIS_RUNNING`] until the transition
    /// the clock owes falls due, [`ROUTE_ANALYSIS_SUCCEEDED`] after it.
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now >= self.completed_at {
            ROUTE_ANALYSIS_SUCCEEDED
        } else {
            ROUTE_ANALYSIS_RUNNING
        }
    }

    /// The modelled `RouteAnalysis` for this record as of `now`.
    ///
    /// The paths are "The status of the analysis at completion" (`smithy_query query="doc"
    /// shape="RouteAnalysisPath" member="CompletionStatus"`), so they are reported only
    /// once the analysis has completed; while it is still `RUNNING` there is no completion
    /// to report. Both are already stored, so no read computes them a second time.
    pub fn to_shape(&self, now: SystemTime) -> RouteAnalysis {
        let completed = self.status_at(now) == ROUTE_ANALYSIS_SUCCEEDED;
        RouteAnalysis {
            global_network_id: Some(self.global_network_id.clone()),
            // "The ID of the AWS account that created the route analysis": this emulator
            // presents exactly one account, which is the one every call runs as.
            owner_account_id: Some(::engine::emulator_account_id().to_string()),
            route_analysis_id: Some(self.id.clone()),
            start_timestamp: Some(epoch_seconds(self.started_at)),
            status: Some(self.status_at(now).to_string()),
            source: Some(self.source.clone()),
            destination: Some(self.destination.clone()),
            include_return_path: self.include_return_path,
            use_middleboxes: self.use_middleboxes,
            forward_path: completed.then(|| self.forward_path.clone()),
            return_path: completed.then(|| self.return_path.clone()).flatten(),
        }
    }
}

/// The path `from` -> `to` over the routing `inventory` holds, as the analysis completes it.
///
/// A routing path runs from one attachment on a transit gateway of the global network to
/// another, over the route table that gateway forwards the source attachment's traffic with,
/// so the completion is decided by what the global network holds for the two endpoints
/// ([`RouteEndpoint::reason_code`]) and by that table, in the order the path depends on them:
///
/// 1. the endpoint the path runs TOWARDS must name an attachment ARN at all, or there is
///    no destination to analyse towards ([`REASON_NO_DESTINATION_ARN_PROVIDED`]);
/// 2. the endpoint it starts FROM must be an attachment on a transit gateway of this
///    global network, then the one it runs towards must be too;
/// 3. the attachment it starts from must belong to a route table whose association is in
///    force, or nothing decides where its traffic goes
///    ([`REASON_TRANSIT_GATEWAY_ATTACHMENT_STABLE_ROUTE_TABLE_NOT_FOUND`]);
/// 4. that table must hold a route for the destination
///    ([`REASON_ROUTE_NOT_FOUND`]) — the most specific one whose prefix holds the address the
///    path runs towards ([`RegisteredGatewayInventory::route_towards`]) — and that route must
///    be carrying traffic ([`REASON_BLACKHOLE_ROUTE_FOR_DESTINATION_FOUND`],
///    [`REASON_INACTIVE_ROUTE_FOR_DESTINATION_FOUND`]) over the very attachment the request
///    named ([`REASON_TRANSIT_GATEWAY_ATTACHMENT_ATTACH_ARN_NO_MATCH`]).
///
/// A path that gets through all of that is [`ROUTE_ANALYSIS_CONNECTED`] and reports the three
/// resources it was forwarded over, in the order it traversed them: the attachment it entered
/// the gateway through, the route table that forwarded it, and the attachment it left through
/// — that last one carrying "the destination CIDR block in the route table" (`smithy_query
/// shape=PathComponent` member=DestinationCidrBlock), the prefix of the route it matched. A
/// path that stops earlier traversed nothing, so it carries NO component: the reason code says
/// where it stopped and the context names the ARN it stopped at.
///
/// `UseMiddleboxes` asks for "the location of middlebox appliances in the route analysis"
/// (`smithy_query query="doc" shape="RouteAnalysis" member="UseMiddleboxes"`), which is a
/// property of the components of a path: nothing reached through a transit gateway
/// registration is a middlebox appliance ([`network_resource_summary`]), so it changes nothing
/// about the components reported here.
pub(super) fn analyze_route_path(
    from: &RouteEndpoint,
    to: &RouteEndpoint,
    inventory: &RegisteredGatewayInventory,
) -> RouteAnalysisPath {
    match traverse_route_path(from, to, inventory) {
        Ok(path) => RouteAnalysisPath {
            completion_status: Some(RouteAnalysisCompletion {
                result_code: Some(ROUTE_ANALYSIS_CONNECTED.to_string()),
                // "The reason code. Available only if a connection is not found."
                // (`smithy_query query="doc" shape="RouteAnalysisCompletion"
                // member="ReasonCode"`), and the context likewise: a connected path carries
                // neither.
                reason_code: None,
                reason_context: None,
            }),
            path: Some(path),
        },
        Err((reason_code, reason_context)) => RouteAnalysisPath {
            completion_status: Some(RouteAnalysisCompletion {
                result_code: Some(ROUTE_ANALYSIS_NOT_CONNECTED.to_string()),
                reason_code: Some(reason_code.to_string()),
                reason_context,
            }),
            path: Some(Vec::new()),
        },
    }
}

/// The components the path `from` -> `to` traverses, or the reason code and context it stops
/// with — the rule [`analyze_route_path`] states, step by step.
#[allow(clippy::type_complexity)]
fn traverse_route_path(
    from: &RouteEndpoint,
    to: &RouteEndpoint,
    inventory: &RegisteredGatewayInventory,
) -> Result<Vec<PathComponent>, (&'static str, Option<std::collections::HashMap<String, String>>)> {
    if to.attachment_arn.is_none() {
        return Err((REASON_NO_DESTINATION_ARN_PROVIDED, None));
    }
    if let Some(reason) = from.reason_code() {
        return Err((reason, from.reason_context()));
    }
    if let Some(reason) = to.reason_code() {
        return Err((reason, to.reason_context()));
    }
    let (Some(source_attachment), Some(destination_attachment)) =
        (from.attachment_id(), to.attachment_id())
    else {
        return Err((
            REASON_TRANSIT_GATEWAY_ATTACHMENT_NOT_FOUND,
            from.reason_context(),
        ));
    };
    let Some(route_table_id) = inventory.route_table_of(source_attachment) else {
        return Err((
            REASON_TRANSIT_GATEWAY_ATTACHMENT_STABLE_ROUTE_TABLE_NOT_FOUND,
            from.reason_context(),
        ));
    };
    let Some(route) = inventory.route_towards(
        route_table_id,
        to.ip_address.as_deref(),
        Some(destination_attachment),
    ) else {
        return Err((REASON_ROUTE_NOT_FOUND, to.reason_context()));
    };
    match route.state.as_str() {
        GATEWAY_ROUTE_STATE_ACTIVE => {}
        GATEWAY_ROUTE_STATE_BLACKHOLE => {
            return Err((
                REASON_BLACKHOLE_ROUTE_FOR_DESTINATION_FOUND,
                to.reason_context(),
            ))
        }
        _ => {
            return Err((
                REASON_INACTIVE_ROUTE_FOR_DESTINATION_FOUND,
                to.reason_context(),
            ))
        }
    }
    if !route
        .attachment_ids
        .iter()
        .any(|held| held == destination_attachment)
    {
        return Err((
            REASON_TRANSIT_GATEWAY_ATTACHMENT_ATTACH_ARN_NO_MATCH,
            to.reason_context(),
        ));
    }
    let (Some(source), Some(table), Some(destination)) = (
        from.summary(),
        inventory
            .resource(TRANSIT_GATEWAY_ROUTE_TABLE_TYPE, route_table_id)
            .map(network_resource_summary),
        to.summary(),
    ) else {
        // The route table the association names is one the inventory reaches through the very
        // registration the attachments were reached through, so a path that has got this far
        // has all three resources; a global network that somehow holds the association without
        // the table reaches no route table carrying the destination.
        return Err((REASON_ROUTE_NOT_FOUND, to.reason_context()));
    };
    Ok(vec![
        path_component(0, source, None),
        path_component(1, table, None),
        path_component(
            2,
            destination,
            Some(route.destination_cidr_block.clone()),
        ),
    ])
}

/// One component of a routing path: where in the path the resource sits, the resource itself,
/// and — for the hop a route forwarded the traffic over — "the destination CIDR block in the
/// route table" (`smithy_query shape=PathComponent` member=DestinationCidrBlock).
fn path_component(
    sequence: i32,
    resource: NetworkResourceSummary,
    destination_cidr_block: Option<String>,
) -> PathComponent {
    PathComponent {
        sequence: Some(sequence),
        resource: Some(resource),
        destination_cidr_block,
    }
}

/// Whether `path` reached its destination.
pub(super) fn route_path_connected(path: &RouteAnalysisPath) -> bool {
    path.completion_status
        .as_ref()
        .and_then(|completion| completion.result_code.as_deref())
        == Some(ROUTE_ANALYSIS_CONNECTED)
}
