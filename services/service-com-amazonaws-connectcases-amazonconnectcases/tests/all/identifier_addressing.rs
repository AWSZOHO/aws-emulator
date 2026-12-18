// SPDX-License-Identifier: CC0-1.0

//! Addressing a resource of a domain by its NAME rather than by its id.
//!
//! RULE: a request may address the resource it is about by NAME instead of by
//! id — a path identifier when the request's `identifierType` is `NAME` (a
//! case's "name" being its reference id), and an identifier structure's name
//! member in place of its id member — and the service resolves that name to the
//! resource of the addressed kind within the domain, refusing a structure that
//! supplies both forms or neither and answering the kind's own not-found
//! refusal for a name that resolves to no such resource.
//!
//! The rows of each table below span what the rule generalises over: every
//! resource KIND a path addresses, every identifier STRUCTURE a body carries,
//! and both ways a request can get the form wrong.

use serde_json::{json, Value};

use crate::harness::{
    batch_get_case_rules_response, batch_get_fields, domain, field_of_type, fields_of_every_type,
    is_minted_id, string_at, title_value, Emulator,
};

/// The `IdentifierType` that reads a path identifier as a name, as
/// `smithy_query(query="shape", shape="IdentifierType")` spells it.
const BY_NAME: &str = "?identifierType=NAME";

/// The `IdentifierType` that reads it as an id: the default, named explicitly
/// so a row can prove naming the default changes nothing.
const BY_ID: &str = "?identifierType=ID";

/// A `required` rule body with no condition at all: the smallest rule a create
/// accepts, for the rows where the rule's body is beside the point.
fn plain_rule() -> Value {
    json!({ "required": { "defaultValue": true, "conditions": [] } })
}

/// Create a case rule and return its id.
async fn case_rule(emulator: &Emulator, domain_id: &str, name: &str) -> String {
    let created = emulator
        .ok(
            name,
            "POST",
            &format!("/domains/{domain_id}/case-rules"),
            json!({ "name": name, "rule": plain_rule() }),
        )
        .await;
    string_at(&created, "caseRuleId", name)
}

/// Create a layout over one field item and return its id.
async fn layout(emulator: &Emulator, domain_id: &str, name: &str, item: Value) -> String {
    let created = emulator
        .ok(
            name,
            "POST",
            &format!("/domains/{domain_id}/layouts"),
            json!({
                "name": name,
                "content": { "basic": { "topPanel": { "sections": [
                    { "fieldGroup": { "fields": [item] } }
                ] } } },
            }),
        )
        .await;
    string_at(&created, "layoutId", name)
}

