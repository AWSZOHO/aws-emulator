// SPDX-License-Identifier: CC0-1.0

//! Cross-cluster connections.
//!
//! One [`Connection`] record carries both views of a connection — the source domain
//! owner's outbound one and the destination owner's inbound one — because they are one
//! resource sharing a `ConnectionId`: `CreateOutboundConnection` mints it,
//! `DescribeOutboundConnections` and `DescribeInboundConnections` report it, and the
//! accept, reject and delete operations move its status.
//!
//! The status values and the quotas the record is judged by live in [`crate::state`]
//! itself, beside the other catalogs and bounds every part of the store reads.
//!
//! The `Filters` both reports take are judged here too
//! ([`inapplicable_connection_filters`]): a filter a report cannot apply is a fact of the
//! request rather than of any stored record, and both reports judge one the same way. The
//! id an operation RESOLVES a connection by is judged here as well
//! ([`connection_id_refusal`]) — against the id's own surface and then against that same
//! filter's value surface, because resolving by id is narrowing the account's connections by
//! it.

use super::*;

use crate::ops::types::Filter;

/// How a connection report states that the `Filters` it was handed cannot be applied: one
/// fixed sentence, naming neither the filter nor the value.
///
/// A report NARROWS its answer by the filters it is given, so a filter it cannot apply has no
/// narrowing to make: the request asked for connections matching something the report does
/// not know about, and answering the unnarrowed set would hand the caller connections it
/// would read as matches. The answer is therefore about the input, and it names nothing of
/// it — what a caller has to fix is which filter it asked for.
pub const INVALID_INPUT_FILTERS: &str = "Invalid input filters provided";

/// The `ValidationException` payload carrying that sentence.
pub fn invalid_input_filters() -> ValidationException {
    ValidationException {
        message: Some(INVALID_INPUT_FILTERS.to_string()),
    }
}

/// The refusal of `filters` for a report that narrows by `properties`, or `None` when every
/// filter given can be applied.
///
/// A filter can be applied when it names one of the properties the report narrows by AND
/// carries at least one value to match against — "a cross-cluster connection must match at
/// least one of the specified values for it to be returned" (`Filter`'s own documentation),
/// so a filter with no values states no requirement for a connection to match. Which
/// properties those are belongs to each report, which is why they are passed in: the two
/// directions narrow by opposite sides of the same connection.
///
/// Nothing here reads the store: whether a filter can be applied is a fact of the request,
/// so the same request is judged the same way whatever the account holds.
pub fn inapplicable_connection_filters(
    filters: &[Filter],
    properties: &[&str],
) -> Option<ValidationException> {
    let applicable = |filter: &Filter| {
        filter
            .name
            .as_deref()
            .is_some_and(|name| properties.contains(&name))
            && filter
                .values
                .as_deref()
                .is_some_and(|values| !values.is_empty())
    };
    match filters.iter().all(applicable) {
        true => None,
        false => Some(invalid_input_filters()),
    }
}

/// The member every operation handed a connection id carries it at, as the MODEL spells it.
const CONNECTION_ID_MEMBER: &str = "ConnectionId";

/// The surface this model declares for a connection id
/// (`smithy_query(query="shape",shape="ConnectionId")`: `@length(min: 10, max: 256)` and
/// `@pattern("^[a-z][a-z0-9\\-]+$")`).
///
/// It is applied HERE rather than at the request boundary (`skip_validation` in
/// `crate::ops::types`), for the one thing a handler has that the boundary does not: the
/// whole value. The validating walk elides a long value before any clause is worded, while a
/// clause stated here quotes the id the caller sent in full, which is how that caller tells
/// which of its inputs was refused.
const CONNECTION_ID_MIN_LENGTH: i64 = 10;
/// See [`CONNECTION_ID_MIN_LENGTH`].
const CONNECTION_ID_MAX_LENGTH: i64 = 256;
/// See [`CONNECTION_ID_MIN_LENGTH`].
const CONNECTION_ID_PATTERN: &str = r"^[a-z][a-z0-9\-]+$";

