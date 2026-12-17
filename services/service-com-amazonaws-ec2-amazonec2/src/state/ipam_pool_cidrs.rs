// SPDX-License-Identifier: CC0-1.0

//! The CIDRs provisioned to an IPAM pool: the store `ProvisionIpamPoolCidr` writes,
//! `GetIpamPoolCidrs` reports and `DeprovisionIpamPoolCidr` takes back.
//!
//! "A CIDR provisioned to an IPAM pool" ([`IpamPoolCidr`]) is a resource of its own — it
//! carries an id, a state and the netmask length it was provisioned with — so it is held in
//! a store of its own, keyed by that id, rather than inside the pool's modelled shape, which
//! has no member for it. The pool it belongs to is held beside the view for the same reason.
//!
//! This is also the store "you cannot delete an IPAM pool if there are allocations in it or
//! CIDRs provisioned to it" (`DeleteIpamPool`) is asked of: every reader of "what is
//! provisioned to this pool" goes through
//! [`ComAmazonawsEc2Amazonec2State::ipam_pool_provisioned_cidrs`], which answers these
//! records beside the BYOIP ranges `MoveByoipCidrToIpam` put in the pool, so one pool cannot
//! be judged empty by one path and occupied by another.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every
//! other primitive there.

use super::*;

/// The id prefix an IPAM pool CIDR is minted with, which is also how its own ARN-free id
/// reads on the wire (`IpamPoolCidr$IpamPoolCidrId`).
pub const IPAM_POOL_CIDR_ID_PREFIX: &str = "ipam-pool-cidr";

/// How many lowercase hexadecimal digits an `IpamPoolCidr$IpamPoolCidrId` carries after
/// [`IPAM_POOL_CIDR_ID_PREFIX`].
///
/// A provisioned CIDR is a record INSIDE a pool rather than a resource a request names by id,
/// and IPAM mints the id of such a record as an OPAQUE identifier: the prefix, a hyphen and one
/// run of lowercase hexadecimal digits WIDER than the 8- and 17-digit resource-id forms, of the
/// one width this family of ids takes ([`IPAM_POOL_ALLOCATION_ID_DIGITS`], the width the pool's
/// other inner record — an allocation — is recorded at, so the two cannot drift apart). The
/// digits carry no ordinal a reader could count with or guess the next of, which is what tells
/// an identifier of this family apart from a resource id, so the mint goes through
/// [`ComAmazonawsEc2Amazonec2State::mint_opaque_hex_id`] rather than through the resource-id
/// counter.
pub const IPAM_POOL_CIDR_ID_DIGITS: usize = IPAM_POOL_ALLOCATION_ID_DIGITS;

/// A CIDR whose provisioning has been asked for and has not settled yet: the
/// `IpamPoolCidrState` enum's `pending-provision` member
/// (`smithy_query(query="shape",shape="IpamPoolCidrState")`), which is what
/// `ProvisionIpamPoolCidr` answers with.
pub const IPAM_POOL_CIDR_STATE_PENDING_PROVISION: &str = "pending-provision";

/// A CIDR whose provisioning has settled: the `IpamPoolCidrState` enum's `provisioned`
/// member, which the clock owes an [`IPAM_POOL_CIDR_STATE_PENDING_PROVISION`] CIDR one
/// [`TRANSITION_DELAY`] after the call that provisioned it.
pub const IPAM_POOL_CIDR_STATE_PROVISIONED: &str = "provisioned";

/// A CIDR whose provisioning settled as a FAILURE: the `IpamPoolCidrState` enum's
/// `failed-provision` member.
///
/// "Details related to why an IPAM pool CIDR FAILED TO BE PROVISIONED"
/// (`IpamPoolCidr$FailureReason`) is the member such a record carries, so work a provision
/// cannot carry out is reported as a settled failure OF THE RANGE rather than as a refusal of
/// the request: the request itself was well formed and was accepted, and what could not be
/// done is the provisioning. The clock owes this state one [`TRANSITION_DELAY`] after the call
/// that asked for it, exactly as it owes [`IPAM_POOL_CIDR_STATE_PROVISIONED`] to a provision
/// that can be carried out.
pub const IPAM_POOL_CIDR_STATE_FAILED_PROVISION: &str = "failed-provision";

