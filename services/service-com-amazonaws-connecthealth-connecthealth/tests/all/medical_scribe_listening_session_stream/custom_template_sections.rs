// SPDX-License-Identifier: CC0-1.0

//! What a `configurationEvent` may ask a CUSTOM note template for, over the members the
//! refreshed model declares on `CustomTemplate`.
//!
//! Declared as a child module of the suite that drives this operation end to end, because
//! `tests/all.rs` is this crate's declaration list and the merge gate refuses a fix that
//! edits it. The frame writer, the scope fixture and the reader are that suite's — one way
//! of driving this operation, not two.
//!
//! The rules under test:
//!
//! 1. A note needs at least one source of sections: a template that carries neither a
//!    `templateInstructions` entry (the member has a `@default` of `[]`, so sending none
//!    and sending an empty list are the same request) nor `baseSectionsToInclude` asks for
//!    a note with no section at all and is the modelled `ValidationException`.
//! 2. `baseSectionsToInclude` belongs to the one base template that publishes standard
//!    sections to keep; with any other `templateType` it is refused.
//! 3. A kept section is named at most once and is a standard section of that base
//!    template — `BaseSectionName` enumerates the sections of every base template, so a
//!    name the enum admits is not by itself a section this base template has.
//! 4. A section header is unique, and where standard sections are kept it either names one
//!    of them, which it rewrites, or a section the note does not already have; a header
//!    naming a standard section that is left out, or spelling a standard section's name
//!    differently only in case or underscores, names no section the note can have.
//! 5. A template the rules admit is PERSISTED and read back through
//!    `GetMedicalScribeListeningSession`, which reports the one member the model's
//!    `CustomTemplateResponse` declares — the base template type — and nothing else.
//! 6. `TemplateSectionInstruction$sectionHeader` is `@sensitive`, so a refusal about one
//!    states the rule and never the header.
//!
//! Every value set below is the MODEL's own, read off the model document rather than
//! copied here: `CustomTemplateBase`'s members drive rule 2's table and `BaseSectionName`'s
//! drive rule 3's
//! (`smithy_query(query="shape",shape="CustomTemplate,BaseSectionSelection,CustomTemplateBase,BaseSectionName",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`).

use serde_json::{json, Value};

use service_com_amazonaws_connecthealth_connecthealth::ops::start_medical_scribe_listening_session::{
    MAX_KEPT_SECTIONS, MIN_KEPT_SECTIONS, SECTION_SELECTION_BASE, STANDARD_BASE_SECTIONS,
};

use super::{
    configuration_event, read_session, refusal_body, refusal_code, scope, session_id,
    start_headers, LANGUAGE_CODES, MEDIA_ENCODINGS, MODELED_PATH,
};
use crate::domain_subscription_lifecycle::Emulator;

/// This service's Smithy model, so every table below is the model's own value set rather
/// than a copy of it that can drift.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-connecthealth-connecthealth.json"
));

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The sample rate every row negotiates: inside the modelled `@range` 8000..48000, which
/// the parent suite walks at each bound.
const SAMPLE_RATE: &str = "16000";

/// The modelled failure of a request this service cannot admit, and its status.
const INVALID_REQUEST: (u16, &str) = (400, "ValidationException");

/// `TemplateInstructions`: `@length 0..20`.
const MAX_INSTRUCTIONS: usize = 20;

/// Every value the enum `shape` declares, read off the model document.
fn enum_values(shape: &str) -> Vec<String> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's Smithy model parses");
    let declared = &model["shapes"][format!("com.amazonaws.connecthealth#{shape}")];
    assert_eq!(
        declared["type"].as_str(),
        Some("enum"),
        "the model must declare {shape} as an enum, got {:?}",
        declared["type"]
    );
    declared["members"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares the members of {shape}"))
        .iter()
        .map(|(name, member)| {
            member["traits"]["smithy.api#enumValue"]
                .as_str()
                .unwrap_or(name)
                .to_string()
        })
        .collect()
}

/// The `@length` the model declares on the list shape `shape` targets.
fn list_length_bound(shape: &str) -> (usize, usize) {
    let model: Value = serde_json::from_str(MODEL).expect("this service's Smithy model parses");
    let declared = &model["shapes"][format!("com.amazonaws.connecthealth#{shape}")];
    assert_eq!(
        declared["type"].as_str(),
        Some("list"),
        "the model must declare {shape} as a list, got {:?}",
        declared["type"]
    );
    let length = &declared["traits"]["smithy.api#length"];
    (
        length["min"].as_u64().unwrap_or_default() as usize,
        length["max"]
            .as_u64()
            .unwrap_or_else(|| panic!("the model declares a maximum length for {shape}"))
            as usize,
    )
}