/// Whether `value` is inside the expression a connection id satisfies: a leading lowercase
/// letter followed by at least one more character, each a lowercase letter, a digit or a
/// hyphen — [`CONNECTION_ID_PATTERN`] read as a pass over the value.
fn inside_connection_id_expression(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && characters.clone().next().is_some()
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// The member a connection id a caller SUPPLIES is narrowed by, as the validation walk spells
/// one element of it.
///
/// An operation handed a `ConnectionId` resolves the connection the way a report does — by
/// narrowing the connections of the account to the one whose id matches, which is the
/// `connection-id` filter of [`inapplicable_connection_filters`]'s own properties — so the
/// value a caller supplies is carried into the FIRST filter's `Values`, and a value that
/// filter cannot carry is refused at that member rather than looked up.
const CONNECTION_ID_FILTER_ELEMENT: &str = "filters.1.member.values.1.member";

/// The longest value the filter a connection is resolved through can carry
/// (`smithy_query(query="shape",shape="NonEmptyString")`: `@length(min: 1, max: 100)`, which
/// `ValueStringList`'s element targets).
///
/// It is SHORTER than the id's own ceiling, which is why a value the id's own surface admits
/// can still be one no filter carries. The two other requirements that shape declares — its
/// minimum length and its character class — cannot be broken by a value the id's surface
/// admits, since that surface bounds the same value at ten characters of a narrower class; a
/// clause states the shape's whole set all the same, because that set is what every value of
/// that member has to satisfy.
pub const CONNECTION_ID_FILTER_VALUE_MAX_LENGTH: usize = 100;

/// The refusal of a connection id this service cannot resolve a connection by, or `None` for
/// one it can.
///
/// TWO surfaces, in the order a request meets them:
///
/// * the id's OWN ([`CONNECTION_ID_MIN_LENGTH`]), stated the way the request boundary states a
///   constraint it enforces itself — ceiling, then expression, then floor, the order this
///   service states one member's clauses in;
/// * then the surface of the FILTER the connection is resolved through
///   ([`CONNECTION_ID_FILTER_VALUE_MAX_LENGTH`]), which bounds the value lower than the id's
///   own ceiling does, so an id the first surface admits can still be one no narrowing
///   carries.
///
/// Either way the answer is about the REQUEST and is given before any connection is looked up:
/// a caller is told to correct the id rather than told that the connection it names does not
/// exist, which it could never be told differently however many times it retried.
#[must_use]
pub fn connection_id_refusal(connection_id: &str) -> Option<ValidationException> {
    use ::aws_smithy_schema_server::ViolationKind;

    let length = i64::try_from(connection_id.chars().count()).unwrap_or(i64::MAX);
    // Ceiling, expression, floor: the order this front door states ONE member's clauses in
    // (`crate::service::validation`'s `in_length_floor_last_order`), so a report stated here
    // reads like one the boundary stated.
    let mut broken: Vec<ViolationKind> = Vec::new();
    if length > CONNECTION_ID_MAX_LENGTH {
        broken.push(ViolationKind::MaxLength(CONNECTION_ID_MAX_LENGTH));
    }
    if !inside_connection_id_expression(connection_id) {
        broken.push(ViolationKind::Pattern(CONNECTION_ID_PATTERN.to_string()));
    }
    if length < CONNECTION_ID_MIN_LENGTH {
        broken.push(ViolationKind::MinLength(CONNECTION_ID_MIN_LENGTH));
    }
    if let Some(message) = crate::service::validation::member_constraints_report(
        CONNECTION_ID_MEMBER,
        connection_id,
        broken,
    ) {
        return Some(ValidationException {
            message: Some(message),
        });
    }

    let filter_max = i64::try_from(CONNECTION_ID_FILTER_VALUE_MAX_LENGTH).unwrap_or(i64::MAX);
    (length > filter_max).then(|| ValidationException {
        message: Some(crate::service::validation::element_constraint_report(
            CONNECTION_ID_FILTER_ELEMENT,
            connection_id,
            ViolationKind::MaxLength(filter_max),
        )),
    })
}

/// One cross-cluster connection between a source (local) domain and a destination
/// (remote) domain, as this emulator persists it.
///
/// A cross-cluster connection is ONE resource with two views: the source domain
/// owner's OUTBOUND connection and the destination owner's INBOUND connection, which
/// share a `ConnectionId` and move through the lifecycle together. This is the single
/// record behind both views — `CreateOutboundConnection` mints it,
/// `DescribeOutboundConnections` reports it as [`Connection::to_outbound`] and
/// `DescribeInboundConnections` reports it as [`Connection::to_inbound`] — so no two
/// operations can report the same connection differently.
#[derive(Debug, Clone)]
pub struct Connection {
    /// `OutboundConnection$ConnectionId`, which is also the inbound view's. Unique
    /// per connection, so it IS the key the store holds the record under.
    pub connection_id: String,
    /// The order the store minted this record in.
    ///
    /// The id is an opaque token, so it does not say which of two records is the
    /// older one; this does, which is what lets the store release the OLDEST deleted
    /// record when it keeps more history than [`CONNECTION_HISTORY`].
    pub sequence: u64,
    /// `OutboundConnection$ConnectionAlias`: the name the create gave the connection.
    pub connection_alias: String,
    /// The source domain this connection is from, as the create's `LocalDomainInfo`
    /// resolved to.
    pub local_domain: AWSDomainInformation,
    /// The destination domain this connection is to, as the create's
    /// `RemoteDomainInfo` resolved to.
    pub remote_domain: AWSDomainInformation,
    /// `OutboundConnection$ConnectionMode`: [`CONNECTION_MODE_DIRECT`] or
    /// [`CONNECTION_MODE_VPC_ENDPOINT`].
    pub connection_mode: String,
    /// `OutboundConnection$ConnectionProperties`, absent when the create carried
    /// none. Stored as the modelled shape rather than a second hand-written mirror
    /// of its members.
    pub connection_properties: Option<ConnectionProperties>,
    /// Where the connection is in its lifecycle: one of
    /// `OutboundConnectionStatusCode`'s values.
    pub status: String,
    /// `OutboundConnectionStatus$Message`: what there is to say about that status
    /// beyond the code — why a validation failed, say. `None` where the code says it
    /// all.
    pub status_message: Option<String>,
    /// The status move the clock owes this connection, if any is outstanding.
    pub owed: Option<OwedStatus>,
    /// The status the DESTINATION owner's view of this connection has come to rest
    /// in for good, where that is no longer the status the shared lifecycle reports;
    /// `None` while both views report the one lifecycle.
    ///
    /// The two views of a connection share a lifecycle until a decision the
    /// destination owner took is a record only THAT owner keeps: refusing a request
    /// is the destination owner's permanent record of the decision, so the source
    /// owner deleting its own view of the connection leaves that record exactly where
    /// it was rather than carrying it along to the deleted status
    /// ([`Connection::begin_delete`]).
    pub inbound_rest: Option<String>,
    /// Whether the connection itself has been PUT IN PLACE — whether it ever reached
    /// [`CONNECTION_STATUS_ACTIVE`], the status at which the cross-cluster link exists.
    ///
    /// It stays set once the connection has been in place, because having been in place
    /// is not something taking the connection down undoes: it is what the destination
    /// owner's view reports information about the connection from
    /// ([`Connection::to_inbound`]).
    pub in_place: bool,
}

impl Connection {
    /// Materialise the status move the clock owes this connection, if `now` is past
    /// its due instant: a request that was being validated becomes one waiting for
    /// the remote domain owner's decision, or one whose validation failed.
    ///
    /// This is the only write a reporting operation makes, and it writes only what
    /// was already owed at the same instant had nobody called.
    ///
    /// A status the clock owes may itself owe the next one ([`connection_successor`]),
    /// so the moves are applied in a loop from the instant each FELL DUE rather than
    /// from `now`: a caller that reads a connection long after it was accepted sees
    /// the status it would have reached without them, not one step of its lifecycle
    /// per call.
    pub fn settle(&mut self, now: SystemTime) {
        while let Some(due) = self.owed.as_ref().map(|owed| owed.due) {
            if now < due {
                return;
            }
            let Some(owed) = self.owed.take() else {
                return;
            };
            self.status = owed.status;
            self.status_message = owed.message;
            // A connection that reaches the active status is one the service has put in
            // place, which the record keeps ([`Connection::in_place`]).
            self.in_place |= self.status == CONNECTION_STATUS_ACTIVE;
            self.owed = connection_successor(&self.status).map(|status| OwedStatus {
                status: status.to_string(),
                message: None,
                due: due + PROVISIONING,
            });
        }
    }

    /// Whether this connection has been deleted: the delete a caller asked for has
    /// been carried out and the record is the account's record OF the deletion rather
    /// than a connection it holds.
    ///
    /// What a deleted connection no longer holds is everything a live one does — the
    /// alias its source domain named it by and the slot it counted against
    /// [`CONNECTION_QUOTA`] — so a source domain can connect to the same destination
    /// under the same alias again.
    pub fn deleted(&self) -> bool {
        self.status == CONNECTION_STATUS_DELETED
    }

    /// Put this connection on its way out of the store, unless a delete already did.
    ///
    /// Taking the connection down is work the service does, so the record is in its
    /// deleting status when the call that asked for this returns and the clock owes it
    /// the deleted status it comes to rest in ([`connection_successor`]). A delete of
    /// a connection a delete already took does not restart that: the record stands as
    /// it is, which is what makes a repeat delete of an id this caller deleted the
    /// no-op it reports rather than a second deletion of one connection.
    ///
    /// The two views follow the deletion together only where both are views of a LIVE
    /// connection. Where the destination owner's side has already come to rest on its
    /// own account — it refused the request, so its record is the record OF that
    /// refusal — or where it never had a view of the connection at all, the inbound
    /// view stays exactly where it was ([`Connection::inbound_rest`]): deleting the
    /// source owner's view of a connection is not the destination owner taking a
    /// decision back.
    pub fn begin_delete(&mut self, now: SystemTime) {
        if self.status == CONNECTION_STATUS_DELETING || self.deleted() {
            return;
        }
        if !self.has_inbound_view() || self.status == CONNECTION_STATUS_REJECTED {
            self.inbound_rest = Some(self.status.clone());
        }
        self.status = CONNECTION_STATUS_DELETING.to_string();
        self.status_message = None;
        self.owed = Some(OwedStatus {
            status: CONNECTION_STATUS_DELETED.to_string(),
            message: None,
            due: now + PROVISIONING,
        });
    }

    /// This record as `OutboundConnection` — the element shape
    /// `DescribeOutboundConnections` reports, and member-for-member the projection
    /// `CreateOutboundConnection` answers with.
    pub fn to_outbound(&self) -> OutboundConnection {
        OutboundConnection {
            local_domain_info: Some(domain_information(&self.local_domain)),
            remote_domain_info: Some(domain_information(&self.remote_domain)),
            connection_id: Some(self.connection_id.clone()),
            connection_alias: Some(self.connection_alias.clone()),
            connection_status: Some(OutboundConnectionStatus {
                status_code: Some(self.status.clone()),
                // "Verbose information for the outbound connection": carried only
                // where the status has something to say the code does not.
                message: self.status_message.clone(),
            }),
            connection_mode: Some(self.connection_mode.clone()),
            connection_properties: self.connection_properties.clone(),
        }
    }

    /// Where the DESTINATION owner's view of this connection is: the status its own
    /// side came to rest in for good, where that is no longer the shared lifecycle's
    /// ([`Connection::inbound_rest`]), and the shared lifecycle's status otherwise.
    ///
    /// Every operation on the destination owner's view of a connection decides from
    /// this rather than from [`Connection::status`], so what that owner is told about
    /// the connection and what it may do with it come from the same status.
    pub fn inbound_status(&self) -> &str {
        self.inbound_rest.as_deref().unwrap_or(&self.status)
    }

    /// Whether this connection has an INBOUND view at all — whether the destination
    /// domain's owner has anything to see or decide about it yet.
    ///
    /// The two views of one connection share a lifecycle, but not every status the
    /// source owner's outbound view reports is one the destination owner's inbound
    /// view can be in: `InboundConnectionStatusCode` carries neither
    /// [`CONNECTION_STATUS_VALIDATING`] nor [`CONNECTION_STATUS_VALIDATION_FAILED`],
    /// while `OutboundConnectionStatusCode` carries both. A request that is still
    /// being validated, or whose validation failed, therefore has no inbound view —
    /// it is reported to the source owner only, and the status set the inbound shape
    /// models is what says so.
    pub fn has_inbound_view(&self) -> bool {
        INBOUND_CONNECTION_STATUS_CODE_VALUES.contains(&self.inbound_status())
    }

    /// This record as `InboundConnection` — the element shape
    /// `DescribeInboundConnections` reports, and the projection every operation on
    /// the destination owner's view of a connection answers with.
    ///
    /// The same stored record [`Connection::to_outbound`] projects, so the two views
    /// of one connection cannot disagree about its id, its endpoints or its mode, and
    /// they report one lifecycle for as long as the connection has one
    /// ([`Connection::inbound_status`]). The inbound shape models no `ConnectionAlias`
    /// and no `ConnectionProperties`: the alias is how the SOURCE domain names the
    /// remote cluster, so it is the source owner's view that carries it.
    pub fn to_inbound(&self) -> InboundConnection {
        InboundConnection {
            local_domain_info: Some(domain_information(&self.local_domain)),
            remote_domain_info: Some(domain_information(&self.remote_domain)),
            connection_id: Some(self.connection_id.clone()),
            connection_status: Some(InboundConnectionStatus {
                status_code: Some(self.inbound_status().to_string()),
                // "Information about the connection": what this service has to say about a
                // connection it has PUT IN PLACE ([`inbound_status_information`]) — the
                // detail the record holds, exactly as the source owner's view carries it
                // ([`Connection::to_outbound`]), and otherwise the text that stands for
                // having no detail to add. A connection never put in place carries no
                // information to report, and the member is reported as the null the record
                // holds ([`crate::service::types_local::connection_records_wire`]).
                message: inbound_status_information(
                    self.in_place,
                    self.status_message.as_deref(),
                ),
            }),
            connection_mode: Some(self.connection_mode.clone()),
        }
    }
}

/// The status a connection moves to ON ITS OWN once it has reached `status`, and
/// `None` where it is somewhere only another call takes it further from.
///
/// A connection's lifecycle has steps the service drives and steps a caller drives:
/// once a domain owner has decided about a request, carrying that decision out is
/// work the service does, so each of those steps falls due [`PROVISIONING`] after the
/// previous one rather than waiting for another call. Where a connection waits for a
/// decision — a validated request waiting to be accepted or rejected — or where it
/// has come to rest, nothing is owed.
pub fn connection_successor(status: &str) -> Option<&'static str> {
    match status {
        CONNECTION_STATUS_PROVISIONING => Some(CONNECTION_STATUS_ACTIVE),
        CONNECTION_STATUS_REJECTING => Some(CONNECTION_STATUS_REJECTED),
        CONNECTION_STATUS_DELETING => Some(CONNECTION_STATUS_DELETED),
        _ => None,
    }
}

