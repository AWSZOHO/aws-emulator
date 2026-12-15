// SPDX-License-Identifier: CC0-1.0

//! The RIST port-pair rule: which port a RIST protocol configuration may name.
//!
//! One rule, in one place, for every RIST configuration this service stores — the ones a
//! source endpoint and a destination endpoint carry (`crate::state::endpoints`) and the ones
//! a router input and a router output carry (`crate::state::routers`) — so the refusal a
//! caller reads cannot differ between them.

/// The detail an odd RIST port is refused with, inside the validation envelope
/// ([`crate::state::validation_failed_message`]): `<Member> must be an even number.`
///
/// Every word of the sentence is fixed for this error class; its one variable part is the
/// member the request carried the port in, as the MODEL names it, so a caller reads the name
/// of the thing it has to change wherever such a member sits.
///
/// TOTAL for every `member`, for the same reason as [`crate::state::range_detail`]: one
/// `format!` of a borrowed `&str`.
pub fn even_port_detail(member: &str) -> String {
    format!("{member} must be an even number.")
}

/// Why a RIST configuration cannot name the port `port` in its member `member`, or `None`
/// when it can.
///
/// RIST carries a session's media on the port it is configured with and that session's
/// control traffic on the port's odd NEIGHBOUR, so a RIST configuration occupies a port PAIR
/// and the port it names is the even half of one: a configuration naming an odd port names
/// half of two pairs, which is not a thing the protocol can be set up for, and MediaConnect
/// refuses it as unacceptable request content
/// ([`crate::state::validation_failed_message`], carried by the operation's own
/// `BadRequestException`, HTTP 400) before anything is stored.
///
/// The rule is the PROTOCOL's, so it is judged for every RIST port member this model
/// declares — `RistStandardDestinationEndpointConfiguration$DestinationIngestPort`,
/// `RistStandardSourceEndpointConfiguration$DestinationIngestPort`,
/// `RistRouterInputConfiguration$Port` and `RistRouterOutputConfiguration$DestinationPort`
/// (`smithy_query(query="shape",shape="RistStandardDestinationEndpointConfiguration,\
/// RistStandardSourceEndpointConfiguration,RistRouterInputConfiguration,\
/// RistRouterOutputConfiguration",model_path="services/\
/// service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/\
/// com-amazonaws-mediaconnect-mediaconnect.json")`) — and independently of the `@range` each
/// of those members declares, which bounds the port rather than its parity.
///
/// TOTAL for every `port`: one remainder of an `i64` by a non-zero literal, which cannot
/// overflow or divide by zero, and the `format!` of [`even_port_detail`].
pub fn rist_port_rejection(member: &str, port: i64) -> Option<String> {
    (port % 2 != 0).then(|| even_port_detail(member))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule holds for the whole class of ports rather than for one value: every even
    /// port is admitted and every odd one is refused with the sentence naming the member,
    /// across the bounds of the widest `@range` any RIST port member declares (1024 to
    /// 65535) and the values either side of each bound.
    #[test]
    fn only_an_even_rist_port_is_admitted() {
        for member in ["DestinationIngestPort", "Port", "DestinationPort"] {
            for port in [
                0_i64, 1, 1023, 1024, 1025, 3000, 3001, 5004, 5007, 30000, 30001, 65530, 65531,
                65534, 65535,
            ] {
                let rejection = rist_port_rejection(member, port);
                if port % 2 == 0 {
                    assert!(
                        rejection.is_none(),
                        "case {member} {port}: an even RIST port is admitted, got \
                         {rejection:?}"
                    );
                } else {
                    assert_eq!(
                        rejection.as_deref(),
                        Some(format!("{member} must be an even number.").as_str()),
                        "case {member} {port}: an odd RIST port is refused by the parity \
                         rule, got {rejection:?}"
                    );
                }
            }
        }
    }
}
