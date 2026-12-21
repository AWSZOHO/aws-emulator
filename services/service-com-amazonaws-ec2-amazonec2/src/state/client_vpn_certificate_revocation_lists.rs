// SPDX-License-Identifier: CC0-1.0

//! The CLIENT CERTIFICATE REVOCATION LIST of a Client VPN endpoint: the store it lives in, the
//! status codes one moves through, the bound on the file it carries, and the writer an import
//! calls.
//!
//! A submodule of [`crate::state`] beside [`super::client_vpn`], which holds the endpoints
//! themselves, and beside [`super::client_vpn_authorization_policies`], which holds their one
//! authorization policy: "Uploading a client certificate revocation list overwrites the
//! existing client certificate revocation list"
//! (`ImportClientVpnClientCertificateRevocationList`), so the revocation list is ONE record per
//! endpoint, keyed by the `ClientVpnEndpointId` both operations that act on one name it by.
//! Everything here is re-exported by `crate::state`, so a handler reaches it as
//! `crate::state::client_vpn_certificate_revocation_list` exactly as it reaches the helpers of
//! the module root.
//!
//! The store itself is a field of [`ComAmazonawsEc2Amazonec2State`]
//! (`client_vpn_certificate_revocation_lists`), because the state struct is one struct; it is
//! only the code that reads and writes it that lives here.

use super::*;

/// "pending" — a `ClientCertificateRevocationListStatusCode` member
/// (`smithy_query(query="shape",shape="ClientCertificateRevocationListStatusCode")`), the state
/// an import leaves the uploaded list in: the endpoint has it, and has not applied it yet.
pub const CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_PENDING: &str = "pending";

/// "active" — the other member of that value set, the state the clock owes a `pending`
/// revocation list one [`TRANSITION_DELAY`] later through
/// [`ComAmazonawsEc2Amazonec2State::materialize_due_transitions`].
pub const CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_ACTIVE: &str = "active";

/// How many bytes of certificate revocation list one Client VPN endpoint may carry.
///
/// CHOSEN: `ImportClientVpnClientCertificateRevocationListRequest$CertificateRevocationList` is
/// a plain `String` with no `@length`
/// (`smithy_query(query="operation",operation="ImportClientVpnClientCertificateRevocationList")`),
/// so the boundary validator cannot refuse an over-long one, and the store keeps the file for
/// as long as the endpoint has a revocation list. A count ceiling is no memory bound on its
/// own, so the file's bytes are charged against the store's byte budget as well
/// ([`client_vpn_certificate_revocation_list_payload_bytes`]). Larger than the bound on an
/// authorization policy document ([`MAX_CLIENT_VPN_AUTHORIZATION_POLICY_DOCUMENT_BYTES`])
/// because a revocation list is a PEM-armoured file that grows with every certificate revoked,
/// rather than one hand-written statement.
pub const MAX_CLIENT_VPN_CERTIFICATE_REVOCATION_LIST_BYTES: usize = 100_000;

/// The one client certificate revocation list of one Client VPN endpoint: the file
/// `ExportClientVpnClientCertificateRevocationList` reports, the status reached so far, and the
/// move the clock may owe it.
///
/// Its own record rather than a modelled shape, because the model declares none: the list is
/// reported by the members of `ExportClientVpnClientCertificateRevocationListResult` and
/// written by those of `ImportClientVpnClientCertificateRevocationListRequest`, and the
/// endpoint it belongs to is the key it is stored under.
#[derive(Debug, Clone)]
pub struct ClientVpnCertificateRevocationListRecord {
    /// "The client certificate revocation list file"
    /// (`ImportClientVpnClientCertificateRevocationListRequest$CertificateRevocationList`) —
    /// stored as the request uploaded it, so a later export reports the same file. Nothing in
    /// this emulator evaluates it: a revocation list is checked against a client's certificate
    /// on the endpoint's own VPN data plane, which no EC2 call reaches.
    pub certificate_revocation_list: String,
    /// "The current state of the client certificate revocation list"
    /// (`ExportClientVpnClientCertificateRevocationListResult$Status`), a
    /// `ClientCertificateRevocationListStatusCode` member.
    pub status: String,
    /// The status the clock owes this list while it is still transient (`pending` -> `active`);
    /// `None` once it has been applied.
    pub pending: Option<PendingStateMove>,
}

/// The caller-chosen bytes one stored revocation list holds: the endpoint it is on and the file
/// itself, on top of the fixed [`STORED_RECORD_OVERHEAD_BYTES`] every stored record costs.
///
/// The ONE definition of that charge, as [`client_vpn_authorization_policy_payload_bytes`] is
/// for a policy: an import charges exactly it, an import that OVERWRITES a list gives back
/// exactly what the overwritten one was charged, and a removal gives back the same number.
pub fn client_vpn_certificate_revocation_list_payload_bytes(
    endpoint_id: &str,
    record: &ClientVpnCertificateRevocationListRecord,
) -> usize {
    STORED_RECORD_OVERHEAD_BYTES
        .saturating_add(endpoint_id.len())
        .saturating_add(record.certificate_revocation_list.len())
}