/// What a connection the service has nothing further to say about reports as its
/// information once it has been put in place: the fixed text the service serializes there.
///
/// It is a PLACEHOLDER rather than a sentence about the connection — recorded behaviour,
/// the model states no value for the member (`ConnectionStatusMessage` carries no
/// `@pattern`, no `@enum` and no default) — and it is what distinguishes "the service has
/// information about this connection and there is nothing particular in it" from "the
/// service has no information about this connection at all", which is the member's absence.
pub const INBOUND_STATUS_NO_INFORMATION: &str = "None";

/// The information the DESTINATION owner's view reports about a connection that is
/// `in_place` and whose record holds `detail`, and `None` where that view reports none.
///
/// `InboundConnectionStatus$Message` is "information about the connection", and a
/// connection the service has not PUT IN PLACE is one it has nothing to report about: a
/// request still waiting for this owner's decision, and a request this owner refused, are
/// decisions about a connection rather than connections, so neither carries the member.
/// Once the connection exists the member is reported — the detail the record holds where
/// there is one, and [`INBOUND_STATUS_NO_INFORMATION`] where there is none — and it goes on
/// being reported while that connection is taken down, because what was put in place stays
/// put in place ([`Connection::in_place`]).
pub fn inbound_status_information(in_place: bool, detail: Option<&str>) -> Option<String> {
    match (in_place, detail) {
        (false, _) => None,
        (true, Some(detail)) => Some(detail.to_string()),
        (true, None) => Some(INBOUND_STATUS_NO_INFORMATION.to_string()),
    }
}