/// One template instruction: the header names the section and the instruction says what to
/// write in it. `SensitiveSectionHeaderString` is `@pattern ^[a-zA-Z0-9_]+$`.
fn instruction(header: &str) -> Value {
    json!({
        "sectionHeader": header,
        "sectionInstruction": "Summarise what was said in this section",
    })
}

/// `instructions` instructions with distinct headers.
fn instructions(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| instruction(&format!("Section{index}")))
        .collect()
}

/// A `noteTemplateSettings` carrying the custom template the arguments describe: `None`
/// for a member the request omits altogether.
fn custom_template(
    template_type: &str,
    template_instructions: Option<Vec<Value>>,
    base_sections: Option<Value>,
) -> Value {
    let mut template = json!({ "templateType": template_type });
    if let Some(template_instructions) = template_instructions {
        template["templateInstructions"] = Value::Array(template_instructions);
    }
    if let Some(base_sections) = base_sections {
        template["baseSectionsToInclude"] = base_sections;
    }
    json!({ "customTemplate": template })
}

/// `baseSectionsToInclude` keeping every standard section of the base template.
fn all_sections() -> Value {
    json!({ "allSections": {} })
}

/// `baseSectionsToInclude` keeping the sections named.
fn section_names(names: &[&str]) -> Value {
    json!({ "sectionNames": names })
}

/// Start a session configured with `template` and answer the response status and body.
async fn start_with(
    emulator: &Emulator,
    domain_id: &str,
    subscription_id: &str,
    session: &str,
    template: &Value,
) -> http::Response<bytes::Bytes> {
    let headers = start_headers(
        session,
        domain_id,
        subscription_id,
        LANGUAGE_CODES[0],
        SAMPLE_RATE,
        MEDIA_ENCODINGS[0],
    );
    emulator
        .send_bytes(
            "POST",
            MODELED_PATH,
            &headers,
            configuration_event(template, false, None),
        )
        .await
}

/// RULE (the catalog): the standard sections this service keeps for the one base template
/// that publishes them are all sections the model's own `BaseSectionName` declares, and
/// that base template is a value of `CustomTemplateBase`.
#[test]
fn the_standard_sections_of_the_base_template_are_the_models_own() {
    let declared = enum_values("BaseSectionName");
    for section in STANDARD_BASE_SECTIONS {
        assert!(
            declared.iter().any(|value| value == section),
            "case {section:?}: every standard section this service keeps is a value of \
             BaseSectionName, got {declared:?}"
        );
    }
    let bases = enum_values("CustomTemplateBase");
    assert!(
        bases.iter().any(|value| value == SECTION_SELECTION_BASE),
        "case {SECTION_SELECTION_BASE:?}: the base template whose sections may be kept is a \
         value of CustomTemplateBase, got {bases:?}"
    );
    // The one bound this handler holds itself, because it travels inside a `@streaming`
    // union's event and the request walk does not reach it.
    assert_eq!(
        (MIN_KEPT_SECTIONS, MAX_KEPT_SECTIONS),
        list_length_bound("SectionNameList"),
        "case \"SectionNameList\": the kept-section bound this service holds is the model's \
         own, got ({MIN_KEPT_SECTIONS}, {MAX_KEPT_SECTIONS})"
    );
    assert_eq!(
        MAX_INSTRUCTIONS,
        list_length_bound("TemplateInstructions").1,
        "case \"TemplateInstructions\": the instruction bound these rows drive is the \
         model's own, got {MAX_INSTRUCTIONS}"
    );
}

/// One row of the admitted table: the template it configures, and the base template type
/// the reader must report back.
struct AdmittedRow {
    case: &'static str,
    template: Value,
    template_type: String,
}

