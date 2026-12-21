// SPDX-License-Identifier: CC0-1.0

//! The embedding stage every surface of this service that answers a VECTOR answers from:
//! how a text-embedding request is read, what the vector carries, and the response envelope
//! the invoked provider publishes for it.
//!
//! NO TRAINED EMBEDDING MODEL RUNS IN THIS EMULATOR, and nothing here pretends otherwise.
//! The values a vector carries are not a model's semantic embedding of the text and are
//! never presented as one: they are the classical TERM-FREQUENCY vector of the text, the
//! workspace's ONE text vectorization
//! ([`::service_common::text_vector::term_frequency_vector`]) — the text's own terms,
//! counted, projected into the model's published number of values by the hashing trick and
//! scaled to unit length. The hash chooses which coordinate a term occupies and nothing
//! else: what the vector carries is the term distribution of the submitted text, computed
//! from that text rather than invented.
//!
//! It is the SAME vector this emulator's Bedrock knowledge bases index a document by and
//! rank a query against (`…bedrockagent…::state::ingestion::document_vector`), which is what
//! makes the two agree: on AWS a knowledge base builds its index by invoking an embedding
//! model through this very surface, so a vector a client asks for here and the vector the
//! index holds for the same text are one vector rather than two that could drift. What a
//! client can rely on is therefore the geometry a vector store's geometry is for, over the
//! lexical signal rather than a learned one: the same text always answers the same vector,
//! every vector carries the number of values the invoked model publishes, a unit vector's
//! values lie in `-1..=1`, and two texts' vectors are close exactly where the texts share
//! terms — while lexical overlap is a weaker signal than a learned embedding's, which is the
//! limit and is stated wherever this vector is reported.
//!
//! WHAT IS REAL AROUND THE VECTOR, as everywhere else in this service: the model
//! resolution, the request schema each provider publishes ([`request_rules`]), the input
//! tokens the text is counted as with the one tokenizer this service counts with
//! ([`super::count_text_tokens`]), the context window that count is bounded by
//! ([`super::context_window`]), the truncation the request asked for ([`truncated`]) and the
//! response envelope the provider documents ([`served_body`]).
//!
//! ONE stage for every caller: `InvokeModel` answers a synchronous embedding from here, and
//! a record of a batch inference job over an embedding model is invoked through this same
//! function by the Bedrock control plane's run step, so a batch record and a synchronous
//! call carrying the same body are answered by one computation rather than by two that
//! could drift.
//!
//! Sources for the request and response envelopes, both in the Amazon Bedrock User Guide's
//! "Inference request parameters and response fields for foundation models": "Amazon Titan
//! Text Embeddings" (`inputText` in, with the `dimensions`, `normalize` and `embeddingTypes`
//! the V2 model publishes; `embedding`, `embeddingsByType` and `inputTextTokenCount` out)
//! and "Cohere Embed" (`texts` and `input_type` in, with `truncate`; `embeddings`, `id`,
//! `texts` and `response_type` out).

use serde_json::{json, Value};

use super::{
    context_window, count_text_tokens, input_rule_violation, required, rule, InputConstraint,
    InputRule, ModelEntry, MALFORMED_BODY_MESSAGE,
};

/// Which provider's embedding request and response envelope a model speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingFamily {
    /// Amazon Titan Text Embeddings: one `inputText` in, one `embedding` out.
    TitanTextEmbeddings,
    /// Cohere Embed: an array of `texts` in, one vector per text out.
    CohereEmbed,
}

/// How one catalogued embedding model is served: the envelope it speaks and the vector it
/// answers.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddingSpec {
    /// The provider's own request and response envelope.
    pub family: EmbeddingFamily,
    /// How many values the model's vector carries when the request asks for no other size.
    pub dimensions: usize,
    /// The vector sizes the request may ASK for, where the model publishes a `dimensions`
    /// parameter — empty for a model whose vector size is fixed, which is what keeps
    /// `dimensions` out of such a model's request schema. Held as the schema reader
    /// compares a submitted number, so the published set is written once.
    pub selectable_dimensions: &'static [i64],
    /// The REPRESENTATIONS the request may ask the vector back in, where the model
    /// publishes an `embeddingTypes` parameter — empty for a model that publishes none,
    /// which keeps that member out of such a model's request schema and the per-type
    /// member out of its response envelope ([`served_body`]).
    pub embedding_types: &'static [&'static str],
}

/// The most texts one Cohere Embed request carries: "the maximum number of texts per call
/// is 96" ("Cohere Embed" in the Amazon Bedrock User Guide). A request past it is refused
/// rather than embedded in part, which also bounds how many vectors one call computes.
const MAX_COHERE_TEXTS: usize = 96;

/// The member a Titan Text Embeddings request carries its text under.
const INPUT_TEXT: &str = "inputText";

/// The member a Titan Text Embeddings V2 request asks for a vector size under.
const DIMENSIONS: &str = "dimensions";

/// The member a Titan Text Embeddings V2 request asks for a unit-length vector under
/// ("normalize – flag indicating whether or not to normalize the output embeddings.
/// Defaults to true").
const NORMALIZE: &str = "normalize";

/// The member a Titan Text Embeddings V2 request asks for its vector's REPRESENTATIONS
/// under ("embeddingTypes" in "Amazon Titan Text Embeddings").
const EMBEDDING_TYPES: &str = "embeddingTypes";

/// The member a Titan Text Embeddings response reports one vector per asked-for
/// representation under, and the member it reports the floating-point vector under at the
/// top level.
const EMBEDDINGS_BY_TYPE: &str = "embeddingsByType";
const EMBEDDING: &str = "embedding";

/// The representations a Titan Text Embeddings V2 vector is published in: the
/// floating-point values themselves, and their one-bit quantization.
const EMBEDDING_TYPE_FLOAT: &str = "float";
const EMBEDDING_TYPE_BINARY: &str = "binary";

/// The `embeddingTypes` values that model publishes, which is both the set its request
/// accepts and the set its response can report a vector under.
pub const TITAN_V2_EMBEDDING_TYPES: &[&str] = &[EMBEDDING_TYPE_FLOAT, EMBEDDING_TYPE_BINARY];

/// The characters one Titan Text Embeddings `inputText` may carry: at least one, and at
/// most the published maximum of the model's own page ("Amazon Titan Text Embeddings":
/// 50,000 characters of input text). A text outside the bounds is refused rather than
/// embedded in part.
const INPUT_TEXT_MIN_LENGTH: usize = 1;
const INPUT_TEXT_MAX_LENGTH: usize = 50_000;

/// How a Titan Text Embeddings request naming a vector size the model does not publish
/// breaks that provider's schema: the published sizes are stated as a CHOICE of subschemas,
/// so a body naming anything else satisfies only the one of them that does not constrain the
/// size, and the complaint is reported at the document root rather than on the member — the
/// whole sentence is fixed text, naming neither the member nor the rejected value.
const DIMENSIONS_SUBSCHEMA_DETAIL: &str = "#: only 1 subschema matches out of 2";

/// The member a Cohere Embed request carries its texts under.
const TEXTS: &str = "texts";

/// The member a Cohere Embed request states what the texts are embedded FOR under, which
/// that provider documents as required.
const INPUT_TYPE: &str = "input_type";

/// The member a Cohere Embed request asks for truncation of an over-long text under.
const TRUNCATE: &str = "truncate";