/// The statuses a connection whose destination owner ACCEPTED the request holds: the
/// decision taken, the connection being put in place, and the connection in place.
const INBOUND_STATUSES_ACCEPTED: [&str; 3] = [
    CONNECTION_STATUS_APPROVED,
    CONNECTION_STATUS_PROVISIONING,
    CONNECTION_STATUS_ACTIVE,
];

/// The statuses a connection whose destination owner REFUSED the request holds: the
/// refusal being carried out, and the refused request at rest.
const INBOUND_STATUSES_REFUSED: [&str; 2] =
    [CONNECTION_STATUS_REJECTING, CONNECTION_STATUS_REJECTED];

/// Whether the connection at `status` already carries the decision that put a request
/// into `decided` — so asking for that decision again asks for an outcome the
/// connection is already in.
///
/// A destination owner's decision about a connection request is taken once: the
/// statuses that follow it are the service carrying it out and the connection resting
/// as that decision left it, all of them the decision still in force. Asking for the
/// decision the connection already carries is therefore the same decision rather than
/// a decision on a connection that cannot take one, while a connection decided the
/// OTHER way, or on its way out of the store, carries no such decision of `decided`.
pub fn inbound_decision_in_force(status: &str, decided: InboundDecision) -> bool {
    match decided {
        InboundDecision::Accepted => INBOUND_STATUSES_ACCEPTED.contains(&status),
        InboundDecision::Refused => INBOUND_STATUSES_REFUSED.contains(&status),
    }
}

