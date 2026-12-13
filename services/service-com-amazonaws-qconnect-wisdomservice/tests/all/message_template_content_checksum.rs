// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `messageTemplateContentSha256`, the content-identity token every
//! projection of a message template reports.
//!
//! Every assertion goes over the wire, through the same [`Emulator`] harness the rest of
//! this crate's suites drive the production router with: only the HTTP status and the JSON
//! body are inspected, so a response that is not computed from persisted state cannot pass.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one recorded request:
//! the member is "the checksum value of the message template content that is referenced by
//! the $LATEST qualifier … calculated by content, language, defaultAttributes and
//! Attachments of the message template"
//! (`smithy_query(query="shape",shape="MessageTemplateData")`), so it is the SHA-256 of a
//! canonical serialization of those four parts as the API itself carries them — 64 lowercase
//! hex digits a client holding the same four parts recomputes for itself, identical on the
//! write and on every later read of the unchanged template, and independent of anything the
//! service minted (an id, a timestamp, a field order, a map's iteration order).
//!
//! The expected value of every row is computed HERE, from the request's own members, by a
//! canonicalisation written out in this suite rather than imported from the implementation:
//! a row passes only when a client that knows the documented rule arrives at the same digest.
//!
//! The rows differ along what the rule generalises over: which channel subtype's content
//! member carries the content and how deeply it nests, how long and how many its strings and
//! lists are, which language it is written in (and whether the create names one at all),
//! which attribute categories `defaultAttributes` declares and how many keys its maps hold,
//! and how many attachments the template holds.

use serde_json::{json, Value};

use super::message_template::{content_for, DEFAULT_LANGUAGE};
use super::resource_tags::{label, Emulator, Reply};

/// The member names the four digested parts are carried under, spelled as the model spells
/// them on `MessageTemplateData` / `ExtendedMessageTemplateData`
/// (`smithy_query(query="shape",shape="ExtendedMessageTemplateData")`).
const PART_CONTENT: &str = "content";
const PART_LANGUAGE: &str = "language";
const PART_DEFAULT_ATTRIBUTES: &str = "defaultAttributes";
const PART_ATTACHMENTS: &str = "attachments";

/// The number of hex digits a SHA-256 is written in, which is the length the modelled
/// `MessageTemplateContentSha256` admits (`length 1..64`, `^[a-zA-Z0-9]+$`).
const SHA256_HEX_LEN: usize = 64;

/// The only `ContentDisposition` the model declares
/// (`smithy_query(query="shape",shape="ContentDisposition")`).
const CONTENT_DISPOSITION: &str = "ATTACHMENT";

/// The message-template surface this suite drives, and the fixtures its rows need. Free
/// functions rather than an inherent impl on the shared harness: the calls are this suite's
/// own.
async fn checksum_knowledge_base(emulator: &Emulator, name: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            "/knowledgeBases",
            Some(json!({ "name": name, "knowledgeBaseType": "MESSAGE_TEMPLATES" })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: the knowledge base this suite nests under must be created, got HTTP \
         {} with body {}",
        reply.status, reply.body
    );
    reply.string("/knowledgeBase/knowledgeBaseId")
}

/// `CreateMessageTemplate` (`POST /knowledgeBases/{knowledgeBaseId}/messageTemplates`).
async fn create_checksum_template(
    emulator: &Emulator,
    knowledge_base: &str,
    body: Value,
) -> Reply {
    emulator
        .send(
            "POST",
            &format!("/knowledgeBases/{}/messageTemplates", label(knowledge_base)),
            Some(body),
        )
        .await
}

/// `GetMessageTemplate`
/// (`GET /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}`).
async fn read_checksum_template(
    emulator: &Emulator,
    knowledge_base: &str,
    message_template: &str,
) -> Reply {
    emulator
        .send(
            "GET",
            &format!(
                "/knowledgeBases/{}/messageTemplates/{}",
                label(knowledge_base),
                label(message_template)
            ),
            None,
        )
        .await
}

