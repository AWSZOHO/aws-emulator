// SPDX-License-Identifier: CC0-1.0

//! The stored CONTEXT STORES of a global network, the transit gateways associated with
//! each, and the context entries a store reports.
//!
//! A context store "maintains context entries, such as security groups, subnets, and
//! attachments, for the resources connected to the transit gateways that you associate with
//! it" (`smithy_query query="doc" shape="CreateContextStore"`). It is a resource of its own
//! — an id, an ARN, a description, a state and tags — hanging off the global network it was
//! created in, and the transit gateways it observes are tied to it by an ASSOCIATION, which
//! carries no id of its own and is therefore keyed by the store plus the gateway's ARN, the
//! way a transit gateway REGISTRATION is keyed by the global network plus that ARN.
//!
//! What a store reports as its context entries is DERIVED from what this service holds for
//! the gateways it observes ([`ComAmazonawsNetworkmanagerNetworkmanagerState::context_entries_of`]),
//! so no entry is stored twice and a read of one never writes.

use super::*;

/// See [`GLOBAL_NETWORK_KIND`]. The model constrains a context store's id itself:
/// `ContextStoreId` carries `pattern ^context-store-([0-9a-f]{8,17})$` (`smithy_query
/// shape=ContextStoreId`), which the 17 hex digits of
/// [`ComAmazonawsNetworkmanagerNetworkmanagerState::next_id`] satisfy. One name serves the
/// id prefix (`context-store-<hex>`) and the ARN resource type (`context-store/<id>`).
pub const CONTEXT_STORE_KIND: &str = "context-store";

/// The resource kind a refusal names when what it is about is one ASSOCIATION between a
/// context store and a transit gateway.
///
/// Like [`TRANSIT_GATEWAY_REGISTRATION_KIND`] this is not an ARN resource type and no id is
/// minted for it: the modelled `ContextStoreAssociation` is the store / gateway pair plus
/// its creation time and state (`smithy_query shape=ContextStoreAssociation`), with no id,
/// so the pair travels in a refusal's `ResourceId` ([`context_store_association_key`]) and
/// this kind in its `ResourceType`.
pub const CONTEXT_STORE_ASSOCIATION_KIND: &str = "context-store-association";

/// How AWS names a CONTEXT STORE where it is the SUBJECT of a refusal about one: the
/// resource kind read as a title, which is what [`kind_title`] renders
/// [`CONTEXT_STORE_KIND`] as and what the recorded refusals addressed at a store — the
/// not-found of an id that names none ([`resource_not_found_message`]) and the invalid-state
/// refusal of one whose state cannot serve the call ([`context_store_invalid_state`]) — both
/// spell.
pub const CONTEXT_STORE_SUBJECT: &str = "Context Store";

/// The TERMINAL state of a context store that has been deleted: one of `ContextStoreState`'s
/// values (`smithy_query shape=ContextStoreState`, mirrored in
/// `ops::types::CONTEXT_STORE_STATE_VALUES`), which carries PENDING, AVAILABLE, UPDATING,
/// DELETING and DELETED — the first four being [`STATE_PENDING`], [`STATE_AVAILABLE`],
/// [`STATE_UPDATING`] and [`STATE_DELETING`], shared with the resources beside it.
///
/// DELETED is a state a store is READ in, not the absence of one: a delete leaves the record
/// where it is and moves it along the trajectory its own documentation describes
/// ([`ContextStoreRecord::deleted_at`]), so the reads addressed at the store go on answering
/// it and the operations that need it `AVAILABLE` refuse it for its state
/// ([`context_store_invalid_state`]) rather than as a resource that is not there.
pub const CONTEXT_STORE_STATE_DELETED: &str = "DELETED";

/// The states of an association between a context store and a transit gateway: "the
/// association is in the ASSOCIATING state when it's created, and changes to ASSOCIATED when
/// it's complete" (`smithy_query query="doc" shape="AssociateContextStore"`), and it "stays
/// in the DISASSOCIATING state until the disassociation completes" (`shape=
/// DisassociateContextStore`). The fourth value `ContextStoreAssociationState` carries is
/// FAILED (`smithy_query shape=ContextStoreAssociationState`, mirrored in
/// `ops::types::CONTEXT_STORE_ASSOCIATION_STATE_VALUES`), which nothing here reports: every
/// association this service accepts is one it can keep, so none of them fails.
pub const ASSOCIATION_STATE_ASSOCIATING: &str = "ASSOCIATING";
/// See [`ASSOCIATION_STATE_ASSOCIATING`].
pub const ASSOCIATION_STATE_ASSOCIATED: &str = "ASSOCIATED";
/// See [`ASSOCIATION_STATE_ASSOCIATING`].
pub const ASSOCIATION_STATE_DISASSOCIATING: &str = "DISASSOCIATING";

/// The two kinds of change a context entry can have undergone between two versions of a
/// store's context entries: `ContextChangeType` carries ADDED and REMOVED (`smithy_query
/// shape=ContextChangeType`, mirrored in `ops::types::CONTEXT_CHANGE_TYPE_VALUES`).
pub const CONTEXT_CHANGE_ADDED: &str = "ADDED";
/// See [`CONTEXT_CHANGE_ADDED`].
pub const CONTEXT_CHANGE_REMOVED: &str = "REMOVED";

/// The `ContextType` of an entry describing an ATTACHMENT, and the `AttachmentType` of the
/// attachment a transit gateway PEERING leaves on the peered gateway.
///
/// "The type of the context entry, for example `SegmentId`, `Subnet`, or `Attachment`"
/// (`smithy_query query="doc" shape="ContextEntry" member="ContextType"`), and
/// `AttachmentType` is "the type of the attachment, for example `VPC`" — the type the
/// PEERED service gives the attachment, which for the attachment Cloud WAN leaves on a
/// transit gateway is its peering attachment.
pub const CONTEXT_TYPE_ATTACHMENT: &str = "Attachment";
/// See [`CONTEXT_TYPE_ATTACHMENT`].
pub const CONTEXT_ATTACHMENT_TYPE_PEERING: &str = "PEERING";

