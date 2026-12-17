// SPDX-License-Identifier: CC0-1.0

//! The criteria a stateful rule states over the APPLICATION LAYER of a flow, and what they are
//! compared against.
//!
//! # The rule this module implements
//!
//! A stateful rule matches a flow only when EVERY criterion it states matches it, and a rule
//! states criteria over more than the five-tuple of its header:
//!
//! * its PROTOCOL may name an APPLICATION protocol rather than a transport one — the modelled
//!   values are `IP`, `TCP`, `UDP`, `ICMP`, `HTTP`, `FTP`, `TLS`, `DNS` and the rest
//!   (`smithy_query(query="shape",shape="StatefulRuleProtocol")`) — and such a keyword matches
//!   a flow only where the flow CARRIES that protocol, whatever transport it runs over;
//! * its options are "the Suricata `RuleOptions` settings" (`StatefulRule$RuleOptions`), among
//!   which a `content` states text the flow must carry and the keyword beside it names WHICH
//!   part of the flow has to carry it — `http.host` is the host the request named, the `Host`
//!   header a domain rule is written on;
//! * a DOMAIN LIST rule group states that same criterion as a list: "the domains that you want
//!   to inspect for in your traffic flows" (`RulesSourceList$Targets`) matched under
//!   "`HTTP_HOST` – Match the domain against the `Host` header of HTTP traffic"
//!   (`RulesSourceList$TargetTypes`), with "allow, reject, alert, or drop behavior to the
//!   domains in your target list" chosen by `$GeneratedRulesType`.
//!
//! So a criterion stated over the application layer is answered off the application-layer
//! REQUEST the flow opened with, which the component carrying the packet offers beside the
//! five-tuple ([`::service_common::firewall_endpoint_packets::InspectedHttpRequest`]) — this
//! service inspects the flow it was handed and invents nothing about it.
//!
//! A criterion stated over content a flow carries NOTHING of matches no such flow, which is the
//! reading this service already takes of a stateless rule inspecting TCP flags
//! ([`super::packet_inspection`]): a firewall must never stop a flow on a criterion that could
//! not be evaluated, and must never let one through on one either.

use ::service_common::firewall_endpoint_packets::{InspectedHttpRequest, InspectedPacket};

use crate::ops::types::RulesSourceList;

use super::packet_inspection::{STATEFUL_ALERT, STATEFUL_DROP, STATEFUL_PASS, STATEFUL_REJECT};

/// The `StatefulRuleProtocol` values that name an APPLICATION protocol: the whole enum minus
/// the three transports and the `IP` that matches everything
/// (`smithy_query(query="shape",shape="StatefulRuleProtocol")`).
const APPLICATION_PROTOCOLS: &[&str] = &[
    "HTTP", "FTP", "TLS", "SMB", "DNS", "DCERPC", "SSH", "SMTP", "IMAP", "MSN", "KRB5", "IKEV2",
    "TFTP", "NTP", "DHCP", "HTTP2", "QUIC",
];

/// The one of them a component of this emulator carries a flow of: an HTTP request, offered
/// with the packet. A rule naming any other application protocol states a criterion over a flow
/// nothing here carries, and matches none.
const HTTP: &str = "HTTP";

/// The `TargetType` that matches a domain list against the host of an HTTP request
/// (`smithy_query(query="shape",shape="TargetType")`).
const HTTP_HOST_TARGET: &str = "HTTP_HOST";

/// The `GeneratedRulesType` values, each the behaviour the list applies to the domains it names
/// (`smithy_query(query="shape",shape="GeneratedRulesType")`).
const ALLOWLIST: &str = "ALLOWLIST";
const DENYLIST: &str = "DENYLIST";
const REJECTLIST: &str = "REJECTLIST";
const ALERTLIST: &str = "ALERTLIST";

/// The option that states text a part of the flow must carry.
const CONTENT_OPTION: &str = "content";

/// The option that makes the `content` before it match without regard to case.
const NOCASE_OPTION: &str = "nocase";