impl ComAmazonawsEc2Amazonec2State {
    /// Whether another revocation list fits inside the store's ceiling
    /// ([`MAX_STORED_RECORDS_PER_STORE`]), on the contract of [`Self::has_vpc_capacity`]: a
    /// writer asks this BEFORE storing one. An import that overwrites the list an endpoint
    /// already has stores no further record, so it does not have to clear this gate.
    pub fn has_client_vpn_certificate_revocation_list_capacity(&self) -> bool {
        self.client_vpn_certificate_revocation_lists.len() < MAX_STORED_RECORDS_PER_STORE
    }

    /// The client certificate revocation list of the endpoint `endpoint_id` names, or `None`
    /// when that endpoint has none.
    pub fn client_vpn_certificate_revocation_list(
        &self,
        endpoint_id: &str,
    ) -> Option<&ClientVpnCertificateRevocationListRecord> {
        self.client_vpn_certificate_revocation_lists.get(endpoint_id)
    }

    /// Upload the one client certificate revocation list of a Client VPN endpoint and answer the
    /// `ClientCertificateRevocationListStatusCode` the import left it in — or `None` when one of
    /// the store's bounds would be crossed and NOTHING was stored.
    ///
    /// The seam `ImportClientVpnClientCertificateRevocationList` calls. "Uploading a client
    /// certificate revocation list overwrites the existing client certificate revocation list",
    /// so the write REPLACES the list the endpoint holds rather than storing a second one. The
    /// clock owes the list [`CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_ACTIVE`] one
    /// [`TRANSITION_DELAY`] later through [`Self::materialize_due_transitions`]: the span is
    /// never zero, so a caller exporting the list straight after the import that uploaded it
    /// still sees [`CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_PENDING`].
    pub fn import_client_vpn_certificate_revocation_list(
        &mut self,
        endpoint_id: String,
        certificate_revocation_list: String,
    ) -> Option<String> {
        // The bound on the file a list carries, which the handler refuses an over-long one with
        // [`invalid_parameter_value`] before reaching here: enforced AGAIN by the one writer of
        // a list, so no caller of the store can leave a file behind that an export would then
        // report.
        if certificate_revocation_list.len() > MAX_CLIENT_VPN_CERTIFICATE_REVOCATION_LIST_BYTES {
            return None;
        }
        let record = ClientVpnCertificateRevocationListRecord {
            certificate_revocation_list,
            status: CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_PENDING.to_string(),
            pending: Some(PendingStateMove::starting_now(
                CLIENT_CERTIFICATE_REVOCATION_LIST_STATUS_ACTIVE,
            )),
        };
        // What the list being overwritten was charged: its bytes go back as this one's are
        // charged, so uploading one file after another cannot grow the store by more than the
        // largest of them.
        let refund = self
            .client_vpn_certificate_revocation_lists
            .get(&endpoint_id)
            .map_or(0, |held| {
                client_vpn_certificate_revocation_list_payload_bytes(&endpoint_id, held)
            });
        let charge = client_vpn_certificate_revocation_list_payload_bytes(&endpoint_id, &record);
        // A count ceiling only for an endpoint this store holds no list for yet, then the byte
        // budget on the NET change: the file is text the caller chose the length of, so
        // replacing a small list with a large one grows the store by the difference.
        if refund == 0 && !self.has_client_vpn_certificate_revocation_list_capacity() {
            return None;
        }
        if self.would_exceed_stored_bytes_after_refund(charge, refund) {
            return None;
        }
        self.release_stored_bytes(refund);
        self.add_stored_bytes(charge);
        let status = record.status.clone();
        self.client_vpn_certificate_revocation_lists
            .insert(endpoint_id, record);
        Some(status)
    }

    /// Drop the client certificate revocation list of the endpoint `endpoint_id` names, giving
    /// its bytes back to the store's budget.
    ///
    /// What [`Self::delete_client_vpn_endpoint`] calls for the endpoint it is taking down: the
    /// list is a file ON an endpoint rather than a resource of its own, so there is nothing left
    /// for it to revoke access to once the endpoint is going away — exactly as that delete drops
    /// the endpoint's authorization policy
    /// ([`Self::drop_client_vpn_authorization_policy`]).
    pub(crate) fn drop_client_vpn_certificate_revocation_list(&mut self, endpoint_id: &str) {
        if let Some(record) = self
            .client_vpn_certificate_revocation_lists
            .remove(endpoint_id)
        {
            self.release_stored_bytes(client_vpn_certificate_revocation_list_payload_bytes(
                endpoint_id,
                &record,
            ));
        }
    }

    /// Apply the `pending` -> `active` move every revocation list that has reached its due
    /// instant by `now` owes.
    ///
    /// Called by [`Self::materialize_due_transitions`], which is what a reporting operation
    /// calls: the move was owed at its instant whether or not anybody asked, so applying it on a
    /// read changes nothing a later caller would not have seen anyway.
    pub(crate) fn materialize_due_client_vpn_certificate_revocation_lists(
        &mut self,
        now: Instant,
    ) {
        for record in self.client_vpn_certificate_revocation_lists.values_mut() {
            if let Some(code) = record
                .pending
                .as_ref()
                .and_then(|pending| pending.due_by(now))
                .map(str::to_string)
            {
                record.status = code;
                record.pending = None;
            }
        }
    }
}