/// How long a DELETED context store stays readable, counted from the instant its delete
/// completed.
///
/// CHOSEN, like [`MAX_CONTEXT_VERSIONS_PER_STORE`]: the model publishes no span and the
/// recordings show only that a deleted store is still read, so this bound exists for one
/// reason — a retained record that nothing ever drops would let a caller repeating a create
/// and a delete grow [`ComAmazonawsNetworkmanagerNetworkmanagerState::context_stores`]
/// without end. It is long enough that a client confirming its delete completed, reconciling
/// its inventory and reading the record's history afterwards still finds it, and past it the
/// store is reachable by nothing: the reads answer the missing resource and the record is
/// forgotten
/// ([`ComAmazonawsNetworkmanagerNetworkmanagerState::forget_unreachable_context_store_records`]).
pub const DELETED_CONTEXT_STORE_RETENTION: Duration = Duration::from_secs(2 * 60 * 60);

/// How many context stores one global network may hold.
///
/// The SERVICE's number, not a chosen bound: a global network holds a single context store,
/// so while one exists a second `CreateContextStore` against the same global network is
/// answered with that operation's modelled `ServiceQuotaExceededException` (HTTP 402,
/// `smithy_query query="operation" operation="CreateContextStore"`) and stores nothing.
/// Deleting the store frees the global network to hold another.
pub const MAX_CONTEXT_STORES_PER_GLOBAL_NETWORK: usize = 1;

/// How many transit gateways one context store may be associated with here. CHOSEN, like
/// [`MAX_CONTEXT_VERSIONS_PER_STORE`]: no published number bounds it and the model carries
/// none. `AssociateContextStore` models no `ServiceQuotaExceededException`, so reaching it
/// is refused with the modelled `ValidationException` (HTTP 400) naming the member that
/// asked.
pub const MAX_ASSOCIATIONS_PER_CONTEXT_STORE: usize = 100;

/// How many past versions of its context entries one context store keeps, so the history a
/// `ListContextChanges` can diff from cannot grow without end. CHOSEN: the model carries no
/// number, and only the newest versions are reachable from a client that has just read one.
pub const MAX_CONTEXT_VERSIONS_PER_STORE: usize = 100;

/// See [`LIMIT_GLOBAL_NETWORKS_PER_ACCOUNT`].
pub const LIMIT_CONTEXT_STORES_PER_GLOBAL_NETWORK: &str = "context-stores-per-global-network";

/// See [`FIELD_CORE_NETWORK_ID`]: the context store a context, a change listing or an
/// association is addressed through.
pub const FIELD_CONTEXT_STORE_ID: &str = "contextStoreId";
/// See [`FIELD_CORE_NETWORK_ID`]: the version a change listing starts from.
pub const FIELD_FROM_VERSION_ID: &str = "fromVersionId";

/// The version a page token of a context listing names: the text ahead of the first `/` of
/// the key it decodes to.
///
/// A context listing pages over the entries of ONE version — "all pages of the same request
/// return the same version" (`smithy_query query="doc" shape="ListContextsResponse"
/// member="VersionId"`) — so the key a page ends on carries that version ahead of the entry
/// it ends on, and the next page is served from the entries that version named rather than
/// from whatever the store holds by then. A version id is a digest and carries no `/`, so the
/// FIRST one ends it.
pub fn page_version(key: &str) -> Option<&str> {
    key.split_once('/').map(|(version, _)| version)
}

/// The key one context entry is paged under inside the version `version_id`: see
/// [`page_version`].
pub fn context_page_key(version_id: &str, context_id: &str) -> String {
    format!("{version_id}/{context_id}")
}

/// A stored context store, back-referencing the global network it was created in.
///
/// Like every record of this service, `state` is not a field but a function of what is
/// stored and the clock ([`Self::state_at`]), so reading one never writes.
#[derive(Debug, Clone)]
pub struct ContextStoreRecord {
    pub id: String,
    pub arn: String,
    pub global_network_id: String,
    pub description: Option<String>,
    pub created_at: SystemTime,
    /// The instant the `PENDING` -> `AVAILABLE` transition the clock owes becomes due: "the
    /// context store is in the PENDING state when it's created, and changes to AVAILABLE
    /// when it's ready to use" (`smithy_query query="doc" shape="CreateContextStore"`).
    pub available_at: SystemTime,
    /// The instant the `UPDATING` -> `AVAILABLE` transition the clock owes becomes due, set
    /// by the update that changed the description and `None` while no update has ever
    /// touched it. See [`Self::state_at`].
    pub updating_until: Option<SystemTime>,
    /// The instant the `DELETING` -> [`CONTEXT_STORE_STATE_DELETED`] transition the clock
    /// owes becomes due, set by the delete this service accepted and `None` while no delete
    /// has been accepted at all.
    ///
    /// The record OUTLIVES its delete: a deleted store settles into the terminal state its
    /// own enumeration carries and is read there ([`Self::state_at`]), which is what lets a
    /// client confirm a delete completed by polling the store until it reports it. See
    /// [`Self::begin_delete`].
    pub deleted_at: Option<SystemTime>,
    /// The `ClientToken` of the request that minted this record, kept so a retry of that
    /// request answers this record instead of minting a second store.
    pub client_token: Option<String>,
    pub tags: Vec<Tag>,
    /// The context-entry versions this store has issued and still holds, oldest first: each
    /// one the entry set the store reported before a change its own operations made to the
    /// transit gateways it observes. A `ListContextChanges` names one of them as the version
    /// to diff the current entries against ([`Self::changes_since`]).
    pub versions: Vec<ContextVersionRecord>,
}

