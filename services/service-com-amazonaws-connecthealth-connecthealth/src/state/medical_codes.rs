// SPDX-License-Identifier: CC0-1.0

//! The medical codes a completed coding job reports, and the document it writes them in.
//!
//! # Where the codes come from
//!
//! The operation "generates medical codes (ICD-10 and CPT) for clinical text"
//! (`smithy_query(query="doc",shape="StartMedicalCodingJob",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`),
//! and nothing in THIS service links clinical text to a code set. The component that does is
//! Amazon Comprehend Medical's ICD-10-CM ontology linking (`InferICD10CM`), which this
//! emulator mounts beside this service, so the codes a job reports are the codes THAT plane
//! returned for the job's own stored text — asked over the emulator's in-process transport,
//! exactly as this service asks a FHIR server about a patient ([`super::insights_run`]) and
//! writes a job's work product into an object store ([`super::object_store_write`]). No
//! second terminology is held here, and nothing in this module reads a code off the text
//! itself.
//!
//! What an answer ESTABLISHES follows the same asymmetry those hops keep
//! ([`CodingAnswer`]): the entities it reports are the codes of the note, an ANSWERED
//! refusal is a note this emulator could not link at all (the linking pass accepts at most
//! the 10,000 characters its `OntologyLinkingBoundedLengthString` declares), and a call
//! NOTHING answered — no ontology-linking plane is mounted in this assembly — establishes
//! nothing, so the job keeps the write it owes rather than storing a document that reports
//! no codes nobody looked for.
//!
//! # The document
//!
//! The model declares no shape for the body — `medicalCodingOutput` carries only the URI of
//! the object
//! (`smithy_query(query="shape",shape="MedicalCodingOutput",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`)
//! — so its composition is RECORDED behaviour, stated here once: a single top-level
//! `medicalCodes` array, each of whose entries carries
//!
//! * `system`, the code set the code belongs to ([`ICD10_CODE_SYSTEM`] for a code the
//!   ICD-10-CM pass linked);
//! * `name`, the code itself, as that code set spells it;
//! * `unit`, how many of it the note supports — one per coded note ([`CODE_UNIT`]); and
//! * `evidence`, the passages of the note the code was read from, each carrying the passage
//!   `text` together with the `startOffset` and `endOffset` it sits at in the job's own
//!   input text.
//!
//! An offset counts CHARACTERS of that text, so `text[startOffset..endOffset]` is literally
//! the passage. The linking pass reports its own offsets in UTF-16 code units, which is how
//! Amazon Comprehend Medical counts a character, so each span is re-expressed in the note's
//! characters here ([`character_span`]) and a span that cuts no passage of the note it was
//! reported for is not carried into the document at all.

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

/// The code set a code the ICD-10-CM ontology-linking pass returned belongs to, as the
/// document's `system` member names it.
pub const ICD10_CODE_SYSTEM: &str = "ICD10";

/// How many of one code a coded note reports.
///
/// The document states a code once per note, with the quantity one: a note is the
/// documentation of a single encounter, however many of its passages state the code.
pub const CODE_UNIT: u32 = 1;

/// The signing name the ontology-linking plane authenticates a request under (that model's
/// `sigv4Name` / `endpointPrefix`,
/// `smithy_query(query="service_info",model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json")`).
const LINKING_SIGNING_NAME: &str = "comprehendmedical";

/// The `X-Amz-Target` the ICD-10-CM linking operation is addressed by: that service's own
/// target prefix and the operation name, which is how an `awsJson1_1` request names what it
/// calls.
const LINKING_TARGET: &str = "ComprehendMedical_20181030.InferICD10CM";

/// The media type an `awsJson1_1` request and its answer carry.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The most bytes an answer to the linking call is read from: a bound on what this service
/// holds in memory for one job, since the entity list the plane reports grows with the note
/// it was given.
const MAX_LINKING_ANSWER_BYTES: usize = 1 << 20;