/// The `input_type` values Cohere publishes.
const INPUT_TYPES: &[&str] = &[
    "search_document",
    "search_query",
    "classification",
    "clustering",
    "image",
];

/// The `truncate` values Cohere publishes: "NONE – returns an error when the input exceeds
/// the maximum input token length. START – discards the start of the input. END – discards
/// the end of the input."
const TRUNCATE_START: &str = "START";
const TRUNCATE_END: &str = "END";
const TRUNCATIONS: &[&str] = &["NONE", TRUNCATE_START, TRUNCATE_END];

/// What a Cohere Embed response reports its vectors' type as: the value that provider
/// documents for an answer of floating-point embeddings.
const EMBEDDINGS_FLOATS: &str = "embeddings_floats";

/// One served embedding: the response body in the provider's own envelope, and the input
/// tokens the submitted text was counted as.
#[derive(Debug, Clone)]
pub struct ServedEmbedding {
    /// The provider's response object, which is what `InvokeModel` answers as its `body`
    /// and what a batch inference record reports as its `modelOutput`.
    pub response: Value,
    /// The tokens the submitted text is, counted with this service's one tokenizer: what
    /// the envelope reports where the provider's response names a count, and what the
    /// invocation is logged and metered under.
    pub input_tokens: u32,
}

/// Serve one embedding request against `model`, or report the sentence the caller refuses
/// it with (the modelled `ValidationException`, HTTP 400, on every surface).
///
/// The order is the order every invoke-surface request is read in: the body is the
/// PROVIDER's own request object, so it is read against that provider's published schema
/// first ([`request_rules`]), and the text it carries is then measured against the model's
/// own context window — an input past it is refused rather than embedded in part
/// ([`context_window`]).
///
/// `request_id` is the identifier the envelope reports where the provider's response
/// carries one; the caller mints it, so it is a value of this service rather than of the
/// request.
pub fn serve_embedding(
    spec: &EmbeddingSpec,
    model: &ModelEntry,
    body: &[u8],
    request_id: &str,
) -> Result<ServedEmbedding, String> {
    let parsed = match serde_json::from_slice::<Value>(body) {
        Ok(value @ Value::Object(_)) => value,
        Ok(_) | Err(_) => return Err(MALFORMED_BODY_MESSAGE.to_string()),
    };
    if let Some(detail) = request_violation(spec, &parsed) {
        return Err(malformed_embedding_request(&detail));
    }
    let submitted = submitted_texts(spec, &parsed)?;
    // "truncate – specifies how the API handles inputs longer than the maximum token
    // length": a request that asked for truncation is served on the text that fits, from the
    // end the member names, and one that asked for none (its default) is refused — never
    // embedded in part silently. The member belongs to the provider that publishes it, so a
    // body of the family whose schema does not declare `truncate` truncates nothing: the
    // Titan family's request object is closed around the members it publishes, so a body
    // carrying that name is already refused ([`titan_request_violation`]).
    let truncate = match spec.family {
        EmbeddingFamily::CohereEmbed => parsed.get(TRUNCATE).and_then(Value::as_str),
        EmbeddingFamily::TitanTextEmbeddings => None,
    };
    let mut texts: Vec<String> = Vec::with_capacity(submitted.len());
    for text in submitted {
        if context_window::exceeds_context_window(model, count_text_tokens(&text)) {
            match truncated(&text, model.context_window, truncate) {
                Some(shortened) => texts.push(shortened),
                None => return Err(context_window::INPUT_TOKENS_EXCEEDED_MESSAGE.to_string()),
            }
        } else {
            texts.push(text);
        }
    }
    // What the envelope reports as the input's tokens is what was EMBEDDED, counted with
    // this service's one tokenizer.
    let input_tokens = texts
        .iter()
        .map(|text| count_text_tokens(text))
        .fold(0_u32, u32::saturating_add);
    let dimensions = requested_dimensions(spec, &parsed);
    // "normalize – flag indicating whether or not to normalize the output embeddings.
    // Defaults to true": every embedding answered here is a unit vector unless the family
    // that publishes the parameter was asked for an unscaled one. The member belongs to the
    // provider that publishes it, as `truncate` above does, so a body of the other family
    // scales nothing, whatever it carries under that name.
    let normalize = match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => parsed
            .get(NORMALIZE)
            .and_then(Value::as_bool)
            .unwrap_or(true),
        EmbeddingFamily::CohereEmbed => true,
    };
    let vectors: Vec<Vec<f32>> = texts
        .iter()
        .map(|text| text_vector(text, dimensions, normalize))
        .collect();
    // The representations the answer carries the vector in: what the request asked for
    // under the member the invoked model publishes for it, or that model's default.
    let types = answered_embedding_types(spec, &parsed);
    Ok(ServedEmbedding {
        response: served_body(spec, &texts, &vectors, input_tokens, request_id, &types),
        input_tokens,
    })
}

/// The text an over-long input is embedded as, where the request asked for truncation — or
/// `None` where it asked for none, which is the refusal the caller answers with.
///
/// "START – discards the start of the input. END – discards the end of the input" ("Cohere
/// Embed" in the Amazon Bedrock User Guide), so the text kept is the LAST `window` tokens or
/// the FIRST `window` tokens, cut on a token boundary by this service's own tokenizer
/// ([`super::truncate_to_tokens`], [`super::token_ends`]) — the same one the count was taken
/// with. `NONE`, which is the documented default, "returns an error".
fn truncated(text: &str, window: u32, truncate: Option<&str>) -> Option<String> {
    match truncate {
        Some(TRUNCATE_END) => Some(super::truncate_to_tokens(text, window)),
        Some(TRUNCATE_START) => {
            let ends = super::token_ends(text);
            let dropped = ends.len().saturating_sub(window as usize);
            // The offset the kept tail starts at: the end of the last token discarded.
            let from = dropped.checked_sub(1).and_then(|last| ends.get(last).copied());
            Some(from.map_or_else(|| text.to_string(), |from| text[from..].trim_start().to_string()))
        }
        _ => None,
    }
}

/// How an embedding request broke the invoked provider's published request schema, in the
/// sentence the invoke surfaces state a malformed body in.
///
/// The `detail` is the failing member's JSON pointer and the constraint it broke, built by
/// the one reader of a published request schema this service has
/// ([`super::input_rule_violation`]), so a body refused here is refused with the same
/// diagnostic as every other body this service reads.
fn malformed_embedding_request(detail: &str) -> String {
    format!("Malformed input request: {detail}, please reformat your input and try again.")
}

/// How an embedding body breaks the invoked provider's published request schema, as the
/// detail of a [`malformed_embedding_request`], or `None` when it satisfies it.
///
/// Each provider states its own schema, and therefore its own complaints: the Titan family's
/// request is a closed object whose length bounds and published vector sizes are reported
/// without naming the member ([`titan_request_violation`]), while a Cohere body is read by
/// the one published-schema reader this service has ([`super::input_rule_violation`]).
fn request_violation(spec: &EmbeddingSpec, parsed: &Value) -> Option<String> {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => titan_request_violation(spec, parsed),
        EmbeddingFamily::CohereEmbed => schema_rule_violation(spec, parsed),
    }
}

/// How a body breaks the rules of its model's schema that the one published-schema reader of
/// this service states ([`request_rules`]).
fn schema_rule_violation(spec: &EmbeddingSpec, parsed: &Value) -> Option<String> {
    request_rules(spec)
        .iter()
        .find_map(|rule| input_rule_violation(rule, parsed))
}

