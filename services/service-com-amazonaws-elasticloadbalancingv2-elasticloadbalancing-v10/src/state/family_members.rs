// SPDX-License-Identifier: CC0-1.0

//! The members a load balancer's FAMILY does not carry, and the refusal a request stating
//! one earns.
//!
//! Several members of this API belong to SOME families of load balancer and to no other,
//! and the model states that in the member's own documentation rather than as an error
//! shape: `CreateLoadBalancerInput$Scheme` closes with "You can't specify a scheme for a
//! Gateway Load Balancer", and the two members that give a listener its SOCKET say the same
//! — `CreateListenerInput$Protocol` "You can't specify a protocol for a Gateway Load
//! Balancer" and `CreateListenerInput$Port` "You can't specify a port for a Gateway Load
//! Balancer" (`smithy_query(query="operation",operation="CreateListener")`), repeated
//! verbatim on `ModifyListenerInput`'s own two members.
//!
//! RULE: a member the family of the load balancer a request addresses does not carry is
//! refused — with this service's own input refusal (`400` `ValidationError`), in the words
//! Elastic Load Balancing refuses that member with — when, and only when, the request STATES
//! it; the request that states none of them is served, and the resource it creates carries
//! none of those members at all, which an optional member's ABSENCE is how a read reports.
//!
//! And the CONVERSE, for the two members that give a listener its socket: a member the family
//! DOES carry is one the resource cannot be without, so a call that would leave a listener of
//! such a family without it is refused in the same way ([`check_listener_socket_members`]). A
//! listener of those families accepts a client's own connection, and a connection is accepted
//! at a port under a protocol — a stored listener missing either is one no client could reach
//! and no read could report a socket for.
//!
//! Both halves matter. A member stated for a family that carries none is a pairing no
//! resource of this service can hold, so storing it would leave a listener with a port its
//! load balancer cannot listen on and a load balancer with a scheme its nodes cannot have —
//! and dropping it silently would answer a client a configuration it did not ask for. A
//! member left out by the family that carries none is the VALID form of that request, so
//! nothing here refuses it, and nothing defaults a value in for it.
//!
//! The SENTENCE is the member's own, as recorded behaviour words it, and each is worded about
//! the resource that does not carry the member: a member of the LOAD BALANCER names the
//! family of load balancer that carries none of it
//! ([`unsupported_family_member_message`]), and a member of its LISTENER names the family's
//! listeners ([`unsupported_listener_member_message`]) — the two refusals recorded for this
//! rule, each applied to every member of its own resource.
//!
//! Read here ONCE, so every operation that takes one of those members — the create that
//! first stores it and the modification that replaces it — refuses the same requests with
//! the same sentence, and the family that carries the member is judged by no rule here.

use super::{family_type_name, LoadBalancerFamily};

/// The `Scheme` member, named as the refusal names it: the member of
/// `CreateLoadBalancerInput` the Gateway family carries none of.
pub const SCHEME_MEMBER: &str = "Scheme";

/// The `Protocol` member of a listener — "the protocol for connections from clients to the
/// load balancer" — as the refusal about a listener names it, in the prose that sentence is
/// written in.
pub const LISTENER_PROTOCOL_MEMBER: &str = "protocol";

/// The `Port` member of a listener — "the port on which the load balancer is listening" —
/// named the same way.
pub const LISTENER_PORT_MEMBER: &str = "port";

/// How the refusal names a family of load balancer: the display name AWS writes it with, in
/// the PLURAL the sentence is worded in ("… for Gateway Load Balancers.").
///
/// Beside [`super::family_prose_name`], which names ONE load balancer of the family with the
/// article that fits it, and [`super::family_type_name`], which is the
/// `LoadBalancerTypeEnum` value a refusal quotes.
pub fn family_plural_name(family: LoadBalancerFamily) -> &'static str {
    match family {
        LoadBalancerFamily::Application => "Application Load Balancers",
        LoadBalancerFamily::Network => "Network Load Balancers",
        LoadBalancerFamily::Gateway => "Gateway Load Balancers",
    }
}