impl ContextStoreRecord {
    /// This store's lifecycle state as of `now`, by the rule [`GlobalNetworkRecord::state_at`]
    /// states: [`STATE_DELETING`] and then [`CONTEXT_STORE_STATE_DELETED`] once a delete has
    /// been accepted, `UPDATING` while an update is outstanding, `PENDING` until the create
    /// settles, and `AVAILABLE` once none of those is.
    ///
    /// The deletion leads, and is terminal: no later call can take the record out of it, so a
    /// store that was `UPDATING` when its delete was accepted reports the delete rather than
    /// the change it will never finish.
    pub fn state_at(&self, now: SystemTime) -> &'static str {
        if let Some(due) = self.deleted_at {
            return if now < due {
                STATE_DELETING
            } else {
                CONTEXT_STORE_STATE_DELETED
            };
        }
        if self.updating_until.is_some_and(|due| now < due) {
            STATE_UPDATING
        } else if now < self.available_at {
            STATE_PENDING
        } else {
            STATE_AVAILABLE
        }
    }

    /// Whether this store is ready to use as of `now`: the one state the operations that
    /// change it or read its contexts require ("the context store must be in the AVAILABLE
    /// state", `smithy_query query="doc"
    /// shape="UpdateContextStore,DeleteContextStore,AssociateContextStore,ListContexts"`).
    pub fn is_available(&self, now: SystemTime) -> bool {
        self.state_at(now) == STATE_AVAILABLE
    }

    /// Whether a delete has been accepted for this store, so it is on the `DELETING` ->
    /// [`CONTEXT_STORE_STATE_DELETED`] trajectory and will never be `AVAILABLE` again.
    ///
    /// This is what separates the two ways a store can fail the `AVAILABLE` precondition its
    /// operations document: a store that is still settling a create or a change is
    /// TRANSIENTLY unavailable and the same call succeeds once the transition the clock owes
    /// falls due, while a deleted one is permanently in a state that cannot serve the call —
    /// which is the refusal [`context_store_invalid_state`] words.
    pub fn is_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Whether the operations addressed at this store still report it as of `now`: every
    /// store except one whose delete completed more than [`DELETED_CONTEXT_STORE_RETENTION`]
    /// ago, which nothing can reach any more.
    pub fn is_readable(&self, now: SystemTime) -> bool {
        self.deleted_at
            .is_none_or(|due| now < due + DELETED_CONTEXT_STORE_RETENTION)
    }

    /// Accept a delete of this store at `now`: the record stays, and the `DELETING` ->
    /// [`CONTEXT_STORE_STATE_DELETED`] transition the clock owes falls due a [`SETTLE_DELAY`]
    /// later, so a caller reading the store straight after its delete still sees it
    /// `DELETING`.
    ///
    /// The delete RELEASES everything the store held beside its own identity: its tags, which
    /// are metadata of a resource the caller has asked to be rid of, and the context-entry
    /// versions it had issued, which only the context reads could have served and those are
    /// refused for a deleted store. So the record left behind is read with no tag — which is
    /// what the recorded read of a deleted store reports, while the delete's own answer
    /// reports the record as the call found it, tags included, the way every delete of this
    /// service answers — and a retained record cannot hold a version history no reader can
    /// reach. Everything that identifies the store is kept, so the reads addressed at it go on
    /// answering the store it was.
    pub fn begin_delete(&mut self, now: SystemTime) {
        self.deleted_at = Some(now + SETTLE_DELAY);
        self.tags.clear();
        self.versions.clear();
    }

    /// Record `description` as this store's description, at `now`, answering whether that
    /// CHANGED the record.
    ///
    /// A change leaves the store `UPDATING` until the transition the clock owes falls due a
    /// [`SETTLE_DELAY`] later; an update that asks for the description the store already
    /// carries is no change, so it writes nothing and owes no transition — the rule
    /// [`write_supplied`] states for every update of this service.
    pub fn set_description(&mut self, description: Option<String>, now: SystemTime) -> bool {
        if !write_supplied(&mut self.description, description.map(Some)) {
            return false;
        }
        self.updating_until = Some(now + SETTLE_DELAY);
        true
    }

    /// The modelled `ContextStore` for this record, as of `now`.
    pub fn to_shape(&self, now: SystemTime) -> ContextStore {
        self.to_shape_with_state(self.state_at(now))
    }

    /// The modelled `ContextStore` for this record, forcing `state` — the form
    /// [`Self::to_shape`] renders the state it computed through.
    pub fn to_shape_with_state(&self, state: &str) -> ContextStore {
        ContextStore {
            global_network_id: Some(self.global_network_id.clone()),
            context_store_id: Some(self.id.clone()),
            context_store_arn: Some(self.arn.clone()),
            description: self.description.clone(),
            created_at: Some(epoch_seconds(self.created_at)),
            state: Some(state.to_string()),
            tags: Some(self.tags.clone()),
        }
    }

    /// The entries the version `version_id` named, where `current` is the entry set this store
    /// reports now, or `None` when this store has issued no such version.
    ///
    /// The CURRENT version is one of them: its id is the digest of `current`
    /// ([`context_version_id`]), so a client that has just read the entries is answered from
    /// those entries. Every other version is one this store RECORDED before a change its own
    /// operations made to what it observes ([`Self::versions`]), which is what keeps the
    /// version a client read before that change readable afterwards.
    pub fn entries_of_version<'a>(
        &'a self,
        version_id: &str,
        current: &'a [ContextEntryRecord],
    ) -> Option<&'a [ContextEntryRecord]> {
        if version_id == context_version_id(current) {
            return Some(current);
        }
        self.versions
            .iter()
            .find(|version| version.id == version_id)
            .map(|version| version.entries.as_slice())
    }

    /// The changes between the version `from_version_id` names and the entry set `current`
    /// is, or `None` when this store has issued no such version.
    ///
    /// The CURRENT version has no change to report: a client that reads its entries and asks
    /// straight away what changed since is answered an empty list rather than a refusal. The
    /// diff against any other version is the entries `current` has gained
    /// ([`CONTEXT_CHANGE_ADDED`]) and those it has lost ([`CONTEXT_CHANGE_REMOVED`]) — which
    /// is what the two values `ContextChangeType` carries describe.
    pub fn changes_since(
        &self,
        from_version_id: &str,
        current: &[ContextEntryRecord],
    ) -> Option<Vec<(&'static str, ContextEntryRecord)>> {
        let held = self.entries_of_version(from_version_id, current)?;
        let mut changes: Vec<(&'static str, ContextEntryRecord)> = current
            .iter()
            .filter(|entry| !held.contains(entry))
            .map(|entry| (CONTEXT_CHANGE_ADDED, entry.clone()))
            .collect();
        changes.extend(
            held.iter()
                .filter(|entry| !current.contains(entry))
                .map(|entry| (CONTEXT_CHANGE_REMOVED, entry.clone())),
        );
        Some(changes)
    }
}

