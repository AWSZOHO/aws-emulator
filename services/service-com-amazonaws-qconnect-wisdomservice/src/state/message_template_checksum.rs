// SPDX-License-Identifier: CC0-1.0

//! The content checksum a message template reports, and the canonical rendering every
//! digest and fingerprint of a template's content is taken over.
//!
//! `messageTemplateContentSha256` is "the checksum value of the message template content
//! that is referenced by the $LATEST qualifier … calculated by content, language,
//! defaultAttributes and Attachments of the message template"
//! (`smithy_query(query="shape",shape="MessageTemplateData")`, member
//! `messageTemplateContentSha256`), so the digest is taken over THOSE FOUR PARTS as the
//! API itself carries them: each modelled shape is rendered by this service's own restJson1
//! codec — the one that puts the same shape on the wire — and that rendering is re-emitted
//! in a canonical form (object members in key order, no insignificant whitespace) before it
//! is digested.
//!
//! Rendering through the codec rather than through a Rust `Debug` is what makes the value a
//! function of the CONTENT a caller sent: the member spelling is the model's, two callers
//! that sent the same content get the same digest, and a value that is internal to this
//! emulator — a minted attachment id, a field order, a map's hash iteration order — cannot
//! reach it. Canonicalising the codec's output is what removes the one order the codec
//! cannot fix: a map is written in its own iteration order, which is not stable across two
//! maps holding the same pairs.

use super::*;
use crate::ops::types::{MessageTemplateAttributes, MessageTemplateContentProvider};

/// The member names the four digested parts are carried under, spelled as the model spells
/// them on `MessageTemplateData` / `ExtendedMessageTemplateData`
/// (`smithy_query(query="shape",shape="ExtendedMessageTemplateData")`): the digest is taken
/// over the parts as the API names them, not over names this emulator chose.
const PART_CONTENT: &str = "content";
const PART_LANGUAGE: &str = "language";
const PART_DEFAULT_ATTRIBUTES: &str = "defaultAttributes";
const PART_ATTACHMENTS: &str = "attachments";

/// The members one attachment contributes, spelled as `MessageTemplateAttachment` spells
/// the two the caller supplied (`name`, `contentDisposition`), plus the digest of the FILE
/// those metadata describe.
///
/// The file goes in as its own SHA-256 rather than as its bytes, so an attachment changes
/// the template's content checksum when its contents change and not when this emulator
/// mints a new id for the same upload: `attachmentId` is minted here
/// ([`MessageTemplateAttachmentFile::attachment_id`]) and is no part of what a caller sent.
const ATTACHMENT_NAME: &str = "name";
const ATTACHMENT_CONTENT_DISPOSITION: &str = "contentDisposition";
const ATTACHMENT_CONTENT_SHA256: &str = "contentSha256";

/// The `messageTemplateContentSha256` every projection of a message template reports: the
/// lowercase hex SHA-256 of the canonical rendering of the four documented parts.
///
/// The four parts go in under the names the model carries them under, in key order, and a
/// part the template does not carry is left out — exactly as the wire form leaves an absent
/// member out — so the digest is a pure function of what the template holds. The result is
/// 64 lowercase hex digits, which is what the modelled `MessageTemplateContentSha256`
/// admits (`length 1..64`, `^[a-zA-Z0-9]+$`).
pub fn message_template_content_sha256(
    content: Option<&MessageTemplateContentProvider>,
    language: Option<&str>,
    default_attributes: Option<&MessageTemplateAttributes>,
    attachments: &[MessageTemplateAttachmentFile],
) -> String {
    use ::sha2::Digest;

    let mut parts: Vec<(&str, String)> = Vec::new();
    if let Some(rendered) = content.and_then(content_json) {
        parts.push((PART_CONTENT, rendered));
    }
    if let Some(language) = language {
        parts.push((PART_LANGUAGE, json_string(language)));
    }
    if let Some(rendered) = default_attributes.and_then(attributes_json) {
        parts.push((PART_DEFAULT_ATTRIBUTES, rendered));
    }
    if !attachments.is_empty() {
        parts.push((PART_ATTACHMENTS, attachments_json(attachments)));
    }
    ::hex::encode(::sha2::Sha256::digest(json_object(&parts).as_bytes()))
}

/// The attachments of a template as ONE canonical JSON array, in the order the template
/// holds them — the order they were uploaded in, which is the order every read reports them
/// in.
fn attachments_json(attachments: &[MessageTemplateAttachmentFile]) -> String {
    use ::sha2::Digest;

    let entries: Vec<String> = attachments
        .iter()
        .map(|attachment| {
            let file_sha256 = ::hex::encode(::sha2::Sha256::digest(&attachment.body));
            json_object(&[
                (
                    ATTACHMENT_CONTENT_DISPOSITION,
                    json_string(&attachment.content_disposition),
                ),
                (ATTACHMENT_CONTENT_SHA256, json_string(&file_sha256)),
                (ATTACHMENT_NAME, json_string(&attachment.name)),
            ])
        })
        .collect();
    format!("[{}]", entries.join(","))
}