/// Whether the protocol criterion `stated` names an APPLICATION protocol and, where it does,
/// whether `packet`'s own flow carries that protocol — `None` for a keyword that names no
/// application protocol at all, which is a criterion over the transport the caller compares
/// itself.
#[must_use]
pub fn application_protocol_match(stated: &str, packet: &InspectedPacket) -> Option<bool> {
    let stated = stated.trim();
    if !APPLICATION_PROTOCOLS
        .iter()
        .any(|named| stated.eq_ignore_ascii_case(named))
    {
        return None;
    }
    Some(stated.eq_ignore_ascii_case(HTTP) && packet.http.is_some())
}

/// WHICH part of a flow one `content` criterion is stated over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContentBuffer {
    /// The host the request named, which is its `Host` header.
    HttpHost,
    /// The method it asked with.
    HttpMethod,
    /// The target it asked for.
    HttpUri,
    /// A part of the flow this emulator carries nothing of — the raw payload a `content`
    /// standing on its own is stated over among them.
    NotCarried,
}

impl ContentBuffer {
    /// What `request` carries in this buffer, or `None` for a buffer no flow of this emulator
    /// carries.
    ///
    /// The host is read the way an inspection engine normalises that buffer — lower case, and
    /// without the port a client appends to it when it is not the one its scheme states — so a
    /// rule naming a domain is compared against the domain the request named and not against
    /// the spelling one client happened to send.
    fn carried(self, request: &InspectedHttpRequest) -> Option<String> {
        match self {
            Self::HttpHost => Some(normalised_host(&request.host)),
            Self::HttpMethod => Some(request.method.clone()),
            Self::HttpUri => Some(request.uri.clone()),
            Self::NotCarried => None,
        }
    }
}

/// The keywords that name a buffer as a STICKY one: each names the buffer of the `content`
/// options that come AFTER it, which is the form a rule written in the current spelling uses.
const STICKY_BUFFERS: &[(&str, ContentBuffer)] = &[
    ("http.host", ContentBuffer::HttpHost),
    ("http.method", ContentBuffer::HttpMethod),
    ("http.uri", ContentBuffer::HttpUri),
];

/// The keywords that name a buffer as a MODIFIER of the `content` BEFORE them, which is the
/// older spelling of the same criterion — so a rule written either way states the same thing.
const BUFFER_MODIFIERS: &[(&str, ContentBuffer)] = &[
    ("http_host", ContentBuffer::HttpHost),
    ("http_method", ContentBuffer::HttpMethod),
    ("http_uri", ContentBuffer::HttpUri),
];

/// The buffer `keyword` names in `table`, or `None` for a keyword that names none there.
fn named_buffer(table: &[(&str, ContentBuffer)], keyword: &str) -> Option<ContentBuffer> {
    table
        .iter()
        .find(|(named, _)| keyword.eq_ignore_ascii_case(named))
        .map(|(_, buffer)| *buffer)
}

/// ONE `content` criterion of a rule: the bytes, the buffer it is stated over, and whether the
/// comparison regards case.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ContentCriterion {
    /// The buffer of the flow that has to carry the bytes.
    buffer: ContentBuffer,
    /// The bytes themselves, as the option stated them ([`stated_content`]) — BYTES rather than
    /// text, because a `content` states "mixed text and hex" and a byte written in hex is not
    /// a character.
    text: Vec<u8>,
    /// Whether a `nocase` beside it takes the case out of the comparison.
    any_case: bool,
}

impl ContentCriterion {
    /// Whether the flow `packet` belongs to carries this criterion's bytes in its buffer.
    ///
    /// A criterion with NO bytes is one this reading could not read out of the rule at all
    /// ([`stated_content`]), and it matches nothing: a firewall must not stop a flow on a
    /// criterion that was never evaluated, and must not let one through on one either.
    fn matched_by(&self, packet: &InspectedPacket) -> bool {
        if self.text.is_empty() {
            return false;
        }
        let Some(request) = packet.http.as_ref() else {
            // The flow carries no application-layer request at all, so no criterion over one
            // can have been evaluated against it.
            return false;
        };
        let Some(carried) = self.buffer.carried(request) else {
            return false;
        };
        if self.any_case {
            return carries(
                &carried.as_bytes().to_ascii_lowercase(),
                &self.text.to_ascii_lowercase(),
            );
        }
        carries(carried.as_bytes(), &self.text)
    }
}