/// The `IpamPoolCidrFailureReason$Code` of a provision there was no space for: the
/// `IpamPoolCidrFailureCode` enum's `cidr-not-available` member
/// (`smithy_query(query="shape",shape="IpamPoolCidrFailureCode")`), that catalog's own name
/// for "the range this pool was to be given could not be had".
pub const IPAM_POOL_CIDR_FAILURE_CODE_NOT_AVAILABLE: &str = "cidr-not-available";

/// The `IpamPoolCidrFailureReason$Message` AWS reports beside
/// [`IPAM_POOL_CIDR_FAILURE_CODE_NOT_AVAILABLE`].
///
/// "A message related to why an IPAM pool CIDR failed to be provisioned"
/// (`smithy_query(query="doc",shape="IpamPoolCidrFailureReason",member="Message")`) is wording
/// the SERVICE owns — the model documents the member and not its text, so the sentence below is
/// the one the recorded response for this failure class carries, rather than prose of this
/// crate's: one FIXED sentence with no variable parts at all — it names neither the pool whose
/// space ran out nor the size that was asked for, so nothing of the request or of the store is
/// interpolated into it. A client that tells "no space in the parent pool" apart from the other
/// failures of the catalog by this text reads the same sentence here as from AWS.
pub const IPAM_POOL_CIDR_FAILURE_MESSAGE_NOT_AVAILABLE: &str =
    "A CIDR with this netmask length is not available in the parent pool.";

/// A CIDR whose deprovisioning has been asked for and has not settled yet: the
/// `IpamPoolCidrState` enum's `pending-deprovision` member, which
/// `DeprovisionIpamPoolCidr` answers with.
pub const IPAM_POOL_CIDR_STATE_PENDING_DEPROVISION: &str = "pending-deprovision";

/// A CIDR whose deprovisioning has settled: the `IpamPoolCidrState` enum's `deprovisioned`
/// member, the TERMINAL state of that work.
///
/// The record KEEPS being reported under the `IpamPoolCidrId` the deprovision answered with
/// ([`ComAmazonawsEc2Amazonec2State::materialize_due_ipam_pool_cidr_moves`] writes the state
/// onto it): a terminal state nothing can read is a terminal state nothing can WAIT for, and
/// polling the range's record until its state is no longer a `pending-` one is how a caller
/// finds out that a deprovision has finished. The pool no longer HOLDS the range from the
/// instant the deprovision was asked for ([`ipam_pool_cidr_holds_space`]), so what the record
/// reports from then on is what became of a range the pool has already given back.
pub const IPAM_POOL_CIDR_STATE_DEPROVISIONED: &str = "deprovisioned";

/// A CIDR whose deprovisioning settled as a FAILURE: the `IpamPoolCidrState` enum's
/// `failed-deprovision` member, the other terminal state of that work.
///
/// The range is still the pool's — nothing was given back — so it still holds space
/// ([`ipam_pool_cidr_holds_space`]) and a later call may ask for its release again, exactly as a
/// BYOIP range in its own [`BYOIP_CIDR_STATE_FAILED_DEPROVISION`] may. What the record reports
/// beside the state is WHY ([`ipam_pool_cidr_deprovision_blocked`]).
pub const IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION: &str = "failed-deprovision";

/// The `IpamPoolCidrFailureReason` a deprovision that could not take carries: space is still
/// ASSIGNED out of the range, so the pool cannot give it back.
///
/// "Details related to why an IPAM pool CIDR failed to be provisioned"
/// (`IpamPoolCidr$FailureReason`) is what a SETTLED failure of a pool CIDR reports, whichever
/// direction the work was going in, so a release blocked by an allocation is reported there
/// rather than as a refusal of the request: the request was well formed and was accepted, and
/// what could not be done is the release.
///
/// The sentence is the one EC2 words this OUTCOME with for an address range — "The request to
/// deprovision the address range was not successful. Ensure that all EIPs from the range have
/// been deallocated and try again" (`ByoipCidrState`'s `failed-deprovision`) — read onto what
/// holds an IPAM pool's space, which is an allocation rather than an Elastic IP address. FIXED
/// text with no variable part, the way the other failure sentence of this record is
/// ([`IPAM_POOL_CIDR_FAILURE_MESSAGE_NOT_AVAILABLE`]): WHICH allocations still hold the range is
/// what `GetIpamPoolAllocations` answers, so nothing of the store is interpolated here.
///
/// No `Code`: the published catalog (`IpamPoolCidrFailureCode`, whose members are
/// [`IPAM_POOL_CIDR_FAILURE_CODE_NOT_AVAILABLE`] and `limit-exceeded`) has no member for a
/// release something still holds, and a value outside an enum's members is not one a client can
/// read.
pub fn ipam_pool_cidr_deprovision_blocked() -> IpamPoolCidrFailureReason {
    IpamPoolCidrFailureReason {
        code: None,
        message: Some(
            "The request to deprovision the CIDR was not successful. Ensure that all \
             allocations from the CIDR have been released and try again."
                .to_string(),
        ),
    }
}

