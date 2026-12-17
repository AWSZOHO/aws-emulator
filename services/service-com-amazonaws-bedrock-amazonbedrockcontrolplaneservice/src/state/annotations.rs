// SPDX-License-Identifier: CC0-1.0

//! The ANNOTATION SET of an Automated Reasoning policy build workflow: the corrections to
//! the policy's rules, variables and types a build carries, and the hash that identifies
//! the set a read reports.
//!
//! One file per concern of this service's store: the record the set is held on lives with
//! the rest of the build workflow family ([`super::automated_reasoning_policies`]), and the
//! rendering and the digest of that set — which every operation reporting an
//! `annotationSetHash` shares — live here.

use ::serde_json::{Map, Value};

use crate::ops::types::{
    AutomatedReasoningPolicyAnnotation, AutomatedReasoningPolicyTypeValueAnnotation,
};

/// The members `AutomatedReasoningPolicyAnnotation` declares, in the order the model
/// declares them
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")`).
///
/// Both halves of [`annotation_set_hash`] read this list: the canonical document of ONE
/// annotation states every one of these members, and the SET is digested in this order.
const ANNOTATION_MEMBERS: [&str; 13] = [
    "addType",
    "updateType",
    "deleteType",
    "addVariable",
    "updateVariable",
    "deleteVariable",
    "addRule",
    "updateRule",
    "deleteRule",
    "addRuleFromNaturalLanguage",
    "updateFromRulesFeedback",
    "updateFromScenarioFeedback",
    "ingestContent",
];

/// The members `AutomatedReasoningPolicyTypeValueAnnotation` declares, in the order the
/// model declares them — the same rule one level down, for the corrections to ONE value of
/// a custom type an `updateType` annotation carries.
const TYPE_VALUE_MEMBERS: [&str; 3] = ["addTypeValue", "updateTypeValue", "deleteTypeValue"];

/// The `annotationSetHash` of a build workflow's annotation set: 128 digits of `[0-9a-z]`,
/// as `AutomatedReasoningPolicyHash` requires
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyHash")`).
///
/// A function of the annotation SET alone, exactly as [`super::policy_definition_hash`] is a
/// function of the definition alone, so a read of a set reports the hash a write of that
/// same set reports and any change to the set — a different annotation, or a different value
/// in one — changes it. That is what the member documents it for: "a hash value representing
/// the current state of the annotations … used for optimistic concurrency control when
/// updating annotations"
/// (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyAnnotations")`).
///
/// The digest is SHA-512 hex, whose 128 lowercase hex digits are exactly the width and the
/// alphabet the shape admits — the same digest and the same reason as the policy
/// definition's hash — taken over a canonical rendering of the set rather than over the
/// request bytes, so a set written two ways hashes alike. That rendering is the canonical
/// document of each annotation ([`canonical_annotation`]), the documents separated by a
/// comma and FRAMED BY NOTHING, in the order the union declares the correction each one
/// is — so:
///
/// * a set holding no annotations renders as no bytes at all, and hashes to the SHA-512 of
///   the empty input, which is RECORDED behaviour: the one annotation set whose content is
///   known from its digest alone is the empty one, and Amazon Bedrock publishes the digest of
///   zero bytes for it (the same reasoning that fixes
///   [`super::POLICY_DEFINITION_DIGEST_FORMAT_VERSION`] from the one definition whose content
///   its digest fixes);
/// * a set holding the same corrections written in another order hashes alike, because the
///   sequence the digest is taken over is the model's declaration order rather than the order
///   the writer listed them in — also RECORDED, from a set whose two corrections are
///   published in one order and digested in the other. Annotations asking for the SAME kind
///   of correction keep the order they were written in, since nothing else orders them.
///
/// The whole rendering — the null-filled union documents, the comma between them and that
/// order — is what the wire corpus `simparity-wire-aws-v1` publishes: the annotation reads
/// and writes of the fixtures
/// `bedrock-automated-reasoning-import-build-assets-and-annotations` and
/// `bedrock-reasoning-policy-refine-annotations` replay against Amazon Bedrock's own digests
/// of their empty, one-correction and two-correction sets, which is what fixes it rather than
/// any one value quoted here.
#[must_use]
pub fn annotation_set_hash(annotations: &[AutomatedReasoningPolicyAnnotation]) -> String {
    use ::sha2::{Digest, Sha512};

    ::hex::encode(Sha512::digest(
        canonical_annotation_set(annotations).as_bytes(),
    ))
}