/// The member the linking request carries the text in, and the members of its answer this
/// service reads
/// (`smithy_query(query="closure",operation="InferICD10CM",model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json")`).
const TEXT_MEMBER: &str = "Text";
const ENTITIES_MEMBER: &str = "Entities";
const CONCEPTS_MEMBER: &str = "ICD10CMConcepts";
const CODE_MEMBER: &str = "Code";
const BEGIN_OFFSET_MEMBER: &str = "BeginOffset";
const END_OFFSET_MEMBER: &str = "EndOffset";

/// One passage of the note a code was read from: the passage itself, and where it sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// The passage, which is literally the note's characters between the two offsets.
    pub text: String,
    /// The character offset the passage starts at.
    pub start_offset: usize,
    /// The character offset one past its last character.
    pub end_offset: usize,
}

/// One code a note supports, with every passage it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MedicalCode {
    /// The code set it belongs to, as the document names that set.
    pub system: String,
    /// The code itself, as that code set spells it.
    pub name: String,
    pub unit: u32,
    pub evidence: Vec<Evidence>,
}

/// What asking the ontology-linking plane about a job's text established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodingAnswer {
    /// The plane linked the note, and these are the codes it returned — EMPTY for a note it
    /// linked no code in, which is that plane reporting that the note supports none.
    Coded(Vec<MedicalCode>),
    /// The plane ANSWERED a refusal: it could not link this note at all.
    Refused,
    /// Nothing that links an ontology answered, so nothing is established about the note.
    Unanswered,
}

/// Ask the ICD-10-CM ontology-linking plane for the codes of `text`, in `region`, over this
/// emulator's own in-process transport.
///
/// The call reaches no network: it goes back into this same emulator, carries the credential
/// the framework hands this service (signed through the workspace's one in-process signer,
/// under the signing name that plane authenticates), and is answered by whatever
/// ontology-linking plane this assembly mounts.
pub async fn infer_medical_codes(
    callback: &EmbeddedEmulator,
    region: &str,
    text: &str,
) -> CodingAnswer {
    // The Region lands in the authority the question is addressed to, so it is held to the
    // Region-label form first, as every in-process question of this workspace holds it.
    let Some(region_label) = ::service_common::arn::region_label(region) else {
        return CodingAnswer::Unanswered;
    };
    let host = format!("{LINKING_SIGNING_NAME}.{region_label}.amazonaws.com");
    let Ok(payload) = ::serde_json::to_vec(&::serde_json::json!({ TEXT_MEMBER: text })) else {
        return CodingAnswer::Unanswered;
    };
    let Ok(mut request) = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", AWS_JSON_1_1)
        .header(::service_common::rpc_target::TARGET_HEADER, LINKING_TARGET)
        .body(payload)
    else {
        return CodingAnswer::Unanswered;
    };
    if ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        LINKING_SIGNING_NAME,
        region_label,
        callback,
    )
    .await
    .is_err()
    {
        return CodingAnswer::Unanswered;
    }
    let (parts, payload) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(payload)));
    let Ok(request) = ::aws_smithy_runtime_api::http::Request::try_from(request) else {
        return CodingAnswer::Unanswered;
    };
    let connector = callback.http_connector();
    let Ok(answer) = HttpConnector::call(&connector, request).await else {
        return CodingAnswer::Unanswered;
    };
    let linked = answer.status().is_success();
    let Some(bytes) = answer.body().bytes() else {
        return CodingAnswer::Unanswered;
    };
    if bytes.len() > MAX_LINKING_ANSWER_BYTES {
        return CodingAnswer::Unanswered;
    }
    // A call the front door refused reached no service at all, so it establishes nothing —
    // told from an addressed service's own answer by the workspace's one reading of that
    // refusal.
    if ::service_common::in_process_refusal::is_transport_refusal(bytes) {
        return CodingAnswer::Unanswered;
    }
    if !linked {
        return CodingAnswer::Refused;
    }
    let Ok(document) = ::serde_json::from_slice::<::serde_json::Value>(bytes) else {
        return CodingAnswer::Unanswered;
    };
    // Only an answer carrying the list that operation reports is an answer about the note.
    let Some(entities) = document
        .get(ENTITIES_MEMBER)
        .and_then(::serde_json::Value::as_array)
    else {
        return CodingAnswer::Unanswered;
    };
    CodingAnswer::Coded(codes_from_entities(text, entities))
}