/// One CIDR provisioned to one IPAM pool: the modelled [`IpamPoolCidr`] every operation that
/// reports one answers with, the pool it belongs to, and the state move the clock still owes
/// it.
///
/// The pool id and the move are held beside the view rather than on it for the reason the
/// module docs give: the modelled shape carries neither.
#[derive(Debug, Clone)]
pub struct IpamPoolCidrRecord {
    /// The `IpamPoolId` of the pool this CIDR is provisioned to.
    pub ipam_pool_id: String,
    /// The CIDR as every reader of it reports it.
    pub view: IpamPoolCidr,
    /// The state the clock owes this CIDR, if it owes one — `provisioned` after a
    /// provision, `deprovisioned` after a deprovision.
    pub pending: Option<PendingStateMove>,
    /// What the CIDR reports about the failure once the move the clock owes it is a FAILED
    /// one; nothing at all for a move that settles as a success.
    ///
    /// Held beside the view rather than on it because the record carries no failure WHILE the
    /// work is still under way: "details related to why an IPAM pool CIDR failed to be
    /// provisioned" (`IpamPoolCidr$FailureReason`) is what a SETTLED failure reports, so the
    /// reason is applied at the instant the state becomes the failed one
    /// ([`ComAmazonawsEc2Amazonec2State::materialize_due_ipam_pool_cidr_moves`]).
    pub failure_reason_when_due: Option<IpamPoolCidrFailureReason>,
}

/// The failure a provision the pool could not be given a range for settles as: the
/// `IpamPoolCidrFailureCode` member for a range that could not be had, paired with the fixed
/// sentence AWS words that class with.
///
/// The ONE place the pair is built, so the code and the message of this failure class cannot
/// be reported out of step with each other.
pub fn ipam_pool_cidr_not_available() -> IpamPoolCidrFailureReason {
    IpamPoolCidrFailureReason {
        code: Some(IPAM_POOL_CIDR_FAILURE_CODE_NOT_AVAILABLE.to_string()),
        message: Some(IPAM_POOL_CIDR_FAILURE_MESSAGE_NOT_AVAILABLE.to_string()),
    }
}

/// Refuse a provision that asks a TOP-LEVEL pool with no Amazon-provided space for a SIZE
/// instead of a range: HTTP 400 `InvalidParameterValue`.
///
/// "Can be used for provisioning Amazon-provided IPv6 CIDRs to top-level pools and for
/// provisioning CIDRs to pools with source pools. Cannot be used to provision BYOIP CIDRs to
/// top-level pools" (`ProvisionIpamPoolCidrRequest$NetmaskLength`): a size asks the service to
/// CHOOSE the range, which it can only do out of space it already holds — the source pool's,
/// or the Amazon-provided space a public IP source of `amazon` draws on — so a top-level pool
/// with neither has to be given the range itself. One member's value is at fault, which is the
/// class EC2 answers, and the sentence names the POOL the request asked, so a caller
/// provisioning to several pools in one loop can tell which one refused; everything around the
/// id is fixed text.
pub fn netmask_length_without_amazon_space<E>(pool_id: &str) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "The request cannot contain Netmask Length for {}. A top-level pool without amazon \
         PublicIpSource must use an explicit CIDR.",
        echoed_resource_id(pool_id)
    ))
}

/// Whether the range of a CIDR record in `state` has LEFT its pool for good: its deprovision
/// has settled, so the record is a tombstone reporting what became of a range the pool no
/// longer holds.
///
/// Such a record is still reported by every reader of a pool's CIDRs — that is what makes the
/// terminal state observable — but it is not the pool's record of a range any more, so the
/// range can be provisioned to the pool again and a second deprovision of it names nothing:
/// both of those resolve the pool's ranges through
/// [`ComAmazonawsEc2Amazonec2State::ipam_pool_cidr`], which passes a tombstone by.
pub fn ipam_pool_cidr_has_left_pool(state: Option<&str>) -> bool {
    state == Some(IPAM_POOL_CIDR_STATE_DEPROVISIONED)
}