/// One version of a context store's context entries: the id that version is named by and
/// the entries it held, so a later `ListContextChanges` can say what has changed since.
#[derive(Debug, Clone)]
pub struct ContextVersionRecord {
    /// The version's id, which is [`context_version_id`] of its entries.
    pub id: String,
    /// The entries the store reported at that version.
    pub entries: Vec<ContextEntryRecord>,
}

/// A stored association between a context store and one transit gateway.
///
/// The pair IS its identity ([`context_store_association_key`]) — the modelled shape carries
/// no id — and a transit gateway "can't be associated with more than one context store"
/// (`smithy_query query="doc" shape="AssociateContextStore"`), which is a rule over the
/// whole store rather than over one key.
#[derive(Debug, Clone)]
pub struct ContextStoreAssociationRecord {
    pub context_store_id: String,
    pub transit_gateway_arn: String,
    pub created_at: SystemTime,
    /// The instant the `ASSOCIATING` -> `ASSOCIATED` transition the clock owes becomes due.
    pub associated_at: SystemTime,
}

impl ContextStoreAssociationRecord {
    /// This association's state as of `now`: [`ASSOCIATION_STATE_ASSOCIATING`] until the
    /// transition the clock owes falls due and [`ASSOCIATION_STATE_ASSOCIATED`] after it.
    pub fn state_at(&self, now: SystemTime) -> &'static str {
        if now >= self.associated_at {
            ASSOCIATION_STATE_ASSOCIATED
        } else {
            ASSOCIATION_STATE_ASSOCIATING
        }
    }

    /// The modelled `ContextStoreAssociation` for this record, as of `now`.
    pub fn to_shape(&self, now: SystemTime) -> ContextStoreAssociation {
        self.to_shape_with_state(self.state_at(now))
    }

    /// The modelled `ContextStoreAssociation` for this record, forcing `state` — used by
    /// `DisassociateContextStore`, which reports the association it just removed as
    /// [`ASSOCIATION_STATE_DISASSOCIATING`].
    pub fn to_shape_with_state(&self, state: &str) -> ContextStoreAssociation {
        ContextStoreAssociation {
            context_store_id: Some(self.context_store_id.clone()),
            transit_gateway_arn: Some(self.transit_gateway_arn.clone()),
            created_at: Some(epoch_seconds(self.created_at)),
            state: Some(state.to_string()),
        }
    }
}

/// The key the association store holds one association under: the context store, then the
/// transit gateway's ARN, so one store's associations are a contiguous run of the map
/// ordered by that ARN and a pagination token can name an offset into it.
pub fn context_store_association_key(context_store_id: &str, transit_gateway_arn: &str) -> String {
    format!("{context_store_id}/{transit_gateway_arn}")
}

/// How AWS names ONE association between a context store and a transit gateway where that
/// association is the SUBJECT of a refusal: the store it is addressed through, then the
/// gateway it ties to that store.
///
/// The association carries no id of its own ([`context_store_association_key`]), so the pair
/// is what a refusal about it has to name; the recorded refusals of a repeat associate and of
/// a read of an association that is gone both lead with this phrase and differ only in what
/// they say about it.
fn association_subject(context_store_id: &str, transit_gateway_arn: &str) -> String {
    format!("Association {context_store_id} to {transit_gateway_arn}")
}

/// The modelled `ValidationException` (HTTP 400) an associate answers when the store /
/// gateway pair it names is one this service ALREADY holds.
///
/// The pair IS the association's identity, so a second associate of the same pair has no
/// association left to create and is refused rather than answered with the stored one: a
/// caller told its request succeeded would believe it had just made the tie. The refusal is a
/// failure of the request against stored state rather than of one member's value, so it
/// carries [`VALIDATION_REASON_OTHER`] and no `Fields` entry, the envelope every
/// request-against-state refusal of this service carries ([`dependents_block_delete`]).
pub fn context_store_association_exists(
    context_store_id: &str,
    transit_gateway_arn: &str,
) -> ValidationException {
    ValidationException {
        message: format!(
            "{} already exists.",
            association_subject(context_store_id, transit_gateway_arn)
        ),
        reason: Some(VALIDATION_REASON_OTHER.to_string()),
        reason_code: None,
        fields: None,
    }
}