/// The rules of an embedding model's published request schema that the one published-schema
/// reader of this service states — a member that must be there, and the JSON type each one
/// is declared as.
///
/// The Titan family's CLOSED key set, its text-length bounds and its published vector sizes
/// are not among them: that provider words those complaints differently
/// ([`titan_request_violation`]).
fn request_rules(spec: &EmbeddingSpec) -> Vec<InputRule> {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => vec![
            required(&[INPUT_TEXT]),
            rule(&[NORMALIZE], InputConstraint::Flag),
            rule(&[EMBEDDING_TYPES], InputConstraint::Items),
        ],
        EmbeddingFamily::CohereEmbed => vec![
            required(&[TEXTS]),
            rule(&[TEXTS], InputConstraint::Items),
            required(&[INPUT_TYPE]),
            rule(&[INPUT_TYPE], InputConstraint::OneOfText(INPUT_TYPES)),
            rule(&[TRUNCATE], InputConstraint::OneOfText(TRUNCATIONS)),
        ],
    }
}

/// The members a Titan Text Embeddings request may carry: the text, and the parameters the
/// INVOKED model publishes beside it.
///
/// Source: the request object of "Amazon Titan Text Embeddings" in the Amazon Bedrock User
/// Guide (`inputText`, with `dimensions`, `normalize` and `embeddingTypes` where the model
/// publishes them).
fn titan_declared_members(spec: &EmbeddingSpec) -> Vec<&'static str> {
    let mut members = vec![INPUT_TEXT, NORMALIZE];
    if !spec.selectable_dimensions.is_empty() {
        members.push(DIMENSIONS);
    }
    if !spec.embedding_types.is_empty() {
        members.push(EMBEDDING_TYPES);
    }
    members
}

/// How a Titan Text Embeddings body breaks that provider's published request schema, or
/// `None` when it fits.
///
/// The schema is CLOSED, so a key the invoked model's request does not declare — a
/// text-generation parameter mixed into an embedding body, a misspelling — is refused rather
/// than dropped, and the complaint names that key. The member-level constraints follow, read
/// through the one schema reader of this service where it states them
/// ([`schema_rule_violation`]), and the ones this provider words its own way are stated here:
/// the text's published length bounds, reported as the bound and the text's own length
/// without naming the member, and the vector size, reported as the document-root choice it is
/// ([`DIMENSIONS_SUBSCHEMA_DETAIL`]).
fn titan_request_violation(spec: &EmbeddingSpec, parsed: &Value) -> Option<String> {
    let declared = titan_declared_members(spec);
    if let Some(key) = parsed
        .as_object()
        .and_then(|members| members.keys().find(|key| !declared.contains(&key.as_str())))
    {
        return Some(format!("extraneous key [{key}] is not permitted"));
    }
    schema_rule_violation(spec, parsed)
        .or_else(|| titan_input_text_violation(parsed))
        .or_else(|| titan_dimensions_violation(spec, parsed))
        .or_else(|| titan_embedding_types_violation(spec, parsed))
}

/// How the TEXT a Titan Text Embeddings body carries breaks the schema: it is a string, of
/// the published number of characters.
///
/// A text outside the bounds is reported as the bound and the text's own character count,
/// with no member named — the length sentence this provider's schema states — while a member
/// bound to another JSON type is reported as every other body of this service reports one,
/// by its pointer. An ABSENT text is the required-member rule's own answer
/// ([`request_rules`]) and is silent here.
fn titan_input_text_violation(parsed: &Value) -> Option<String> {
    let member = parsed.get(INPUT_TEXT).filter(|value| !value.is_null())?;
    let Some(text) = member.as_str() else {
        return Some(format!(
            "#/{INPUT_TEXT}: {} is not of the expected type",
            super::shown_input_value(member)
        ));
    };
    let length = text.chars().count();
    if length < INPUT_TEXT_MIN_LENGTH {
        return Some(format!(
            "expected minLength: {INPUT_TEXT_MIN_LENGTH}, actual: {length}"
        ));
    }
    (length > INPUT_TEXT_MAX_LENGTH).then(|| {
        format!("expected maxLength: {INPUT_TEXT_MAX_LENGTH}, actual: {length}")
    })
}

/// How the vector SIZE a Titan Text Embeddings body asked for breaks the schema: the size is
/// one of the set the invoked model publishes, and anything else — another number, or a
/// value of another type — is the root-level choice failure that set is stated as.
///
/// A model that publishes no choice of size declares no such member at all, so a body
/// carrying one is already refused as an extraneous key ([`titan_request_violation`]).
fn titan_dimensions_violation(spec: &EmbeddingSpec, parsed: &Value) -> Option<String> {
    let member = parsed.get(DIMENSIONS).filter(|value| !value.is_null())?;
    let published = member
        .as_i64()
        .is_some_and(|size| spec.selectable_dimensions.contains(&size));
    (!published).then(|| DIMENSIONS_SUBSCHEMA_DETAIL.to_string())
}

/// How the REPRESENTATIONS a Titan Text Embeddings body asked for break the schema: every
/// entry is one of the set the invoked model publishes, and the list is no longer than that
/// set.
///
/// The member being a list at all is the type rule's answer ([`request_rules`]). The member
/// asks for a SET of the published representations, so a list carrying more entries than the
/// model publishes representations cannot be one, and is refused by the count — the same
/// `maxItems` form this module refuses an over-long list of texts by. An entry outside the
/// published set is stated as this service states every other value outside a published set,
/// by the entry's own pointer: the recorded corpus carries no refusal of either class to word
/// it from.
fn titan_embedding_types_violation(spec: &EmbeddingSpec, parsed: &Value) -> Option<String> {
    let entries = parsed.get(EMBEDDING_TYPES).and_then(Value::as_array)?;
    let published = spec.embedding_types.len();
    if entries.len() > published {
        return Some(format!(
            "#/{EMBEDDING_TYPES}: expected maxItems: {published}, actual: {}",
            entries.len()
        ));
    }
    entries.iter().enumerate().find_map(|(index, entry)| {
        let published = entry
            .as_str()
            .is_some_and(|name| spec.embedding_types.contains(&name));
        (!published).then(|| {
            format!(
                "#/{EMBEDDING_TYPES}/{index}: {} is not a valid enum value",
                super::shown_input_value(entry)
            )
        })
    })
}

/// The representations one answer carries its vector in: the published types the request
/// ASKED for, and the floating-point one a request that asked for none is answered in
/// ("embeddingTypes" defaults to the floating-point vector, which is the one the envelope
/// reports at the top level).
///
/// One entry per PUBLISHED representation the request named, in the order the model publishes
/// them: the member asks for a set, so naming one twice asks for nothing more, and the
/// answered set is therefore never larger than the published one however many entries the
/// body carried — which is what bounds the quantization work a request can ask for
/// ([`vector_as`]) by the catalogue rather than by the body.
///
/// Empty for a model whose request publishes no such choice: that model's envelope reports
/// the single vector alone, with no per-type member.
fn answered_embedding_types(spec: &EmbeddingSpec, parsed: &Value) -> Vec<&'static str> {
    if spec.embedding_types.is_empty() {
        return Vec::new();
    }
    let entries = parsed
        .get(EMBEDDING_TYPES)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let asked: Vec<&'static str> = spec
        .embedding_types
        .iter()
        .copied()
        .filter(|published| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .any(|name| name == *published)
        })
        .collect();
    if asked.is_empty() {
        return vec![EMBEDDING_TYPE_FLOAT];
    }
    asked
}