/// `CreateMessageTemplateAttachment`
/// (`POST /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}/attachments`).
async fn upload_checksum_attachment(
    emulator: &Emulator,
    knowledge_base: &str,
    message_template: &str,
    name: &str,
    file: &[u8],
) -> Reply {
    emulator
        .send(
            "POST",
            &format!(
                "/knowledgeBases/{}/messageTemplates/{}/attachments",
                label(knowledge_base),
                label(message_template)
            ),
            Some(json!({
                "contentDisposition": CONTENT_DISPOSITION,
                "name": name,
                "body": ::aws_smithy_types::base64::encode(file),
            })),
        )
        .await
}

/// One JSON value as canonical text: an object's members in KEY order, a list in its own
/// order (which is the caller's and is part of the content), and every scalar as JSON writes
/// it. Written out here rather than imported, so a row pins the serialization a client would
/// canonicalise for itself.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(members) => {
            let mut names: Vec<&String> = members.keys().collect();
            names.sort_unstable();
            let entries: Vec<String> = names
                .into_iter()
                .map(|name| {
                    let member = members.get(name).unwrap_or(&Value::Null);
                    format!("{}:{}", json_text(name), canonical(member))
                })
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        Value::Array(elements) => {
            let entries: Vec<String> = elements.iter().map(canonical).collect();
            format!("[{}]", entries.join(","))
        }
        Value::String(text) => json_text(text),
        other => other.to_string(),
    }
}

/// One string as JSON text, escaped as JSON escapes it.
fn json_text(value: &str) -> String {
    Value::String(value.to_string()).to_string()
}

/// The lowercase hex SHA-256 of some bytes.
fn sha256_hex(bytes: &[u8]) -> String {
    use ::sha2::Digest;

    ::hex::encode(::sha2::Sha256::digest(bytes))
}

/// One attachment a template holds, as a row states it.
#[derive(Clone)]
struct Attachment {
    name: String,
    file: Vec<u8>,
}

/// The `messageTemplateContentSha256` the documented rule yields for one template: the
/// SHA-256 of the canonical serialization of the four parts, with a part the template does
/// not carry left out.
///
/// An attachment goes in as the two members the caller supplied and the digest of the FILE
/// they describe, so the value a client recomputes cannot depend on the id the service
/// minted for the upload.
fn expected_checksum(
    content: Option<&Value>,
    language: &str,
    default_attributes: Option<&Value>,
    attachments: &[Attachment],
) -> String {
    let mut document = serde_json::Map::new();
    if let Some(content) = content {
        document.insert(PART_CONTENT.to_string(), content.clone());
    }
    document.insert(PART_LANGUAGE.to_string(), json!(language));
    if let Some(default_attributes) = default_attributes {
        document.insert(PART_DEFAULT_ATTRIBUTES.to_string(), default_attributes.clone());
    }
    if !attachments.is_empty() {
        let entries: Vec<Value> = attachments
            .iter()
            .map(|attachment| {
                json!({
                    "contentDisposition": CONTENT_DISPOSITION,
                    "contentSha256": sha256_hex(&attachment.file),
                    "name": attachment.name,
                })
            })
            .collect();
        document.insert(PART_ATTACHMENTS.to_string(), Value::Array(entries));
    }
    sha256_hex(canonical(&Value::Object(document)).as_bytes())
}

/// One row of the checksum table.
struct Case {
    case: &'static str,
    /// The `channelSubtype` the content applies to.
    channel_subtype: &'static str,
    content: Option<Value>,
    /// The `language` the create names, or `None` when it names none.
    language: Option<&'static str>,
    default_attributes: Option<Value>,
}

impl Case {
    /// The create body this row sends: the required members plus the parts it states.
    fn body(&self, name: &str) -> Value {
        let mut body = json!({ "name": name, "channelSubtype": self.channel_subtype });
        if let Some(content) = &self.content {
            body["content"] = content.clone();
        }
        if let Some(language) = self.language {
            body["language"] = json!(language);
        }
        if let Some(default_attributes) = &self.default_attributes {
            body["defaultAttributes"] = default_attributes.clone();
        }
        body
    }