/// The field ids a layout's `topPanel` reports, in order.
fn layout_item_ids(read: &Value) -> Vec<String> {
    read.get("content")
        .and_then(|content| content.get("basic"))
        .and_then(|basic| basic.get("topPanel"))
        .and_then(|panel| panel.get("sections"))
        .and_then(Value::as_array)
        .map(|sections| {
            sections
                .iter()
                .filter_map(|section| section.get("fieldGroup"))
                .filter_map(|group| group.get("fields"))
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|item| item.get("id"))
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a path identifier is read as the resource's NAME when the request's
/// `identifierType` says `NAME`, and as its id otherwise.
///
/// The rows span every kind a path of this service addresses — a template, a
/// layout, a field, a case rule and a case (whose name is its reference id) —
/// each read through the operation that reports enough to say WHICH record
/// answered, and each also addressed by its id and by the explicit default so
/// the two forms are shown to resolve the same record.
#[tokio::test]
async fn a_path_identifier_is_read_as_a_name_when_the_request_says_so() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "name-addressing-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let text = field_of_type(&fields, "Text");

    // A template, a layout and a case rule, each under a name of its own.
    let template_created = emulator
        .ok(
            "CreateTemplate",
            "POST",
            &format!("/domains/{domain_id}/templates"),
            json!({ "name": "addressed-template" }),
        )
        .await;
    let template_id = string_at(&template_created, "templateId", "CreateTemplate");
    let layout_id = layout(
        &emulator,
        &domain_id,
        "addressed-layout",
        json!({ "id": text }),
    )
    .await;
    let rule_id = case_rule(&emulator, &domain_id, "addressed-rule").await;

    // A case carrying a reference id, which is the "name" a path addresses a
    // case by.
    let case_created = emulator
        .ok(
            "CreateCase",
            "POST",
            &format!("/domains/{domain_id}/cases"),
            json!({
                "templateId": template_id,
                "fields": [
                    title_value("the addressed case"),
                    { "id": "reference_id", "value": { "stringValue": "REF-0001" } },
                ],
            }),
        )
        .await;
    let case_id = string_at(&case_created, "caseId", "CreateCase");

    // Each row: the read, the identifier the path carries, the suffix that says
    // how to read it, and the member of the answer that names the record.
    let rows: Vec<(&str, String, &str, &str, &str)> = vec![
        (
            "GetTemplate by name",
            format!("/domains/{domain_id}/templates/addressed-template"),
            BY_NAME,
            "templateId",
            template_id.as_str(),
        ),
        (
            "GetTemplate by id",
            format!("/domains/{domain_id}/templates/{template_id}"),
            "",
            "templateId",
            template_id.as_str(),
        ),
        (
            "GetTemplate by id, named explicitly",
            format!("/domains/{domain_id}/templates/{template_id}"),
            BY_ID,
            "templateId",
            template_id.as_str(),
        ),
        (
            "GetLayout by name",
            format!("/domains/{domain_id}/layouts/addressed-layout"),
            BY_NAME,
            "layoutId",
            layout_id.as_str(),
        ),
        (
            "GetLayout by id",
            format!("/domains/{domain_id}/layouts/{layout_id}"),
            "",
            "layoutId",
            layout_id.as_str(),
        ),
        (
            "GetCase by reference id",
            format!("/domains/{domain_id}/cases/REF-0001"),
            BY_NAME,
            "templateId",
            template_id.as_str(),
        ),
        (
            "GetCase by id",
            format!("/domains/{domain_id}/cases/{case_id}"),
            "",
            "templateId",
            template_id.as_str(),
        ),
    ];

    for (case, path, suffix, member, expected) in rows {
        let read = emulator
            .ok(case, "POST", &format!("{path}{suffix}"), json!({}))
            .await;
        let reported = string_at(&read, member, case);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {member} {expected:?}, got {reported:?} in {read:?}"
        );
    }

    // A WRITE addressed by name reaches the same record, which the read by id
    // shows: renaming the case rule by its name, and deleting the field by its
    // name, are both seen through a read addressed by id.
    let case = "UpdateCaseRule by name";
    emulator
        .ok(
            case,
            "PUT",
            &format!("/domains/{domain_id}/case-rules/addressed-rule{BY_NAME}"),
            json!({ "description": "renamed through its name" }),
        )
        .await;
    let answer = batch_get_case_rules_response(&emulator, case, &domain_id, &[&rule_id]).await;
    let described = answer
        .get("caseRules")
        .and_then(Value::as_array)
        .and_then(|rules| rules.first())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no case rule was reported in {answer:?}"));
    assert_eq!(
        described.get("description").and_then(Value::as_str),
        Some("renamed through its name"),
        "case {case:?}: the write must reach the rule the name resolves to, got {described:?}"
    );

    let case = "DeleteField by name";
    emulator
        .ok(
            case,
            "DELETE",
            &format!("/domains/{domain_id}/fields/field-Text{BY_NAME}"),
            json!({}),
        )
        .await;
    let (reported, _) =
        batch_get_fields(&emulator, case, &domain_id, std::slice::from_ref(&text)).await;
    assert_eq!(
        reported
            .first()
            .and_then(|field| field.get("deleted"))
            .and_then(Value::as_bool),
        Some(true),
        "case {case:?}: the delete must reach the field the name resolves to, got {reported:?}"
    );
}