/// The texts one request submits, in the order it carries them: the one `inputText` of a
/// Titan request, and every entry of a Cohere request's `texts`.
fn submitted_texts(spec: &EmbeddingSpec, parsed: &Value) -> Result<Vec<String>, String> {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => Ok(vec![parsed
            .get(INPUT_TEXT)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()]),
        EmbeddingFamily::CohereEmbed => {
            let entries = parsed
                .get(TEXTS)
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            if entries.len() > MAX_COHERE_TEXTS {
                return Err(malformed_embedding_request(&format!(
                    "#/{TEXTS}: expected maxItems: {MAX_COHERE_TEXTS}, actual: {}",
                    entries.len()
                )));
            }
            if entries.is_empty() {
                return Err(malformed_embedding_request(&format!(
                    "#/{TEXTS}: expected minItems: 1, actual: 0"
                )));
            }
            let mut texts = Vec::with_capacity(entries.len());
            for (index, entry) in entries.iter().enumerate() {
                let Some(text) = entry.as_str() else {
                    return Err(malformed_embedding_request(&format!(
                        "#/{TEXTS}/{index}: {entry} is not of the expected type"
                    )));
                };
                texts.push(text.to_string());
            }
            Ok(texts)
        }
    }
}

/// How many values the vectors of one request carry: the size the request asked for, where
/// the model publishes a choice and the request named one of it, and the model's own
/// otherwise.
fn requested_dimensions(spec: &EmbeddingSpec, parsed: &Value) -> usize {
    parsed
        .get(DIMENSIONS)
        .and_then(Value::as_i64)
        .filter(|size| spec.selectable_dimensions.contains(size))
        .and_then(|size| usize::try_from(size).ok())
        .unwrap_or(spec.dimensions)
}

/// The response body one served embedding request answers with, in the provider's own
/// envelope.
///
/// `types` are the representations the Titan envelope reports the vector in
/// ([`answered_embedding_types`]): one member of `embeddingsByType` per representation, and
/// the top-level `embedding` only where the floating-point one is among them — a request
/// that asked for the quantized vector alone is answered that vector alone, so a client
/// reading the member it asked for never finds the other representation under it.
fn served_body(
    spec: &EmbeddingSpec,
    texts: &[String],
    vectors: &[Vec<f32>],
    input_tokens: u32,
    request_id: &str,
    types: &[&str],
) -> Value {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => {
            let vector = vectors.first().map(Vec::as_slice).unwrap_or_default();
            let mut response = serde_json::Map::new();
            if types.is_empty() || types.contains(&EMBEDDING_TYPE_FLOAT) {
                response.insert(EMBEDDING.to_string(), json!(vector));
            }
            if !types.is_empty() {
                let by_type: serde_json::Map<String, Value> = types
                    .iter()
                    .map(|name| ((*name).to_string(), vector_as(name, vector)))
                    .collect();
                response.insert(EMBEDDINGS_BY_TYPE.to_string(), Value::Object(by_type));
            }
            response.insert("inputTextTokenCount".to_string(), json!(input_tokens));
            Value::Object(response)
        }
        EmbeddingFamily::CohereEmbed => json!({
            "id": request_id,
            "embeddings": vectors,
            "texts": texts,
            "response_type": EMBEDDINGS_FLOATS,
        }),
    }
}

/// One vector in the representation `name` names.
///
/// The floating-point representation is the computed vector itself; the BINARY one is that
/// same vector quantized to one bit per value ([`quantized_vector`]).
fn vector_as(name: &str, vector: &[f32]) -> Value {
    if name == EMBEDDING_TYPE_BINARY {
        return json!(quantized_vector(vector));
    }
    json!(vector)
}

/// The BINARY representation of `vector`: one bit per value, each the side of one hyperplane
/// the vector lies on.
///
/// What a binary embedding is FOR is Hamming distance standing in for the floating-point
/// vector's angle, so that a bit-packed index ranks texts the way the vectors themselves do.
/// That is a property of the quantization, and the quantization with it is the random
/// hyperplane projection of locality-sensitive hashing (Charikar, *Similarity Estimation
/// Techniques from Rounding Algorithms*, 2002): bit `b` is the side of hyperplane `b` the
/// vector lies on, and two vectors therefore agree on a bit with probability `1 - θ/π` for
/// the angle `θ` between them — two texts whose vectors are close agree on more bits than
/// two whose vectors are not, and half the bits of any one vector are set, as a quantized
/// index requires.
///
/// Quantizing the values' own signs instead would not do it: the vector these bits quantize
/// is a term-frequency vector ([`text_vector`]), whose values are counts — never negative,
/// and zero at every coordinate the text's terms do not occupy — so the sign of each value
/// carries only which coordinates are occupied and every pair of texts would agree on nearly
/// every bit.
///
/// The hyperplanes are fixed (their coordinates are a derived standard normal draw,
/// [`hyperplane_coordinate`]), so one vector always quantizes to one bit string
/// and a client that stored the bits of a text finds them again. Only the coordinates the
/// text OCCUPIES contribute, so the work is bounded by the invoked model's published vector
/// size — at worst that size times itself — and never by the length of the request.
fn quantized_vector(vector: &[f32]) -> Vec<u8> {
    let mut projections = vec![0.0_f32; vector.len()];
    for (coordinate, value) in vector.iter().enumerate() {
        if *value == 0.0 {
            continue;
        }
        for (bit, projection) in projections.iter_mut().enumerate() {
            *projection += value * hyperplane_coordinate(bit, coordinate);
        }
    }
    projections
        .iter()
        .map(|projection| u8::from(*projection > 0.0))
        .collect()
}

/// The coordinate `coordinate` of the hyperplane bit `bit` is the side of.
///
/// The hyperplanes are drawn from the STANDARD NORMAL distribution, which is the draw the
/// `1 - θ/π` law above holds for: a hyperplane whose coordinates are standard normal has a
/// uniformly distributed direction, so the probability that it separates two vectors is
/// exactly their angle over `π`. Drawing the coordinates from `{-1, 1}` instead would not
/// do it for the vectors quantized here — a term-frequency vector occupies few coordinates,
/// so such a projection takes few discrete values and lands on zero often, which biases
/// every text's bits the same way and flattens the ranking.
///
/// The draw is DERIVED rather than random: each coordinate is the Box–Muller transform of two
/// uniforms mixed from the hyperplane, the coordinate and which of the two it is
/// ([`hashed_uniform`]), so every process draws the same hyperplanes and one vector always
/// quantizes to one bit string.
fn hyperplane_coordinate(bit: usize, coordinate: usize) -> f32 {
    // Box–Muller: two uniforms in (0, 1] become one standard normal value.
    let first = hashed_uniform(bit, coordinate, 0);
    let second = hashed_uniform(bit, coordinate, 1);
    #[allow(clippy::cast_possible_truncation)]
    {
        ((-2.0 * first.ln()).sqrt() * (2.0 * ::std::f64::consts::PI * second).cos()) as f32
    }
}