/// The sentence a request stating a member of the LOAD BALANCER that its family does not
/// carry is refused with: the MEMBER the caller has to drop, and the family of load balancer
/// that carries none of it.
///
/// Those two are the whole of it — the value the request gave the member is not in it,
/// because the rule is about the member being stated at all rather than about which value it
/// was given, and neither is any identifier of the load balancer, because the caller already
/// named it. Recorded behaviour words it exactly this way for the scheme of a Gateway Load
/// Balancer, down to the closing period.
pub fn unsupported_family_member_message(member: &str, family: LoadBalancerFamily) -> String {
    format!(
        "{member} is not supported for {}.",
        family_plural_name(family)
    )
}

/// The sentence a request stating a member of a LISTENER that its load balancer's family does
/// not carry is refused with: the member, in the prose the sentence names it in, and the
/// family's listeners — named by the `LoadBalancerTypeEnum` value that family is created
/// under ([`family_type_name`]).
///
/// A listener's members are refused about the LISTENER rather than about the load balancer,
/// which is what recorded behaviour words for a protocol stated on a Gateway Load Balancer's
/// listener, so every member of a listener under this rule is worded with it.
pub fn unsupported_listener_member_message(member: &str, family: LoadBalancerFamily) -> String {
    format!(
        "A {member} cannot be specified for {} listeners",
        family_type_name(family)
    )
}

/// Whether a listener of a load balancer of `family` carries the two members that give it a
/// socket of its own, `Protocol` and `Port`.
///
/// Every family whose listeners accept a client's own connection does — an Application Load
/// Balancer's listener answers an HTTP request on its port, a Network Load Balancer's hands
/// the connection it accepted on its port to what its target group selects. The Gateway
/// family's does not: "you can't specify a protocol for a Gateway Load Balancer", "you can't
/// specify a port for a Gateway Load Balancer".
pub fn family_carries_listener_socket(family: LoadBalancerFamily) -> bool {
    family != LoadBalancerFamily::Gateway
}

/// The sentence a call that would leave a listener of a family that CARRIES the socket
/// members without one of them is refused with: the member that has to be stated, named as a
/// listener's own member, and nothing else — no family, because every family whose listeners
/// accept a connection carries it, and no value, because the request gave the member none.
///
/// Recorded behaviour words it exactly this way for a listener created with no port: "A
/// listener port must be specified".
pub fn required_listener_member_message(member: &str) -> String {
    format!("A listener {member} must be specified")
}

