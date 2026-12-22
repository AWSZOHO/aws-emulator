// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT this service's own request validator holds a member to where the expression
//! the model PUBLISHES for that member merely GENERALISES it.
//!
//! ## The rule
//!
//! A member's expression is a rule about the REQUEST: a value outside it is refused in the
//! input-validation plane — the constraint envelope naming the member and quoting the
//! expression ([`super::validation`]) — before anything the request names is resolved and
//! before any handler is asked. Where the validator in front of this service measures a member
//! against a NARROWER class than its published expression describes, that rule reaches no
//! request here at all: the value satisfies the expression, travels past the boundary and is
//! answered from a lookup or from an identifier the handler could not read — a different error
//! class and a diagnostic about a different fault.
//!
//! ## Which class, and which member
//!
//! An ARN names ONE resource, and the resource segment of a queue's ARN is `queue/<queue id>`:
//! the identifier it carries is a NAME of this service, written in the charset every name
//! member of this model declares (`^[a-zA-Z0-9_.-]+$`,
//! [`crate::state::is_resource_name_character`]), and a value carrying anything else there
//! names no queue — this service's validator refuses it as invalid input rather than letting it
//! reach a lookup. The published expression generalises that: its resource tail is `\S+`, which
//! a path separator, an ARN's own `:` and every other non-blank character are among, so the
//! expression admits an identifier that is no name of this service at all.
//!
//! The class is the CHARSET and not the name's LENGTH: an identifier longer than a name of this
//! service may be is one the class admits, and is read by the operation that addresses the
//! queue instead ([`crate::state::queue_arn_format_refusal`]).
//!
//! The class follows the MEMBER as its own input shape declares it, which is why it is keyed
//! here by the expression the model declares for that member
//! ([`::service_common::unapplied_patterns::AppliedClass`]): a `ChannelARN` and a `StreamARN`
//! carrying an identifier that is no name of this service are answered by the operation's own
//! layer, on the FORMAT of the identifier ([`crate::state::channel_arn_format_refusal`],
//! [`crate::state::stream_arn_format_refusal`]), and keep their published expression as the
//! class their boundary applies.
//!
//! ## What is NOT decided here
//!
//! Nothing about the refusal: the clause quotes the member's DECLARED expression and is stated
//! in the envelope, the error code and the status [`super::validation`] owns, beside the
//! violations the framework's own walk found. Nor is the rest of the queue ARN grammar: an
//! identifier this class ADMITS that still names no queue of this service — one longer than a
//! name of this service may be — is read by the operation that addresses the queue and refused
//! on its FORMAT ([`crate::state::queue_arn_format_refusal`]), which is a different answer about
//! a different fault. The queue RECORD surface states its own parameter errors instead of this
//! envelope ([`super::queue_parameters`]), so no class is applied for it here.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::unapplied_patterns::{modelled_pattern_admits, AdmittedValues};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The expression `QueueARN` declares, as the model writes it
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#QueueARN")`).
const QUEUE_ARN: &str = r"^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$";

/// The resource segment a queue's ARN carries, as that expression spells it: the segment the
/// queue's own identifier follows.
const QUEUE_RESOURCE: &str = ":queue/";

/// Which values the class this service's validator applies to the member declaring `declared`
/// admits, or `None` for an expression it applies as published.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its model
/// declares and a member whose expression is not among these is untouched.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        QUEUE_ARN => Some(names_one_queue),
        _ => None,
    }
}

/// Whether `value` names ONE queue: the identifier after the queue's resource segment is
/// written in the charset a name of this service is written in, and the published expression
/// accounts for the value.
///
/// The resource segment read is the LAST one the value carries, which is the segment the
/// operation behind this layer reads the queue's identifier out of too: the published
/// expression's region segment is `.*`, so a value carrying that same text ahead of its account
/// still names its queue in the last segment, and the two layers agree on which segment the
/// identifier is.
///
/// Two independent reads and no expression of this module's own: the text is the MODEL's, held
/// to by the same engines every other request of this tree is held to
/// ([`modelled_pattern_admits`]), and the one thing that text reads more widely is what its
/// resource tail reaches, which is a linear pass over the value against the charset the model
/// declares for a name ([`crate::state::is_resource_name_character`]).
fn names_one_queue(value: &str) -> bool {
    value
        .rsplit_once(QUEUE_RESOURCE)
        .is_some_and(|(_, identifier)| {
            !identifier.is_empty()
                && identifier
                    .chars()
                    .all(crate::state::is_resource_name_character)
        })
        && modelled_pattern_admits(QUEUE_ARN, value)
}

/// Every value of `req` this service's validator refuses for the class it applies to its
/// member, for the operation `O` — each reported as that member's DECLARED expression, for
/// [`super::validation`] to word.
///
/// Empty for the queue RECORD surface, whose own model declares no validation error and whose
/// refusals are the parameter sentences its own layer states ([`super::queue_parameters`]), and
/// empty for every operation none of whose members has a class to apply, which is read off the
/// input schema before the request is read at all.
///
/// What this body compiles per operation is the forwarding alone: the deciding around it is the
/// shared walk's and [`stated_violations`]'s, which are one body for every operation, because
/// the one integration-test binary of this workspace links every service crate at once and a
/// generic body is one copy per operation of each of them.
pub(super) fn violations_outside_the_applied_class<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    if super::queue_parameters::states_its_own_parameter_errors::<O>() {
        return Vec::new();
    }
    stated_violations(
        ::service_common::unapplied_patterns::violations_outside_the_applied_class::<O>(
            protocol,
            req,
            applied_class,
            &[],
        ),
    )
}