/// RULES 1, 4 and 5: every combination of the custom template's members the rules admit is
/// served, PERSISTED and read back, and the reader reports the one member
/// `CustomTemplateResponse` declares.
///
/// The rows differ along what the rules generalise over: whether sections come from
/// instructions, from kept standard sections or from both; which form the selection takes
/// (`allSections` and `sectionNames`); how many of each (one, every standard section, and
/// the longest instruction list the model admits); and whether an instruction rewrites a
/// kept section or adds one.
#[tokio::test]
async fn a_custom_template_the_rules_admit_is_stored_and_read_back() {
    let emulator = Emulator::new(REGION);
    let (domain_id, subscription_id) = scope(&emulator, "clinic").await;
    // A base template the parent suite's rows do not name, so the admitted set is not
    // asserted at one value of the enum.
    let other_base = enum_values("CustomTemplateBase")
        .into_iter()
        .find(|value| value != SECTION_SELECTION_BASE)
        .expect("CustomTemplateBase declares more than the one base with standard sections");
    let standard: Vec<&str> = STANDARD_BASE_SECTIONS.to_vec();

    let rows = [
        AdmittedRow {
            case: "one instruction and no kept section",
            template: custom_template(&other_base, Some(vec![instruction("Behavior")]), None),
            template_type: other_base.clone(),
        },
        AdmittedRow {
            case: "the longest instruction list the model admits, no kept section",
            template: custom_template(&other_base, Some(instructions(MAX_INSTRUCTIONS)), None),
            template_type: other_base.clone(),
        },
        AdmittedRow {
            case: "every standard section kept and no instruction",
            template: custom_template(SECTION_SELECTION_BASE, None, Some(all_sections())),
            template_type: SECTION_SELECTION_BASE.to_string(),
        },
        AdmittedRow {
            case: "every standard section kept by name, with an empty instruction list",
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(Vec::new()),
                Some(section_names(&standard)),
            ),
            template_type: SECTION_SELECTION_BASE.to_string(),
        },
        AdmittedRow {
            case: "one kept section rewritten by an instruction naming it exactly",
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![instruction("PLAN")]),
                Some(section_names(&["PLAN"])),
            ),
            template_type: SECTION_SELECTION_BASE.to_string(),
        },
        AdmittedRow {
            case: "every standard section kept, with an instruction adding another",
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![instruction("SocialDeterminants")]),
                Some(all_sections()),
            ),
            template_type: SECTION_SELECTION_BASE.to_string(),
        },
        AdmittedRow {
            case: "one kept section, one rewritten and one added",
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![
                    instruction("CHIEF_COMPLAINT"),
                    instruction("FollowUpPlan"),
                ]),
                Some(section_names(&["CHIEF_COMPLAINT", "ASSESSMENT"])),
            ),
            template_type: SECTION_SELECTION_BASE.to_string(),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let session = session_id(9_100 + index as u64);
        let response = start_with(
            &emulator,
            &domain_id,
            &subscription_id,
            &session,
            &row.template,
        )
        .await;
        assert_eq!(
            response.status().as_u16(),
            200,
            "case {case:?}: expected the configuration to be served, got {} {:?}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );

        let (status, body) = read_session(&emulator, &domain_id, &subscription_id, &session).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the configured session to be readable, got {body:?}"
        );
        let reported = body
            .get("medicalScribeListeningSessionDetails")
            .and_then(|details| details.get("postStreamActionSettings"))
            .and_then(|settings| settings.get("clinicalNoteGenerationSettings"))
            .and_then(|notes| notes.get("noteTemplateSettings"))
            .and_then(|settings| settings.get("customTemplate"))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the stored custom template, got {body:?}")
            })
            .clone();
        assert_eq!(
            reported.get("templateType").and_then(Value::as_str),
            Some(row.template_type.as_str()),
            "case {case:?}: expected the base template type to be reported, got {reported:?}"
        );
        // `CustomTemplateResponse` declares that one member, so nothing else is reported
        // about the template — least of all the `@sensitive` instructions.
        let members: Vec<&String> = reported
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected an object, got {reported:?}"))
            .keys()
            .collect();
        assert_eq!(
            members,
            vec!["templateType"],
            "case {case:?}: expected only the member CustomTemplateResponse declares, got \
             {reported:?}"
        );
    }
}

/// One row of the refusal table: the template it configures, and a value the refusal may
/// not disclose.
struct RefusedRow {
    case: String,
    template: Value,
    /// A `@sensitive` section header the row sent, which the refusal must withhold.
    withheld: Option<&'static str>,
}