/// The modelled `ResourceNotFoundException` (HTTP 404) an operation addressed AT one
/// association answers when the store / gateway pair holds none — one never made, one already
/// removed, or one made against a different store.
///
/// The prose names the association the refusal is about rather than the service-wide
/// [`RESOURCE_NOT_FOUND_MESSAGE`]: a caller looping over several gateways is otherwise
/// answered the same sentence for every one of them. `ResourceId` stays the pair
/// ([`context_store_association_key`]) and `ResourceType` this kind, as the shape requires.
pub fn context_store_association_not_found(
    context_store_id: &str,
    transit_gateway_arn: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: deleted_or_missing(&association_subject(
            context_store_id,
            transit_gateway_arn,
        )),
        resource_id: context_store_association_key(context_store_id, transit_gateway_arn),
        resource_type: CONTEXT_STORE_ASSOCIATION_KIND.to_string(),
        context: None,
    }
}

/// The modelled `ValidationException` (HTTP 400) an operation addressed at a context store
/// answers when the store EXISTS but its lifecycle state cannot serve the call.
///
/// Every operation that changes a store or reads what it observes documents the same
/// precondition — "the context store must be in the AVAILABLE state" (`smithy_query
/// query="doc" shape="UpdateContextStore,DeleteContextStore,AssociateContextStore,
/// ListContexts"`) — and a store whose delete has been accepted can never satisfy it again
/// ([`ContextStoreRecord::is_deleted`]): the record is still there, so the refusal is about
/// its STATE and not about a resource that cannot be found, and no retry will clear it, so it
/// is a validation failure of the request against the stored store rather than this service's
/// retryable conflict. A store that is merely settling a create or a change is refused the
/// other way, by the operation's own concurrent-state answer, because the very same call
/// succeeds once the transition the clock owes it falls due.
///
/// The prose names the store the request addressed, with [`CONTEXT_STORE_SUBJECT`] ahead of
/// the id, and carries no `Fields` entry: the member's value is a store this service really
/// holds, so no input field is at fault. `Reason` is [`VALIDATION_REASON_OTHER`], the
/// envelope every request-against-state refusal of this service carries
/// ([`dependents_block_delete`]).
pub fn context_store_invalid_state(context_store_id: &str) -> ValidationException {
    ValidationException {
        message: format!("{CONTEXT_STORE_SUBJECT} {context_store_id} is in invalid state."),
        reason: Some(VALIDATION_REASON_OTHER.to_string()),
        reason_code: None,
        fields: None,
    }
}

/// The modelled `ValidationException` (HTTP 400) a `DeleteContextStore` answers while the
/// store still holds associations, naming every transit gateway still tied to it, or `None`
/// when nothing is tied to it at all.
///
/// "You must disassociate all transit gateways from the context store before you can delete
/// it" (`smithy_query query="doc" shape="DeleteContextStore"`), and the caller's remedy is to
/// disassociate exactly those gateways — so the refusal LISTS them, read from this service's
/// own state, rather than only saying that something is associated. The envelope is the one
/// [`dependents_block_delete`] builds: [`VALIDATION_REASON_OTHER`] and no `Fields` entry,
/// because no input member is at fault.
pub fn context_store_associations_block_delete(
    transit_gateway_arns: &[String],
) -> Option<ValidationException> {
    if transit_gateway_arns.is_empty() {
        return None;
    }
    Some(ValidationException {
        message: format!(
            "{CONTEXT_STORE_SUBJECT} has undeleted associations: {}.",
            transit_gateway_arns.join(", ")
        ),
        reason: Some(VALIDATION_REASON_OTHER.to_string()),
        reason_code: None,
        fields: None,
    })
}

/// The modelled `ResourceNotFoundException` (HTTP 404) a read that DIFFS two versions of a
/// store's context entries answers when this service holds no context data for that store at
/// all.
///
/// A diff needs a baseline to measure against: where the store has never held a context entry
/// there is no context data to compare, which is a different answer from "nothing changed
/// between these two versions" — the one a client diffing versions must be able to tell apart.
/// The prose names the store the request addressed (no trailing stop, as recorded), and
/// `ResourceId` / `ResourceType` carry it as the missing resource.
pub fn no_contexts_found(context_store_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("No contexts found for context store: {context_store_id}"),
        resource_id: context_store_id.to_string(),
        resource_type: CONTEXT_STORE_KIND.to_string(),
        context: None,
    }
}

/// One context entry a store reports: the members of the modelled `ContextEntry`
/// (`smithy_query shape=ContextEntry`) as this service computes them.
///
/// A record rather than the generated shape because entries are COMPARED — the changes
/// between two versions of a store's entries are the set difference
/// ([`ContextStoreRecord::changes_since`]) — and the generated shape carries no `PartialEq`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContextEntryRecord {
    /// `ContextId`: the id of the ENTRY, which is the store it belongs to and the resource
    /// it describes — the one pair that names this entry and no other.
    pub context_id: String,
    /// `ContextType`, e.g. [`CONTEXT_TYPE_ATTACHMENT`].
    pub context_type: &'static str,
    /// `PublicId`: "the ID of the resource, for example a security group ID, subnet ID, or
    /// transit gateway attachment ID" (`smithy_query query="doc" shape="ContextEntry"
    /// member="PublicId"`).
    pub public_id: String,
    /// `Region`: the Amazon Web Services Region the resource is in.
    pub region: String,
    /// `AttachmentType`, which "Network Manager returns only when the context type is
    /// `Attachment`" (`smithy_query query="doc" shape="ContextEntry"
    /// member="AttachmentType"`).
    pub attachment_type: Option<&'static str>,
}