/// Whether a CIDR in `state` still holds space in its pool — whether it is one of the
/// "CIDRs provisioned to it" a `DeleteIpamPool` is refused for.
///
/// A range whose deprovisioning the caller has ALREADY asked for is not: the caller has
/// taken it back, and "to deprovision pool CIDRs, see DeprovisionIpamPoolCidr"
/// (`DeleteIpamPool`) is exactly the step that asking performs, so the pool no longer counts
/// it against a delete. Neither is a range whose provisioning FAILED: nothing was ever given
/// to the pool, so there is no space for it to hold. Everything else does — a range whose
/// RELEASE failed ([`IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION`]) among them: nothing was given
/// back, so the pool holds it still and a later call may ask for its release again.
pub fn ipam_pool_cidr_holds_space(state: Option<&str>) -> bool {
    !matches!(
        state,
        Some(IPAM_POOL_CIDR_STATE_PENDING_DEPROVISION)
            | Some(IPAM_POOL_CIDR_STATE_DEPROVISIONED)
            | Some(IPAM_POOL_CIDR_STATE_FAILED_PROVISION)
    )
}

/// The caller-chosen bytes one stored pool CIDR holds: the range itself, which is the only
/// text the caller chose.
///
/// The fixed [`STORED_RECORD_OVERHEAD_BYTES`] every stored record costs is charged on top by
/// the writer, exactly as [`ipam_policy_payload_bytes`] is charged for a policy.
pub fn ipam_pool_cidr_payload_bytes(view: &IpamPoolCidr) -> usize {
    STORED_RECORD_OVERHEAD_BYTES + view.cidr.as_deref().map_or(0, str::len)
}

/// Spread `value` across all of its bits, so a figure derived from the store's counter reads as
/// an opaque value rather than as a count.
///
/// Every step is invertible — a multiplication by an odd constant and a xor with a shift of
/// the value itself — so this is a BIJECTION of its input: two counter values can never be
/// spread onto one value. Nothing is read off a clock or a random source, so the same sequence
/// of calls derives the same figures.
pub(super) fn spread_counter(value: u64) -> u64 {
    let mut spread = value.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    spread ^= spread >> 30;
    spread = spread.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    spread ^= spread >> 27;
    spread = spread.wrapping_mul(0x94d0_49bb_1331_11eb);
    spread ^ (spread >> 31)
}

impl ComAmazonawsEc2Amazonec2State {
    /// Mint the id one provisioned CIDR is reported by: [`IPAM_POOL_CIDR_ID_PREFIX`] and
    /// [`IPAM_POOL_CIDR_ID_DIGITS`] lowercase hexadecimal digits, the form AWS hands out for
    /// an `IpamPoolCidr$IpamPoolCidrId`.
    ///
    /// The ONE mint of this id, so every stored pool CIDR — a provision that settles as a
    /// success and one that settles as a failure alike — is reported by an id of one form. It
    /// goes through the crate's OPAQUE identifier mint ([`Self::mint_opaque_hex_id`]), the same
    /// one an allocation's id is minted by, so the digits carry no ordinal a reader could count
    /// with and no two provisions of one run share them.
    fn mint_ipam_pool_cidr_id(&mut self) -> String {
        self.mint_opaque_hex_id(IPAM_POOL_CIDR_ID_PREFIX, IPAM_POOL_CIDR_ID_DIGITS)
    }

    /// Whether another IPAM pool CIDR fits inside the store's ceiling
    /// ([`MAX_STORED_RECORDS_PER_STORE`]) — the same contract as
    /// [`Self::has_ipam_pool_capacity`]: a writer asks first and refuses when it answers
    /// `false`, so repeated provisions cannot grow memory without bound.
    pub fn has_ipam_pool_cidr_capacity(&self) -> bool {
        self.ipam_pool_cidrs.len() < MAX_STORED_RECORDS_PER_STORE
    }

    /// The CIDRs provisioned to the pool `pool_id` names, as the records the store holds,
    /// in the one order every reader of them reports: the order of their ids.
    pub fn ipam_pool_cidr_records(&self, pool_id: &str) -> Vec<&IpamPoolCidrRecord> {
        self.ipam_pool_cidrs
            .values()
            .filter(|record| record.ipam_pool_id == pool_id)
            .collect()
    }

