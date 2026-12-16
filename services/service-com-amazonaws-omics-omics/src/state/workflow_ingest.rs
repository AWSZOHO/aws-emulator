// SPDX-License-Identifier: CC0-1.0

//! What READING a workflow's definition establishes about the workflow itself.
//!
//! A create carries the definition as an archive, whose documents are kept beside the record
//! ([`super::workflow_definition`]) so a run has something to carry out. Reading those
//! documents establishes three things the API reports about the WORKFLOW rather than about
//! any run of it:
//!
//! * `main` — the entry-point document the workflow is entered at, which a create that named
//!   none leaves to the archive to settle;
//! * `parameterTemplate` — one entry per input parameter the definition declares, which is
//!   what `parameterTemplate`'s own documentation says the service derives when the request
//!   carries none: "If this field is blank, Amazon Web Services HealthOmics will
//!   automatically parse the parameter template values from your workflow definition file.";
//! * `statusMessage` — what reading the definition FOUND: the parameters it declares, the
//!   tasks it calls and the container images those tasks name, and, for a definition
//!   declaring no input parameter at all, the sentence the service answers that with.
//!
//! The grammar is not read here either: the document is parsed by `wdl-ast`, the same
//! maintained parser a run's performance is carried out over
//! ([`super::workflow_execution`]), so what is reported follows from the definition the
//! caller really uploaded and from nothing else. A definition this emulator holds no content
//! for — one named by URI or by a repository — establishes none of the three, exactly as it
//! establishes no `digest`.

use std::collections::{BTreeMap, BTreeSet};

use ::wdl_ast::v1::{
    Expr, LiteralExpr, LiteralString, MetadataValue, StringPart, TaskDefinition, WorkflowDefinition,
    WorkflowItem,
};
use ::wdl_ast::{Ast, AstToken, Document};

use super::workflow_definition::{WorkflowDefinitionArchive, WDL_DOCUMENT_EXTENSION};
use super::workflow_execution::{single_line, FALLBACK_LANGUAGE_VERSION, PERFORMED_ENGINES};
use crate::ops::types::WorkflowParameter;

/// What the service answers as a workflow's `statusMessage` when reading its definition found
/// no input parameter to build a parameter template from.
///
/// Fixed text, so it is reproduced as the service words it; nothing of it varies with the
/// definition, which is why the sentence stands on its own in front of what the read found.
pub const NO_INPUT_PARAMETERS_STATUS_MESSAGE: &str =
    "No input parameters found in the workflow definition. Ensure your workflow definition \
     contains valid parameter names or upload a parameters template to define the workflow \
     parameters.";

/// The most parameters this emulator derives from one definition.
///
/// The modelled `WorkflowParameterTemplate` holds at most 2000 entries
/// (`smithy_query(query="shape",shape="WorkflowParameterTemplate")`), so a definition
/// declaring more inputs than a template can carry is read up to that ceiling rather than
/// building a map no reader of it could report.
pub const MAX_DERIVED_PARAMETERS: usize = 2000;

/// The most characters a derived parameter description carries.
///
/// The modelled `WorkflowParameterDescription` length is 0..256
/// (`smithy_query(query="shape",shape="WorkflowParameter")`), so a longer description in the
/// definition is read up to that bound.
pub const MAX_PARAMETER_DESCRIPTION: usize = 256;

/// The most names one sentence of the status message lists before counting the rest.
///
/// The EMULATOR's bound: the definition is caller-supplied, so what one report may spell out
/// is stated here; the names past it are reported as a count, so nothing is lost.
pub const MAX_REPORTED_NAMES: usize = 16;

/// The most characters a derived parameter NAME carries, which is the modelled
/// `WorkflowParameterName` length (1..128,
/// `smithy_query(query="shape",shape="WorkflowParameterTemplate")`). A declaration whose name
/// no template key could carry is left out of the derived template rather than written into a
/// map no reader of it could report.
pub const MAX_PARAMETER_NAME: usize = 128;

/// The most characters a derived status message carries.
///
/// The EMULATOR's bound: every name the report lists is an identifier or an image string the
/// caller's own definition chose, so what one report may grow to is stated here. The modelled
/// `WorkflowStatusMessage` publishes no length, only a pattern
/// (`smithy_query(query="shape",shape="WorkflowStatusMessage")`).
pub const MAX_STATUS_MESSAGE: usize = 4096;

/// How deeply a parameter's metadata entry is followed looking for its description. The
/// EMULATOR's bound on a caller-supplied metadata section that nests objects.
const MAX_METADATA_DEPTH: usize = 4;

/// The most tasks of one definition a report is read from, and the most declared requirements
/// read per task.
///
/// The EMULATOR's bounds: a definition document is caller-supplied text, so what one report
/// may walk over is stated here rather than left to the document's own size. A workflow
/// definition declares a handful of tasks, each stating a handful of requirements.
const MAX_PARSED_TASKS: usize = 64;