impl ContextEntryRecord {
    /// The modelled `ContextEntry` for this record.
    ///
    /// `SegmentType` and `AvailabilityZone` stay absent: Network Manager "returns this value
    /// only when the context type is `SegmentId`" and "only when the context type is
    /// `Subnet`" respectively (`smithy_query query="doc" shape="ContextEntry"
    /// member="SegmentType"`), and every entry this service computes describes an attachment.
    pub fn to_shape(&self) -> ContextEntry {
        ContextEntry {
            context_id: Some(self.context_id.clone()),
            context_type: Some(self.context_type.to_string()),
            segment_type: None,
            public_id: Some(self.public_id.clone()),
            region: Some(self.region.clone()),
            availability_zone: None,
            attachment_type: self.attachment_type.map(str::to_string),
        }
    }
}

/// The id of the version `entries` ARE: a digest of the entries themselves, so the id a read
/// reports is a function of what it reported and of nothing else.
///
/// Two reads of an unchanged entry set therefore answer the SAME version id without anything
/// being stored between them, and a set that has gained or lost an entry answers a different
/// one — which is what makes the id a client hands to `ListContextChanges` name the entries
/// it was answered. The digest is taken over the canonical text of each entry's members, so
/// the id depends on the entries and not on the order a walk of the store happened to
/// produce them in.
pub fn context_version_id(entries: &[ContextEntryRecord]) -> String {
    use ::sha2::{Digest, Sha256};

    let mut canonical: Vec<String> = entries
        .iter()
        .map(|entry| {
            format!(
                "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                entry.context_id,
                entry.context_type,
                entry.public_id,
                entry.region,
                entry.attachment_type.unwrap_or_default()
            )
        })
        .collect();
    canonical.sort();
    let mut digest = Sha256::new();
    for line in canonical {
        digest.update(line.as_bytes());
        digest.update(*b"\n");
    }
    ::hex::encode(digest.finalize())
}

impl ComAmazonawsNetworkmanagerNetworkmanagerState {
    /// The context store `context_store_id` as a reader of it sees it as of `now`, or `None`
    /// where this service holds none under that id — a store whose retention has run out
    /// ([`ContextStoreRecord::is_readable`]) included, since nothing reaches that record any
    /// more.
    pub fn readable_context_store(
        &self,
        context_store_id: &str,
        now: SystemTime,
    ) -> Option<&ContextStoreRecord> {
        self.context_stores
            .get(context_store_id)
            .filter(|record| record.is_readable(now))
    }

    /// The same record for WRITING: the one mapping [`Self::readable_context_store`] reads
    /// through, so a write and a read resolve the same store for the same id.
    pub fn readable_context_store_mut(
        &mut self,
        context_store_id: &str,
        now: SystemTime,
    ) -> Option<&mut ContextStoreRecord> {
        self.context_stores
            .get_mut(context_store_id)
            .filter(|record| record.is_readable(now))
    }