    /// The record the pool `pool_id` holds for the range `cidr`, if it holds one.
    ///
    /// One pool holds at most one record per range — a second provision of the same range
    /// would say nothing the first does not — which is what makes this the lookup
    /// `DeprovisionIpamPoolCidr` resolves its `Cidr` through.
    pub fn ipam_pool_cidr(&self, pool_id: &str, cidr: &str) -> Option<&IpamPoolCidrRecord> {
        self.ipam_pool_cidrs.values().find(|record| {
            record.ipam_pool_id == pool_id
                && record.view.cidr.as_deref() == Some(cidr)
                // A record whose deprovision has SETTLED is not the pool's record of that
                // range any more ([`ipam_pool_cidr_has_left_pool`]): it only reports what
                // became of a range the pool gave back, so the range is free to be
                // provisioned again and there is nothing left for a deprovision to take.
                && !ipam_pool_cidr_has_left_pool(record.view.state.as_deref())
        })
    }

    /// Provision `cidr` to the pool `pool_id` names and answer the CIDR as the store then
    /// holds it — `None` when the store is at its ceiling and NOTHING was stored.
    ///
    /// The ONE way a pool CIDR is stored, so the members the SERVICE owns cannot be built two
    /// ways: the id and the `pending-provision` state it starts in are minted here, the way
    /// [`Self::insert_creating_ipam_pool`] mints a pool's, and the netmask length is the
    /// range's own rather than a caller's claim about it. The clock owes the CIDR
    /// `provisioned` one [`TRANSITION_DELAY`] later, which is RECORDED rather than slept for,
    /// so a caller acting straight after the call still sees the transient state.
    ///
    /// A pool created WITHIN another draws this range out of that pool's space, which is "a
    /// CIDR assignment from an IPAM pool to another IPAM pool" ([`IpamPoolAllocation`]) — so
    /// the SOURCE pool is given the allocation that assignment is, through the one writer of
    /// that store ([`Self::allocate_ipam_pool_cidr`]), and the space stops being free of the
    /// source pool at the same instant this range starts being held by this one. Either both
    /// records are stored or neither is: the ceilings are asked for the pair before the first
    /// write.
    pub fn provision_ipam_pool_cidr(
        &mut self,
        pool_id: &str,
        cidr: &str,
        netmask_length: Option<i32>,
    ) -> Option<IpamPoolCidr> {
        let view = IpamPoolCidr {
            cidr: Some(cidr.to_string()),
            state: Some(IPAM_POOL_CIDR_STATE_PENDING_PROVISION.to_string()),
            // "Details related to why an IPAM pool CIDR failed to be provisioned"
            // (`IpamPoolCidr$FailureReason`): nothing has failed, so there is nothing to
            // report about it.
            failure_reason: None,
            ipam_pool_cidr_id: None,
            netmask_length,
        };
        let charge = ipam_pool_cidr_payload_bytes(&view);
        let assignment = self.ipam_pool_assignment_to(pool_id, cidr);
        let assignment_charge = assignment
            .as_ref()
            .map_or(0, |(_, allocation)| ipam_pool_allocation_payload_bytes(allocation));
        if !self.has_ipam_pool_cidr_capacity()
            || self.would_exceed_stored_bytes(charge.saturating_add(assignment_charge))
            || (assignment.is_some() && !self.has_ipam_pool_allocation_capacity())
        {
            return None;
        }
        let cidr_id = self.mint_ipam_pool_cidr_id();
        let mut view = view;
        view.ipam_pool_cidr_id = Some(cidr_id.clone());
        self.add_stored_bytes(charge);
        self.ipam_pool_cidrs.insert(
            cidr_id,
            IpamPoolCidrRecord {
                ipam_pool_id: pool_id.to_string(),
                view: view.clone(),
                pending: Some(PendingStateMove::starting_now(
                    IPAM_POOL_CIDR_STATE_PROVISIONED,
                )),
                // The move this provision owes settles as a SUCCESS, so there is no failure
                // to report when it falls due.
                failure_reason_when_due: None,
            },
        );
        if let Some((source_pool_id, allocation)) = assignment {
            // No `ClientToken` names this allocation: the request that made it names the
            // provisioned RANGE, which is what a replay of it is answered by.
            self.allocate_ipam_pool_cidr(&source_pool_id, None, allocation);
        }
        Some(view)
    }