/// Whether `carried` holds `wanted` anywhere in it — a `content` is matched wherever it occurs
/// in the buffer, which is what makes a rule naming a domain match a host that holds it.
fn carries(carried: &[u8], wanted: &[u8]) -> bool {
    carried.windows(wanted.len()).any(|run| run == wanted)
}

/// The `content` criteria one rule's options state, in the order they were written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentCriteria {
    /// Each criterion the options stated; empty for a rule stating none, which asks nothing of
    /// the flow's content.
    stated: Vec<ContentCriterion>,
}

impl ContentCriteria {
    /// The criteria `options` state — each option as the pair of its keyword and the setting
    /// beside it, in the order the rule wrote them.
    ///
    /// Both spellings of a buffer are read: a STICKY keyword names the buffer of every
    /// `content` after it ([`STICKY_BUFFERS`]), and a MODIFIER keyword names the buffer of the
    /// `content` before it ([`BUFFER_MODIFIERS`]). Everything else is left as it is: an option
    /// this reading does not take for a criterion is not turned into one.
    #[must_use]
    pub fn stated_by<'a>(options: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Self {
        let mut stated: Vec<ContentCriterion> = Vec::new();
        let mut sticky = ContentBuffer::NotCarried;
        for (keyword, setting) in options {
            let keyword = keyword.trim();
            if let Some(buffer) = named_buffer(STICKY_BUFFERS, keyword) {
                sticky = buffer;
                continue;
            }
            if let Some(buffer) = named_buffer(BUFFER_MODIFIERS, keyword) {
                if let Some(last) = stated.last_mut() {
                    last.buffer = buffer;
                }
                continue;
            }
            if keyword.eq_ignore_ascii_case(CONTENT_OPTION) {
                // A `content` whose text this reading cannot read — one stating none at all, and
                // one naming bytes it cannot decode — states a criterion that cannot be
                // evaluated, so it is kept with no text and matches no flow
                // ([`ContentCriterion::matched_by`]) rather than being dropped, which would
                // leave the rule matching flows nothing had been compared against.
                stated.push(ContentCriterion {
                    buffer: sticky,
                    text: setting.and_then(stated_content).unwrap_or_default(),
                    any_case: false,
                });
                continue;
            }
            if keyword.eq_ignore_ascii_case(NOCASE_OPTION) {
                if let Some(last) = stated.last_mut() {
                    last.any_case = true;
                }
            }
        }
        Self { stated }
    }

    /// Whether the flow `packet` belongs to satisfies EVERY criterion stated: a rule that
    /// states none asks nothing of the content, and one whose criteria are stated over content
    /// the flow carries nothing of matches no flow at all.
    #[must_use]
    pub fn matched_by(&self, packet: &InspectedPacket) -> bool {
        self.stated
            .iter()
            .all(|criterion| criterion.matched_by(packet))
    }
}