/// The two decisions a destination domain owner can take about a cross-cluster
/// connection request: `AcceptInboundConnection`'s and `RejectInboundConnection`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundDecision {
    /// The request was accepted, so the service puts the connection in place.
    Accepted,
    /// The request was refused, so the service carries the refusal out.
    Refused,
}

/// The connection properties a connection created in `connection_mode` HOLDS, given
/// the ones its create named.
///
/// A [`CONNECTION_MODE_DIRECT`] connection is the one cross-cluster search runs over,
/// and whether such a search tolerates the remote cluster being down is a property OF
/// that connection: it carries a `SkipUnavailable` setting whether or not the create
/// named one, at [`SKIP_UNAVAILABLE_ENABLED`] where it named none. Everything the
/// create did name is kept exactly as it was given, and a connection in the other mode
/// holds the properties it was created with and no more — `Endpoint` is the property
/// of that mode ("applicable for VPC_ENDPOINT connection mode").
pub fn resolved_connection_properties(
    connection_mode: &str,
    requested: Option<ConnectionProperties>,
) -> Option<ConnectionProperties> {
    if connection_mode != CONNECTION_MODE_DIRECT {
        return requested;
    }
    let mut properties = requested.unwrap_or_default();
    let mut cross_cluster_search = properties.cross_cluster_search.unwrap_or_default();
    if cross_cluster_search.skip_unavailable.is_none() {
        cross_cluster_search.skip_unavailable = Some(SKIP_UNAVAILABLE_ENABLED.to_string());
    }
    properties.cross_cluster_search = Some(cross_cluster_search);
    Some(properties)
}