/// The CHARACTER span of `text` that the UTF-16 code-unit span `begin..end` names.
///
/// The linking pass counts a character as Amazon Comprehend Medical counts one — in UTF-16
/// code units — while this document's offsets index the note's characters, so one span is
/// re-expressed in the other's unit here. `None` when either end falls inside a character or
/// past the end of the note, which is a span that cuts no passage of it.
fn character_span(text: &str, begin: usize, end: usize) -> Option<(usize, usize)> {
    if end < begin {
        return None;
    }
    let mut units = 0usize;
    let mut characters = 0usize;
    let mut start_at = None;
    let mut end_at = None;
    for character in text.chars() {
        if units == begin {
            start_at = Some(characters);
        }
        if units == end {
            end_at = Some(characters);
        }
        units += character.len_utf16();
        characters += 1;
    }
    // The end of the text is a position a span may name: an entity running to the last
    // character ends there.
    if units == begin {
        start_at = Some(characters);
    }
    if units == end {
        end_at = Some(characters);
    }
    Some((start_at?, end_at?))
}

/// The codes `entities` reports for `text`, as the document carries them.
///
/// One entry per CODE: an entity the pass linked to a code is a passage stating that code, so
/// two entities linked to one code are two passages of one entry rather than two entries. An
/// entity the pass linked no code to states no code, and one whose span cuts no passage of
/// the note cites nothing, so neither is carried. The order is the order the pass reports its
/// entities in, which is the order the note states them.
#[must_use]
pub fn codes_from_entities(text: &str, entities: &[::serde_json::Value]) -> Vec<MedicalCode> {
    let mut codes: Vec<MedicalCode> = Vec::new();
    for entity in entities {
        // The linked concepts are ranked by the pass's own score, so the code of the entity
        // is the one it ranked first.
        let linked = entity
            .get(CONCEPTS_MEMBER)
            .and_then(::serde_json::Value::as_array)
            .and_then(|concepts| concepts.first())
            .and_then(|concept| concept.get(CODE_MEMBER))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        if linked.is_empty() {
            continue;
        }
        let begin = entity
            .get(BEGIN_OFFSET_MEMBER)
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or_default();
        let end = entity
            .get(END_OFFSET_MEMBER)
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or_default();
        let Some((start_offset, end_offset)) = usize::try_from(begin)
            .ok()
            .zip(usize::try_from(end).ok())
            .and_then(|(begin, end)| character_span(text, begin, end))
        else {
            continue;
        };
        let passage: String = text.chars().take(end_offset).skip(start_offset).collect();
        if passage.is_empty() {
            continue;
        }
        let evidence = Evidence {
            text: passage,
            start_offset,
            end_offset,
        };
        match codes.iter_mut().find(|code| code.name == linked) {
            Some(code) => {
                if !code.evidence.contains(&evidence) {
                    code.evidence.push(evidence);
                }
            }
            None => codes.push(MedicalCode {
                system: ICD10_CODE_SYSTEM.to_string(),
                name: linked.to_string(),
                unit: CODE_UNIT,
                evidence: vec![evidence],
            }),
        }
    }
    codes
}