/// The bytes one `content` setting states, or `None` for one that states none — a setting whose
/// bytes this reading cannot read included, which the caller keeps as a criterion that matches
/// nothing ([`ContentCriteria::stated_by`]).
///
/// The setting is written as a quoted string of "mixed text and hex": a byte may be written as
/// its own escape — `\"`, `\;` and `\\` — or as hexadecimal between pipes, which is how a rule
/// spells a byte that is not text. The digits between the pipes are read by the maintained hex
/// codec this crate already declares, so nothing here decodes one; the spaces between pairs
/// separate them and state no byte of their own. What comes out is the BYTES the rule states,
/// so a byte that is no character is the byte it names.
///
/// A block the rule never closed, digits that are no byte sequence, and a trailing escape that
/// states no character all leave a setting this reading cannot read.
fn stated_content(setting: &str) -> Option<Vec<u8>> {
    let written = setting.trim();
    let written = written
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(written);
    if written.is_empty() {
        return None;
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut characters = written.chars();
    let mut digits: Option<String> = None;
    while let Some(character) = characters.next() {
        if character == '|' {
            match digits.take() {
                Some(written) => bytes.extend(::hex::decode(written).ok()?),
                None => digits = Some(String::new()),
            }
            continue;
        }
        if let Some(pending) = digits.as_mut() {
            if !character.is_whitespace() {
                pending.push(character);
            }
            continue;
        }
        let stated = if character == '\\' {
            characters.next()?
        } else {
            character
        };
        let mut encoded = [0_u8; 4];
        bytes.extend_from_slice(stated.encode_utf8(&mut encoded).as_bytes());
    }
    if digits.is_some() {
        return None;
    }
    (!bytes.is_empty()).then_some(bytes)
}

/// The action the DOMAIN LIST `list` takes on the flow `packet` belongs to, and `None` where
/// the list decides nothing about it.
///
/// "The domains that you want to inspect for in your traffic flows" are matched as
/// `RulesSourceList$Targets` states them — an explicit name matches that domain, and a name
/// under an initial `.` matches it and every subdomain of it — against the part of the flow
/// `$TargetTypes` names. `HTTP_HOST` is "the `Host` header of HTTP traffic", which a flow of
/// this emulator carries; `TLS_SNI` is a name a client states inside a TLS handshake and
/// `AWS_ROUTE_53_RESOLVED_DOMAIN` is the name an address was resolved for, neither of which any
/// flow here carries, so a list matched only on those decides nothing.
///
/// What the decision IS comes from `$GeneratedRulesType`: a list applies "allow, reject, alert,
/// or drop behavior to the domains in your target list", so a `DENYLIST` stops the flows whose
/// domain it names and an `ALLOWLIST` stops the ones it does not — while a flow carrying no
/// domain at all is a flow the list states no criterion about.
#[must_use]
pub fn domain_list_action(list: &RulesSourceList, packet: &InspectedPacket) -> Option<&'static str> {
    if !list
        .target_types
        .iter()
        .any(|named| named.trim().eq_ignore_ascii_case(HTTP_HOST_TARGET))
    {
        return None;
    }
    let domain = normalised_host(&packet.http.as_ref()?.host);
    if domain.is_empty() {
        return None;
    }
    let named = list
        .targets
        .iter()
        .any(|target| domain_covered(target.trim(), &domain));
    let generated = list.generated_rules_type.trim();
    if generated.eq_ignore_ascii_case(ALLOWLIST) {
        return Some(if named { STATEFUL_PASS } else { STATEFUL_DROP });
    }
    if !named {
        return None;
    }
    if generated.eq_ignore_ascii_case(DENYLIST) {
        return Some(STATEFUL_DROP);
    }
    if generated.eq_ignore_ascii_case(REJECTLIST) {
        return Some(STATEFUL_REJECT);
    }
    if generated.eq_ignore_ascii_case(ALERTLIST) {
        return Some(STATEFUL_ALERT);
    }
    None
}

/// Whether the domain specification `target` covers `domain`, which is already normalised:
/// "explicit names … matches only the domain", and "names that use a domain wildcard, which you
/// indicate with an initial `.` … matches `example.com` and matches all subdomains of
/// `example.com`" (`RulesSourceList$Targets`).
fn domain_covered(target: &str, domain: &str) -> bool {
    let target = target.trim_end_matches('.').to_lowercase();
    if let Some(suffix) = target.strip_prefix('.') {
        return domain == suffix || domain.ends_with(&format!(".{suffix}"));
    }
    domain == target
}