/// A stored domain reference in the container the wire reports it in.
pub fn domain_information(info: &AWSDomainInformation) -> DomainInformationContainer {
    DomainInformationContainer {
        aws_domain_information: Some(info.clone()),
    }
}

/// The values of a domain's `DomainConfig` options, as ONE snapshot: the
/// configuration a change started FROM, which is what cancelling that change puts
/// back.
///
/// Every member is the [`Domain`] field holding one option an `UpdateDomainConfig`
/// request can set, so a snapshot carries the whole configuration a change could
/// have moved and nothing else: the domain's identity, its history and the
/// resources it holds are not options and are never restored.
#[derive(Debug, Clone)]
pub struct DomainOptions {
    pub(super) cluster_config: ClusterConfig,
    pub(super) ebs_options: Option<EBSOptions>,
    pub(super) access_policies: Option<String>,
    pub(super) ip_address_type: Option<String>,
    pub(super) snapshot_options: Option<SnapshotOptions>,
    pub(super) vpc_options: Option<VPCDerivedInfo>,
    pub(super) cognito_options: Option<CognitoOptions>,
    pub(super) encryption_at_rest_options: Option<EncryptionAtRestOptions>,
    pub(super) node_to_node_encryption_options: Option<NodeToNodeEncryptionOptions>,
    pub(super) advanced_options: BTreeMap<String, String>,
    pub(super) log_publishing_options: BTreeMap<String, LogPublishingOption>,
    pub(super) domain_endpoint_options: Option<DomainEndpointOptions>,
    pub(super) advanced_security_options: Option<AdvancedSecurityOptions>,
    pub(super) identity_center_options: Option<IdentityCenterOptions>,
    pub(super) auto_tune_options: Option<AutoTuneOptions>,
    pub(super) off_peak_window_options: Option<OffPeakWindowOptions>,
    pub(super) software_update_options: Option<SoftwareUpdateOptions>,
    pub(super) aiml_options: Option<AIMLOptionsOutput>,
    pub(super) deployment_strategy_options: Option<DeploymentStrategyOptions>,
    pub(super) automated_snapshot_pause_options: Option<AutomatedSnapshotPauseOptions>,
    pub(super) catalog_options: Option<CatalogOptions>,
    pub(super) use_case: String,
    pub(super) engine_mode: String,
}

