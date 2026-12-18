// SPDX-License-Identifier: CC0-1.0

//! Applying the guardrail an INVOKE-API request NAMED, over the body that request carries.
//!
//! `InvokeModel` and `InvokeModelWithResponseStream` turn a guardrail on with
//! `guardrailIdentifier` and `guardrailVersion` — "the unique identifier of the guardrail that
//! you want to use. If you don't provide a value, no guardrail is applied to the invocation" —
//! so a request that names one is INVOKED UNDER it: the prompt the body carries is evaluated
//! against the revision's policies on the input side, the text the turn serves on the output
//! side, and the body the caller gets back reports what the guardrail did
//! ([`super::enforced_guardrail::GUARDRAIL_ACTION_FIELD`]) — the service's own member, the same
//! one the account-enforced guardrail reports its action under, so a caller reads one member
//! whichever guardrail applied.
//!
//! The POLICIES are the ones the control plane published for that revision
//! ([`super::guardrail_registry`]) and the evaluation is the one `ApplyGuardrail` and the
//! Converse surfaces run ([`super::guardrail_evaluation::apply`]), so a guardrail cannot block
//! one surface and pass another for the same text. What this module contributes is what the
//! INVOKE surfaces submit to it: the prompt text out of the invoked family's own request object,
//! and — where the body asked for SELECTIVE guarding — only the spans that body marked.
//!
//! Two guardrails can apply to one invocation: the one the request named and the one this
//! account enforces ([`super::enforced_guardrail`]). Each is applied in turn, over the turn the
//! previous stage left, and the one action member reports the stronger of what they did
//! ([`reported_action`]), so an invocation either of them intervened on is reported as one that
//! was intervened on.
//!
//! Nothing here writes: it reads the published revision and evaluates text against it.

use super::enforced_guardrail::{ACTION_INTERVENED, ACTION_NONE};
use super::guardrail_evaluation::{apply, GuardedContent};
use super::guardrail_registry::{self, ResolvedGuardrail};
use super::{InvokeTurn, ModelEntry, ModelFamily};
use crate::ops::types::GuardrailAssessment;

/// The guardrail an invoke request named, with the text that request submitted to it.
///
/// Resolving the revision needs this service's store and is cheap; evaluating the policies
/// against the text is neither, so the two are separate — exactly as the Converse surfaces
/// split them ([`super::guardrail_evaluation::converse_guardrail`]).
#[derive(Debug, Clone)]
pub struct NamedGuardrail {
    applied: ResolvedGuardrail,
    /// The text the body submits to the guardrail, each piece as the body carries it.
    guarded: Vec<String>,
}

/// The guardrail the request's own reference names, or `None` where it named none, named one
/// this account does not hold, or carries no body a guardrail can read.
///
/// A request this plane SERVES has already been held to the guardrail rules the model documents
/// ([`super::validate_invoke_request`]), which refuse a reference addressing no guardrail, one
/// naming no revision and one this account does not hold — so `None` here is the unguarded
/// invocation, not a refusal withheld.
///
/// Call it with no store of this service held.
#[must_use]
pub fn named<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identifier: Option<&str>,
    version: Option<&str>,
    body: &[u8],
) -> Option<NamedGuardrail> {
    let identifier = identifier
        .map(str::trim)
        .filter(|identifier| !identifier.is_empty())?;
    // `guardrailVersion`'s own pattern admits the empty string, which selects no revision; a
    // reference that states none is read against the guardrail's working revision, the one
    // every other surface of this plane reads such a reference against.
    let version = version
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .unwrap_or(guardrail_registry::DRAFT_VERSION);
    let applied = guardrail_registry::resolve(engine, identifier, version)?;
    let parsed = ::serde_json::from_slice::<::serde_json::Value>(body).ok()?;
    let guarded = guarded_pieces(&parsed);
    Some(NamedGuardrail { applied, guarded })
}

