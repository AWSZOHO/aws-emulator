// SPDX-License-Identifier: CC0-1.0

//! The Amplify UI code generator this emulator runs: the React project sources a codegen
//! job renders out of the app environment it addresses.
//!
//! `StartCodegenJob` starts a RUN of the code generator over one app environment, and what
//! that run produces is project code. Everything rendered here is read off the records
//! this store already holds — a module's name, a component's element tree and the
//! properties of each element, a form's fields, a theme's design tokens — so the artifact
//! a job publishes is the app environment as it stood when the clock made the job's
//! transition due, and no part of it is synthesised from the request that started the job.
//!
//! What the job's render configuration decides is the FORM the project takes:
//! `ReactStartCodegenJobData$script` is the extension every module is written at, and
//! `$renderTypeDeclarations` whether a type declaration is rendered beside each module
//! (`smithy_query(query="shape", shape="ReactStartCodegenJobData")`).
//!
//! The generator REPORTS what it could not render rather than dropping it: a record with
//! no name has no module to be written to, and two records that render to one module name
//! cannot both be written. Those are the `codegenErrors` of the job's status message, and
//! a run that produces any of them generated no project — see
//! [`super::codegen_artifact`], which is what turns this product into the job's published
//! outcome.
//!
//! Two runs over an unchanged app environment render the same bytes: every map is walked in
//! key order and every record list in the store's own creation order, so an artifact is a
//! function of the state and the configuration alone.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::*;
use crate::ops::types::{ComponentConditionProperty, ComponentPropertyBindingProperties, FormButton};

/// The directory inside the project every rendered module is written under — the
/// directory an Amplify React app keeps its generated UI components in.
const PROJECT_DIRECTORY: &str = "src/ui-components";

/// The module the environment's themes are rendered into.
const THEME_MODULE: &str = "studioTheme";

/// The module that re-exports every other module of the project.
const INDEX_MODULE: &str = "index";

/// The package the rendered modules import the UI primitives from.
const UI_PACKAGE: &str = "@aws-amplify/ui-react";

/// The entry point the rendered modules import the override helper from.
const UI_INTERNAL_PACKAGE: &str = "@aws-amplify/ui-react/internal";

/// The element a form is rendered as, and the primitive every rendered field is written
/// with: both are primitives of [`UI_PACKAGE`].
const FORM_ELEMENT: &str = "Flex";
const FORM_FIELD_ELEMENT: &str = "TextField";
const FORM_BUTTON_ELEMENT: &str = "Button";

/// What the job's render configuration asks the generator for.
#[derive(Debug, Clone)]
pub(super) struct ReactProject {
    /// The extension every rendered module is written at.
    pub extension: &'static str,
    /// Whether a type declaration is rendered beside each module.
    pub type_declarations: bool,
    /// Whether the modules themselves are rendered as TypeScript, which is what
    /// `ReactStartCodegenJobData$script` naming the TypeScript script means.
    pub typed: bool,
}

/// The project form one job's render configuration names.
///
/// `CodegenJobRenderConfig` is a union with the single `react` variant, so every job of
/// this service renders a React project (`smithy_query(query="shape",
/// shape="CodegenJobRenderConfig")`).
pub(super) fn react_project(config: &CodegenJobRenderConfig) -> ReactProject {
    let CodegenJobRenderConfig::React(react) = config;
    let extension = script_extension(react.script.as_deref());
    ReactProject {
        extension,
        type_declarations: react.render_type_declarations,
        typed: extension == TYPESCRIPT_SCRIPT,
    }
}

/// The `JSScript` value whose modules are TypeScript, out of the three the model declares
/// (`smithy_query(query="shape", shape="JSScript")` — `["jsx", "tsx", "js"]`).
const TYPESCRIPT_SCRIPT: &str = "tsx";

/// The extension a module is written at for the script the job names.
///
/// The three values are `JSScript`'s declared ones, and each is already the extension a
/// React project writes that script at. A job naming none is rendered at `jsx`, the
/// extension a React project without TypeScript uses: the model declares no default for
/// the member, so this is the generator's own choice rather than a modelled one.
fn script_extension(script: Option<&str>) -> &'static str {
    match script {
        Some("tsx") => "tsx",
        Some("js") => "js",
        _ => "jsx",
    }
}