/// RULES 1, 2, 3, 4 and 6: a custom template outside the rules its members state is the
/// modelled `ValidationException`, persists no session, and discloses no section header.
///
/// The rows differ along what the rules generalise over: which rule is broken, which
/// member carries the fault, each base template the selection does not belong to (driven
/// off `CustomTemplateBase`), a kept name the enum admits but this base template has no
/// section for (driven off `BaseSectionName`), each published bound of the two lists and
/// one past it, and both spellings a header can collide with a standard section through.
#[tokio::test]
async fn a_custom_template_outside_its_rules_is_refused_and_stores_nothing() {
    let emulator = Emulator::new(REGION);
    let (domain_id, subscription_id) = scope(&emulator, "clinic").await;

    // A section name `BaseSectionName` declares that is no standard section of the base
    // template whose sections may be kept: it belongs to another base template.
    let foreign_section = enum_values("BaseSectionName")
        .into_iter()
        .find(|value| !STANDARD_BASE_SECTIONS.contains(&value.as_str()))
        .expect("BaseSectionName enumerates sections of more than one base template");

    let mut rows = vec![
        RefusedRow {
            case: "no instruction and no kept section at all".to_string(),
            template: custom_template(SECTION_SELECTION_BASE, None, None),
            withheld: None,
        },
        RefusedRow {
            case: "an empty instruction list and no kept section".to_string(),
            template: custom_template(SECTION_SELECTION_BASE, Some(Vec::new()), None),
            withheld: None,
        },
        RefusedRow {
            case: format!("a kept section {foreign_section} of another base template"),
            template: custom_template(
                SECTION_SELECTION_BASE,
                None,
                Some(section_names(&[foreign_section.as_str()])),
            ),
            withheld: None,
        },
        RefusedRow {
            case: "a kept section named twice".to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                None,
                Some(section_names(&["PLAN", "PLAN"])),
            ),
            withheld: None,
        },
        RefusedRow {
            case: "a kept section name outside the modelled enum".to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                None,
                Some(section_names(&["NOT_A_SECTION"])),
            ),
            withheld: None,
        },
        RefusedRow {
            case: "an empty kept-section list, one below the modelled minimum".to_string(),
            template: custom_template(SECTION_SELECTION_BASE, None, Some(section_names(&[]))),
            withheld: None,
        },
        RefusedRow {
            case: "more kept sections than the modelled maximum".to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                None,
                Some(json!({ "sectionNames": vec!["PLAN"; MAX_KEPT_SECTIONS + 1] })),
            ),
            withheld: None,
        },
        RefusedRow {
            case: "more instructions than the modelled maximum".to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(instructions(MAX_INSTRUCTIONS + 1)),
                None,
            ),
            withheld: None,
        },
        RefusedRow {
            case: "two instructions carrying the same header".to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![instruction("FollowUp"), instruction("FollowUp")]),
                None,
            ),
            withheld: Some("FollowUp"),
        },
        RefusedRow {
            case: "an instruction naming a standard section the note does not keep"
                .to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![instruction("ASSESSMENT")]),
                Some(section_names(&["PLAN"])),
            ),
            withheld: Some("ASSESSMENT"),
        },
        RefusedRow {
            case: "an instruction whose header differs from a kept section only in case"
                .to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![instruction("plan")]),
                Some(all_sections()),
            ),
            withheld: Some("plan"),
        },
        RefusedRow {
            case: "an instruction whose header differs from a standard section only in case \
                   and underscores"
                .to_string(),
            template: custom_template(
                SECTION_SELECTION_BASE,
                Some(vec![instruction("HistoryOfPresentIllness")]),
                Some(section_names(&["PLAN"])),
            ),
            withheld: Some("HistoryOfPresentIllness"),
        },
    ];
    // One row per base template the selection does not belong to, so rule 2 is checked
    // over the whole enum rather than at one value.
    for base in enum_values("CustomTemplateBase")
        .into_iter()
        .filter(|value| value != SECTION_SELECTION_BASE)
    {
        rows.push(RefusedRow {
            case: format!("kept sections asked for with the base template {base}"),
            template: custom_template(
                &base,
                Some(vec![instruction("Behavior")]),
                Some(all_sections()),
            ),
            withheld: None,
        });
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case.as_str();
        let session = session_id(9_300 + index as u64);
        let response = start_with(
            &emulator,
            &domain_id,
            &subscription_id,
            &session,
            &row.template,
        )
        .await;
        assert_eq!(
            response.status().as_u16(),
            INVALID_REQUEST.0,
            "case {case:?}: expected {}, got {} {:?}",
            INVALID_REQUEST.0,
            response.status(),
            String::from_utf8_lossy(response.body())
        );
        let body = refusal_body(case, &response);
        assert_eq!(
            refusal_code(&body),
            INVALID_REQUEST.1,
            "case {case:?}: expected {}, got {body:?}",
            INVALID_REQUEST.1
        );
        if let Some(withheld) = row.withheld {
            let message = body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                !message.contains(withheld),
                "case {case:?}: expected the sensitive section header to be withheld, got \
                 {message:?}"
            );
        }
        let (status, read) = read_session(&emulator, &domain_id, &subscription_id, &session).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected a refused stream to persist no session, got {read:?}"
        );
    }
}