/// RULE: an identifier STRUCTURE in a body names its resource by its id member
/// or by its name member, and both resolve to the same record.
///
/// The rows span every structure the service carries one in: a field
/// identifier (a read of a case, a batch read of fields), a field value (the
/// write paths), a case rule identifier, a template reference, a required-field
/// reference, a layout's field items and a layout configuration's default
/// layout.
#[tokio::test]
async fn an_identifier_structure_resolves_its_resource_by_name() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "structure-addressing-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let text = field_of_type(&fields, "Text");
    let note = json!({ "stringValue": "a customer note" });

    // A template addressed by name, a required field addressed by name, and a
    // default layout addressed by name: all three are resolved to the ids the
    // stored record carries.
    let layout_id = layout(
        &emulator,
        &domain_id,
        "structure-layout",
        // The layout's own field item names its field by NAME.
        json!({ "name": "field-Text" }),
    )
    .await;
    let read_layout = emulator
        .ok(
            "GetLayout after a create by name",
            "POST",
            &format!("/domains/{domain_id}/layouts/{layout_id}"),
            json!({}),
        )
        .await;
    assert_eq!(
        layout_item_ids(&read_layout),
        vec![text.clone()],
        "case \"GetLayout after a create by name\": the item must be stored against the id the \
         name resolves to, got {read_layout:?}"
    );

    let created_template = emulator
        .ok(
            "CreateTemplate naming its references by name",
            "POST",
            &format!("/domains/{domain_id}/templates"),
            json!({
                "name": "structure-template",
                "requiredFields": [{ "name": "field-Text" }],
                "layoutConfiguration": { "defaultLayoutName": "structure-layout" },
            }),
        )
        .await;
    let template_id = string_at(
        &created_template,
        "templateId",
        "CreateTemplate naming its references by name",
    );
    let read_template = emulator
        .ok(
            "GetTemplate after a create by name",
            "POST",
            &format!("/domains/{domain_id}/templates/{template_id}"),
            json!({}),
        )
        .await;
    assert_eq!(
        read_template.get("requiredFields"),
        Some(&json!([{ "fieldId": text }])),
        "case \"GetTemplate after a create by name\": the required field must be stored against \
         the id the name resolves to, got {read_template:?}"
    );
    assert_eq!(
        read_template.get("layoutConfiguration"),
        Some(&json!({ "defaultLayout": layout_id })),
        "case \"GetTemplate after a create by name\": the default layout must be stored against \
         the id the name resolves to, got {read_template:?}"
    );

    // A case created through `templateName` and a field value addressed by
    // name: the case holds the value against the resolved field id.
    let created_case = emulator
        .ok(
            "CreateCase naming its template and its field by name",
            "POST",
            &format!("/domains/{domain_id}/cases"),
            json!({
                "templateName": "structure-template",
                "fields": [
                    { "name": "Title", "value": { "stringValue": "a case created by name" } },
                    { "name": "field-Text", "value": note },
                ],
            }),
        )
        .await;
    let case_id = string_at(
        &created_case,
        "caseId",
        "CreateCase naming its template and its field by name",
    );
    assert!(
        is_minted_id(&case_id),
        "case \"CreateCase naming its template and its field by name\": the caseId must be \
         server-minted, got {case_id:?}"
    );
    let case_rule_id = case_rule(&emulator, &domain_id, "structure-rule").await;

    // Each row: the call, its body, the member of the answer to read, and what
    // that member must carry once the name is resolved.
    let rows: Vec<(&str, &str, String, Value, &str, Value)> = vec![
        (
            "GetCase projecting a field by name",
            "POST",
            format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "name": "field-Text" }] }),
            "fields",
            json!([{ "id": text, "value": note, "name": "field-Text" }]),
        ),
        (
            "GetCase projecting the same field by id",
            "POST",
            format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "id": text }] }),
            "fields",
            json!([{ "id": text, "value": note, "name": "field-Text" }]),
        ),
        (
            "GetCase projecting no field at all",
            "POST",
            format!("/domains/{domain_id}/cases/{case_id}"),
            json!({}),
            "templateId",
            json!(template_id),
        ),
        (
            "SearchCases projecting a field by name",
            "POST",
            format!("/domains/{domain_id}/cases-search"),
            json!({ "fields": [{ "name": "field-Text" }] }),
            "cases",
            json!([{
                "caseId": case_id,
                "templateId": template_id,
                "fields": [{ "id": text, "value": note, "name": "field-Text" }],
                "tags": {},
            }]),
        ),
        (
            "SearchCases filtering on a field addressed by name",
            "POST",
            format!("/domains/{domain_id}/cases-search"),
            json!({
                "filter": { "field": { "equalTo": { "name": "field-Text", "value": note } } },
                "fields": [{ "id": text }],
            }),
            "cases",
            json!([{
                "caseId": case_id,
                "templateId": template_id,
                "fields": [{ "id": text, "value": note, "name": "field-Text" }],
                "tags": {},
            }]),
        ),
        (
            "SearchCases filtering on a value no case holds",
            "POST",
            format!("/domains/{domain_id}/cases-search"),
            json!({
                "filter": {
                    "field": { "equalTo": { "name": "field-Text", "value": { "stringValue": "nothing holds this" } } }
                },
            }),
            "cases",
            json!([]),
        ),
        (
            "BatchGetField naming a field by name",
            "POST",
            format!("/domains/{domain_id}/fields-batch"),
            json!({ "fields": [{ "name": "field-Text" }] }),
            "errors",
            json!([]),
        ),
        (
            "BatchGetCaseRule naming a rule by name",
            "POST",
            format!("/domains/{domain_id}/rules-batch"),
            json!({ "caseRules": [{ "name": "structure-rule" }] }),
            "errors",
            json!([]),
        ),
    ];

    for (case, method, path, body, member, expected) in rows {
        let answer = emulator.ok(case, method, &path, body).await;
        let reported = answer.get(member);
        assert_eq!(
            reported,
            Some(&expected),
            "case {case:?}: expected {member} to be {expected:?}, got {reported:?} in {answer:?}"
        );
    }

    // The batch reads resolve the record itself, not only its absence from the
    // error list: each reports the id the name resolved to.
    let case = "BatchGetField reports the id a name resolved to";
    let (reported, _) =
        batch_get_fields(&emulator, case, &domain_id, std::slice::from_ref(&text)).await;
    assert_eq!(
        reported.first().and_then(|field| field.get("fieldId")),
        Some(&json!(text)),
        "case {case:?}: expected the resolved field id, got {reported:?}"
    );
    let case = "BatchGetCaseRule reports the id a name resolved to";
    let answer = emulator
        .ok(
            case,
            "POST",
            &format!("/domains/{domain_id}/rules-batch"),
            json!({ "caseRules": [{ "name": "structure-rule" }] }),
        )
        .await;
    assert_eq!(
        answer
            .get("caseRules")
            .and_then(Value::as_array)
            .and_then(|rules| rules.first())
            .and_then(|rule| rule.get("caseRuleId")),
        Some(&json!(case_rule_id)),
        "case {case:?}: expected the resolved case rule id, got {answer:?}"
    );

    // An UPDATE addressing its field by name writes against the same field a
    // read by id reports.
    let case = "UpdateCase writing a field value addressed by name";
    let updated = json!({ "stringValue": "the note, written by name" });
    emulator
        .ok(
            case,
            "PUT",
            &format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "name": "field-Text", "value": updated }] }),
        )
        .await;
    let read = emulator
        .ok(
            case,
            "POST",
            &format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "id": text }] }),
        )
        .await;
    assert_eq!(
        read.get("fields"),
        Some(&json!([{ "id": text, "value": updated, "name": "field-Text" }])),
        "case {case:?}: the write must reach the field the name resolves to, got {read:?}"
    );
}