    /// Record a provision of `cidr` — or of a range of `netmask_length` bits when the request
    /// named a size rather than a range — that the pool CANNOT be given, and answer the CIDR as
    /// the store then holds it; `None` when the store is at its ceiling and NOTHING was stored.
    ///
    /// A provision the pool cannot be given is not something wrong with the REQUEST whenever
    /// what is missing is SPACE rather than a member's value: the space a pool draws on changes
    /// without the caller, so the same call could succeed later without a thing being corrected.
    /// Both shapes of that condition come here — a size no free block of the source pool fits,
    /// and a range outside everything the source pool holds — so the provision is accepted and
    /// the range it would have created settles as a failure: the record starts
    /// [`IPAM_POOL_CIDR_STATE_PENDING_PROVISION`] like any other and the clock owes it
    /// [`IPAM_POOL_CIDR_STATE_FAILED_PROVISION`] with `reason` beside it, rather than
    /// `provisioned`.
    ///
    /// Nothing is assigned out of any pool for it: the range was never given to this pool, so no
    /// source pool gives up space for one and the record holds none
    /// ([`ipam_pool_cidr_holds_space`] reads a settled failure as holding nothing).
    pub fn provision_failing_ipam_pool_cidr(
        &mut self,
        pool_id: &str,
        cidr: Option<&str>,
        netmask_length: Option<i32>,
        reason: IpamPoolCidrFailureReason,
    ) -> Option<IpamPoolCidr> {
        let view = IpamPoolCidr {
            // The range the request NAMED, and nothing at all for a request that named a size
            // instead: no range was then chosen, so the size asked for is the only thing such a
            // record knows about the range it would have held.
            cidr: cidr.map(str::to_string),
            state: Some(IPAM_POOL_CIDR_STATE_PENDING_PROVISION.to_string()),
            // Reported once the failure has SETTLED, which is the move recorded below.
            failure_reason: None,
            ipam_pool_cidr_id: None,
            netmask_length,
        };
        // The message beside the failure is the SERVICE's own wording rather than anything the
        // caller chose, so what this record costs the store's budget of caller-supplied data
        // is what every other pool CIDR record costs — which is also what is refunded when it
        // is removed.
        let charge = ipam_pool_cidr_payload_bytes(&view);
        if !self.has_ipam_pool_cidr_capacity() || self.would_exceed_stored_bytes(charge) {
            return None;
        }
        let cidr_id = self.mint_ipam_pool_cidr_id();
        let mut view = view;
        view.ipam_pool_cidr_id = Some(cidr_id.clone());
        self.add_stored_bytes(charge);
        self.ipam_pool_cidrs.insert(
            cidr_id,
            IpamPoolCidrRecord {
                ipam_pool_id: pool_id.to_string(),
                view: view.clone(),
                pending: Some(PendingStateMove::starting_now(
                    IPAM_POOL_CIDR_STATE_FAILED_PROVISION,
                )),
                failure_reason_when_due: Some(reason),
            },
        );
        Some(view)
    }

    /// The allocation the pool `pool_id` draws on holds for the range `cidr` assigned to that
    /// pool, and the pool holding it — `None` when `pool_id` names a top-level pool, which
    /// draws on no pool at all.
    ///
    /// The one place that assignment is built, so the allocation a provision makes and the one
    /// a deprovision gives back ([`Self::release_ipam_pool_allocation_of`]) name the same
    /// range, resource and pool. What the allocation reports about the resource is the POOL's
    /// own: "the Amazon Web Services Region of the resource" is the Region that pool allocates
    /// in — its locale, or the Region of its IPAM when it has none — and the owner is the
    /// account holding it.
    fn ipam_pool_assignment_to(
        &self,
        pool_id: &str,
        cidr: &str,
    ) -> Option<(String, IpamPoolAllocation)> {
        let pool = self.ipam_pools.get(pool_id)?;
        let source_pool_id = pool.source_ipam_pool_id.clone()?;
        Some((
            source_pool_id,
            IpamPoolAllocation {
                cidr: Some(cidr.to_string()),
                // Minted by the store's one writer of an allocation.
                ipam_pool_allocation_id: None,
                // "A description of the pool allocation"
                // (`IpamPoolAllocation$Description`): nobody described this assignment —
                // provisioning a range to a pool carries no description at all.
                description: None,
                resource_id: Some(pool_id.to_string()),
                resource_type: Some(
                    IPAM_POOL_ALLOCATION_RESOURCE_TYPE_IPAM_POOL.to_string(),
                ),
                resource_region: pool.locale.clone().or_else(|| pool.ipam_region.clone()),
                resource_owner: pool.owner_id.clone(),
                // "The tags for the IPAM pool allocation" (`IpamPoolAllocation$Tags`):
                // nothing tagged this assignment, which no request made.
                tags: None,
            },
        ))
    }