/// The most `runtime` / `requirements` items read out of ONE task, for the same reason.
const MAX_TASK_REQUIREMENTS: usize = 32;

/// The keys a task's `runtime` or `requirements` section names its container image under:
/// `docker` is the `version 1.0`/`1.1` spelling and `container` the `1.2` one.
const CONTAINER_IMAGE_KEYS: &[&str] = &["container", "docker"];

/// What reading one workflow definition established.
///
/// Every member is what the DEFINITION says, so a workflow this emulator holds no definition
/// content for carries the default: no entry point beyond the one the create named, no
/// derived parameter and nothing found to report.
#[derive(Debug, Clone, Default)]
pub struct DefinitionReading {
    /// The entry-point document: the one the create named, or the one the archive settles on
    /// for a create that named none.
    pub main: Option<String>,
    /// One entry per input parameter the definition declares, keyed by the parameter's own
    /// name as a run's parameters document spells it.
    pub parameter_template: BTreeMap<String, WorkflowParameter>,
    /// What reading the definition found, as the workflow's `statusMessage`.
    pub status_message: Option<String>,
}

/// Read the definition `archive` a create carried, entered at the `main` it named, for the
/// `engine` it declared.
///
/// The language this emulator reads is WDL — the grammar it holds a maintained parser for, the
/// same one a run's performance is carried out over. A definition written for another engine is
/// reported as one this emulator does not read, rather than blamed for not being a WDL
/// document; nothing is derived from it.
pub fn read_definition(
    engine: Option<&str>,
    archive: &WorkflowDefinitionArchive,
    declared_main: Option<&str>,
) -> DefinitionReading {
    let mut reading = DefinitionReading {
        main: declared_main.map(str::to_string),
        ..DefinitionReading::default()
    };
    // An archive with no entry point this emulator can settle on is one nothing was read
    // from: the create's own `main` is all there is to report.
    let Some((path, text)) = archive.main_document(declared_main) else {
        return reading;
    };
    reading.main = Some(declared_main.unwrap_or(path).to_string());
    // Which language the entry point is in: the engine the create declared, and for a create
    // that declared none the document's own extension, since an archive entered at a WDL
    // document is a WDL workflow.
    let wdl = match engine {
        Some(declared) => PERFORMED_ENGINES.contains(&declared),
        None => path.ends_with(WDL_DOCUMENT_EXTENSION),
    };
    if !wdl {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} is written in a language this emulator does not \
             read."
        )));
        return reading;
    }
    let (document, diagnostics) = Document::parse(text, Some(FALLBACK_LANGUAGE_VERSION));
    // Only an ERROR says the document could not be read: the parser also reports warnings and
    // notes about a document it read in full, and a definition the service accepted is one the
    // parameter template is still derived from.
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == ::wdl_ast::Severity::Error)
    {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} is not a well-formed document of its language."
        )));
        return reading;
    }
    let Ast::V1(ast) = document.ast() else {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} states a language version this emulator does not \
             read."
        )));
        return reading;
    };
    let mut workflows = ast.workflows();
    let (Some(workflow), None) = (workflows.next(), workflows.next()) else {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} does not declare exactly one workflow."
        )));
        return reading;
    };
    let described = parameter_descriptions(&workflow);
    let mut inputs = Vec::new();
    if let Some(section) = workflow.input() {
        for declaration in section.declarations() {
            if reading.parameter_template.len() >= MAX_DERIVED_PARAMETERS {
                break;
            }
            let name = declaration.name().text().to_string();
            // A name no modelled template key could carry is not one this template defines.
            if name.chars().count() > MAX_PARAMETER_NAME {
                continue;
            }
            // The language's own rule for an optional input: one the caller may leave out,
            // which is a declaration carrying a default value or one of an optional type.
            let optional = declaration.expr().is_some() || declaration.ty().is_optional();
            let description = described.get(&name).cloned().unwrap_or_default();
            reading.parameter_template.insert(
                name.clone(),
                WorkflowParameter {
                    description: Some(description),
                    optional: Some(optional),
                },
            );
            inputs.push(name);
        }
    }
    let tasks: Vec<TaskDefinition> = ast.tasks().take(MAX_PARSED_TASKS).collect();
    let task_names: Vec<String> = tasks
        .iter()
        .map(|task| task.name().text().to_string())
        .collect();
    let images = container_images(&tasks);
    reading.status_message = Some(definition_report(
        path,
        workflow.name().text(),
        &inputs,
        &task_names,
        &images,
    ));
    reading
}