/// The host a request named, as an inspection engine holds that buffer: lower case, without the
/// trailing dot a fully qualified name may carry, and without the port a client appends when it
/// is not the one the scheme states.
///
/// The host and its port are split by the workspace's ONE reading of an addressed host
/// ([`::service_common::data_plane_addressing::host_only`], where the userinfo and the
/// IPv6-literal brackets are read), so this holds only what the BUFFER adds to it.
fn normalised_host(host: &str) -> String {
    ::service_common::data_plane_addressing::host_only(host.trim())
        .trim_end_matches('.')
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One packet of a flow carrying the HTTP request `host`/`method`/`uri`.
    fn http_packet(host: &str, method: &str, uri: &str) -> InspectedPacket {
        InspectedPacket {
            protocol: "tcp".to_string(),
            source: "10.0.1.10".to_string(),
            source_port: 49_152,
            destination: "10.0.2.10".to_string(),
            destination_port: 80,
            http: Some(InspectedHttpRequest {
                host: host.to_string(),
                method: method.to_string(),
                uri: uri.to_string(),
            }),
        }
    }

    /// One packet of a flow whose application layer this emulator carries nothing of.
    fn bare_packet() -> InspectedPacket {
        InspectedPacket {
            http: None,
            ..http_packet("", "", "")
        }
    }

    /// The criteria the option list `options` states, for the rows below.
    fn criteria(options: &[(&str, Option<&str>)]) -> ContentCriteria {
        ContentCriteria::stated_by(options.iter().copied())
    }

    /// RULE: a protocol keyword naming an APPLICATION protocol matches a flow only where the
    /// flow carries that protocol, and a keyword naming a transport is left to the caller.
    #[test]
    fn an_application_protocol_keyword_matches_only_a_flow_carrying_that_protocol() {
        // (case, the keyword, the packet, what the keyword decides)
        let rows: &[(&str, &str, InspectedPacket, Option<bool>)] = &[
            (
                "http against a flow carrying an HTTP request",
                "HTTP",
                http_packet("shop.example.internal", "GET", "/"),
                Some(true),
            ),
            (
                "http, lower case, against the same flow",
                "http",
                http_packet("shop.example.internal", "GET", "/"),
                Some(true),
            ),
            (
                "http against a flow carrying no request",
                "HTTP",
                bare_packet(),
                Some(false),
            ),
            (
                "another application protocol against an HTTP flow",
                "TLS",
                http_packet("shop.example.internal", "GET", "/"),
                Some(false),
            ),
            (
                "the next version of the same protocol",
                "HTTP2",
                http_packet("shop.example.internal", "GET", "/"),
                Some(false),
            ),
            (
                "a transport keyword",
                "TCP",
                http_packet("shop.example.internal", "GET", "/"),
                None,
            ),
            (
                "the keyword that matches every protocol",
                "IP",
                http_packet("shop.example.internal", "GET", "/"),
                None,
            ),
        ];
        for (case, keyword, packet, expected) in rows {
            let decided = application_protocol_match(keyword, packet);
            assert_eq!(
                decided, *expected,
                "case {case:?}: expected {expected:?}, got {decided:?}"
            );
        }
    }

    /// One row of the content-criteria table below: the case, the options the rule states, the
    /// packet they are matched against, and whether they match it.
    ///
    /// Named rather than written out at the binding, which is the form this workspace's lints
    /// ask for.
    type ContentRow<'a> = (
        &'a str,
        Vec<(&'a str, Option<&'a str>)>,
        InspectedPacket,
        bool,
    );

    /// RULE: every `content` criterion a rule states has to be carried by the buffer it is
    /// stated over, and a criterion over a buffer the flow carries nothing of matches nothing.
    #[test]
    fn every_content_criterion_is_matched_against_the_buffer_it_names() {
        let blocked = "blocked.example.internal";
        // (case, the options, the packet, whether the criteria match)
        let rows: &[ContentRow<'_>] = &[
            (
                "the sticky buffer form, on the host it names",
                vec![
                    ("http.host", None),
                    ("content", Some("\"blocked.example.internal\"")),
                    ("sid", Some("1")),
                ],
                http_packet(blocked, "GET", "/"),
                true,
            ),
            (
                "the sticky buffer form, on another host",
                vec![
                    ("http.host", None),
                    ("content", Some("\"blocked.example.internal\"")),
                ],
                http_packet("allowed.example.internal", "GET", "/"),
                false,
            ),
            (
                "the modifier form after the content",
                vec![
                    ("content", Some("\"blocked.example.internal\"")),
                    ("http_host", None),
                ],
                http_packet(blocked, "GET", "/"),
                true,
            ),
            (
                "the host carried with the port the client appended",
                vec![
                    ("http.host", None),
                    ("content", Some("\"blocked.example.internal\"")),
                ],
                http_packet("blocked.example.internal:8080", "GET", "/"),
                true,
            ),
            (
                "a content whose case differs, without nocase",
                vec![
                    ("http.host", None),
                    ("content", Some("\"Blocked.Example.Internal\"")),
                ],
                http_packet(blocked, "GET", "/"),
                false,
            ),
            (
                "the same content with nocase",
                vec![
                    ("http.host", None),
                    ("content", Some("\"Blocked.Example.Internal\"")),
                    ("nocase", None),
                ],
                http_packet(blocked, "GET", "/"),
                true,
            ),
            (
                "two criteria over two buffers, both carried",
                vec![
                    ("http.method", None),
                    ("content", Some("\"POST\"")),
                    ("http.uri", None),
                    ("content", Some("\"/orders\"")),
                ],
                http_packet(blocked, "POST", "/orders?page=2"),
                true,
            ),
            (
                "two criteria over two buffers, one of them not carried",
                vec![
                    ("http.method", None),
                    ("content", Some("\"POST\"")),
                    ("http.uri", None),
                    ("content", Some("\"/orders\"")),
                ],
                http_packet(blocked, "GET", "/orders"),
                false,
            ),
            (
                "a content written with a hexadecimal byte",
                vec![("http.uri", None), ("content", Some("\"/a|2f|b\""))],
                http_packet(blocked, "GET", "/a/b"),
                true,
            ),
            (
                "a content written with a NON-ASCII byte sequence",
                // The UTF-8 of `/café`, written as the bytes a rule states for it.
                vec![
                    ("http.uri", None),
                    ("content", Some("\"/caf|c3 a9|\"")),
                ],
                http_packet(blocked, "GET", "/café"),
                true,
            ),
            (
                "the same byte sequence against a path that does not carry it",
                vec![
                    ("http.uri", None),
                    ("content", Some("\"/caf|c3 a9|\"")),
                ],
                http_packet(blocked, "GET", "/cafe"),
                false,
            ),
            (
                "a content over the raw payload, which no flow here carries",
                vec![("content", Some("\"blocked.example.internal\""))],
                http_packet(blocked, "GET", "/"),
                false,
            ),
            (
                "a criterion over a host, against a flow carrying no request",
                vec![
                    ("http.host", None),
                    ("content", Some("\"blocked.example.internal\"")),
                ],
                bare_packet(),
                false,
            ),
            (
                "a rule stating no content at all",
                vec![("msg", Some("\"only a message\"")), ("sid", Some("7"))],
                bare_packet(),
                true,
            ),
            (
                "a content whose bytes this reading cannot read",
                vec![("http.host", None), ("content", Some("\"|zz|\""))],
                http_packet(blocked, "GET", "/"),
                false,
            ),
            (
                "a content whose hexadecimal block the rule never closed",
                vec![("http.host", None), ("content", Some("\"|c3\""))],
                http_packet(blocked, "GET", "/"),
                false,
            ),
            (
                "a content ending in an escape that states no character",
                vec![
                    ("http.host", None),
                    ("content", Some("\"blocked.example.internal\\\"")),
                ],
                http_packet(blocked, "GET", "/"),
                false,
            ),
            (
                "a content stating no text at all",
                vec![("http.host", None), ("content", None)],
                http_packet(blocked, "GET", "/"),
                false,
            ),
            (
                "a content stating no text, retargeted by a modifier after it",
                vec![("content", None), ("http_host", None)],
                http_packet(blocked, "GET", "/"),
                false,
            ),
        ];
        for (case, options, packet, expected) in rows {
            let matched = criteria(options).matched_by(packet);
            assert_eq!(
                matched, *expected,
                "case {case:?}: expected the criteria to match == {expected}, got {matched}"
            );
        }
    }

    /// RULE: a domain list decides a flow by matching the domain the request named against its
    /// targets, with the behaviour its generated-rules type states.
    #[test]
    fn a_domain_list_decides_a_flow_by_the_domain_its_request_named() {
        let list = |targets: &[&str], target_types: &[&str], generated: &str| RulesSourceList {
            targets: targets.iter().map(|target| (*target).to_string()).collect(),
            target_types: target_types
                .iter()
                .map(|kind| (*kind).to_string())
                .collect(),
            generated_rules_type: generated.to_string(),
        };
        // (case, the list, the packet, the action it takes)
        let rows: &[(&str, RulesSourceList, InspectedPacket, Option<&str>)] = &[
            (
                "a denylist naming the domain the request named",
                list(
                    &["blocked.example.internal"],
                    &[HTTP_HOST_TARGET],
                    DENYLIST,
                ),
                http_packet("blocked.example.internal", "GET", "/"),
                Some(STATEFUL_DROP),
            ),
            (
                "a denylist naming another domain",
                list(
                    &["blocked.example.internal"],
                    &[HTTP_HOST_TARGET],
                    DENYLIST,
                ),
                http_packet("allowed.example.internal", "GET", "/"),
                None,
            ),
            (
                "a denylist naming a domain wildcard, on a subdomain",
                list(&[".example.internal"], &[HTTP_HOST_TARGET], DENYLIST),
                http_packet("shop.example.internal", "GET", "/"),
                Some(STATEFUL_DROP),
            ),
            (
                "a denylist naming a domain wildcard, on the domain itself",
                list(&[".example.internal"], &[HTTP_HOST_TARGET], DENYLIST),
                http_packet("example.internal", "GET", "/"),
                Some(STATEFUL_DROP),
            ),
            (
                "a denylist naming a domain wildcard, on a name that only ends the same way",
                list(&[".example.internal"], &[HTTP_HOST_TARGET], DENYLIST),
                http_packet("notexample.internal", "GET", "/"),
                None,
            ),
            (
                "an allowlist naming the domain the request named",
                list(
                    &["allowed.example.internal"],
                    &[HTTP_HOST_TARGET],
                    ALLOWLIST,
                ),
                http_packet("allowed.example.internal", "GET", "/"),
                Some(STATEFUL_PASS),
            ),
            (
                "an allowlist naming another domain",
                list(
                    &["allowed.example.internal"],
                    &[HTTP_HOST_TARGET],
                    ALLOWLIST,
                ),
                http_packet("other.example.internal", "GET", "/"),
                Some(STATEFUL_DROP),
            ),
            (
                "a rejectlist naming the domain",
                list(
                    &["blocked.example.internal"],
                    &[HTTP_HOST_TARGET],
                    REJECTLIST,
                ),
                http_packet("blocked.example.internal", "GET", "/"),
                Some(STATEFUL_REJECT),
            ),
            (
                "an alertlist naming the domain",
                list(
                    &["blocked.example.internal"],
                    &[HTTP_HOST_TARGET],
                    ALERTLIST,
                ),
                http_packet("blocked.example.internal", "GET", "/"),
                Some(STATEFUL_ALERT),
            ),
            (
                "a list matched on a name no flow here carries",
                list(&["blocked.example.internal"], &["TLS_SNI"], DENYLIST),
                http_packet("blocked.example.internal", "GET", "/"),
                None,
            ),
            (
                "a denylist against a flow carrying no request",
                list(
                    &["blocked.example.internal"],
                    &[HTTP_HOST_TARGET],
                    DENYLIST,
                ),
                bare_packet(),
                None,
            ),
        ];
        for (case, list, packet, expected) in rows {
            let decided = domain_list_action(list, packet);
            assert_eq!(
                decided, *expected,
                "case {case:?}: expected {expected:?}, got {decided:?}"
            );
        }
    }
}