    /// Start deprovisioning the range `cidr` of the pool `pool_id` names, and answer the CIDR
    /// as the store then holds it — `None` when the pool holds no such range.
    ///
    /// "Deprovision a CIDR provisioned from an IPAM pool" is work AWS reports as under way:
    /// the `IpamPoolCidrState` catalog carries both `pending-deprovision` and
    /// `deprovisioned`, so the record is left in the TRANSIENT state with the clock owing it
    /// a terminal one — the same arrangement, on the same clock, as the provision above.
    /// Reaching the terminal state leaves the record READABLE in it
    /// ([`Self::materialize_due_ipam_pool_cidr_moves`]), so a caller polling the range's own
    /// record sees the deprovision settle rather than an id that stops existing.
    ///
    /// WHICH terminal state follows from what is still ASSIGNED out of the range: a pool
    /// cannot give back space something is still drawing from, so a range with an allocation
    /// inside it settles [`IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION`] carrying why
    /// ([`ipam_pool_cidr_deprovision_blocked`]) and the pool keeps it, while a range nothing
    /// holds settles [`IPAM_POOL_CIDR_STATE_DEPROVISIONED`]. The allocations themselves — and
    /// the resources holding them — are left exactly as they are either way: this call releases
    /// nothing a caller did not release.
    ///
    /// A BYOIP address range IPAM manages is provisioned to the pool too
    /// (`ByoipCidr$IpamPoolId`), and it is the pool's record of that range: it stops being
    /// managed by this pool at once, the way `MoveByoipCidrToIpam` put it in at once, and the
    /// range itself is left exactly as it was — it is once again a range the account holds
    /// outside IPAM.
    pub fn deprovision_ipam_pool_cidr(
        &mut self,
        pool_id: &str,
        cidr: &str,
    ) -> Option<IpamPoolCidr> {
        let blocked = !self.ipam_pool_allocations_within(pool_id, cidr).is_empty();
        self.start_ipam_pool_cidr_deprovision(pool_id, cidr, blocked)
    }

    /// The ranges ASSIGNED out of the pool `pool_id` names that sit inside `cidr` — the space
    /// of that range something is still drawing from.
    ///
    /// Read off the ONE store of a pool's allocations ([`Self::ipam_pool_allocation_records`]),
    /// so what blocks a release is exactly what `GetIpamPoolAllocations` reports: an allocation
    /// to a VPC, to a pool created within this one, or to anything else that was given space
    /// out of this range.
    pub fn ipam_pool_allocations_within(&self, pool_id: &str, cidr: &str) -> Vec<String> {
        self.ipam_pool_allocation_records(pool_id)
            .into_iter()
            .filter_map(|record| record.view.cidr.clone())
            .filter(|allocated| cidr_block_contains_block(cidr, allocated))
            .collect()
    }