/// One uniform value in `(0, 1]`, mixed from `(bit, coordinate, ordinal)`.
///
/// The mixing is this module's own (the SplitMix64 finalizer — Steele, Lea and Flood, *Fast
/// Splittable Pseudorandom Number Generators*, 2014 — whose avalanche sends neighbouring
/// inputs far apart) rather than a hasher whose algorithm the standard library does not
/// promise across releases: the bits a client stored for a text are the bits this emulator
/// answers for it after a toolchain change as well.
fn hashed_uniform(bit: usize, coordinate: usize, ordinal: u64) -> f64 {
    let bit = u64::try_from(bit).unwrap_or_default();
    let coordinate = u64::try_from(coordinate).unwrap_or_default();
    let seed = mixed(bit)
        .wrapping_add(mixed(coordinate).rotate_left(32))
        .wrapping_add(ordinal);
    #[allow(clippy::cast_precision_loss)]
    {
        // The open end at zero is what keeps the logarithm above finite.
        (mixed(seed) as f64 + 1.0) / (u64::MAX as f64 + 1.0)
    }
}

/// `value` mixed so that every bit of it reaches every bit of the result.
fn mixed(value: u64) -> u64 {
    let mut mixed = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}

/// The vector of `text`: `dimensions` values computed from the text itself, scaled to unit
/// length where the request asked for a normalized vector.
///
/// NO TRAINED MODEL RUNS HERE (see this module's docs): the vector is the workspace's ONE
/// text vectorization — the term-frequency vector of the vector-space model, projected into
/// the model's published number of values by the hashing trick
/// ([`::service_common::text_vector::term_frequency_vector`]) — which is the same vector
/// this emulator's knowledge bases index a text by. Every value is finite, and the work is
/// linear in the text, whose length the invoked model's own context window has already
/// bounded ([`serve_embedding`]).
fn text_vector(text: &str, dimensions: usize, normalize: bool) -> Vec<f32> {
    ::service_common::text_vector::term_frequency_vector(text, dimensions, normalize)
}

impl super::ComAmazonawsBedrockruntimeAmazonbedrockfrontendserviceState {
    /// The id an embedding answer reports where the provider's response envelope carries
    /// one: 32 hex characters, the width that provider's own request identifier reads.
    ///
    /// Derived from the state counter plus the request's own values, exactly as this
    /// service's other minted ids are ([`Self::mint_invocation_id`]), so two requests never
    /// collide and the id is not a guessable sequence. `ordinal` is what the CALLER mixes
    /// in beside the model: the clock for a synchronous call, the record's own position for
    /// a record of a batch inference job.
    pub fn mint_embedding_id(&mut self, model_id: &str, ordinal: i64) -> String {
        use ::sha2::{Digest, Sha256};
        self.next_id += 1;
        let seed = format!("{}:{}:{}", self.next_id, model_id, ordinal);
        let digest = Sha256::digest(seed.as_bytes());
        ::hex::encode(digest)[..32].to_string()
    }
}

#[cfg(test)]
mod tests {
    //! The embedding stage itself, driven on bodies built by hand: what a vector carries,
    //! which requests are refused and what each provider's envelope reports. What the
    //! surfaces ANSWER over their own wire is `tests/all/embedding_inference.rs`.

    use super::*;

    /// The Titan Text Embeddings V2 spec, as the catalogue carries it.
    const TITAN_V2: EmbeddingSpec = EmbeddingSpec {
        family: EmbeddingFamily::TitanTextEmbeddings,
        dimensions: 1024,
        selectable_dimensions: &[256, 512, 1024],
        embedding_types: TITAN_V2_EMBEDDING_TYPES,
    };

    /// The first-generation Titan Text Embeddings spec, which publishes neither a choice of
    /// vector size nor a choice of representation.
    const TITAN_G1: EmbeddingSpec = EmbeddingSpec {
        family: EmbeddingFamily::TitanTextEmbeddings,
        dimensions: 1536,
        selectable_dimensions: &[],
        embedding_types: &[],
    };

    /// The Cohere Embed spec, as the catalogue carries it.
    const COHERE: EmbeddingSpec = EmbeddingSpec {
        family: EmbeddingFamily::CohereEmbed,
        dimensions: 1024,
        selectable_dimensions: &[],
        embedding_types: &[],
    };

    /// A model entry of the catalogue's shape, with the context window the published model
    /// reads.
    fn entry(model_id: &str, window: u32) -> ModelEntry {
        ModelEntry {
            model_id: model_id.to_string(),
            family: None,
            modality: super::super::ModelModality::Embedding,
            lifecycle: super::super::ModelLifecycle::Active,
            supports_converse: false,
            supports_count_tokens: false,
            supports_async_invoke: false,
            max_output_tokens: 0,
            max_token_budget: 0,
            context_window: window,
            offers_on_demand: true,
            embedding: None,
        }
    }