    /// The language this template is written in: the one the create named, or the language a
    /// create that named none reports.
    fn effective_language(&self) -> &str {
        self.language.unwrap_or(DEFAULT_LANGUAGE)
    }
}

/// The rows the rule is asserted over. They differ along the content member and how deeply
/// it nests, the size and count of its strings and lists, the language, and which attribute
/// categories `defaultAttributes` declares.
fn cases() -> Vec<Case> {
    let mut cases: Vec<Case> = vec![
        Case {
            case: "email content, a language, no attributes",
            channel_subtype: "EMAIL",
            content: Some(content_for("EMAIL")),
            language: Some("en_US"),
            default_attributes: None,
        },
        Case {
            case: "sms content, another language, one custom attribute",
            channel_subtype: "SMS",
            content: Some(content_for("SMS")),
            language: Some("de_DE"),
            default_attributes: Some(json!({ "customAttributes": { "orderId": "A-1" } })),
        },
        Case {
            case: "whatsapp content, no language named, three custom attributes",
            channel_subtype: "WHATSAPP",
            content: Some(content_for("WHATSAPP")),
            language: None,
            default_attributes: Some(json!({
                "customAttributes": { "orderId": "A-2", "agentAlias": "ada", "zebra": "last" }
            })),
        },
        Case {
            case: "push content nesting a notification service, every attribute category",
            channel_subtype: "PUSH",
            content: Some(content_for("PUSH")),
            language: Some("ja_JP"),
            default_attributes: Some(json!({
                "systemAttributes": {
                    "name": "Order enquiry",
                    "customerEndpoint": { "address": "+15550100" },
                    "systemEndpoint": { "address": "+15550199" },
                },
                "agentAttributes": { "firstName": "Ada", "lastName": "Lovelace" },
                "customerProfileAttributes": {
                    "profileId": "p-1",
                    "firstName": "Grace",
                    "custom": { "tier": "gold", "since": "2019" },
                },
                "customAttributes": { "orderId": "A-3" },
            })),
        },
        Case {
            case: "email content carrying both body formats and fifteen headers",
            channel_subtype: "EMAIL",
            content: Some(json!({
                "email": {
                    "subject": "Order {{Customer.FirstName}}",
                    "body": {
                        "plainText": { "content": "Hello {{Customer.FirstName}}." },
                        "html": { "content": "<p>Hello {{Customer.FirstName}}.</p>" },
                    },
                    "headers": (0..15)
                        .map(|index| json!({
                            "name": format!("X-Header-{index}"),
                            "value": format!("value-{index}"),
                        }))
                        .collect::<Vec<Value>>(),
                }
            })),
            language: Some("fr_FR"),
            default_attributes: None,
        },
        Case {
            case: "content whose text carries characters JSON escapes",
            channel_subtype: "SMS",
            content: Some(json!({
                "sms": {
                    "body": {
                        "plainText": {
                            "content": "quote \" backslash \\ newline \n tab \t umlaut \u{fc} \u{1f600}"
                        }
                    }
                }
            })),
            language: Some("it_IT"),
            default_attributes: None,
        },
        Case {
            case: "a template with no content at all",
            channel_subtype: "EMAIL",
            content: None,
            language: Some("es_ES"),
            default_attributes: Some(json!({ "customAttributes": { "orderId": "A-4" } })),
        },
    ];
    // A long body, so the rule is asserted on a content far larger than any row above.
    cases.push(Case {
        case: "sms content whose body is several kilobytes",
        channel_subtype: "SMS",
        content: Some(json!({
            "sms": { "body": { "plainText": { "content": "b".repeat(8192) } } }
        })),
        language: Some("pt_BR"),
        default_attributes: None,
    });
    cases
}