/// The guardrail stage of an invoke request that named one: the turn to serve under it, and the
/// action to report.
///
/// The input side is evaluated first and short-circuits the rest, as it does on the Converse
/// surfaces: a prompt the guardrail blocked is one the model answered nothing for, so the turn
/// carries the revision's blocked INPUT messaging. A text the output side blocked carries the
/// blocked OUTPUT messaging instead, and one a policy only MASKED is served with the values it
/// matched masked in it.
///
/// Synchronous, CPU-bound work with no await of its own, over text
/// [`super::guardrail_checks::budgeted_texts`] bounds: a request-time caller runs it off the
/// async worker, as every other guardrail stage of this service does.
///
/// `trace` says whether the request asked for the guardrail's own assessments and for the whole
/// of them (`X-Amzn-Bedrock-Trace`); where it asked, the body the invocation answers carries
/// them ([`TRACE_FIELD`]).
#[must_use]
pub fn guard_invoke_turn(
    guardrail: NamedGuardrail,
    model: &ModelEntry,
    family: ModelFamily,
    trace: Trace,
    turn: InvokeTurn,
) -> (InvokeTurn, &'static str) {
    let NamedGuardrail { applied, guarded } = guardrail;
    let on_input = apply(&applied, &submitted(guarded), true, trace.full);
    // The INPUT side is read first and short-circuits the rest: a prompt the guardrail refused is
    // one the model answered nothing for, so there is no generation to assess and the trace
    // reports the input assessment alone.
    if on_input.blocked {
        let mut turn = turn.intervened(
            family,
            &model.model_id,
            applied.policies.blocked_messaging(true),
        );
        traced(
            &mut turn,
            &trace,
            &applied.id,
            None,
            &on_input.assessment,
            None,
        );
        return (turn, ACTION_INTERVENED);
    }
    let generated = turn.text.clone();
    let on_output = apply(&applied, &submitted(vec![generated.clone()]), false, trace.full);
    let mut turn = if on_output.blocked {
        turn.intervened(
            family,
            &model.model_id,
            applied.policies.blocked_messaging(false),
        )
    } else if let Some(masked) = on_output.outputs.first() {
        // A policy that masks rather than blocks leaves the turn served, with the values it
        // matched masked in the text it carries — which is a different body than the model
        // generated, so the invocation is one the guardrail acted on.
        turn.intervened(family, &model.model_id, masked)
    } else {
        turn
    };
    let acted = on_output.blocked || !on_output.outputs.is_empty();
    traced(
        &mut turn,
        &trace,
        &applied.id,
        Some(&generated),
        &on_input.assessment,
        Some(&on_output.assessment),
    );
    match acted {
        true => (turn, ACTION_INTERVENED),
        // The guardrail was applied and acted on nothing, which is reported too: a caller can
        // tell a guarded invocation that passed from an unguarded one.
        false => (turn, ACTION_NONE),
    }
}

/// `X-Amzn-Bedrock-Trace` — whether the request asked for the guardrail's own assessments on the
/// body it gets back, and for the whole of them rather than only what the policies placed.
///
/// Source: `InvokeModelRequest$trace` and its `Trace` enum
/// (`smithy_query(query="shape",shape="Trace")`: `DISABLED | ENABLED | ENABLED_FULL`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Trace {
    pub traced: bool,
    pub full: bool,
}

impl Trace {
    /// The trace the request asked for, as its own header named it.
    #[must_use]
    pub fn named(trace: Option<&str>) -> Self {
        let named = trace.unwrap_or_default().trim();
        let full = named.eq_ignore_ascii_case(TRACE_ENABLED_FULL);
        Self {
            traced: full || named.eq_ignore_ascii_case(TRACE_ENABLED),
            full,
        }
    }
}

/// The `Trace` values that ask for the assessments.
const TRACE_ENABLED: &str = "ENABLED";
const TRACE_ENABLED_FULL: &str = "ENABLED_FULL";

/// The member Amazon Bedrock itself adds to the body of a TRACED invocation, carrying what the
/// guardrail assessed. Like [`super::enforced_guardrail::GUARDRAIL_ACTION_FIELD`] it is no
/// model's response field and no modelled member of this service's shapes — the service injects
/// it into the body — which is why it travels as a body member rather than as a modelled one.
pub const TRACE_FIELD: &str = "amazon-bedrock-trace";