    /// The vector of one served Titan answer, as a client reads it out of the envelope.
    fn vector_of(served: &ServedEmbedding, case: &str) -> Vec<f64> {
        served.response["embedding"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected an embedding, got {served:?}"))
            .iter()
            .map(|value| value.as_f64().unwrap_or(f64::NAN))
            .collect()
    }

    /// RULE: a served embedding carries the number of values the invoked model publishes —
    /// the size the request asked for where the model publishes a choice — every value of a
    /// unit vector lies in -1..=1, and the same text always answers the same vector.
    #[test]
    fn a_vector_carries_the_published_number_of_values_for_the_text_submitted() {
        // (case, the body, the values the vector must carry)
        let rows: [(&str, Value, usize); 4] = [
            (
                "the model's own size",
                json!({"inputText": "a cat sat on the mat"}),
                1024,
            ),
            (
                "the smallest published size",
                json!({"inputText": "a cat sat on the mat", "dimensions": 256}),
                256,
            ),
            (
                "a middle published size",
                json!({"inputText": "another text entirely", "dimensions": 512}),
                512,
            ),
            (
                "a text of no tokens to hash",
                json!({"inputText": "!!! ???"}),
                1024,
            ),
        ];
        let model = entry("amazon.titan-embed-text-v2:0", 8192);
        for (case, body, expected) in rows {
            let served = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "an-id")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected a vector, got {message:?}")
                });
            let vector = vector_of(&served, case);
            assert_eq!(
                vector.len(),
                expected,
                "case {case:?}: expected {expected} values, got {}",
                vector.len()
            );
            for (position, value) in vector.iter().enumerate() {
                assert!(
                    (-1.0..=1.0).contains(value),
                    "case {case:?}: value {position} of a unit vector lies in -1..=1, got {value}"
                );
            }
            // The same text, embedded again: an embedding is a function of the text, so a
            // client that stored a vector and embeds the text again finds the same one.
            let again = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "another")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected a vector, got {message:?}")
                });
            assert_eq!(
                vector_of(&again, case),
                vector,
                "case {case:?}: the same text must answer the same vector"
            );
        }
    }

    /// RULE: texts that share tokens share coordinates, so their vectors are closer than
    /// those of texts sharing none — the property a vector store searches these vectors by.
    #[test]
    fn vectors_of_texts_sharing_tokens_are_closer_than_vectors_of_texts_sharing_none() {
        let model = entry("amazon.titan-embed-text-v2:0", 8192);
        let embed = |text: &str| -> Vec<f64> {
            let body = json!({ "inputText": text, "dimensions": 256 });
            let served = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "an-id")
                .expect("the body is a Titan Text Embeddings request");
            vector_of(&served, text)
        };
        let cosine =
            |left: &[f64], right: &[f64]| -> f64 { left.iter().zip(right).map(|(a, b)| a * b).sum() };
        let base = embed("the quick brown fox jumps over the lazy dog");
        let overlapping = embed("the quick brown fox naps");
        let disjoint = embed("entirely unrelated wording about submarines");
        let near = cosine(&base, &overlapping);
        let far = cosine(&base, &disjoint);
        assert!(
            near > far,
            "case \"shared tokens\": expected the overlapping text to score above the disjoint \
             one, got {near} and {far}"
        );
        let itself = cosine(&base, &base);
        assert!(
            itself > 0.99,
            "case \"the same text\": a unit vector's cosine with itself is 1, got {itself}"
        );
    }

    /// RULE: each provider's own response envelope is what a served embedding answers in —
    /// one `embedding` with the input's token count for Titan, one vector per submitted text
    /// with the texts and the response type for Cohere.
    #[test]
    fn the_response_is_the_providers_own_envelope() {
        let titan = serve_embedding(
            &TITAN_V2,
            &entry("amazon.titan-embed-text-v2:0", 8192),
            br#"{"inputText":"a cat sat on the mat"}"#,
            "0123456789abcdef0123456789abcdef",
        )
        .expect("a Titan Text Embeddings request is served");
        assert_eq!(
            titan.response["inputTextTokenCount"].as_u64(),
            Some(u64::from(titan.input_tokens)),
            "case \"titan\": the envelope reports the counted input tokens, got {}",
            titan.response
        );
        assert!(
            titan.input_tokens > 0,
            "case \"titan\": the submitted text counts as tokens, got {}",
            titan.input_tokens
        );

        let cohere = serve_embedding(
            &COHERE,
            &entry("cohere.embed-english-v3", 512),
            br#"{"texts":["one text","another text"],"input_type":"search_document"}"#,
            "0123456789abcdef0123456789abcdef",
        )
        .expect("a Cohere Embed request is served");
        let vectors = cohere.response["embeddings"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case \"cohere\": expected embeddings, got {cohere:?}"));
        assert_eq!(
            vectors.len(),
            2,
            "case \"cohere\": one vector per submitted text, got {}",
            vectors.len()
        );
        assert_eq!(
            cohere.response["response_type"].as_str(),
            Some(EMBEDDINGS_FLOATS),
            "case \"cohere\": the envelope reports its vectors' type, got {}",
            cohere.response
        );
        assert_eq!(
            cohere.response["texts"],
            json!(["one text", "another text"]),
            "case \"cohere\": the envelope reports the texts it embedded, got {}",
            cohere.response
        );
        assert_eq!(
            cohere.response["id"].as_str(),
            Some("0123456789abcdef0123456789abcdef"),
            "case \"cohere\": the envelope reports the id the service minted, got {}",
            cohere.response
        );
        assert_ne!(
            vectors[0], vectors[1],
            "case \"cohere\": two different texts answer two different vectors"
        );
    }

    /// RULE: a body outside the invoked provider's published request schema, and an input
    /// past the model's own context window, are refused rather than embedded.
    #[test]
    fn a_request_outside_the_published_schema_is_refused() {
        let titan_model = entry("amazon.titan-embed-text-v2:0", 8192);
        let cohere_model = entry("cohere.embed-english-v3", 512);
        // (case, the spec, the model, the body, what the refusal must name)
        let rows: [(&str, &EmbeddingSpec, &ModelEntry, &str, &str); 10] = [
            (
                "bytes that are not JSON",
                &TITAN_V2,
                &titan_model,
                "not json at all",
                "Malformed input request",
            ),
            (
                "JSON that is not an object",
                &TITAN_V2,
                &titan_model,
                r#"["a cat"]"#,
                "Malformed input request",
            ),
            (
                "no text at all",
                &TITAN_V2,
                &titan_model,
                r#"{"dimensions":256}"#,
                INPUT_TEXT,
            ),
            (
                "an empty text",
                &TITAN_V2,
                &titan_model,
                r#"{"inputText":""}"#,
                "minLength",
            ),
            (
                "a text bound to another JSON type",
                &TITAN_V2,
                &titan_model,
                r#"{"inputText":["a cat"]}"#,
                INPUT_TEXT,
            ),
            (
                "a Titan text past the context window, which that provider publishes no \
                 truncation for",
                &TITAN_V2,
                &entry("amazon.titan-embed-text-v2:0", 8),
                r#"{"inputText":"one two three four five six seven eight nine ten"}"#,
                "Input Tokens Exceeded",
            ),
            (
                "a vector size the model does not publish",
                &TITAN_V2,
                &titan_model,
                r#"{"inputText":"a cat","dimensions":768}"#,
                DIMENSIONS_SUBSCHEMA_DETAIL,
            ),
            (
                "no texts at all",
                &COHERE,
                &cohere_model,
                r#"{"input_type":"search_document"}"#,
                TEXTS,
            ),
            (
                "no input type",
                &COHERE,
                &cohere_model,
                r#"{"texts":["a cat"]}"#,
                INPUT_TYPE,
            ),
            (
                "an input type the provider does not publish",
                &COHERE,
                &cohere_model,
                r#"{"texts":["a cat"],"input_type":"indexing"}"#,
                INPUT_TYPE,
            ),
        ];
        for (case, spec, model, body, names) in rows {
            let message = match serve_embedding(spec, model, body.as_bytes(), "an-id") {
                Err(message) => message,
                Ok(served) => panic!(
                    "case {case:?}: expected the request to be refused, got {}",
                    served.response
                ),
            };
            assert!(
                message.contains(names),
                "case {case:?}: expected a refusal naming {names:?}, got {message:?}"
            );
        }

        // An input past the model's own context window, which asked for no truncation (the
        // documented default): refused in the service's one sentence for that class, never
        // embedded in part.
        let long = "word ".repeat(1_000);
        let body = json!({ "texts": [long.clone()], "input_type": "search_document" });
        let answered = serve_embedding(&COHERE, &cohere_model, body.to_string().as_bytes(), "an-id");
        assert_eq!(
            answered.err(),
            Some(context_window::INPUT_TOKENS_EXCEEDED_MESSAGE.to_string()),
            "case \"an input past the context window\": expected the input-tokens refusal"
        );
        let body = json!({
            "texts": [long.clone()],
            "input_type": "search_document",
            "truncate": "NONE",
        });
        let answered = serve_embedding(&COHERE, &cohere_model, body.to_string().as_bytes(), "an-id");
        assert_eq!(
            answered.err(),
            Some(context_window::INPUT_TOKENS_EXCEEDED_MESSAGE.to_string()),
            "case \"NONE truncation\": expected the input-tokens refusal"
        );
    }

    /// RULE: an over-long input the request asked to TRUNCATE is embedded on the text that
    /// fits — the first tokens for `END`, the last for `START` — and the envelope reports
    /// the tokens that were embedded, so the member the request carried is acted on rather
    /// than ignored.
    #[test]
    fn an_over_long_input_is_truncated_from_the_end_the_request_names() {
        let model = entry("cohere.embed-english-v3", 512);
        let opening = "alpha beta gamma ";
        let closing = " delta epsilon zeta";
        let long = format!("{opening}{}{closing}", "word ".repeat(1_000));
        // (case, the truncation asked for, the words that must survive it)
        let rows: [(&str, &str, &str); 2] = [
            ("the end discarded", TRUNCATE_END, "alpha"),
            ("the start discarded", TRUNCATE_START, "zeta"),
        ];
        for (case, truncate, surviving) in rows {
            let body = json!({
                "texts": [long.clone()],
                "input_type": "search_document",
                "truncate": truncate,
            });
            let served = serve_embedding(&COHERE, &model, body.to_string().as_bytes(), "an-id")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected the input to be truncated, got {message:?}")
                });
            assert!(
                served.input_tokens <= model.context_window,
                "case {case:?}: expected at most {} tokens embedded, got {}",
                model.context_window,
                served.input_tokens
            );
            assert!(
                served.input_tokens > 0,
                "case {case:?}: the text that fits is still embedded, got {}",
                served.input_tokens
            );
            // The kept end is the one the member names: the text that survived carries the
            // words from that end, and a vector of it differs from a vector of the other
            // end's text.
            let kept = truncated(&long, model.context_window, Some(truncate))
                .unwrap_or_else(|| panic!("case {case:?}: the text is truncated"));
            assert!(
                kept.contains(surviving),
                "case {case:?}: expected the text from the kept end ({surviving:?}), got \
                 {kept:?}"
            );
        }
    }

    /// A Titan model entry whose context window is far wider than any text these rows carry,
    /// so what a row proves is the SCHEMA rule under test rather than the separate
    /// context-window stage that reads the text afterwards.
    fn wide_titan_entry() -> ModelEntry {
        entry("amazon.titan-embed-text-v2:0", u32::MAX)
    }

    /// RULE: a Titan Text Embeddings body is checked against the CLOSED request object the
    /// invoked model publishes — a key it does not declare, a text outside the published
    /// character bounds and a vector size outside the published set are each refused, in that
    /// provider's own wording for the class.
    #[test]
    fn a_titan_embedding_body_outside_the_published_schema_is_refused_in_that_providers_wording()
    {
        let model = wide_titan_entry();
        let over_long = "a".repeat(INPUT_TEXT_MAX_LENGTH + 1);
        // (case, the spec, the body, the whole refusal owed)
        let rows: [(&str, &EmbeddingSpec, Value, String); 11] = [
            (
                "an empty text",
                &TITAN_V2,
                json!({"inputText": "", "dimensions": 256}),
                "Malformed input request: expected minLength: 1, actual: 0, please reformat \
                 your input and try again."
                    .to_string(),
            ),
            (
                "a text one character past the published maximum",
                &TITAN_V2,
                json!({"inputText": over_long, "dimensions": 256}),
                format!(
                    "Malformed input request: expected maxLength: {INPUT_TEXT_MAX_LENGTH}, \
                     actual: {}, please reformat your input and try again.",
                    INPUT_TEXT_MAX_LENGTH + 1
                ),
            ),
            (
                "a text-generation parameter mixed into an embedding body",
                &TITAN_V2,
                json!({"inputText": "a cat", "dimensions": 256, "maxTokenCount": 5}),
                "Malformed input request: extraneous key [maxTokenCount] is not permitted, \
                 please reformat your input and try again."
                    .to_string(),
            ),
            (
                "a misspelled member",
                &TITAN_V2,
                json!({"inputtext": "a cat"}),
                "Malformed input request: extraneous key [inputtext] is not permitted, please \
                 reformat your input and try again."
                    .to_string(),
            ),
            (
                "a vector size between two the model publishes",
                &TITAN_V2,
                json!({"inputText": "a cat", "dimensions": 384}),
                "Malformed input request: #: only 1 subschema matches out of 2, please \
                 reformat your input and try again."
                    .to_string(),
            ),
            (
                "a vector size below every one the model publishes",
                &TITAN_V2,
                json!({"inputText": "a cat", "dimensions": 128}),
                "Malformed input request: #: only 1 subschema matches out of 2, please \
                 reformat your input and try again."
                    .to_string(),
            ),
            (
                "a vector size written as a string",
                &TITAN_V2,
                json!({"inputText": "a cat", "dimensions": "256"}),
                "Malformed input request: #: only 1 subschema matches out of 2, please \
                 reformat your input and try again."
                    .to_string(),
            ),
            (
                "a vector size asked of a model that publishes no choice of size",
                &TITAN_G1,
                json!({"inputText": "a cat", "dimensions": 256}),
                "Malformed input request: extraneous key [dimensions] is not permitted, \
                 please reformat your input and try again."
                    .to_string(),
            ),
            (
                "a representation asked of a model that publishes no choice of representation",
                &TITAN_G1,
                json!({"inputText": "a cat", "embeddingTypes": ["binary"]}),
                "Malformed input request: extraneous key [embeddingTypes] is not permitted, \
                 please reformat your input and try again."
                    .to_string(),
            ),
            (
                "a representation outside the published set",
                &TITAN_V2,
                json!({"inputText": "a cat", "embeddingTypes": ["int8"]}),
                "Malformed input request: #/embeddingTypes/0: int8 is not a valid enum \
                 value, please reformat your input and try again."
                    .to_string(),
            ),
            (
                "more representations than the model publishes",
                &TITAN_V2,
                json!({"inputText": "a cat", "embeddingTypes": ["float", "binary", "float"]}),
                "Malformed input request: #/embeddingTypes: expected maxItems: 2, actual: 3, \
                 please reformat your input and try again."
                    .to_string(),
            ),
        ];
        for (case, spec, body, expected) in rows {
            let answered = serve_embedding(spec, &model, body.to_string().as_bytes(), "an-id");
            let actual = match answered {
                Err(message) => message,
                Ok(served) => panic!(
                    "case {case:?}: expected the request to be refused, got {}",
                    served.response
                ),
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // The bounds themselves are INSIDE the schema: a text of exactly the published
        // maximum, and one of the published minimum, are embedded rather than refused.
        for (case, length) in [
            ("the published maximum", INPUT_TEXT_MAX_LENGTH),
            ("the published minimum", INPUT_TEXT_MIN_LENGTH),
        ] {
            let body = json!({"inputText": "a".repeat(length), "dimensions": 256});
            let served = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "an-id");
            assert!(
                served.is_ok(),
                "case {case:?}: expected a text of {length} characters to be embedded, got {:?}",
                served.err()
            );
        }
    }

    /// One row of the envelope table: the model's spec, the body a client submits, the
    /// members the answer must carry and the representations `embeddingsByType` must hold.
    struct EnvelopeRow {
        case: &'static str,
        spec: &'static EmbeddingSpec,
        body: Value,
        members: Vec<&'static str>,
        representations: Vec<&'static str>,
    }

    /// RULE: a Titan Text Embeddings answer reports its vector under every representation the
    /// invoked model publishes and the request asked for, and the top-level `embedding`
    /// carries the floating-point one — only where that one was asked for.
    #[test]
    fn the_envelope_reports_the_vector_under_every_representation_the_request_asked_for() {
        let model = wide_titan_entry();
        let rows: [EnvelopeRow; 6] = [
            EnvelopeRow {
                case: "a request that names one representation twice",
                spec: &TITAN_V2,
                body: json!({
                    "inputText": "a cat",
                    "dimensions": 256,
                    "embeddingTypes": ["binary", "binary"],
                }),
                members: vec![EMBEDDINGS_BY_TYPE, "inputTextTokenCount"],
                representations: vec![EMBEDDING_TYPE_BINARY],
            },
            EnvelopeRow {
                case: "a request that asks for no representation",
                spec: &TITAN_V2,
                body: json!({
                    "inputText": "a cat sat on the mat",
                    "dimensions": 1024,
                    "normalize": true,
                }),
                members: vec![EMBEDDING, EMBEDDINGS_BY_TYPE, "inputTextTokenCount"],
                representations: vec![EMBEDDING_TYPE_FLOAT],
            },
            EnvelopeRow {
                case: "a request that asks for the floating-point vector",
                spec: &TITAN_V2,
                body: json!({"inputText": "a cat", "dimensions": 256, "embeddingTypes": ["float"]}),
                members: vec![EMBEDDING, EMBEDDINGS_BY_TYPE, "inputTextTokenCount"],
                representations: vec![EMBEDDING_TYPE_FLOAT],
            },
            EnvelopeRow {
                case: "a request that asks for the quantized vector alone",
                spec: &TITAN_V2,
                body: json!({
                    "inputText": "a cat",
                    "dimensions": 256,
                    "embeddingTypes": ["binary"],
                }),
                members: vec![EMBEDDINGS_BY_TYPE, "inputTextTokenCount"],
                representations: vec![EMBEDDING_TYPE_BINARY],
            },
            EnvelopeRow {
                case: "a request that asks for both",
                spec: &TITAN_V2,
                body: json!({
                    "inputText": "a cat",
                    "dimensions": 512,
                    "embeddingTypes": ["float", "binary"],
                }),
                members: vec![EMBEDDING, EMBEDDINGS_BY_TYPE, "inputTextTokenCount"],
                representations: vec![EMBEDDING_TYPE_FLOAT, EMBEDDING_TYPE_BINARY],
            },
            EnvelopeRow {
                case: "a model that publishes no choice of representation",
                spec: &TITAN_G1,
                body: json!({"inputText": "a cat"}),
                members: vec![EMBEDDING, "inputTextTokenCount"],
                representations: Vec::new(),
            },
        ];
        for EnvelopeRow {
            case,
            spec,
            body,
            members,
            representations,
        } in rows
        {
            let served = serve_embedding(spec, &model, body.to_string().as_bytes(), "an-id")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected the embedding to be served, got {message:?}")
                });
            let answered = served
                .response
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected an envelope, got {served:?}"));
            let mut carried: Vec<&str> = answered.keys().map(String::as_str).collect();
            carried.sort_unstable();
            let mut expected = members.clone();
            expected.sort_unstable();
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the envelope to carry {expected:?}, got {carried:?}"
            );
            if representations.is_empty() {
                continue;
            }
            let by_type = served.response[EMBEDDINGS_BY_TYPE]
                .as_object()
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected one vector per representation, got {served:?}")
                });
            let mut held: Vec<&str> = by_type.keys().map(String::as_str).collect();
            held.sort_unstable();
            let mut asked = representations.clone();
            asked.sort_unstable();
            assert_eq!(
                held, asked,
                "case {case:?}: expected the representations {asked:?}, got {held:?}"
            );
            let size = body["dimensions"].as_u64().map_or(spec.dimensions, |size| {
                usize::try_from(size).unwrap_or(spec.dimensions)
            });
            for (name, vector) in &by_type {
                let values = vector.as_array().unwrap_or_else(|| {
                    panic!("case {case:?}: expected {name} to carry a vector, got {vector}")
                });
                assert_eq!(
                    values.len(),
                    size,
                    "case {case:?}: expected {size} values under {name}, got {}",
                    values.len()
                );
                if name == EMBEDDING_TYPE_BINARY {
                    assert!(
                        values
                            .iter()
                            .all(|value| matches!(value.as_u64(), Some(0 | 1))),
                        "case {case:?}: the quantized vector carries one bit per value, got \
                         {vector}"
                    );
                }
            }
            // The floating-point representation and the top-level member are ONE vector, so
            // a client reading either finds the same values.
            if representations.contains(&EMBEDDING_TYPE_FLOAT) {
                assert_eq!(
                    by_type[EMBEDDING_TYPE_FLOAT], served.response[EMBEDDING],
                    "case {case:?}: expected the floating-point representation to be the \
                     top-level vector, got {served:?}"
                );
            }
        }
    }

    /// RULE: the quantized representation is a locality-sensitive quantization of the
    /// computed vector — a stable bit per value, about half of them set, whose AGREEMENT
    /// ranks texts the way the vectors themselves do, which is what a bit-packed index
    /// searches by.
    #[test]
    fn the_quantized_representation_ranks_texts_the_way_the_vectors_themselves_do() {
        let model = wide_titan_entry();
        // The bits of a text, at the smallest vector size the model publishes — the width a
        // quantized index is narrowest at, so the margin below is the hardest one to hold.
        const WIDTH: usize = 256;
        let bits = |text: &str| -> Vec<u64> {
            let body = json!({
                "inputText": text,
                "dimensions": WIDTH,
                "embeddingTypes": ["binary"],
            });
            let served = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "an-id")
                .unwrap_or_else(|message| {
                    panic!("case {text:?}: expected the embedding to be served, got {message:?}")
                });
            served.response[EMBEDDINGS_BY_TYPE][EMBEDDING_TYPE_BINARY]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|value| value.as_u64().unwrap_or_default())
                .collect()
        };
        let agreement = |left: &[u64], right: &[u64]| -> f64 {
            let agreed = left
                .iter()
                .zip(right)
                .filter(|(left, right)| left == right)
                .count();
            #[allow(clippy::cast_precision_loss)]
            {
                agreed as f64 / WIDTH as f64
            }
        };
        // (case, a text, a text that says nearly the same, a text about something else)
        let rows: [(&str, &str, &str, &str); 3] = [
            (
                "a sleeping cat",
                "A kitten is sleeping on the sofa",
                "A small cat naps on the couch",
                "Quarterly tax filing deadlines",
            ),
            (
                "a crossing fox",
                "the quick brown fox jumps over the lazy dog",
                "a quick brown fox leaps over a lazy dog",
                "entirely unrelated wording about submarines",
            ),
            (
                "a delayed train",
                "the morning train to the harbour was delayed again",
                "the harbour train ran late this morning",
                "photosynthesis converts light into chemical energy",
            ),
        ];
        for (case, base_text, paraphrase, unrelated) in rows {
            let base = bits(base_text);
            assert_eq!(
                base.len(),
                WIDTH,
                "case {case:?}: expected {WIDTH} bits, got {}",
                base.len()
            );
            assert!(
                base.iter().all(|bit| *bit <= 1),
                "case {case:?}: every value of the quantized vector is one bit, got {base:?}"
            );
            // The same text always quantizes to the same bits, so a client that stored them
            // finds them again.
            assert_eq!(
                bits(base_text),
                base,
                "case {case:?}: one text has one bit string"
            );
            // About half the bits are set: a quantization that set nearly all of them, or
            // nearly none, would rank every pair of texts alike.
            let set = base.iter().filter(|bit| **bit == 1).count();
            assert!(
                (WIDTH / 4..=WIDTH * 3 / 4).contains(&set),
                "case {case:?}: expected a balanced bit string, got {set} of {WIDTH} set"
            );
            let near = agreement(&base, &bits(paraphrase));
            let far = agreement(&base, &bits(unrelated));
            assert!(
                near > far + 0.07,
                "case {case:?}: expected the paraphrase to agree on clearly more bits than \
                 the unrelated text, got {near} and {far}"
            );
        }
    }
}
