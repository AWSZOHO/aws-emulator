// SPDX-License-Identifier: CC0-1.0

//! The sentences a call that addressed a gateway no account holds is refused with.
//!
//! The service states that one absence in a wording of its own per operation
//! family — the read, the update, and the two capability operations — so they live
//! together here rather than each inside the handler that raises one.

/// The message a READ of an absent gateway is refused with: the id that resolved
/// to nothing, and the service's guidance to check it.
///
/// A gateway's `gatewayId` is modelled as a plain `ID`, so the only identifier a
/// refusal can name is the id the request path carried.
pub fn gateway_not_found_message(gateway_id: &str) -> String {
    format!(
        "No gateway with ID {gateway_id} was found. Please verify that you supplied the correct \
         gateway ID and try again."
    )
}

/// The message an UPDATE of an absent gateway is refused with. The service words
/// this one differently from the read above ([`gateway_not_found_message`]), so
/// the two are kept as the two sentences they are rather than collapsed into one.
pub fn gateway_not_found_for_update_message(gateway_id: &str) -> String {
    format!(
        "A gateway with ID {gateway_id} could not be found. Please verify you supplied the \
         correct gateway ID and try again."
    )
}

/// The message a call addressing one CAPABILITY of a gateway is refused with when
/// no gateway holds the id it named.
///
/// The capability operations resolve the gateway by looking it up among the
/// gateways the ACCOUNT holds, and state the absence of that account-qualified
/// gateway: the account the lookup ran in and the id the request path carried,
/// joined by `_`, which is how this family of the service names one gateway.
///
/// The account is the one every ARN this emulator mints carries, so a refusal and
/// the gateways a caller can see agree about which account is being addressed. One
/// place, so the read of a capability and the write of one cannot word the same
/// absence two ways.
pub fn gateway_not_found_for_capability_message(gateway_id: &str) -> String {
    let account = ::engine::EMULATOR_ACCOUNT_ID;
    format!("The given Gateway {account}_{gateway_id} doesn't exist during list")
}