/// The members that trace carries: the guardrail's own section, the text it assessed on the
/// output side, the input assessment keyed by the guardrail that made it, and one such map per
/// assessed output.
const TRACE_GUARDRAIL_MEMBER: &str = "guardrail";
const TRACE_MODEL_OUTPUT_MEMBER: &str = "modelOutput";
const TRACE_INPUT_MEMBER: &str = "input";
const TRACE_OUTPUTS_MEMBER: &str = "outputs";

/// Write the guardrail's assessments onto the body this invocation answers, where the request
/// asked for them.
///
/// `model_output` is the text the OUTPUT side assessed, which an invocation blocked on its input
/// has none of — nothing was generated for it — and `output` is that side's assessment, absent
/// for the same reason. Each assessment is keyed by the guardrail that made it, as every trace
/// of this service keys one.
fn traced(
    turn: &mut InvokeTurn,
    trace: &Trace,
    guardrail_id: &str,
    model_output: Option<&str>,
    input: &GuardrailAssessment,
    output: Option<&GuardrailAssessment>,
) {
    if !trace.traced {
        return;
    }
    let Some(body) = turn.response.as_object_mut() else {
        return;
    };
    let keyed = |assessment: &GuardrailAssessment| {
        ::serde_json::json!({ guardrail_id: assessment_json(assessment) })
    };
    let mut guardrail = ::serde_json::Map::new();
    if let Some(generated) = model_output {
        guardrail.insert(
            TRACE_MODEL_OUTPUT_MEMBER.to_string(),
            ::serde_json::json!([generated]),
        );
    }
    guardrail.insert(TRACE_INPUT_MEMBER.to_string(), keyed(input));
    guardrail.insert(
        TRACE_OUTPUTS_MEMBER.to_string(),
        match output {
            Some(assessment) => ::serde_json::json!([keyed(assessment)]),
            None => ::serde_json::json!([]),
        },
    );
    body.insert(
        TRACE_FIELD.to_string(),
        ::serde_json::json!({ TRACE_GUARDRAIL_MEMBER: ::serde_json::Value::Object(guardrail) }),
    );
}

/// One assessment as the JSON document a trace carries it in.
///
/// An assessment is a MODELLED shape — the very one `ApplyGuardrail` answers in its own
/// `assessments` — so it is rendered through that operation's own schema by the tree's one
/// schema-driven renderer of a modelled shape to JSON
/// (`service_common::management_events::recorded_shape`, whose member names are the model's own),
/// rather than by a hand-written mapping that could drift from the shape it renders.
fn assessment_json(assessment: &GuardrailAssessment) -> ::serde_json::Value {
    let answered = crate::ops::types::ApplyGuardrailOutput {
        assessments: vec![assessment.clone()],
        ..crate::ops::types::ApplyGuardrailOutput::default()
    };
    ::service_common::management_events::recorded_shape(
        &answered,
        crate::ops::types::APPLY_GUARDRAIL_OUTPUT_SCHEMA,
        ::service_common::management_events::WithheldFromRecord::default(),
    )
    .get(ASSESSMENTS_MEMBER)
    .and_then(|assessments| assessments.get(0))
    .cloned()
    .unwrap_or_else(|| ::serde_json::Value::Object(::serde_json::Map::new()))
}

/// The member of that answer the assessment is rendered under.
const ASSESSMENTS_MEMBER: &str = "assessments";

/// What ONE side submits to the guardrail: the texts, with none of the qualified material a
/// contextual grounding filter scores against — an invoke body carries no grounding source and
/// no query, those being blocks of the apply and Converse surfaces alone.
fn submitted(texts: Vec<String>) -> GuardedContent {
    GuardedContent {
        guarded: texts,
        ..GuardedContent::default()
    }
}

/// The ONE action an invocation reports for the guardrails that applied to it: the stronger of
/// what the request's own guardrail and the account-enforced one did.
///
/// An invocation either of them INTERVENED on is reported as intervened; one they both merely
/// passed is reported as passed; and one no guardrail applied to at all reports no action member
/// at all, which is what tells an unguarded invocation from a guarded one that passed.
#[must_use]
pub fn reported_action(
    named: Option<&'static str>,
    enforced: Option<&'static str>,
) -> Option<&'static str> {
    match (named, enforced) {
        (None, None) => None,
        (acted, other) if acted == Some(ACTION_INTERVENED) || other == Some(ACTION_INTERVENED) => {
            Some(ACTION_INTERVENED)
        }
        _ => Some(ACTION_NONE),
    }
}