/// One file the generator rendered: where it sits in the project, and its source.
#[derive(Debug, Clone)]
pub(super) struct GeneratedFile {
    pub path: String,
    pub source: String,
}

/// What one run of the generator produced over one app environment.
#[derive(Debug, Default)]
pub(super) struct RenderedProject {
    /// The project's files, in the order the generator wrote them.
    pub files: Vec<GeneratedFile>,
    /// What it could not render, one entry per record it had to leave out.
    pub errors: Vec<String>,
}

/// Which record a planned module is rendered from.
enum Subject<'a> {
    Component(&'a StoredComponent),
    Form(&'a StoredForm),
}

/// Render one app environment into the project a codegen job publishes.
///
/// Every component and every named form becomes one module, the environment's themes
/// become the design-token module, and the index re-exports all of them — the layout an
/// Amplify React app consumes. A record the generator cannot write a module for is
/// reported in [`RenderedProject::errors`] instead.
///
/// The render is BOUNDED as it goes: the generator stops as soon as the project it has
/// written passes [`MAX_CODEGEN_ARTIFACT_SOURCE_BYTES`] and reports that instead, so an
/// over-size project is never materialised in full — the only module it may pass that bound
/// by is the one it was writing, which is rendered from one stored record.
pub(super) fn render_project(
    components: &[StoredComponent],
    forms: &[StoredForm],
    themes: &[StoredTheme],
    project: &ReactProject,
) -> RenderedProject {
    let mut errors: Vec<String> = Vec::new();
    let mut planned: Vec<(String, Subject<'_>)> = Vec::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();

    // Which modules the project holds is settled BEFORE anything is rendered: a module
    // that references another component of the same environment imports it from that
    // module, so the generator has to know the whole set first.
    for component in components {
        let module = identifier(&component.name);
        if taken.insert(module.clone()) {
            planned.push((module, Subject::Component(component)));
        } else {
            errors.push(duplicate_module(&module));
        }
    }
    for form in forms {
        let Some(name) = form.name.as_deref().filter(|name| !name.is_empty()) else {
            // A module is addressed by its name, and a form a write left without one has
            // none to be addressed by, so there is nothing to write the form to.
            errors.push(format!(
                "the form {} carries no name, so no component module could be rendered \
                 for it",
                form.id
            ));
            continue;
        };
        let module = identifier(name);
        if taken.insert(module.clone()) {
            planned.push((module, Subject::Form(form)));
        } else {
            errors.push(duplicate_module(&module));
        }
    }

    let local: BTreeSet<String> = planned.iter().map(|(module, _)| module.clone()).collect();
    let mut written = Written::default();
    for (module, subject) in &planned {
        let (body, used) = match subject {
            Subject::Component(component) => component_body(component),
            Subject::Form(form) => form_body(form),
        };
        written.write(
            module_path(module, project.extension),
            module_source(module, &body, &used, &local, project),
        );
        if project.type_declarations {
            written.write(
                module_path(module, DECLARATION_EXTENSION),
                declaration_source(module),
            );
        }
        if written.is_over_the_bound() {
            // The project has outgrown what this emulator publishes an artifact of, so the
            // rest of it is not rendered at all.
            errors.push(over_the_source_bound());
            return RenderedProject {
                files: written.files,
                errors,
            };
        }
    }
    if !themes.is_empty() {
        written.write(
            module_path(THEME_MODULE, project.extension),
            theme_source(themes),
        );
    }
    written.write(
        module_path(INDEX_MODULE, project.extension),
        index_source(&planned, !themes.is_empty()),
    );
    if written.is_over_the_bound() {
        errors.push(over_the_source_bound());
    }

    RenderedProject {
        files: written.files,
        errors,
    }
}

/// The project as it is written, with the bytes it holds so far.
///
/// It is what makes [`MAX_CODEGEN_ARTIFACT_SOURCE_BYTES`] bound the WORK of a run rather
/// than only what the run retains: the generator asks after every file it writes whether
/// the project has passed that bound, and stops there.
#[derive(Debug, Default)]
struct Written {
    files: Vec<GeneratedFile>,
    bytes: usize,
}

impl Written {
    /// Write one file, counting what the project now holds.
    fn write(&mut self, path: String, source: String) {
        self.bytes = self
            .bytes
            .saturating_add(path.len())
            .saturating_add(source.len());
        self.files.push(GeneratedFile { path, source });
    }

    /// Whether the project has passed what this emulator publishes an artifact of.
    fn is_over_the_bound(&self) -> bool {
        self.bytes > MAX_CODEGEN_ARTIFACT_SOURCE_BYTES
    }
}

/// Why a project this emulator will not publish an artifact of was not generated.
fn over_the_source_bound() -> String {
    format!(
        "the generated project is over the {MAX_CODEGEN_ARTIFACT_SOURCE_BYTES} bytes of \
         source this emulator publishes an artifact of"
    )
}

/// The extension a type declaration is written at.
const DECLARATION_EXTENSION: &str = "d.ts";

/// Why two records cannot both be rendered.
fn duplicate_module(module: &str) -> String {
    format!("more than one entity renders to the module {module}, so only one of them could be generated")
}

/// Where one module sits in the project.
fn module_path(module: &str, extension: &str) -> String {
    format!("{PROJECT_DIRECTORY}/{module}.{extension}")
}

/// The banner every rendered file opens with, which is what tells a reader of the project
/// that the file is generated and will be rewritten by the next job.
const GENERATED_BANNER: &str = "/*\n * Generated by the Amplify UI code generator. Do not \
                                edit this file: the next code\n * generation job rewrites \
                                it.\n */\n/* eslint-disable */\n";

/// One module: its imports, its props type where the project is typed, and the element
/// tree its component returns.
fn module_source(
    module: &str,
    body: &str,
    used: &BTreeSet<String>,
    local: &BTreeSet<String>,
    project: &ReactProject,
) -> String {
    let mut source = String::from(GENERATED_BANNER);
    source.push_str("import * as React from \"react\";\n");
    let _ = writeln!(
        source,
        "import {{ getOverrideProps }} from \"{UI_INTERNAL_PACKAGE}\";"
    );
    let primitives: Vec<&str> = used
        .iter()
        .filter(|tag| !local.contains(*tag))
        .map(String::as_str)
        .collect();
    if !primitives.is_empty() {
        let _ = writeln!(
            source,
            "import {{ {} }} from \"{UI_PACKAGE}\";",
            primitives.join(", ")
        );
    }
    // An element whose type names another component of the same app environment is that
    // component, so the module it was rendered into is what the reference imports.
    for tag in used
        .iter()
        .filter(|tag| local.contains(*tag) && tag.as_str() != module)
    {
        let _ = writeln!(source, "import {tag} from \"./{tag}\";");
    }
    source.push('\n');
    if project.typed {
        let _ = writeln!(source, "export type {module}Props = {PROPS_TYPE};");
        let _ = writeln!(
            source,
            "\nexport default function {module}(props: {module}Props) {{"
        );
    } else {
        let _ = writeln!(source, "export default function {module}(props) {{");
    }
    source.push_str("  const { overrides } = props;\n  return (\n");
    source.push_str(body);
    source.push_str("  );\n}\n");
    source
}

/// The props every rendered component takes: the overrides a caller applies to the
/// elements of its tree, keyed by each element's own name.
const PROPS_TYPE: &str = "{ overrides?: Record<string, Record<string, unknown>> }";

/// The type declaration rendered beside a module when the job asks for one.
fn declaration_source(module: &str) -> String {
    let mut source = String::from(GENERATED_BANNER);
    source.push_str("import * as React from \"react\";\n\n");
    let _ = writeln!(source, "export declare type {module}Props = {PROPS_TYPE};");
    let _ = writeln!(
        source,
        "export default function {module}(props: {module}Props): React.ReactElement;"
    );
    source
}

/// The index module: one re-export per module the project holds.
fn index_source(planned: &[(String, Subject<'_>)], themed: bool) -> String {
    let mut source = String::from(GENERATED_BANNER);
    for (module, _) in planned {
        let _ = writeln!(source, "export {{ default as {module} }} from \"./{module}\";");
    }
    if themed {
        let _ = writeln!(source, "export * from \"./{THEME_MODULE}\";");
    }
    source
}

/// The element tree of one component, and the element types it uses.
fn component_body(component: &StoredComponent) -> (String, BTreeSet<String>) {
    let mut body = String::new();
    let mut used = BTreeSet::new();
    let root = Element {
        component_type: &component.component_type,
        name: &component.name,
        properties: &component.properties,
        children: component.children.as_deref().unwrap_or_default(),
    };
    render_element(&mut body, ELEMENT_DEPTH, &root, &mut used);
    (body, used)
}

/// How deep the returned element tree is indented inside the module.
const ELEMENT_DEPTH: usize = 2;

/// One element of a component's tree: the type it renders as, the name its overrides are
/// keyed by, its properties and whatever it nests.
struct Element<'a> {
    component_type: &'a str,
    name: &'a str,
    properties: &'a HashMap<String, ComponentProperty>,
    children: &'a [ComponentChild],
}

/// Write one element, and every element it nests, as JSX.
///
/// It descends the stored `children` tree, whose DEPTH is whatever the request that stored
/// it carried — bounded where every self-nesting shape of this service is bounded, by the
/// depth guard the vendored JSON deserializer applies at the entry of each recursive
/// reader (see the note on `read_member!` in `crate::ops::types`), which refuses a body
/// nested past its own limit. So no stored tree can drive this descent deeper than that.
fn render_element(
    out: &mut String,
    depth: usize,
    element: &Element<'_>,
    used: &mut BTreeSet<String>,
) {
    let tag = identifier(element.component_type);
    used.insert(tag.clone());
    let indent = "  ".repeat(depth);
    let mut attributes = String::new();
    for (name, property) in in_key_order(element.properties) {
        if let Some(attribute) = jsx_attribute(name, property) {
            attributes.push(' ');
            attributes.push_str(&attribute);
        }
    }
    // Every element carries the overrides keyed by its own name, which is how a caller of
    // the generated component overrides one element of its tree.
    let _ = write!(
        attributes,
        " {{...getOverrideProps(overrides, {})}}",
        js_string(element.name)
    );
    if element.children.is_empty() {
        let _ = writeln!(out, "{indent}<{tag}{attributes} />");
        return;
    }
    let _ = writeln!(out, "{indent}<{tag}{attributes}>");
    for child in element.children {
        let nested = Element {
            component_type: &child.component_type,
            name: &child.name,
            properties: &child.properties,
            children: child.children.as_deref().unwrap_or_default(),
        };
        render_element(out, depth + 1, &nested, used);
    }
    let _ = writeln!(out, "{indent}</{tag}>");
}

/// One element's form: the element a form is rendered as, carrying one field per field the
/// form holds and one button per call to action it declares.
fn form_body(form: &StoredForm) -> (String, BTreeSet<String>) {
    let mut body = String::new();
    let mut used = BTreeSet::new();
    used.insert(FORM_ELEMENT.to_string());
    let indent = "  ".repeat(ELEMENT_DEPTH);
    let inner = "  ".repeat(ELEMENT_DEPTH + 1);
    let name = form.name.as_deref().unwrap_or_default();
    let _ = writeln!(
        body,
        "{indent}<{FORM_ELEMENT} as=\"form\" direction=\"column\" \
         {{...getOverrideProps(overrides, {})}}>",
        js_string(name)
    );
    if let Some(fields) = &form.fields {
        for (field, config) in in_key_order(fields) {
            if config.excluded == Some(true) {
                // A field the form excludes is not part of it, so no input is rendered
                // for it.
                continue;
            }
            used.insert(FORM_FIELD_ELEMENT.to_string());
            let _ = writeln!(body, "{inner}{}", form_field(field, config));
        }
    }
    for (role, button) in form_buttons(form) {
        if button.excluded == Some(true) {
            continue;
        }
        used.insert(FORM_BUTTON_ELEMENT.to_string());
        let label = button.children.clone().unwrap_or_else(|| role.to_string());
        let _ = writeln!(
            body,
            "{inner}<{FORM_BUTTON_ELEMENT} type={} children={} \
             {{...getOverrideProps(overrides, {})}} />",
            js_string(role),
            js_string(&label),
            js_string(role)
        );
    }
    let _ = writeln!(body, "{indent}</{FORM_ELEMENT}>");
    (body, used)
}

/// The buttons one form declares, each under the role `FormCTA` holds it at
/// (`smithy_query(query="shape", shape="FormCTA")` — `clear`, `cancel` and `submit`).
fn form_buttons(form: &StoredForm) -> Vec<(&'static str, &FormButton)> {
    let Some(cta) = &form.cta else {
        return Vec::new();
    };
    [
        ("submit", cta.submit.as_ref()),
        ("clear", cta.clear.as_ref()),
        ("cancel", cta.cancel.as_ref()),
    ]
    .into_iter()
    .filter_map(|(role, button)| button.map(|button| (role, button)))
    .collect()
}

/// One field of a form, as the UI library's text field carrying what the field's
/// configuration holds.
///
/// Every attribute written here is a property of that primitive, filled from the member of
/// `FieldConfig` / `FieldInputConfig` that decides it
/// (`smithy_query(query="shape", shape="FieldConfig,FieldInputConfig")`): the label, the
/// input's own name, the type of input it takes, its placeholder, its descriptive text,
/// its initial value and whether it is required or read-only.
fn form_field(field: &str, config: &FieldConfig) -> String {
    let mut attributes = String::new();
    let label = config.label.clone().unwrap_or_else(|| field.to_string());
    let _ = write!(attributes, " label={}", js_string(&label));
    let input_name = config
        .input_type
        .as_ref()
        .and_then(|input| input.name.clone())
        .unwrap_or_else(|| field.to_string());
    let _ = write!(attributes, " name={}", js_string(&input_name));
    if let Some(input) = &config.input_type {
        if !input.r#type.is_empty() {
            let _ = write!(attributes, " type={}", js_string(&input.r#type));
        }
        if let Some(placeholder) = &input.placeholder {
            let _ = write!(attributes, " placeholder={}", js_string(placeholder));
        }
        if let Some(text) = &input.descriptive_text {
            let _ = write!(attributes, " descriptiveText={}", js_string(text));
        }
        if let Some(value) = input.default_value.as_ref().or(input.value.as_ref()) {
            let _ = write!(attributes, " defaultValue={}", js_string(value));
        }
        if input.required == Some(true) {
            attributes.push_str(" isRequired={true}");
        }
        if input.read_only == Some(true) {
            attributes.push_str(" isReadOnly={true}");
        }
    }
    format!(
        "<{FORM_FIELD_ELEMENT}{attributes} {{...getOverrideProps(overrides, {})}} />",
        js_string(field)
    )
}

/// The design tokens of one app environment: one exported constant per theme, in the
/// store's creation order, and the theme a generated app uses by default.
fn theme_source(themes: &[StoredTheme]) -> String {
    let mut source = String::from(GENERATED_BANNER);
    let mut exported: Vec<String> = Vec::new();
    for theme in themes {
        let constant = identifier(&theme.name);
        if exported.contains(&constant) {
            // Two themes of one environment cannot share a name, so this is unreachable;
            // the second would silently replace the first if it were.
            continue;
        }
        let _ = writeln!(
            source,
            "export const {constant} = {{\n  name: {},\n  tokens: {},\n  overrides: {},\n}};",
            js_string(&theme.name),
            theme_tokens(&theme.values, 1),
            theme_tokens(theme.overrides.as_deref().unwrap_or_default(), 1)
        );
        exported.push(constant);
    }
    if let Some(first) = exported.first() {
        let _ = writeln!(source, "\nexport const {THEME_MODULE} = {first};");
    }
    source
}

/// One level of a theme's values as a JavaScript object literal: the key each value is
/// held at, carrying either its value or the children it nests.
///
/// Bounded by the same depth guard [`render_element`] descends under: `ThemeValue$children`
/// is a self-nesting shape of a request body, so the codec that read it refused anything
/// nested past its own limit.
fn theme_tokens(values: &[ThemeValues], depth: usize) -> String {
    if values.is_empty() {
        return "{}".to_string();
    }
    let indent = "  ".repeat(depth + 1);
    let closing = "  ".repeat(depth);
    let mut rendered = String::from("{\n");
    for entry in values {
        let key = entry.key.as_deref().unwrap_or_default();
        let Some(value) = &entry.value else {
            continue;
        };
        if let Some(children) = value.children.as_deref().filter(|kids| !kids.is_empty()) {
            let _ = writeln!(
                rendered,
                "{indent}{}: {},",
                js_string(key),
                theme_tokens(children, depth + 1)
            );
            continue;
        }
        let _ = writeln!(
            rendered,
            "{indent}{}: {{ value: {} }},",
            js_string(key),
            js_string(value.value.as_deref().unwrap_or_default())
        );
    }
    let _ = write!(rendered, "{closing}}}");
    rendered
}

/// One property of an element as a JSX attribute, or nothing where the property names no
/// attribute a React element takes or carries no value to write.
fn jsx_attribute(name: &str, property: &ComponentProperty) -> Option<String> {
    let attribute = attribute_name(name)?;
    Some(match property_expression(property)? {
        Expression::Text(text) => format!("{attribute}={}", js_string(&text)),
        Expression::Code(code) => format!("{attribute}={{{code}}}"),
    })
}

/// What one property is written as: a string literal, or a JavaScript expression.
enum Expression {
    Text(String),
    Code(String),
}

impl Expression {
    /// The expression as it is written inside a JavaScript expression position.
    fn code(&self) -> String {
        match self {
            Expression::Text(text) => js_string(text),
            Expression::Code(code) => code.clone(),
        }
    }
}

/// What one `ComponentProperty` is written as.
///
/// The member that carries the value decides it, in the order the shape declares them
/// (`smithy_query(query="shape", shape="ComponentProperty")`): a fixed value, a value
/// bound to a binding property or to a collection item, the concatenation of other
/// properties, a signed-in user's attribute, the property of another component, a
/// conditional, or the default the property falls back to. A property that carries none of
/// those writes no attribute at all.
///
/// `concat` and `condition` nest properties, so this walks them under the same bound
/// [`render_element`] descends under: both are self-nesting shapes of a request body, which
/// the codec that read it refused nested past its own limit.
fn property_expression(property: &ComponentProperty) -> Option<Expression> {
    if let Some(value) = &property.value {
        // `ComponentProperty$type` names the type of the value the property carries, so a
        // value the request typed as a boolean or a number is written as that literal
        // rather than as a string — and only when the value really is one.
        return Some(match property.r#type.as_deref() {
            Some("Boolean") if value == "true" || value == "false" => {
                Expression::Code(value.clone())
            }
            Some("Number") if value.parse::<f64>().is_ok() => Expression::Code(value.clone()),
            _ => Expression::Text(value.clone()),
        });
    }
    if let Some(binding) = property
        .binding_properties
        .as_ref()
        .or(property.collection_binding_properties.as_ref())
    {
        return Some(Expression::Code(binding_expression(binding)));
    }
    if let Some(parts) = &property.concat {
        let parts: Vec<String> = parts
            .iter()
            .filter_map(|part| property_expression(part).map(|part| part.code()))
            .collect();
        if parts.is_empty() {
            return None;
        }
        return Some(Expression::Code(format!(
            "[{}].join(\"\")",
            parts.join(", ")
        )));
    }
    if let Some(attribute) = &property.user_attribute {
        return Some(Expression::Code(format!(
            "userAttributes[{}]",
            js_string(attribute)
        )));
    }
    if let (Some(component), Some(member)) = (&property.component_name, &property.property) {
        return Some(Expression::Code(format!(
            "{}.{}",
            identifier(component),
            identifier(member)
        )));
    }
    if let Some(condition) = &property.condition {
        return condition_expression(condition).map(Expression::Code);
    }
    if let Some(value) = property.default_value.as_ref().or(property.imported_value.as_ref()) {
        return Some(Expression::Text(value.clone()));
    }
    None
}

/// A property bound to a binding property: the binding, and the field of it the property
/// reads when it names one.
fn binding_expression(binding: &ComponentPropertyBindingProperties) -> String {
    match binding.field.as_deref().filter(|field| !field.is_empty()) {
        Some(field) => format!(
            "{}?.{}",
            identifier(&binding.property),
            identifier(field)
        ),
        None => identifier(&binding.property),
    }
}

/// A conditional property as a JavaScript conditional, or nothing where the condition
/// names no comparison this generator writes.
fn condition_expression(condition: &ComponentConditionProperty) -> Option<String> {
    let operator = js_operator(condition.operator.as_deref()?)?;
    let subject = match (&condition.property, &condition.field) {
        (Some(property), Some(field)) if !field.is_empty() => {
            format!("{}?.{}", identifier(property), identifier(field))
        }
        (Some(property), _) => identifier(property),
        _ => return None,
    };
    let operand = js_string(condition.operand.as_deref()?);
    let then = condition
        .then
        .as_deref()
        .and_then(property_expression)
        .map_or_else(|| UNDEFINED.to_string(), |then| then.code());
    let otherwise = condition
        .r#else
        .as_deref()
        .and_then(property_expression)
        .map_or_else(|| UNDEFINED.to_string(), |otherwise| otherwise.code());
    Some(format!(
        "{subject} {operator} {operand} ? {then} : {otherwise}"
    ))
}

/// What a branch of a conditional writes when the condition names no property for it.
const UNDEFINED: &str = "undefined";

/// The JavaScript comparison one `ComponentConditionProperty$operator` names.
///
/// `operator` is free text in the model ("the operator to use to perform the evaluation",
/// `smithy_query(query="doc", shape="ComponentConditionProperty", member="operator")`), so
/// the comparisons are the ones Amplify Studio writes conditions with; a condition naming
/// anything else is left out of the generated code rather than guessed at.
fn js_operator(operator: &str) -> Option<&'static str> {
    match operator {
        "eq" => Some("==="),
        "ne" => Some("!=="),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "le" => Some("<="),
        "ge" => Some(">="),
        _ => None,
    }
}

/// `name` as a JSX attribute name, or nothing for a property name no attribute can be
/// written from.
///
/// A property name is free text, and it is written into the generated source as code, so
/// only a name that is already an attribute name is written: it begins with a letter and
/// carries letters, digits, hyphens and underscores. Anything else would have to be
/// rewritten into a name the element does not have.
fn attribute_name(name: &str) -> Option<&str> {
    let mut characters = name.chars();
    let first = characters.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    characters
        .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
        .then_some(name)
}

/// `name` as a JavaScript identifier.
///
/// A module name, an element's type and a binding's name are all written into the source as
/// code, and all three are free text in the model, so every character outside the set an
/// identifier is written with is replaced and a name that would begin with a digit is
/// prefixed. Nothing a caller stores can therefore spell an expression, a path or an
/// archive entry of its own.
fn identifier(name: &str) -> String {
    let mut written: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '$' {
                character
            } else {
                '_'
            }
        })
        .collect();
    if written.is_empty() {
        written.push('_');
    }
    if written.starts_with(|character: char| character.is_ascii_digit()) {
        written.insert(0, '_');
    }
    written
}

/// `text` as a JavaScript string literal.
///
/// A JSON string is a JavaScript string, so the value is rendered by the JSON serializer
/// this crate already carries rather than escaped by hand: a stored value cannot close the
/// literal it is written into.
fn js_string(text: &str) -> String {
    ::serde_json::Value::String(text.to_string()).to_string()
}

/// One map's entries in key order, so a rendered file is a function of the records alone
/// and not of the order a hash map happens to hold them in.
fn in_key_order<T>(map: &HashMap<String, T>) -> Vec<(&String, &T)> {
    let mut entries: Vec<(&String, &T)> = map.iter().collect();
    entries.sort_by_key(|(key, _)| *key);
    entries
}