/// The checksum a reply reports, asserted to be 64 lowercase hex digits.
fn reported_checksum(case: &str, reply: &Reply) -> String {
    let reported = reply.string("/messageTemplate/messageTemplateContentSha256");
    assert_eq!(
        reported.len(),
        SHA256_HEX_LEN,
        "case {case:?}: expected {SHA256_HEX_LEN} hex digits, got {reported:?}"
    );
    assert!(
        reported
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "case {case:?}: expected lowercase hex digits, got {reported:?}"
    );
    reported
}

#[tokio::test]
async fn the_content_checksum_is_the_sha256_a_client_recomputes_from_the_four_parts() {
    let emulator = Emulator::new();
    let knowledge_base = checksum_knowledge_base(&emulator, "checksum-derivation").await;

    for (index, case) in cases().into_iter().enumerate() {
        let created = create_checksum_template(
            &emulator,
            &knowledge_base,
            case.body(&format!("derivation-{index}")),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected HTTP 200, got HTTP {} with body {}",
            case.case, created.status, created.body
        );
        let expected = expected_checksum(
            case.content.as_ref(),
            case.effective_language(),
            case.default_attributes.as_ref(),
            &[],
        );
        let reported = reported_checksum(case.case, &created);
        assert_eq!(
            reported, expected,
            "case {:?}: the create must report the SHA-256 of the canonical content, language, \
             defaultAttributes and attachments; expected {expected}, got {reported}",
            case.case
        );

        // The same value on the read of the unchanged template: the member is a function of
        // stored content, so the write and every later read agree.
        let template = created.string("/messageTemplate/messageTemplateId");
        let read = read_checksum_template(&emulator, &knowledge_base, &template).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the read must be served, got HTTP {} with body {}",
            case.case, read.status, read.body
        );
        assert_eq!(
            reported_checksum(case.case, &read),
            expected,
            "case {:?}: the read of the unchanged template must report the same checksum as its \
             create, expected {expected}, body {}",
            case.case,
            read.body
        );
    }
}

#[tokio::test]
async fn two_templates_built_from_the_same_four_parts_report_one_checksum() {
    let emulator = Emulator::new();
    let first_base = checksum_knowledge_base(&emulator, "checksum-first").await;
    let second_base = checksum_knowledge_base(&emulator, "checksum-second").await;

    for (index, case) in cases().into_iter().enumerate() {
        // The same four parts under a different name, in a different knowledge base, with a
        // description and tags the other row does not carry: none of those is one of the
        // four, so the two templates report one checksum.
        let mut elsewhere = case.body(&format!("twin-{index}"));
        elsewhere["description"] = json!("a description the twin does not carry");
        elsewhere["tags"] = json!({ "env": "twin" });

        let here = create_checksum_template(
            &emulator,
            &first_base,
            case.body(&format!("here-{index}")),
        )
        .await;
        let there = create_checksum_template(&emulator, &second_base, elsewhere).await;
        for (which, reply) in [("here", &here), ("elsewhere", &there)] {
            assert_eq!(
                reply.status, 200,
                "case {:?} ({which}): expected HTTP 200, got HTTP {} with body {}",
                case.case, reply.status, reply.body
            );
        }
        let expected = expected_checksum(
            case.content.as_ref(),
            case.effective_language(),
            case.default_attributes.as_ref(),
            &[],
        );
        assert_eq!(
            reported_checksum(case.case, &here),
            expected,
            "case {:?}: the first template must report the digest of the four parts, body {}",
            case.case,
            here.body
        );
        assert_eq!(
            reported_checksum(case.case, &there),
            expected,
            "case {:?}: a template built from the same four parts must report the same digest, \
             body {}",
            case.case,
            there.body
        );
    }
}