/// The text the body submits to the guardrail it named.
///
/// The whole prompt the invoked family's request object carries
/// ([`super::prompt_text_pieces_of_json`] is this service's one reader of those members), or —
/// where the body asked for SELECTIVE guarding, by naming a tag suffix in its inline
/// configuration — only the spans that body MARKED with the matching tag: "use tags to
/// selectively evaluate content", so content outside them is content the request did not submit.
fn guarded_pieces(parsed: &::serde_json::Value) -> Vec<String> {
    let pieces = super::prompt_text_pieces_of_json(parsed);
    let Some(suffix) = super::guarded_tag_suffix(parsed) else {
        return pieces;
    };
    pieces
        .iter()
        .flat_map(|piece| super::guarded_spans(piece, suffix))
        .collect()
}

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::*;

    /// RULE: a guarded invocation reports ONE action member for every guardrail that applied to
    /// it, and an invocation no guardrail applied to reports none — so a caller tells an
    /// unguarded call from a guarded one that passed.
    #[test]
    fn the_reported_action_is_the_stronger_of_what_the_guardrails_did() {
        for (case, named, enforced, expected) in [
            ("no guardrail applied at all", None, None, None),
            (
                "the request's guardrail passed, no enforcement",
                Some(ACTION_NONE),
                None,
                Some(ACTION_NONE),
            ),
            (
                "the request's guardrail intervened",
                Some(ACTION_INTERVENED),
                None,
                Some(ACTION_INTERVENED),
            ),
            (
                "the enforced guardrail intervened, the request's passed",
                Some(ACTION_NONE),
                Some(ACTION_INTERVENED),
                Some(ACTION_INTERVENED),
            ),
            (
                "the request's intervened, the enforced one passed",
                Some(ACTION_INTERVENED),
                Some(ACTION_NONE),
                Some(ACTION_INTERVENED),
            ),
            (
                "both passed",
                Some(ACTION_NONE),
                Some(ACTION_NONE),
                Some(ACTION_NONE),
            ),
            (
                "only the account enforces one, and it passed",
                None,
                Some(ACTION_NONE),
                Some(ACTION_NONE),
            ),
        ] {
            let reported = reported_action(named, enforced);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: what a body submits to the guardrail it named is the prompt text of the invoked
    /// family's request object, and only the MARKED spans where the body asked for selective
    /// guarding.
    ///
    /// The rows differ along the family whose request object carries the prompt and whether the
    /// body marks content: an unmarked body of two families, a marked body, and a body whose
    /// marking names a suffix nothing in it carries.
    #[test]
    fn a_body_submits_its_prompt_or_only_the_spans_it_marked() {
        let tagged = "before <amazon-bedrock-guardrails-guardContent_x>the marked part\
                      </amazon-bedrock-guardrails-guardContent_x> after";
        for (case, body, expected) in [
            (
                "a Converse-shaped body, unmarked",
                json!({"messages": [{"role": "user", "content": [{"text": "a plain prompt"}]}]}),
                vec!["a plain prompt".to_string()],
            ),
            (
                "a raw-prompt body, unmarked",
                json!({"prompt": "a plain prompt"}),
                vec!["a plain prompt".to_string()],
            ),
            (
                "a body that marks the content to guard",
                json!({
                    "amazon-bedrock-guardrailConfig": {"tagSuffix": "x"},
                    "prompt": tagged,
                }),
                vec!["the marked part".to_string()],
            ),
            (
                "a body whose marking names a suffix nothing carries",
                json!({
                    "amazon-bedrock-guardrailConfig": {"tagSuffix": "y"},
                    "prompt": tagged,
                }),
                Vec::new(),
            ),
        ] {
            let submitted = guarded_pieces(&body);
            assert_eq!(
                submitted, expected,
                "case {case:?}: expected {expected:?}, got {submitted:?}"
            );
        }
    }
}