/// The content union as ONE canonical rendering, or `None` when the codec cannot render it.
///
/// THE ONE PLACE this service renders that shape for a digest, so the content checksum and
/// a create's idempotency fingerprint cannot disagree about it.
fn content_json(content: &MessageTemplateContentProvider) -> Option<String> {
    canonical_shape_json(&MessageTemplateContentProvider::SCHEMA, content)
}

/// A `MessageTemplateAttributes` object as ONE canonical rendering, or `None` when the
/// codec cannot render it. THE ONE PLACE that shape is rendered for a digest.
fn attributes_json(attributes: &MessageTemplateAttributes) -> Option<String> {
    canonical_shape_json(&MessageTemplateAttributes::SCHEMA, attributes)
}

/// The content union as ONE part of a [`request_fingerprint`]: its canonical rendering, so
/// a create that carries the same content twice fingerprints it the same way — and so the
/// idempotency fingerprint and the content checksum read the content alike.
pub fn content_fingerprint(content: Option<&MessageTemplateContentProvider>) -> String {
    content.and_then(content_json).unwrap_or_default()
}

/// A `MessageTemplateAttributes` object as ONE part of a [`request_fingerprint`]: its
/// canonical rendering, so the two maps it reaches (`customAttributes`, `caseAttributes`,
/// and the `custom` map of `customerProfileAttributes`) go in in KEY order and a replay of
/// the identical create is one request rather than an idempotency conflict.
pub fn attributes_fingerprint(attributes: Option<&MessageTemplateAttributes>) -> String {
    attributes.and_then(attributes_json).unwrap_or_default()
}

/// One modelled shape as canonical JSON: the restJson1 rendering this service answers that
/// shape with, re-emitted with every object's members in key order and no insignificant
/// whitespace.
///
/// `None` when the codec cannot render the value — a caller then digests the part as absent
/// rather than digesting a rendering this emulator made up.
fn canonical_shape_json(
    schema: &::aws_smithy_schema::Schema,
    value: &dyn ::aws_smithy_schema::serde::SerializableStruct,
) -> Option<String> {
    use ::aws_smithy_schema::codec::Codec;
    use ::aws_smithy_schema::serde::ShapeSerializer;

    let mut serializer =
        ::aws_smithy_schema_server::json::JsonCodec::rest_json().create_serializer();
    if let Err(error) = serializer.write_struct(schema, value) {
        ::tracing::warn!(
            %error,
            "the JSON codec could not render a message-template shape, so it is no part of the content checksum"
        );
        return None;
    }
    let rendered: ::serde_json::Value = match ::serde_json::from_str(&serializer.into_string()) {
        Ok(rendered) => rendered,
        Err(error) => {
            ::tracing::warn!(
                %error,
                "the JSON codec rendered a message-template shape this service cannot canonicalise, so it is no part of the content checksum"
            );
            return None;
        }
    };
    let mut canonical = String::new();
    write_canonical(&rendered, &mut canonical);
    Some(canonical)
}

/// One JSON object as canonical text: `member` entries in KEY order, each value already
/// canonical text, and nothing between them.
fn json_object(members: &[(&str, String)]) -> String {
    let mut members: Vec<&(&str, String)> = members.iter().collect();
    members.sort_by(|left, right| left.0.cmp(right.0));
    let entries: Vec<String> = members
        .into_iter()
        .map(|(name, value)| format!("{}:{value}", json_string(name)))
        .collect();
    format!("{{{}}}", entries.join(","))
}

/// One string as canonical JSON text: the JSON string form, escaped exactly as the codec
/// escapes it.
fn json_string(value: &str) -> String {
    ::serde_json::Value::String(value.to_string()).to_string()
}

/// Write one already-parsed JSON value as canonical text: an object's members in key order,
/// a list in its own order (which is the caller's and is part of the content), and every
/// scalar as JSON writes it.
fn write_canonical(value: &::serde_json::Value, out: &mut String) {
    match value {
        ::serde_json::Value::Object(members) => {
            let mut names: Vec<&String> = members.keys().collect();
            names.sort_unstable();
            out.push('{');
            for (index, name) in names.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&json_string(name));
                out.push(':');
                if let Some(member) = members.get(name) {
                    write_canonical(member, out);
                }
            }
            out.push('}');
        }
        ::serde_json::Value::Array(elements) => {
            out.push('[');
            for (index, element) in elements.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(element, out);
            }
            out.push(']');
        }
        ::serde_json::Value::String(text) => out.push_str(&json_string(text)),
        other => out.push_str(&other.to_string()),
    }
}