/// Enforce that rule for the two members that give a listener its socket, for a listener of
/// a load balancer of `family` left on `protocol` and `port` — the values the call LEAVES on
/// the listener, so a create judges what it would store and a modification what it would
/// leave behind.
///
/// `Ok(())` when the two members are exactly the ones the family carries: both left on a
/// listener of a family that carries them, and neither on a listener of the family that
/// carries none. A member stated for a family that carries none earns the message
/// [`unsupported_listener_member_message`] words, and a member LEFT OUT by a family that
/// carries it the message [`required_listener_member_message`] words, each naming the member
/// the caller has to act on. The PORT is the one named when both are wrong, which is the
/// member recorded behaviour names for such a request.
pub fn check_listener_socket_members(
    family: LoadBalancerFamily,
    protocol: Option<&str>,
    port: Option<i32>,
) -> Result<(), String> {
    if family_carries_listener_socket(family) {
        // The converse half of the rule: this family's listeners accept a client's own
        // connection, so each of the two members that say WHERE and HOW one is accepted has
        // to be stated ([`required_listener_member_message`]). The PORT is named first, as it
        // is when a family that carries neither states both.
        if port.is_none() {
            return Err(required_listener_member_message(LISTENER_PORT_MEMBER));
        }
        if protocol.is_none() {
            return Err(required_listener_member_message(LISTENER_PROTOCOL_MEMBER));
        }
        return Ok(());
    }
    if port.is_some() {
        return Err(unsupported_listener_member_message(
            LISTENER_PORT_MEMBER,
            family,
        ));
    }
    if protocol.is_some() {
        return Err(unsupported_listener_member_message(
            LISTENER_PROTOCOL_MEMBER,
            family,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the socket-member table: the case, the family, the `Protocol` and the `Port`
    /// the call states, and the refusal it must earn.
    type SocketRow = (
        &'static str,
        LoadBalancerFamily,
        Option<&'static str>,
        Option<i32>,
        Option<&'static str>,
    );

    /// RULE: the socket members a listener carries are exactly the ones its load balancer's
    /// family has — a member the family does not carry is refused when the request states it,
    /// and a member the family does carry is refused when the request leaves it out.
    ///
    /// The rows span what the rule generalises over: every family the model's
    /// `LoadBalancerTypeEnum` names, crossed with the four ways a request can state the two
    /// members that give a listener its socket (neither, each alone, both) — and, for the
    /// family that carries them, the values its listeners really carry.
    #[test]
    fn a_listener_carries_the_socket_members_only_where_its_family_has_them() {
        let rows: &[SocketRow] = &[
            (
                "an application listener stating both members",
                LoadBalancerFamily::Application,
                Some("HTTP"),
                Some(80),
                None,
            ),
            (
                "a network listener stating both members",
                LoadBalancerFamily::Network,
                Some("TCP"),
                Some(443),
                None,
            ),
            (
                "an application listener stating neither",
                LoadBalancerFamily::Application,
                None,
                None,
                Some("A listener port must be specified"),
            ),
            (
                "a network listener stating only its port",
                LoadBalancerFamily::Network,
                None,
                Some(6081),
                Some("A listener protocol must be specified"),
            ),
            (
                "an application listener stating only its protocol",
                LoadBalancerFamily::Application,
                Some("HTTPS"),
                None,
                Some("A listener port must be specified"),
            ),
            (
                "a gateway listener stating neither member",
                LoadBalancerFamily::Gateway,
                None,
                None,
                None,
            ),
            (
                "a gateway listener stating a protocol",
                LoadBalancerFamily::Gateway,
                Some("GENEVE"),
                None,
                Some("A protocol cannot be specified for gateway listeners"),
            ),
            (
                "a gateway listener stating a port",
                LoadBalancerFamily::Gateway,
                None,
                Some(6081),
                Some("A port cannot be specified for gateway listeners"),
            ),
            (
                "a gateway listener stating both",
                LoadBalancerFamily::Gateway,
                Some("GENEVE"),
                Some(6081),
                Some("A port cannot be specified for gateway listeners"),
            ),
        ];
        for (case, family, protocol, port, expected) in rows {
            let answer = check_listener_socket_members(*family, *protocol, *port);
            assert_eq!(
                answer.as_ref().err().map(String::as_str),
                *expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: the refusal names the member the caller has to drop and the resource that carries
    /// none of it, and nothing else — no value of the request and no identifier.
    ///
    /// The rows span the two sentences this rule is worded in, the members each covers and
    /// every family, so a member is refused in the same shape wherever it is read.
    #[test]
    fn the_refusal_names_the_member_and_the_family() {
        let rows: &[(&str, LoadBalancerFamily, &str)] = &[
            (
                SCHEME_MEMBER,
                LoadBalancerFamily::Gateway,
                "Scheme is not supported for Gateway Load Balancers.",
            ),
            (
                SCHEME_MEMBER,
                LoadBalancerFamily::Network,
                "Scheme is not supported for Network Load Balancers.",
            ),
            (
                SCHEME_MEMBER,
                LoadBalancerFamily::Application,
                "Scheme is not supported for Application Load Balancers.",
            ),
        ];
        for (member, family, expected) in rows {
            let stated = unsupported_family_member_message(member, *family);
            assert_eq!(
                stated, *expected,
                "case {member:?}: expected {expected:?}, got {stated:?}"
            );
        }

        let listener_rows: &[(&str, LoadBalancerFamily, &str)] = &[
            (
                LISTENER_PROTOCOL_MEMBER,
                LoadBalancerFamily::Gateway,
                "A protocol cannot be specified for gateway listeners",
            ),
            (
                LISTENER_PORT_MEMBER,
                LoadBalancerFamily::Gateway,
                "A port cannot be specified for gateway listeners",
            ),
            (
                LISTENER_PORT_MEMBER,
                LoadBalancerFamily::Application,
                "A port cannot be specified for application listeners",
            ),
        ];
        for (member, family, expected) in listener_rows {
            let stated = unsupported_listener_member_message(member, *family);
            assert_eq!(
                stated, *expected,
                "case {member:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // And the sentence for a member the family carries and the request left out, which
        // names the member alone.
        let required_rows: &[(&str, &str)] = &[
            (LISTENER_PORT_MEMBER, "A listener port must be specified"),
            (
                LISTENER_PROTOCOL_MEMBER,
                "A listener protocol must be specified",
            ),
        ];
        for (member, expected) in required_rows {
            let stated = required_listener_member_message(member);
            assert_eq!(
                stated, *expected,
                "case {member:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