    /// Forget every context-store record no reader can reach any more as of `now`: a deleted
    /// store stays readable for [`DELETED_CONTEXT_STORE_RETENTION`] and nothing can reach it
    /// after that, so its record and the associations tying transit gateways to it are
    /// dropped.
    ///
    /// This is what keeps [`Self::context_stores`] bounded by
    /// [`MAX_CONTEXT_STORES_PER_GLOBAL_NETWORK`] per global network plus one retention window
    /// of deletes: every record past it is gone, so a caller repeating a create and a delete
    /// cannot grow the map without end.
    ///
    /// Called by every WRITE of this slice and by no read: every reader filters an
    /// unreachable record out instead ([`Self::readable_context_store`]), so what a reader
    /// reports never depends on whether some other caller swept first.
    pub fn forget_unreachable_context_store_records(&mut self, now: SystemTime) {
        let expired: Vec<String> = self
            .context_stores
            .iter()
            .filter(|(_, record)| !record.is_readable(now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.untie_context_store(&id);
            self.context_stores.remove(&id);
        }
    }

    /// The context stores this service still holds as LIVE resources: every record whose
    /// delete has not been accepted ([`ContextStoreRecord::is_deleted`]).
    ///
    /// A deleted store stays readable — it is reported by the operations addressed at it and
    /// by the listing — but it holds nothing and occupies nothing: it is no longer one of the
    /// stores its global network HAS, which is what the per-global-network quota counts and
    /// what an idempotent create could answer with.
    pub fn live_context_stores(&self) -> impl Iterator<Item = &ContextStoreRecord> {
        self.context_stores
            .values()
            .filter(|store| !store.is_deleted())
    }

    /// How many LIVE context stores `global_network_id` holds, for the per-global-network
    /// quota: "deleting the store frees the global network to hold another"
    /// ([`MAX_CONTEXT_STORES_PER_GLOBAL_NETWORK`]), so a store that has been deleted is not
    /// one of them even though its record is still read ([`Self::live_context_stores`]).
    pub fn context_store_count_of(&self, global_network_id: &str) -> usize {
        self.live_context_stores()
            .filter(|store| store.global_network_id == global_network_id)
            .count()
    }

    /// How many transit gateways `context_store_id` is associated with, for the
    /// per-store bound.
    pub fn context_store_association_count_of(&self, context_store_id: &str) -> usize {
        self.context_store_associations
            .values()
            .filter(|association| association.context_store_id == context_store_id)
            .count()
    }

    /// The context store, other than `besides`, that `transit_gateway_arn` is already
    /// associated with, or `None` when no other store observes that gateway.
    ///
    /// A transit gateway "can't be associated with more than one context store"
    /// (`smithy_query query="doc" shape="AssociateContextStore"`), so this is what an
    /// associate checks before it stores anything.
    pub fn context_store_observing(
        &self,
        transit_gateway_arn: &str,
        besides: &str,
    ) -> Option<&str> {
        self.context_store_associations
            .values()
            .find(|association| {
                association.transit_gateway_arn == transit_gateway_arn
                    && association.context_store_id != besides
            })
            .map(|association| association.context_store_id.as_str())
    }

    /// The transit gateways `context_store_id` is still associated with, in the order the
    /// association store holds them (by gateway ARN), for a refusal that has to name them.
    pub fn context_store_association_arns_of(&self, context_store_id: &str) -> Vec<String> {
        self.context_store_associations
            .values()
            .filter(|association| association.context_store_id == context_store_id)
            .map(|association| association.transit_gateway_arn.clone())
            .collect()
    }

    /// Whether this service holds any CONTEXT DATA for `context_store_id`: an entry it reports
    /// now, or one a version it still holds reported.
    ///
    /// A store's entries are derived from the transit gateways it observes
    /// ([`Self::context_entries_of`]), and the versions it keeps are the entry sets it
    /// reported before each change to those gateways
    /// ([`ContextStoreRecord::versions`]) — so this is false exactly for a store that has
    /// never held a context entry, which is the store a diff of its versions has no baseline
    /// for ([`no_contexts_found`]). A store whose entries have all gone away still holds the
    /// data the diff reports as removed, so it is true for that one.
    pub fn context_data_held(&self, context_store_id: &str) -> bool {
        self.context_stores
            .get(context_store_id)
            .is_some_and(|store| {
                store
                    .versions
                    .iter()
                    .any(|version| !version.entries.is_empty())
                    || !self.context_entries_of(context_store_id).is_empty()
            })
    }

    /// The context entries the context store `context_store_id` holds, in entry-id order.
    ///
    /// A context store maintains its entries "for the resources connected to the transit
    /// gateways that you associate with it" (`smithy_query query="doc"
    /// shape="CreateContextStore"`), so the entries are a function of the associations the
    /// store holds and of what this service knows those gateways to be connected to.
    ///
    /// What it knows is the attachment Cloud WAN itself leaves on a peered transit gateway:
    /// every transit gateway PEERING of the global network that owns the store holds the id
    /// of that attachment ([`PeeringRecord::transit_gateway_peering_attachment_id`]), which
    /// is a "transit gateway attachment ID" exactly as `ContextEntry$PublicId` describes
    /// one. The subnets and security groups BEHIND such a gateway are resources of Amazon
    /// VPC, of which this service holds no inventory — the position
    /// [`Self::telemetry_resources`] takes for the VPN connections a registered gateway
    /// carries — so an entry is reported for each attachment this service really holds and
    /// for nothing else.
    ///
    /// Nothing is written: every entry is computed from the stored associations and
    /// peerings, so a read of a store's contexts leaves the store as the next caller would
    /// have found it.
    pub fn context_entries_of(&self, context_store_id: &str) -> Vec<ContextEntryRecord> {
        let Some(store) = self.context_stores.get(context_store_id) else {
            return Vec::new();
        };
        let observed: BTreeSet<&str> = self
            .context_store_associations
            .values()
            .filter(|association| association.context_store_id == context_store_id)
            .map(|association| association.transit_gateway_arn.as_str())
            .collect();
        let mut entries: Vec<ContextEntryRecord> = self
            .peerings_of_global_network(&store.global_network_id)
            .filter(|peering| observed.contains(peering.resource_arn.as_str()))
            .map(|peering| ContextEntryRecord {
                context_id: format!(
                    "{context_store_id}/{}",
                    peering.transit_gateway_peering_attachment_id
                ),
                context_type: CONTEXT_TYPE_ATTACHMENT,
                public_id: peering.transit_gateway_peering_attachment_id.clone(),
                region: peering.edge_location.clone(),
                attachment_type: Some(CONTEXT_ATTACHMENT_TYPE_PEERING),
            })
            .collect();
        entries.sort();
        entries
    }

    /// The version the context store `context_store_id` reports NOW: its id and the entries it
    /// names, for a caller about to change what that store observes.
    ///
    /// Nothing is written here — the entries are computed ([`Self::context_entries_of`]) and
    /// the id is their digest — so the caller decides whether to record the version it was
    /// handed, and bounds the history it records it in.
    pub fn context_version_now(&self, context_store_id: &str) -> ContextVersionRecord {
        let entries = self.context_entries_of(context_store_id);
        ContextVersionRecord {
            id: context_version_id(&entries),
            entries,
        }
    }

    /// The versions the context store `context_store_id` has issued and still holds, for
    /// WRITING, or `None` when this service holds no such store.
    ///
    /// Every write of this service that changes which transit gateways a store observes
    /// records the version it took from [`Self::context_version_now`] here first, so the
    /// version a client could have read before that change stays diffable afterwards
    /// ([`ContextStoreRecord::changes_since`]). The caller does the recording, and trims the
    /// history to [`MAX_CONTEXT_VERSIONS_PER_STORE`] as it does, so the bound on that growth
    /// is stated where the growth happens.
    pub fn context_version_history_mut(
        &mut self,
        context_store_id: &str,
    ) -> Option<&mut Vec<ContextVersionRecord>> {
        self.context_stores
            .get_mut(context_store_id)
            .map(|store| &mut store.versions)
    }

    /// Drop everything the context store `context_store_id` holds beside its own record: the
    /// associations tying transit gateways to it, which are addressed only through it and so
    /// are unreachable once it is gone. Answers how many were removed.
    pub fn untie_context_store(&mut self, context_store_id: &str) -> usize {
        let keys: Vec<String> = self
            .context_store_associations
            .iter()
            .filter(|(_, association)| association.context_store_id == context_store_id)
            .map(|(key, _)| key.clone())
            .collect();
        let removed = keys.len();
        for key in keys {
            self.context_store_associations.remove(&key);
        }
        removed
    }
}

/// What the CLOCK does to a deleted context store, driven by a clock the test supplies
/// rather than by waiting: the two states a delete leads through, the retention that bounds
/// how long the record is read, and the sweep that forgets it afterwards.
#[cfg(test)]
mod tests {
    use super::*;