impl DomainOptions {
    /// The option values `domain` holds right now.
    pub fn capture(domain: &Domain) -> Self {
        Self {
            cluster_config: domain.cluster_config.clone(),
            ebs_options: domain.ebs_options.clone(),
            access_policies: domain.access_policies.clone(),
            ip_address_type: domain.ip_address_type.clone(),
            snapshot_options: domain.snapshot_options.clone(),
            vpc_options: domain.vpc_options.clone(),
            cognito_options: domain.cognito_options.clone(),
            encryption_at_rest_options: domain.encryption_at_rest_options.clone(),
            node_to_node_encryption_options: domain.node_to_node_encryption_options.clone(),
            advanced_options: domain.advanced_options.clone(),
            log_publishing_options: domain.log_publishing_options.clone(),
            domain_endpoint_options: domain.domain_endpoint_options.clone(),
            advanced_security_options: domain.advanced_security_options.clone(),
            identity_center_options: domain.identity_center_options.clone(),
            auto_tune_options: domain.auto_tune_options.clone(),
            off_peak_window_options: domain.off_peak_window_options.clone(),
            software_update_options: domain.software_update_options.clone(),
            aiml_options: domain.aiml_options.clone(),
            deployment_strategy_options: domain.deployment_strategy_options.clone(),
            automated_snapshot_pause_options: domain.automated_snapshot_pause_options.clone(),
            catalog_options: domain.catalog_options.clone(),
            use_case: domain.use_case.clone(),
            engine_mode: domain.engine_mode.clone(),
        }
    }

    /// Put these values back on `domain`, leaving everything that is not one of its
    /// options alone.
    pub fn restore(self, domain: &mut Domain) {
        domain.cluster_config = self.cluster_config;
        domain.ebs_options = self.ebs_options;
        domain.access_policies = self.access_policies;
        domain.ip_address_type = self.ip_address_type;
        domain.snapshot_options = self.snapshot_options;
        domain.vpc_options = self.vpc_options;
        domain.cognito_options = self.cognito_options;
        domain.encryption_at_rest_options = self.encryption_at_rest_options;
        domain.node_to_node_encryption_options = self.node_to_node_encryption_options;
        domain.advanced_options = self.advanced_options;
        domain.log_publishing_options = self.log_publishing_options;
        domain.domain_endpoint_options = self.domain_endpoint_options;
        domain.advanced_security_options = self.advanced_security_options;
        domain.identity_center_options = self.identity_center_options;
        domain.auto_tune_options = self.auto_tune_options;
        domain.off_peak_window_options = self.off_peak_window_options;
        domain.software_update_options = self.software_update_options;
        domain.aiml_options = self.aiml_options;
        domain.deployment_strategy_options = self.deployment_strategy_options;
        domain.automated_snapshot_pause_options = self.automated_snapshot_pause_options;
        domain.catalog_options = self.catalog_options;
        domain.use_case = self.use_case;
        domain.engine_mode = self.engine_mode;
    }

    /// `option`'s value as the string `CancelledChangeProperty$CancelledValue` and
    /// `$ActiveValue` are, for an option whose value IS one.
    ///
    /// `None` for the structured containers and the maps: how this service renders
    /// one of them as a single string is not published, and an unpublished rendering
    /// is not invented — the property is then reported by name alone.
    pub fn option_value(&self, option: &str) -> Option<String> {
        match option {
            OPT_ACCESS_POLICIES => self.access_policies.clone(),
            OPT_IP_ADDRESS_TYPE => self.ip_address_type.clone(),
            OPT_USE_CASE => Some(self.use_case.clone()),
            OPT_ENGINE_MODE => Some(self.engine_mode.clone()),
            _ => None,
        }
    }
}