/// The document a completed job stores at the location it reports: `codes`, under the one
/// top-level member the recorded object carries.
#[must_use]
pub fn medical_codes_document(codes: &[MedicalCode]) -> ::serde_json::Value {
    let codes: Vec<::serde_json::Value> = codes
        .iter()
        .map(|code| {
            ::serde_json::json!({
                "system": code.system,
                "name": code.name,
                "unit": code.unit,
                "evidence": code
                    .evidence
                    .iter()
                    .map(|passage| ::serde_json::json!({
                        "text": passage.text,
                        "startOffset": passage.start_offset,
                        "endOffset": passage.end_offset,
                    }))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    ::serde_json::json!({ "medicalCodes": codes })
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::serde_json::json;

    /// One entity as the linking pass reports it, with its offsets in UTF-16 code units and
    /// its linked concepts ranked by that pass's own score.
    fn entity(text: &str, begin: usize, end: usize, code: &str) -> ::serde_json::Value {
        json!({
            "Text": text,
            "BeginOffset": begin,
            "EndOffset": end,
            "ICD10CMConcepts": [
                { "Code": code, "Description": "the concept it ranked first", "Score": 0.9 },
                { "Code": "Z00.00", "Description": "a lower-ranked candidate", "Score": 0.1 },
            ],
        })
    }

    /// Every passage a code cites is literally the note's characters between the offsets it
    /// is cited with — the invariant a consumer cuts the note by — whatever the note is.
    #[test]
    fn every_cited_passage_is_the_note_at_its_own_offsets() {
        // The rows differ along what the rule generalises over: where in the note the
        // passages sit, how many codes are reported, whether one code is stated twice, and
        // whether the note carries characters outside ASCII or outside the Basic Multilingual
        // Plane, where one character advances a reported offset by two.
        let rows: Vec<(&str, String, Vec<::serde_json::Value>)> = vec![
            (
                "one code at the start",
                "cough since Monday".to_string(),
                vec![entity("cough", 0, 5, "R05.9")],
            ),
            (
                "one code at the very end",
                "the patient reports a cough".to_string(),
                vec![entity("cough", 22, 27, "R05.9")],
            ),
            (
                "two codes",
                "hypertension and asthma".to_string(),
                vec![
                    entity("hypertension", 0, 12, "I10"),
                    entity("asthma", 17, 23, "J45.909"),
                ],
            ),
            (
                "one code stated twice",
                "cough; the cough is dry".to_string(),
                vec![
                    entity("cough", 0, 5, "R05.9"),
                    entity("cough", 11, 16, "R05.9"),
                ],
            ),
            (
                "a note carrying a character outside the Basic Multilingual Plane",
                "🩺 cough noted".to_string(),
                vec![entity("cough", 3, 8, "R05.9")],
            ),
            (
                "a note carrying characters outside ASCII",
                "fièvre et cough".to_string(),
                vec![entity("cough", 10, 15, "R05.9")],
            ),
        ];
        for (case, note, entities) in &rows {
            let characters: Vec<char> = note.chars().collect();
            let codes = codes_from_entities(note, entities);
            assert!(
                !codes.is_empty(),
                "case {case:?}: a linked note must report the codes the pass returned, got \
                 {codes:?}"
            );
            for code in &codes {
                assert_eq!(
                    (code.system.as_str(), code.unit),
                    (ICD10_CODE_SYSTEM, CODE_UNIT),
                    "case {case:?}: a linked code names its set and one unit, got {code:?}"
                );
                assert!(
                    !code.evidence.is_empty(),
                    "case {case:?}: a reported code cites the note, got {code:?}"
                );
                for passage in &code.evidence {
                    let cut: String = characters
                        .get(passage.start_offset..passage.end_offset)
                        .unwrap_or_default()
                        .iter()
                        .collect();
                    assert_eq!(
                        cut, passage.text,
                        "case {case:?}: the note at {}..{} must be the cited passage, got \
                         {cut:?} for {passage:?}",
                        passage.start_offset, passage.end_offset
                    );
                }
            }
        }
    }

    /// A code is reported exactly for an entity the pass LINKED, with the code it ranked
    /// first; an entity it linked nothing to, and a span that cuts no passage of the note,
    /// report nothing.
    #[test]
    fn only_a_linked_entity_whose_span_cuts_the_note_is_reported() {
        let note = "cough since Monday";
        // One row per answer shape the pass can report, over the same note.
        let rows: Vec<(&str, Vec<::serde_json::Value>, Vec<&str>)> = vec![
            (
                "a linked entity",
                vec![entity("cough", 0, 5, "R05.9")],
                vec!["R05.9"],
            ),
            (
                "an entity with no linked concept",
                vec![json!({
                    "Text": "Monday",
                    "BeginOffset": 12,
                    "EndOffset": 18,
                    "ICD10CMConcepts": [],
                })],
                Vec::new(),
            ),
            (
                "an entity carrying no concepts member at all",
                vec![json!({ "Text": "cough", "BeginOffset": 0, "EndOffset": 5 })],
                Vec::new(),
            ),
            (
                "a span past the end of the note",
                vec![entity("cough", 100, 105, "R05.9")],
                Vec::new(),
            ),
            ("an empty span", vec![entity("", 5, 5, "R05.9")], Vec::new()),
            ("no entity at all", Vec::new(), Vec::new()),
        ];
        for (case, entities, expected) in &rows {
            let reported: Vec<String> = codes_from_entities(note, entities)
                .into_iter()
                .map(|code| code.name)
                .collect();
            assert_eq!(
                reported,
                expected
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<_>>(),
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// Two entities linked to ONE code are two passages of one entry, in the order the note
    /// states them, and a repeated span is cited once.
    #[test]
    fn entities_sharing_a_code_are_one_entry() {
        let note = "cough; the cough is dry";
        let codes = codes_from_entities(
            note,
            &[
                entity("cough", 0, 5, "R05.9"),
                entity("cough", 11, 16, "R05.9"),
                entity("cough", 11, 16, "R05.9"),
            ],
        );
        assert_eq!(
            codes.len(),
            1,
            "one code is one entry however many passages state it, got {codes:?}"
        );
        assert_eq!(
            codes
                .first()
                .map(|code| code
                    .evidence
                    .iter()
                    .map(|passage| (passage.start_offset, passage.end_offset))
                    .collect::<Vec<_>>())
                .unwrap_or_default(),
            vec![(0, 5), (11, 16)],
            "the passages are the note's own spans, each once, got {codes:?}"
        );
    }

    /// The document carries the codes under the one top-level member the recorded object
    /// carries, with every member of an entry present — and an empty array for a note the
    /// pass linked no code in.
    #[test]
    fn the_document_carries_the_codes_under_its_one_member() {
        let note = "hypertension and asthma";
        let codes = codes_from_entities(
            note,
            &[
                entity("hypertension", 0, 12, "I10"),
                entity("asthma", 17, 23, "J45.909"),
            ],
        );
        let document = medical_codes_document(&codes);
        let written = document["medicalCodes"]
            .as_array()
            .unwrap_or_else(|| panic!("the document carries medicalCodes, got {document}"));
        assert_eq!(
            written.len(),
            2,
            "every code the pass returned is carried, got {document}"
        );
        for code in written {
            assert_eq!(
                (code["system"].as_str(), code["unit"].as_u64()),
                (Some(ICD10_CODE_SYSTEM), Some(u64::from(CODE_UNIT))),
                "every entry states its code set and unit, got {code}"
            );
            assert!(
                code["name"].as_str().is_some_and(|name| !name.is_empty()),
                "every entry names its code, got {code}"
            );
            let evidence = code["evidence"]
                .as_array()
                .unwrap_or_else(|| panic!("every entry cites the note, got {code}"));
            for passage in evidence {
                let start = passage["startOffset"].as_u64().unwrap_or_default() as usize;
                let end = passage["endOffset"].as_u64().unwrap_or_default() as usize;
                let cut: String = note.chars().take(end).skip(start).collect();
                assert_eq!(
                    passage["text"].as_str(),
                    Some(cut.as_str()),
                    "a cited passage is the note at its own offsets, got {passage}"
                );
            }
        }
        assert_eq!(
            medical_codes_document(&[]),
            json!({ "medicalCodes": [] }),
            "a note the pass linked no code in carries no code"
        );
    }
}