    /// The write behind [`Self::deprovision_ipam_pool_cidr`], with the outcome of the release
    /// already decided: `blocked` says that space is still assigned out of the range, so the
    /// move the clock owes it is the failed one.
    ///
    /// Separate from the decision so a CASCADE ([`Self::deprovision_ipam_pool_cidrs`]) — which
    /// deletes the allocations along with the pool, so nothing is left drawing from the range —
    /// takes its ranges back through this one writer without being blocked by the allocations
    /// it is itself removing.
    ///
    /// A range leaving a pool created WITHIN another is space that pool no longer holds, so the
    /// allocation the source pool held for it goes back
    /// ([`Self::release_ipam_pool_allocation_of`]) — at this instant rather than when the
    /// deprovision settles, because a `pending-deprovision` range already holds no space
    /// ([`ipam_pool_cidr_holds_space`]). A release that is going to FAIL gives nothing back:
    /// the range never leaves the pool, so the source pool never has it again.
    pub(super) fn start_ipam_pool_cidr_deprovision(
        &mut self,
        pool_id: &str,
        cidr: &str,
        blocked: bool,
    ) -> Option<IpamPoolCidr> {
        let held = self
            .ipam_pool_cidr(pool_id, cidr)
            .and_then(|record| record.view.ipam_pool_cidr_id.clone());
        if let Some(cidr_id) = held {
            let view = {
                let record = self.ipam_pool_cidrs.get_mut(&cidr_id)?;
                record.view.state =
                    Some(IPAM_POOL_CIDR_STATE_PENDING_DEPROVISION.to_string());
                record.pending = Some(PendingStateMove::starting_now(if blocked {
                    IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION
                } else {
                    IPAM_POOL_CIDR_STATE_DEPROVISIONED
                }));
                // Reported at the instant the failed state is, the way the failure of a
                // provision is ([`Self::materialize_due_ipam_pool_cidr_moves`]).
                record.failure_reason_when_due =
                    blocked.then(ipam_pool_cidr_deprovision_blocked);
                record.view.clone()
            };
            if !blocked {
                if let Some(source_pool_id) = self
                    .ipam_pools
                    .get(pool_id)
                    .and_then(|pool| pool.source_ipam_pool_id.clone())
                {
                    self.release_ipam_pool_allocation_of(&source_pool_id, pool_id, cidr);
                }
            }
            return Some(view);
        }
        let byoip = self.byoip_cidrs.get_mut(cidr)?;
        if byoip.byoip_cidr.ipam_pool_id.as_deref() != Some(pool_id) {
            return None;
        }
        byoip.byoip_cidr.ipam_pool_id = None;
        byoip.byoip_cidr.pool_id = None;
        Some(IpamPoolCidr {
            cidr: Some(cidr.to_string()),
            state: Some(IPAM_POOL_CIDR_STATE_DEPROVISIONED.to_string()),
            failure_reason: None,
            // A BYOIP range is held by its range rather than by an id of this store, so
            // there is no `IpamPoolCidrId` to report for it.
            ipam_pool_cidr_id: None,
            netmask_length: cidr_block_prefix_length(cidr).and_then(|length| i32::try_from(length).ok()),
        })
    }

    /// Remove every CIDR record of the pool `pool_id` names, giving the bytes they held back
    /// to the store's budget.
    ///
    /// A record names its pool for as long as it is stored, so a pool that LEAVES the store
    /// takes its records with it rather than leaving rows naming a pool nothing resolves.
    pub(super) fn remove_ipam_pool_cidrs(&mut self, pool_id: &str) {
        let doomed: Vec<String> = self
            .ipam_pool_cidrs
            .iter()
            .filter(|(_, record)| record.ipam_pool_id == pool_id)
            .map(|(cidr_id, _)| cidr_id.clone())
            .collect();
        for cidr_id in doomed {
            if let Some(record) = self.ipam_pool_cidrs.remove(&cidr_id) {
                self.release_stored_bytes(ipam_pool_cidr_payload_bytes(&record.view));
            }
        }
    }

    /// Apply the state moves the clock owes the stored pool CIDRs, as of `now`.
    ///
    /// A `pending-provision` range is `provisioned` once its own instant has passed — or
    /// `failed-provision`, carrying the reason recorded for it, when the work it asked for
    /// could not be carried out ([`Self::provision_failing_ipam_pool_cidr`]) — and a
    /// `pending-deprovision` one is `deprovisioned` at its instant, or
    /// [`IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION`] carrying the reason recorded for it when
    /// space was still assigned out of the range: either way a terminal state a caller polling
    /// that record waits for. All of
    /// them are owed whether or not anybody called, which is why they are applied from
    /// [`Self::materialize_due_transitions`], its one caller, before anything reads the
    /// store.
    pub(super) fn materialize_due_ipam_pool_cidr_moves(&mut self, now: Instant) {
        for record in self.ipam_pool_cidrs.values_mut() {
            let Some(due) = record
                .pending
                .as_ref()
                .and_then(|pending| pending.due_by(now))
            else {
                continue;
            };
            record.view.state = Some(due.to_string());
            // "Details related to why an IPAM pool CIDR failed to be provisioned"
            // (`IpamPoolCidr$FailureReason`): the reason is part of the SETTLED failure, so it
            // starts being reported at the instant the failed state does.
            record.view.failure_reason = record.failure_reason_when_due.take();
            record.pending = None;
        }
    }
}