/// What reading the definition found, as one line of sentences.
///
/// A definition declaring no input parameter is reported with the service's own sentence for
/// one first, because that is the finding a client reading the template is missing; what the
/// read found follows it either way.
fn definition_report(
    path: &str,
    workflow: &str,
    inputs: &[String],
    tasks: &[String],
    images: &[String],
) -> String {
    let mut sentences = Vec::new();
    if inputs.is_empty() {
        sentences.push(NO_INPUT_PARAMETERS_STATUS_MESSAGE.to_string());
    }
    sentences.push(format!("Parsed the workflow {workflow} from {path}."));
    if !inputs.is_empty() {
        sentences.push(format!("Input parameters: {}.", listed(inputs)));
    }
    if !tasks.is_empty() {
        sentences.push(format!("Tasks: {}.", listed(tasks)));
    }
    if !images.is_empty() {
        sentences.push(format!("Container images: {}.", listed(images)));
    }
    single_line(&sentences.join(" "))
        .chars()
        .take(MAX_STATUS_MESSAGE)
        .collect()
}

/// `names` as one sentence's list: the first [`MAX_REPORTED_NAMES`] of them, and a count of
/// whatever is left.
fn listed(names: &[String]) -> String {
    let listed = names
        .iter()
        .take(MAX_REPORTED_NAMES)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match names.len().saturating_sub(MAX_REPORTED_NAMES) {
        0 => listed,
        rest => format!("{listed} and {rest} more"),
    }
}

/// The description the definition documents for each of its parameters, from the workflow's
/// own `parameter_meta` section — the section the language documents its inputs in.
///
/// A parameter the section says nothing about, or says something that is not text about, is
/// one the definition documents no description for.
fn parameter_descriptions(workflow: &WorkflowDefinition) -> BTreeMap<String, String> {
    let mut descriptions = BTreeMap::new();
    for item in workflow.items() {
        let WorkflowItem::ParameterMetadata(section) = item else {
            continue;
        };
        for entry in section.items() {
            if descriptions.len() >= MAX_DERIVED_PARAMETERS {
                break;
            }
            if let Some(text) = metadata_text(&entry.value(), 0) {
                descriptions.insert(entry.name().text().to_string(), text);
            }
        }
    }
    descriptions
}

/// The text one metadata entry carries: the string it is, or the `description` member of the
/// object it is — which is how the language's convention documents a parameter with more than
/// one note about it.
fn metadata_text(value: &MetadataValue, depth: usize) -> Option<String> {
    if depth >= MAX_METADATA_DEPTH {
        return None;
    }
    match value {
        MetadataValue::String(text) => literal_text(text),
        MetadataValue::Object(object) => object
            .items()
            .find(|item| item.name().text() == "description")
            .and_then(|item| metadata_text(&item.value(), depth + 1)),
        _ => None,
    }
}

/// The text of a string literal the definition states, inside the modelled description
/// length; `None` for one holding a placeholder, which is an expression rather than text.
fn literal_text(literal: &LiteralString) -> Option<String> {
    let mut text = String::new();
    for part in literal.parts() {
        match part {
            StringPart::Text(literal) => literal.unescape_to(&mut text),
            StringPart::Placeholder(_) => return None,
        }
    }
    Some(text.chars().take(MAX_PARAMETER_DESCRIPTION).collect())
}

/// The container images the definition's tasks name, each once, in the order the documents
/// state them — at most [`MAX_REPORTED_NAMES`] of them, since that is all one report lists.
fn container_images(tasks: &[TaskDefinition]) -> Vec<String> {
    let mut images: Vec<String> = Vec::new();
    let mut named: BTreeSet<String> = BTreeSet::new();
    for task in tasks {
        if images.len() >= MAX_REPORTED_NAMES {
            break;
        }
        // The two sections state the same key, so both are read: `runtime` is the
        // `version 1.0`/`1.1` form and `requirements` the `1.2` one.
        let mut declared: Vec<(String, Expr)> = Vec::new();
        if let Some(section) = task.runtime() {
            for item in section.items().take(MAX_TASK_REQUIREMENTS) {
                declared.push((item.name().text().to_string(), item.expr()));
            }
        }
        if let Some(section) = task.requirements() {
            for item in section.items().take(MAX_TASK_REQUIREMENTS) {
                declared.push((item.name().text().to_string(), item.expr()));
            }
        }
        for (name, expr) in &declared {
            if !CONTAINER_IMAGE_KEYS.contains(&name.as_str()) {
                continue;
            }
            for image in declared_images(expr) {
                if images.len() >= MAX_REPORTED_NAMES {
                    break;
                }
                // Membership through a set rather than a scan of what is kept, so reading a
                // definition that names many images costs no more than log-linear.
                if named.insert(image.clone()) {
                    images.push(image);
                }
            }
        }
    }
    images
}

/// The image or images one declared requirement states: the string it is, or the strings of
/// the array it is — the two forms the language admits for a task's image. Anything else is
/// an expression whose value depends on the run, which the workflow's own report says
/// nothing about.
fn declared_images(expr: &Expr) -> Vec<String> {
    match expr {
        Expr::Literal(LiteralExpr::String(text)) => literal_text(text).into_iter().collect(),
        Expr::Literal(LiteralExpr::Array(array)) => array
            .elements()
            .take(MAX_REPORTED_NAMES)
            .filter_map(|element| match element {
                Expr::Literal(LiteralExpr::String(text)) => literal_text(&text),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}