/// RULE: a request that gets the form of an identifier wrong is refused — both
/// forms at once, neither form, a name nothing resolves, and a value that is
/// not an `IdentifierType` at all.
///
/// The rows span each way the rule can be broken, over more than one structure
/// and more than one resource kind, with the sentence each refusal states.
#[tokio::test]
async fn an_identifier_the_service_cannot_resolve_is_refused_in_its_own_words() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "addressing-refusal-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let text = field_of_type(&fields, "Text");
    let created = emulator
        .ok(
            "CreateTemplate",
            "POST",
            &format!("/domains/{domain_id}/templates"),
            json!({ "name": "refusal-template" }),
        )
        .await;
    let template_id = string_at(&created, "templateId", "CreateTemplate");
    let case_created = emulator
        .ok(
            "CreateCase",
            "POST",
            &format!("/domains/{domain_id}/cases"),
            json!({
                "templateId": template_id,
                "fields": [title_value("the refusal case")],
            }),
        )
        .await;
    let case_id = string_at(&case_created, "caseId", "CreateCase");

    // Each row: the call, its body, the status and error code it must answer,
    // and the sentence it must state.
    let rows: Vec<(&str, &str, String, Value, u16, &str, String)> = vec![
        (
            "a field identifier carrying both forms",
            "POST",
            format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "id": text, "name": "field-Text" }] }),
            400,
            "ValidationException",
            "fields carries both id and name; provide id or name, not both.".to_string(),
        ),
        (
            "a field identifier carrying neither form",
            "POST",
            format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{}] }),
            400,
            "ValidationException",
            "fields carries neither id nor name; provide id or name.".to_string(),
        ),
        (
            "a field name the domain holds no field under",
            "POST",
            format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "name": "no-such-field" }] }),
            400,
            "ValidationException",
            "No field in this domain has the name 'no-such-field'.".to_string(),
        ),
        (
            "a case rule name the domain holds no rule under",
            "POST",
            format!("/domains/{domain_id}/rules-batch"),
            json!({ "caseRules": [{ "name": "no-such-rule" }] }),
            400,
            "ValidationException",
            "No case rule in this domain has the name 'no-such-rule'.".to_string(),
        ),
        (
            "a template reference carrying both forms",
            "POST",
            format!("/domains/{domain_id}/cases"),
            json!({
                "templateId": template_id,
                "templateName": "refusal-template",
                "fields": [title_value("a case naming its template twice")],
            }),
            400,
            "ValidationException",
            "the request carries both templateId and templateName; provide templateId or \
             templateName, not both."
                .to_string(),
        ),
        (
            "a layout configuration carrying both forms",
            "POST",
            format!("/domains/{domain_id}/templates"),
            json!({
                "name": "two-layout-forms",
                "layoutConfiguration": {
                    "defaultLayout": "00000000-0000-4000-8000-000000000000",
                    "defaultLayoutName": "no-such-layout",
                },
            }),
            400,
            "ValidationException",
            "layoutConfiguration carries both defaultLayout and defaultLayoutName; provide \
             defaultLayout or defaultLayoutName, not both."
                .to_string(),
        ),
        (
            "a layout name the domain holds no layout under",
            "POST",
            format!("/domains/{domain_id}/templates"),
            json!({
                "name": "dangling-layout-name",
                "layoutConfiguration": { "defaultLayoutName": "no-such-layout" },
            }),
            400,
            "ValidationException",
            "No layout in this domain has the name 'no-such-layout'.".to_string(),
        ),
        (
            "an identifierType that is not an IdentifierType",
            "POST",
            format!("/domains/{domain_id}/templates/{template_id}?identifierType=Name"),
            json!({}),
            400,
            "ValidationException",
            // The boundary validator states this one, from the model's own enum
            // value set, before the handler's own re-check is reached.
            "1 validation error detected: Value 'Name' at 'identifierType' failed to satisfy \
             constraint: Member must satisfy enum value set: [ID, NAME]"
                .to_string(),
        ),
        (
            "a field identifier addressed by name where ids only are read",
            "PUT",
            format!("/domains/{domain_id}/case-event-configuration"),
            json!({
                "eventBridge": {
                    "enabled": true,
                    "includedData": { "caseData": { "fields": [{ "name": "field-Text" }] } },
                },
            }),
            400,
            "ValidationException",
            "eventBridge.includedData.caseData.fields addresses a field by name, which \
             PutCaseEventConfiguration does not support; address it by its id instead."
                .to_string(),
        ),
    ];

    for (case, method, path, body, status, code, message) in rows {
        let (reported_status, reported_code, reported_message) = emulator
            .failure_detail(case, method, &path, Some(body))
            .await;
        assert_eq!(
            (reported_status, reported_code.as_str()),
            (status, code),
            "case {case:?}: expected {status} {code}, got {reported_status} {reported_code}: \
             {reported_message}"
        );
        assert_eq!(
            reported_message, message,
            "case {case:?}: expected {message:?}, got {reported_message:?}"
        );
    }

    // A NAME that resolves to no resource of the addressed kind is the kind's
    // own not-found refusal, not a bad request: the request is well formed and
    // the resource is simply not there.
    let rows: Vec<(&str, String)> = vec![
        (
            "a template name the domain holds no template under",
            format!("/domains/{domain_id}/templates/no-such-template?identifierType=NAME"),
        ),
        (
            "a layout name the domain holds no layout under",
            format!("/domains/{domain_id}/layouts/no-such-layout?identifierType=NAME"),
        ),
        (
            "a reference id no case of the domain carries",
            format!("/domains/{domain_id}/cases/NO-SUCH-REF?identifierType=NAME"),
        ),
    ];
    for (case, path) in rows {
        let (status, code) = emulator
            .failure(case, "POST", &path, Some(json!({})))
            .await;
        assert_eq!(
            (status, code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {code}"
        );
    }
}
