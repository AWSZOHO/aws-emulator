// SPDX-License-Identifier: CC0-1.0

//! TUNNEL ENDPOINT MAINTENANCE of a Site-to-Site VPN connection: what one tunnel reports about
//! the maintenance of the endpoint behind it, and the one write path that replaces that
//! endpoint.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there. MAKING a connection and its tunnels lives in `vpn_connection_creation`, what
//! a tunnel has negotiated in `vpn_tunnel_status`, and the connection record itself and its
//! states in `nat_gateways_and_vpn_connections`.
//!
//! Amazon Web Services plans the maintenance of a tunnel endpoint itself and offers it to the
//! account before applying it, which is what "verify existence of a pending maintenance"
//! (`MaintenanceDetails$PendingMaintenance`) reports. NOTHING in this emulator plans maintenance
//! on anything, the same reasoning the scheduled events of an instance are reported under, so no
//! tunnel of this store has maintenance waiting for it and no instant exists at which one would
//! be automatically applied (`MaintenanceDetails$MaintenanceAutoAppliedAfter`).
//!
//! What a tunnel of this store DOES carry is the instant its endpoint was last replaced, because
//! that is a write a caller asked for rather than something a clock produced: replacing a tunnel
//! endpoint is applying maintenance to it, so the instant the replacement was asked for is the
//! "timestamp of last applied maintenance" (`MaintenanceDetails$LastMaintenanceApplied`) the
//! tunnel reports from then on. A tunnel nothing has replaced has never had maintenance applied
//! and reports none.

use super::*;
use crate::ops::types::MaintenanceDetails;

/// What `MaintenanceDetails$PendingMaintenance` reports for a tunnel with no maintenance waiting
/// to be applied to it.
///
/// The member is a plain string in the model (`smithy_query(query="shape",
/// shape="MaintenanceDetails")`), and the Amazon Web Services Site-to-Site VPN User Guide's
/// tunnel endpoint replacement walk-through is what publishes the two values it takes:
/// `Available` for a tunnel that has maintenance to apply, and this one for a tunnel that has
/// none. Nothing in this emulator plans maintenance, so this is the value every tunnel of this
/// store reports.
pub const PENDING_MAINTENANCE_NOT_AVAILABLE: &str = "NotAvailable";

/// What one tunnel reports about the maintenance of the endpoint behind it.
impl VpnConnectionRecord {
    /// "Details for Site-to-Site VPN tunnel endpoint maintenance events"
    /// (`MaintenanceDetails`) of the tunnel of this connection addressed `outside_ip_address`.
    ///
    /// The ONE reading of a tunnel's maintenance, so the operation that reports it and the
    /// operation that applies it cannot disagree about one tunnel. Read it for a tunnel this
    /// connection actually has ([`VpnConnectionRecord::tunnel`]): an address no tunnel of it
    /// reports at is a refusal the caller answers, not a tunnel with empty details.
    pub fn tunnel_maintenance_details(&self, outside_ip_address: &str) -> MaintenanceDetails {
        MaintenanceDetails {
            pending_maintenance: Some(PENDING_MAINTENANCE_NOT_AVAILABLE.to_string()),
            // "The timestamp after which Amazon Web Services will automatically apply
            // maintenance": the instant a maintenance that is WAITING would be applied at, which
            // a tunnel with none waiting has no value for.
            maintenance_auto_applied_after: None,
            last_maintenance_applied: self
                .maintenance_applied
                .get(outside_ip_address)
                .copied()
                .map(system_time_to_date_time),
        }
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// Replace the endpoint of the tunnel of `vpn_connection_id` addressed `outside_ip_address`,
    /// and answer the instant the maintenance that replacement applies was applied at — `None`
    /// when this account holds no such connection or it has no tunnel reporting at that address,
    /// in which case nothing was written.
    ///
    /// The ONE write path for a tunnel endpoint replacement. What it moves is the maintenance
    /// the tunnel reports and nothing else: the tunnel keeps the outside address it is named by,
    /// every option it is running with and the certificate its endpoint presents, so the
    /// connection's configuration document describes it unchanged, and its telemetry keeps the
    /// status and the instant it last changed — that instant is "updated when changes in IKE
    /// (Phase 1), IPSec (Phase 2), or BGP status are detected" (`VgwTelemetry$LastStatusChange`),
    /// and a tunnel that was already reporting a status reports the same one after its endpoint
    /// is replaced. Replacing the same tunnel again moves the instant forward, which is what
    /// makes it the LAST maintenance applied rather than the first.
    pub fn replace_vpn_tunnel_endpoint(
        &mut self,
        vpn_connection_id: &str,
        outside_ip_address: &str,
    ) -> Option<SystemTime> {
        let record = self.vpn_connections.get_mut(vpn_connection_id)?;
        record.tunnel(outside_ip_address)?;
        let applied_at = SystemTime::now();
        record
            .maintenance_applied
            .insert(outside_ip_address.to_string(), applied_at);
        Some(applied_at)
    }
}