/// The violations of `found`, without the echoes beside them: the violation already carries the
/// echo this service's clause would quote, and which half a clause states is decided where every
/// other clause rule lives ([`super::validation`]).
fn stated_violations(found: Vec<(Violation, SubmittedEcho)>) -> Vec<Violation> {
    found
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect()
}

/// The violations of one refused request, stated TOGETHER: the ones the framework's own walk
/// found and the ones `outside` the class this service applies, in the order one refusal states
/// its clauses — and the walk's own alone where the class refused nothing.
///
/// Non-generic for the reason above: the merge is the same for every operation, so only the
/// operation's input schema reaches it.
pub(super) fn stated_together(
    schema: &'static ::aws_smithy_schema::Schema,
    walked: Vec<Violation>,
    outside: Vec<Violation>,
) -> Vec<Violation> {
    if outside.is_empty() {
        return walked;
    }
    ::service_common::unapplied_patterns::stated_together(schema, walked, outside)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expression this module keys its class by is one the MODEL really declares for the
    /// member, read off the model that generated this crate.
    #[test]
    fn the_class_is_keyed_by_an_expression_the_model_declares() {
        let model = ::std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json"
        ))
        .expect("the model that generated this crate ships beside it");
        assert!(
            model.contains(&QUEUE_ARN.replace('\\', "\\\\")),
            "expected the model to declare {QUEUE_ARN:?}"
        );
        assert!(
            applied_class(QUEUE_ARN).is_some(),
            "expected a class for {QUEUE_ARN:?}"
        );
        assert!(
            applied_class(r"^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$").is_none(),
            "expected no class for the stream ARN's expression, whose boundary applies it as \
             published"
        );
    }

    /// RULE: the class admits a value the published expression accounts for whose queue
    /// identifier is written in the charset a NAME of this service is written in, and nothing
    /// else.
    ///
    /// The rows span what the class decides: an identifier at and past the length a name of
    /// this service may be (both inside the class, since the class is the charset and not the
    /// length), each character the charset admits, the two separators an ARN writes, one and
    /// two further path segments, a trailing separator, and values the published expression
    /// itself excludes.
    #[test]
    fn the_class_admits_an_identifier_written_as_a_name_of_this_service() {
        let account = ::engine::emulator_account_id();
        let queue_arn =
            |identifier: &str| format!("arn:aws:kinesis:us-west-2:{account}:queue/{identifier}");
        // (case, the value, whether the class admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "the identifier a create mints",
                queue_arn("b739880c5e591e9212301a639c3c3629"),
                true,
            ),
            ("a short name", queue_arn("a-queue"), true),
            (
                "every character the charset admits",
                queue_arn("aZ09_.-"),
                true,
            ),
            (
                // The length of the identifier is no part of this class: a name past the
                // length a name of this service may be is read by the operation instead.
                "an identifier at the length a name may be",
                queue_arn(&"q".repeat(128)),
                true,
            ),
            (
                "an identifier one past the length a name may be",
                queue_arn(&"q".repeat(129)),
                true,
            ),
            (
                "the recorded case: one further path segment",
                queue_arn("a-queue/extra"),
                false,
            ),
            (
                "the other recorded case: a separator of another ARN segment",
                queue_arn("a-queue:extra"),
                false,
            ),
            (
                "two further path segments",
                queue_arn("a-queue/extra/more"),
                false,
            ),
            ("a trailing separator", queue_arn("a-queue/"), false),
            ("a leading separator", queue_arn("/a-queue"), false),
            (
                "an identifier carrying a character no name of this service does",
                queue_arn("a-queue%2Fextra"),
                false,
            ),
            (
                // Outside the published expression itself, which the class can never be
                // looser than.
                "an identifier carrying a space",
                queue_arn("a queue"),
                false,
            ),
            ("no identifier at all", queue_arn(""), false),
            (
                // The segment read is the LAST one: a value carrying that same text in the
                // region segment the published expression leaves as `.*` still names its queue
                // in the last segment, which is the segment the operation behind this layer
                // reads the identifier out of too.
                "the resource text repeated in the region segment",
                format!("arn:aws:kinesis:queue/x:{account}:queue/a-queue"),
                true,
            ),
            (
                "a resource that is not a queue's",
                format!("arn:aws:kinesis:us-west-2:{account}:stream/a-stream"),
                false,
            ),
            ("no ARN at all", "a-queue".to_string(), false),
        ];

        let admits = applied_class(QUEUE_ARN).expect("the queue ARN carries a class");
        for (case, value, admitted) in rows {
            assert_eq!(
                admits(&value),
                admitted,
                "case {case:?}: expected the class to admit it = {admitted}, got {:?}",
                admits(&value)
            );
        }
    }
}
