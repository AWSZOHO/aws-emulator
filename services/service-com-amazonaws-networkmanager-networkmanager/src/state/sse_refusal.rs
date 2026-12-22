// SPDX-License-Identifier: CC0-1.0

//! How the SSE CONNECT surface words a request the framework refused against the MODEL's own
//! constraints, before any handler of this service ran.
//!
//! The rest of this service answers such a refusal in the clause envelope every AWS service
//! shares — `1 validation error detected: Value at '<member>' failed to satisfy constraint: …`,
//! which `crate::service::EmulatedService::override_refusal` states through
//! [`::service_common::validation_message`] — and the recorded refusals of the attachment and
//! peering surfaces show exactly that envelope. The SSE connect surface does NOT: its recorded
//! refusals are ONE sentence naming the member as the wire spells it and the form or the limit
//! the model declares, with no value of the request echoed back.
//!
//! So the two live side by side, and which one a violation gets is decided HERE, from the
//! violation alone:
//!
//! * a value outside the `@pattern` of one of the ids this surface mints
//!   ([`SSE_CONNECT_KIND`], [`SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX`]) is stated by
//!   [`invalid_sse_value`] over the FORM that pattern admits ([`admitted_id_form`]), whichever
//!   operation carried it and whether it travelled as a path label, a query parameter or a body
//!   member;
//! * a Region list shorter than its `@length` minimum is stated by [`too_few_sse_regions`] over
//!   that minimum.
//!
//! Everything else — every other member, every other constraint class, and a refusal mixing one
//! of these with one of them — keeps the envelope, so a refusal this module does not state
//! cannot lose a clause.

use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

use super::{
    FIELD_SSE_REGIONS, SSE_CONNECT_KIND, SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX,
};

/// The error code the sentences below are answered with: this service's own modelled
/// `ValidationException` (HTTP 400, required `Message`; `smithy_query shape=ValidationException`),
/// which is the code the framework would have answered too. Restated here because the refusal
/// seam replaces the code and the message TOGETHER.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The run of hex digits an SSE connect id ends in, as the model's `@pattern`s write it
/// (`^sse-connect-[0-9a-f]{8,17}$`, `^sse-connect-tgw-attach-[0-9a-f]{17}$`; `smithy_query
/// shape=SseConnectId,SseConnectTransitGatewayAttachmentId`), up to the digit count that follows
/// it.
const HEX_RUN: &str = "[0-9a-f]{";

/// How the SSE connect surface states `refusal`, or `None` for one it does not state — which is
/// every refusal carrying a violation [`sse_surface_clause`] has no sentence for.
///
/// Claims a refusal only when EVERY violation it carries is one of this surface's, the way
/// [`::service_common::validation_message::parameter_pattern_refusal`] claims one: the sentence
/// names a single member, so a refusal faulting a member of this surface and one of another is
/// left to the envelope, which states a clause for each. The member it names is the first the
/// walk found.
pub fn sse_surface_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<String> = violations
        .iter()
        .map(sse_surface_clause)
        .collect::<Option<Vec<String>>>()?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: stated.into_iter().next()?,
    })
}

/// The sentence this surface states for `violation`, or `None` when it states none.
fn sse_surface_clause(violation: &Violation) -> Option<String> {
    match &violation.kind {
        // A value outside one of this surface's id patterns: the form that pattern admits.
        ViolationKind::Pattern(pattern) => {
            Some(invalid_sse_value(&violation.path, &admitted_id_form(pattern)?))
        }
        // The Region list itself below its minimum. An ELEMENT of that list below ITS own
        // minimum is a different member — the walk names it `sseRegions.<position>.member` —
        // and is not this sentence.
        ViolationKind::MinLength(least) if violation.path == FIELD_SSE_REGIONS => {
            Some(too_few_sse_regions(&violation.path, *least))
        }
        _ => None,
    }
}

/// What this surface says for a value outside the `@pattern` of one of its ids: the member the
/// value arrived in, as the wire spells it, and the `form` that pattern admits.
///
/// The value itself is WITHHELD, exactly as in the envelope this service states elsewhere: the
/// requirement is the form the member admits, not the one value that missed it, so the sentence
/// is the same whatever a caller submitted.
#[must_use]
pub fn invalid_sse_value(member: &str, form: &str) -> String {
    format!("Invalid value for '{member}': must match {form}")
}

/// What this surface says for a Region list shorter than its `@length` minimum: the member, and
/// the number of Regions it has to carry.
///
/// `least` is the model's own minimum (`SseRegionNameList` carries `@length` 2 to 30,
/// `smithy_query shape=SseRegionNameList`), so the limit the sentence states is the limit the
/// request was checked against.
#[must_use]
pub fn too_few_sse_regions(member: &str, least: i64) -> String {
    format!("{member} must contain at least {least} regions.")
}

/// The form `pattern` admits, for the `@pattern` of one of the ids this surface mints — a fixed
/// id prefix followed by a run of hex digits and nothing else, which the sentence states as that
/// prefix and the widest run the pattern allows (`^sse-connect-[0-9a-f]{8,17}$` ->
/// `sse-connect-<17hex>`).
///
/// `None` for every other expression, which is what keeps the sentence to this surface: the id
/// shapes of the rest of this service wrap their hex run in a GROUP
/// (`^attachment-([0-9a-f]{8,17})$`, `smithy_query shape=AttachmentId`) and name a prefix this
/// service mints for another kind, so neither half of the check admits them and they keep the
/// clause envelope their own recordings show.
fn admitted_id_form(pattern: &str) -> Option<String> {
    let body = pattern.strip_prefix('^')?.strip_suffix('$')?;
    let (prefix, digits) = body.split_once(HEX_RUN)?;
    let minted = prefix.strip_suffix('-')?;
    if ![
        SSE_CONNECT_KIND,
        SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX,
    ]
    .contains(&minted)
    {
        return None;
    }
    // `{17}` is one width and `{8,17}` a range; an id of the widest run is what this service
    // mints and what the recorded sentences state, so the range is stated by its top.
    let widest: usize = digits.strip_suffix('}')?.split(',').next_back()?.parse().ok()?;
    Some(format!("{prefix}<{widest}hex>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id patterns of this surface, as the model writes them (`smithy_query
    /// shape=SseConnectId,SseConnectTransitGatewayAttachmentId`), state the form they admit;
    /// the id patterns of the rest of this service, and the free-form `@pattern` most of its
    /// strings carry, state none.
    #[test]
    fn only_the_sse_connect_ids_state_a_form() {
        let cases = [
            ("^sse-connect-[0-9a-f]{8,17}$", Some("sse-connect-<17hex>")),
            (
                "^sse-connect-tgw-attach-[0-9a-f]{17}$",
                Some("sse-connect-tgw-attach-<17hex>"),
            ),
            ("^attachment-([0-9a-f]{8,17})$", None),
            ("^peering-([0-9a-f]{8,17})$", None),
            ("^core-network-([0-9a-f]{8,17})$", None),
            ("^[\\s\\S]*$", None),
        ];
        for (pattern, expected) in cases {
            let stated = admitted_id_form(pattern);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {pattern:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