    /// A store created at `created` and settled a [`SETTLE_DELAY`] later, carrying a tag and
    /// one context version, so what a delete releases can be observed.
    fn stored(id: &str, created: SystemTime) -> ContextStoreRecord {
        ContextStoreRecord {
            arn: ComAmazonawsNetworkmanagerNetworkmanagerState::resource_arn(
                CONTEXT_STORE_KIND,
                id,
            ),
            id: id.to_string(),
            global_network_id: "global-network-0123456789abcdef1".to_string(),
            description: Some("stored".to_string()),
            created_at: created,
            available_at: created + SETTLE_DELAY,
            updating_until: None,
            deleted_at: None,
            client_token: None,
            tags: vec![Tag {
                key: Some("Name".to_string()),
                value: Some("stored".to_string()),
            }],
            versions: vec![ContextVersionRecord {
                id: context_version_id(&[]),
                entries: Vec::new(),
            }],
        }
    }

    #[test]
    fn a_delete_releases_what_the_store_held_and_keeps_what_identifies_it() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut record = stored("context-store-0123456789abcdef1", created);
        let deleted_at = created + Duration::from_secs(60);
        record.begin_delete(deleted_at);

        assert!(
            record.tags.is_empty() && record.versions.is_empty(),
            "the delete must release the tags and the version history, got {:?} and {:?}",
            record.tags,
            record.versions
        );
        assert_eq!(
            (
                record.id.as_str(),
                record.description.as_deref(),
                record.created_at
            ),
            (
                "context-store-0123456789abcdef1",
                Some("stored"),
                created
            ),
            "the delete must keep what identifies the store, got {record:?}"
        );
    }

    #[test]
    fn a_deleted_store_walks_its_trajectory_and_stops_being_read_past_its_retention() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut record = stored("context-store-0123456789abcdef1", created);
        let deleted_at = created + Duration::from_secs(60);
        record.begin_delete(deleted_at);
        // The states are read at the instant the delete was accepted, either side of each
        // transition the clock owes, and well past the last of them.
        let settles = deleted_at + SETTLE_DELAY;
        let forgotten = settles + DELETED_CONTEXT_STORE_RETENTION;
        let tick = Duration::from_millis(1);
        for (case, now, state, readable) in [
            ("the instant of the delete", deleted_at, STATE_DELETING, true),
            ("just before it settles", settles - tick, STATE_DELETING, true),
            ("the instant it settles", settles, CONTEXT_STORE_STATE_DELETED, true),
            (
                "just before the retention runs out",
                forgotten - tick,
                CONTEXT_STORE_STATE_DELETED,
                true,
            ),
            (
                "the instant the retention runs out",
                forgotten,
                CONTEXT_STORE_STATE_DELETED,
                false,
            ),
            (
                "a day past the retention",
                forgotten + Duration::from_secs(24 * 60 * 60),
                CONTEXT_STORE_STATE_DELETED,
                false,
            ),
        ] {
            assert_eq!(
                (record.state_at(now), record.is_readable(now)),
                (state, readable),
                "case {case:?}: expected {state} and readable {readable}, got {:?} and {:?}",
                record.state_at(now),
                record.is_readable(now)
            );
        }
    }

    #[test]
    fn the_sweep_forgets_a_store_no_reader_can_reach_and_keeps_every_other() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let live = "context-store-0123456789abcdef1";
        let deleted = "context-store-0fedcba987654321";
        let gateway = "arn:aws:ec2:us-west-2:123456789012:transit-gateway/tgw-0123456789abcdef1";

        let mut state = ComAmazonawsNetworkmanagerNetworkmanagerState::default();
        state.context_stores.insert(live.to_string(), stored(live, created));
        let mut gone = stored(deleted, created);
        gone.begin_delete(created + Duration::from_secs(60));
        state.context_stores.insert(deleted.to_string(), gone);
        state.context_store_associations.insert(
            context_store_association_key(deleted, gateway),
            ContextStoreAssociationRecord {
                context_store_id: deleted.to_string(),
                transit_gateway_arn: gateway.to_string(),
                created_at: created,
                associated_at: created + SETTLE_DELAY,
            },
        );

        // Inside the retention window the deleted record is still one a reader reports, so
        // the sweep keeps it; past the window nothing can reach it, so it goes with the
        // associations addressed only through it.
        let within = created + Duration::from_secs(60) + SETTLE_DELAY;
        state.forget_unreachable_context_store_records(within);
        assert_eq!(
            state.context_stores.len(),
            2,
            "a deleted store inside its retention must be kept, got {:?}",
            state.context_stores.keys().collect::<Vec<_>>()
        );

        let past = within + DELETED_CONTEXT_STORE_RETENTION;
        state.forget_unreachable_context_store_records(past);
        assert_eq!(
            (
                state.context_stores.keys().cloned().collect::<Vec<String>>(),
                state.context_store_associations.len()
            ),
            (vec![live.to_string()], 0),
            "past the retention only the live store must be left, got {:?}",
            state.context_stores.keys().collect::<Vec<_>>()
        );
        assert!(
            state.readable_context_store(deleted, past).is_none()
                && state.readable_context_store(live, past).is_some(),
            "the reader and the sweep must agree on what is still there"
        );
    }
}