#[tokio::test]
async fn an_attachment_enters_the_checksum_as_its_file_rather_than_as_its_minted_id() {
    let emulator = Emulator::new();
    let first_base = checksum_knowledge_base(&emulator, "checksum-attachments-one").await;
    let second_base = checksum_knowledge_base(&emulator, "checksum-attachments-two").await;

    let content = content_for("EMAIL");
    let language = "en_US";
    let body = |name: &str| {
        json!({
            "name": name,
            "channelSubtype": "EMAIL",
            "content": content.clone(),
            "language": language,
        })
    };

    // The rows differ in how many attachments the template holds and what their files are:
    // none, one text file, the same file under another name, and two files.
    let text = Attachment {
        name: "notes.txt".to_string(),
        file: b"the attachment body, as a client uploaded it".to_vec(),
    };
    let binary = Attachment {
        name: "logo.PNG".to_string(),
        file: vec![0x89, 0x50, 0x4e, 0x47, 0x00, 0x01, 0xfa, 0xff],
    };
    let renamed = Attachment {
        name: "renamed.txt".to_string(),
        file: text.file.clone(),
    };
    let edited = Attachment {
        name: text.name.clone(),
        file: b"the attachment body, edited".to_vec(),
    };
    let rows: [(&str, Vec<Attachment>); 5] = [
        ("no attachment", Vec::new()),
        ("one text file", vec![text.clone()]),
        ("the same file under another name", vec![renamed.clone()]),
        ("the same name over another file", vec![edited.clone()]),
        ("two files", vec![text.clone(), binary.clone()]),
    ];

    let mut digests: Vec<(&str, String)> = Vec::new();
    for (index, (case, attachments)) in rows.into_iter().enumerate() {
        let expected = expected_checksum(Some(&content), language, None, &attachments);

        // Two templates in two knowledge bases, holding the same content and the same
        // attachment files: each upload mints its own `attachmentId`, so an id that reached
        // the digest would make the two disagree.
        let mut reported: Vec<String> = Vec::new();
        for (which, base) in [("here", &first_base), ("elsewhere", &second_base)] {
            let created =
                create_checksum_template(&emulator, base, body(&format!("attached-{index}"))).await;
            assert_eq!(
                created.status, 200,
                "case {case:?} ({which}): the template must be created, got HTTP {} with body {}",
                created.status, created.body
            );
            let template = created.string("/messageTemplate/messageTemplateId");
            let mut minted: Vec<String> = Vec::new();
            for attachment in &attachments {
                let upload = upload_checksum_attachment(
                    &emulator,
                    base,
                    &template,
                    &attachment.name,
                    &attachment.file,
                )
                .await;
                assert_eq!(
                    upload.status, 200,
                    "case {case:?} ({which}): the upload of {:?} must be served, got HTTP {} with \
                     body {}",
                    attachment.name, upload.status, upload.body
                );
                minted.push(upload.string("/attachment/attachmentId"));
            }

            let read = read_checksum_template(&emulator, base, &template).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} ({which}): the read must be served, got HTTP {} with body {}",
                read.status, read.body
            );
            assert_eq!(
                read.field("/messageTemplate/attachments")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or_default(),
                attachments.len(),
                "case {case:?} ({which}): the read must report the attachments the template \
                 holds, body {}",
                read.body
            );
            let digest = reported_checksum(case, &read);
            assert_eq!(
                digest, expected,
                "case {case:?} ({which}): expected the digest of the canonical content, language \
                 and attachments {expected}, got {digest} with minted ids {minted:?}",
            );
            reported.push(digest);
        }
        assert_eq!(
            reported.first(),
            reported.last(),
            "case {case:?}: two templates holding the same content and the same attachment files \
             must report one checksum, got {reported:?}"
        );
        digests.push((case, expected));
    }

    // Each row's attachment set is a different content identity, so no two rows share a
    // digest: a file's name and its bytes both reach the checksum.
    for (left_index, (left_case, left)) in digests.iter().enumerate() {
        for (right_case, right) in digests.iter().skip(left_index + 1) {
            assert_ne!(
                left, right,
                "case {left_case:?} vs {right_case:?}: a different attachment set must change the \
                 checksum, both reported {left}"
            );
        }
    }
}