/// The one rendering [`annotation_set_hash`] digests, as its documentation states it: one
/// canonical document per annotation, in the model's declaration order of the corrections,
/// joined by a comma.
fn canonical_annotation_set(annotations: &[AutomatedReasoningPolicyAnnotation]) -> String {
    let mut documents: Vec<(usize, String)> = annotations
        .iter()
        .map(|annotation| {
            (
                annotation_member(annotation).1,
                canonical_annotation(annotation).to_string(),
            )
        })
        .collect();
    // A STABLE sort, so two corrections of one kind stay in the order they were written in.
    documents.sort_by_key(|(member, _)| *member);
    documents
        .iter()
        .map(|(_, document)| document.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

/// Which member of `AutomatedReasoningPolicyAnnotation` an annotation sets, as its NAME and
/// its position in [`ANNOTATION_MEMBERS`] — read off that one list rather than written out a
/// second time, so the name a document states and the order the set is digested in can never
/// disagree.
fn annotation_member(annotation: &AutomatedReasoningPolicyAnnotation) -> (&'static str, usize) {
    let name = match annotation {
        AutomatedReasoningPolicyAnnotation::addType(_) => "addType",
        AutomatedReasoningPolicyAnnotation::updateType(_) => "updateType",
        AutomatedReasoningPolicyAnnotation::deleteType(_) => "deleteType",
        AutomatedReasoningPolicyAnnotation::addVariable(_) => "addVariable",
        AutomatedReasoningPolicyAnnotation::updateVariable(_) => "updateVariable",
        AutomatedReasoningPolicyAnnotation::deleteVariable(_) => "deleteVariable",
        AutomatedReasoningPolicyAnnotation::addRule(_) => "addRule",
        AutomatedReasoningPolicyAnnotation::updateRule(_) => "updateRule",
        AutomatedReasoningPolicyAnnotation::deleteRule(_) => "deleteRule",
        AutomatedReasoningPolicyAnnotation::addRuleFromNaturalLanguage(_) => {
            "addRuleFromNaturalLanguage"
        }
        AutomatedReasoningPolicyAnnotation::updateFromRulesFeedback(_) => {
            "updateFromRulesFeedback"
        }
        AutomatedReasoningPolicyAnnotation::updateFromScenarioFeedback(_) => {
            "updateFromScenarioFeedback"
        }
        AutomatedReasoningPolicyAnnotation::ingestContent(_) => "ingestContent",
    };
    let position = ANNOTATION_MEMBERS
        .iter()
        .position(|member| *member == name)
        .unwrap_or(ANNOTATION_MEMBERS.len());
    (name, position)
}

/// One annotation as its canonical JSON document: the WHOLE union — every member the model
/// declares, in the order it declares them, the twelve this annotation does not ask for as
/// `null` — carrying the members of the correction it does ask for, each of those in the
/// model's order too and an absent optional one as `null`.
///
/// So the document depends on the correction's CONTENT and on nothing else: not on which
/// members the request spelled, not on the order they reached the handler in, and not on the
/// request's whitespace. RECORDED behaviour, read off the one annotation set whose content is
/// known from its published digest.
fn canonical_annotation(annotation: &AutomatedReasoningPolicyAnnotation) -> Value {
    let member = annotation_member(annotation).0;
    let body = match annotation {
        AutomatedReasoningPolicyAnnotation::addType(added) => ::serde_json::json!({
            "name": added.name,
            "description": added.description,
            "values": added
                .values
                .iter()
                .map(|value| ::serde_json::json!({
                    "value": value.value,
                    "description": value.description,
                }))
                .collect::<Vec<_>>(),
        }),
        AutomatedReasoningPolicyAnnotation::updateType(updated) => ::serde_json::json!({
            "name": updated.name,
            "newName": updated.new_name,
            "description": updated.description,
            "values": updated
                .values
                .iter()
                .map(canonical_type_value_annotation)
                .collect::<Vec<_>>(),
        }),
        AutomatedReasoningPolicyAnnotation::deleteType(deleted) => ::serde_json::json!({
            "name": deleted.name,
        }),
        AutomatedReasoningPolicyAnnotation::addVariable(added) => ::serde_json::json!({
            "name": added.name,
            "type": added.r#type,
            "description": added.description,
        }),
        AutomatedReasoningPolicyAnnotation::updateVariable(updated) => ::serde_json::json!({
            "name": updated.name,
            "newName": updated.new_name,
            "description": updated.description,
        }),
        AutomatedReasoningPolicyAnnotation::deleteVariable(deleted) => ::serde_json::json!({
            "name": deleted.name,
        }),
        AutomatedReasoningPolicyAnnotation::addRule(added) => ::serde_json::json!({
            "expression": added.expression,
        }),
        AutomatedReasoningPolicyAnnotation::updateRule(updated) => ::serde_json::json!({
            "ruleId": updated.rule_id,
            "expression": updated.expression,
        }),
        AutomatedReasoningPolicyAnnotation::deleteRule(deleted) => ::serde_json::json!({
            "ruleId": deleted.rule_id,
        }),
        AutomatedReasoningPolicyAnnotation::addRuleFromNaturalLanguage(added) => {
            ::serde_json::json!({ "naturalLanguage": added.natural_language })
        }
        AutomatedReasoningPolicyAnnotation::updateFromRulesFeedback(feedback) => {
            ::serde_json::json!({
                "ruleIds": feedback.rule_ids,
                "feedback": feedback.feedback,
            })
        }
        AutomatedReasoningPolicyAnnotation::updateFromScenarioFeedback(feedback) => {
            ::serde_json::json!({
                "ruleIds": feedback.rule_ids,
                "scenarioExpression": feedback.scenario_expression,
                "feedback": feedback.feedback,
            })
        }
        AutomatedReasoningPolicyAnnotation::ingestContent(ingested) => ::serde_json::json!({
            "content": ingested.content,
        }),
    };
    union_document(&ANNOTATION_MEMBERS, member, body)
}

/// One `AutomatedReasoningPolicyTypeValueAnnotation` — the correction to ONE value of a
/// custom type an `updateType` annotation carries — as its canonical document, on the terms
/// [`canonical_annotation`] renders the annotation itself on.
fn canonical_type_value_annotation(value: &AutomatedReasoningPolicyTypeValueAnnotation) -> Value {
    let (member, body) = match value {
        AutomatedReasoningPolicyTypeValueAnnotation::addTypeValue(added) => (
            "addTypeValue",
            ::serde_json::json!({
                "value": added.value,
                "description": added.description,
            }),
        ),
        AutomatedReasoningPolicyTypeValueAnnotation::updateTypeValue(updated) => (
            "updateTypeValue",
            ::serde_json::json!({
                "value": updated.value,
                "newValue": updated.new_value,
                "description": updated.description,
            }),
        ),
        AutomatedReasoningPolicyTypeValueAnnotation::deleteTypeValue(deleted) => (
            "deleteTypeValue",
            ::serde_json::json!({ "value": deleted.value }),
        ),
    };
    union_document(&TYPE_VALUE_MEMBERS, member, body)
}

/// A union as its canonical document: `members` in the order the model declares them, the
/// one named by `member` carrying `body` and every other one `null`.
///
/// The ONE place that shape is stated, so the annotation union and the type-value union it
/// nests are rendered alike.
fn union_document(members: &[&str], member: &str, body: Value) -> Value {
    let mut body = Some(body);
    Value::Object(
        members
            .iter()
            .map(|name| {
                let value = if *name == member {
                    body.take().unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                ((*name).to_string(), value)
            })
            .collect::<Map<String, Value>>(),
    )
}
