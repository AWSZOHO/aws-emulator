// SPDX-License-Identifier: CC0-1.0

//! This crate's SHAPE DECLARATIONS against the models they are generated from — the
//! invariant a refresh of the published snapshot has to leave standing.
//!
//! RULE under test, stated over every type module rather than over the one shape a refresh
//! last collided on: each shape this service declares is declared EXACTLY ONCE across
//! `src/ops/types/`, from the one model document that declares it, with exactly that
//! document's member list — and a declaration generated from this crate's overlay model
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`) lives in a
//! hand-written module, one a refresh neither rewrites nor deletes.
//!
//! A second declaration of one shape is how a refresh shows up here: the snapshot's own
//! rendering of a shape lands beside the overlay's in the generated `shared_types`, each with
//! its own member list, and both resolve through the same glob re-export of `types/mod.rs` —
//! so which member list reaches the wire stops being decided by this crate at all, and the
//! members AWS answers with that the snapshot omits can be dropped from a response with no
//! wire test obliged to notice.
//!
//! The rows are read out of the crate's own source and out of the two model documents rather
//! than listed here — every type module, and every shape each declares — so the next refresh
//! is judged the same way, whichever shape it re-renders.
//!
//! What each added member carries on the wire is [`crate::local_model_additions`]'s subject;
//! this suite is about WHERE and FROM WHAT each shape is declared.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::local_model_additions::{model_shapes, OVERLAY, SNAPSHOT};

/// The published model snapshot the generated type modules are rendered from, as a
/// `smithy_model!` invocation names its file.
const SNAPSHOT_FILE: &str = "com-amazonaws-ecs-amazonec2containerservicev20141113.json";

/// The overlay model the hand-written declarations are generated from, as a
/// `smithy_model!` invocation names its file.
const OVERLAY_FILE: &str = "local-additions.json";

/// The marker line a module rendered by the scaffold generator carries, and a hand-written
/// module does not: a module carrying it is rewritten by the next refresh. Matched at the head
/// of a module-doc line, as the generator writes it, so a module that only MENTIONS the marker
/// in its prose is not taken for a generated one.
const GENERATED_MARKER: &str = "//! @generated";

/// One shape declaration found in this crate's source.
#[derive(Debug)]
struct Declaration {
    /// The type module's file name, as a failure reports it.
    module: String,
    /// The shape id the declaration names.
    shape: String,
    /// The model file the module's `smithy_model!` names.
    model_file: String,
    /// Whether the module carries the generator's marker.
    generated: bool,
    /// The declared fields, for a structure; `None` for a union, whose variants are named for
    /// the member they carry rather than being one member each.
    fields: Option<Vec<String>>,
}

/// The text between the first pair of double quotes on `line`.
fn quoted(line: &str) -> String {
    let rest = line
        .split_once('"')
        .unwrap_or_else(|| panic!("a quoted argument on {line:?}"))
        .1;
    rest.split_once('"')
        .unwrap_or_else(|| panic!("a closing quote on {line:?}"))
        .0
        .to_string()
}

/// A member or field name with its case and word separators dropped (`task_arn` and `taskArn`
/// both become `taskarn`), so a Rust field is compared with the model member it renders
/// WITHOUT this test restating the generator's naming convention.
fn normalised(name: &str) -> String {
    name.trim_start_matches("r#")
        .chars()
        .filter(|c| *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Every module under `src/ops/types/`, sorted — `mod.rs` left out, which declares no shape.
fn type_modules() -> Vec<PathBuf> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops/types");
    let mut modules: Vec<PathBuf> = std::fs::read_dir(&directory)
        .unwrap_or_else(|e| panic!("this crate's {} is readable: {e}", directory.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter(|path| path.file_name().is_some_and(|name| name != "mod.rs"))
        .collect();
    modules.sort();
    assert!(
        !modules.is_empty(),
        "this crate declares its shapes in {}, which holds no module",
        directory.display()
    );
    modules
}

/// Every shape declaration under `src/ops/types/`, read out of the crate's own source.
///
/// A module that declares a shape names exactly one model in a `smithy_model!` invocation and
/// declares its shapes with `#[smithy_macros::smithy(shape = …)]` (a structure) or
/// `union_for = …` (a union), each followed by the Rust item it derives.
fn declarations() -> Vec<Declaration> {
    let mut found = Vec::new();
    for path in type_modules() {
        let module = path
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .to_string();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("module {module} is readable: {e}"));
        let generated = source
            .lines()
            .any(|line| line.trim_start().starts_with(GENERATED_MARKER));
        let lines: Vec<&str> = source.lines().collect();

        let declaring: Vec<usize> = lines
            .iter()
            .enumerate()
            // The shape id sits on the attribute's own line, whether the attribute is written
            // on one line or spread over several beside another argument.
            .filter(|(_, line)| {
                line.contains("shape = \"com.amazonaws.ecs#")
                    || line.contains("union_for = \"com.amazonaws.ecs#")
            })
            .map(|(index, _)| index)
            .collect();
        if declaring.is_empty() {
            // A module that declares no shape: this crate has one that only states where a
            // member the snapshot omits is declared.
            continue;
        }

        let models: Vec<String> = lines
            .iter()
            .filter(|line| line.trim_start().starts_with("smithy_macros::smithy_model!("))
            .map(|line| {
                quoted(line)
                    .rsplit('/')
                    .next()
                    .expect("a model path names a file")
                    .to_string()
            })
            .collect();
        assert_eq!(
            models.len(),
            1,
            "module {module} must name exactly one model to generate its declarations from, \
             names {models:?}"
        );

        for index in declaring {
            let shape = quoted(lines[index]);
            let item = lines[index + 1..]
                .iter()
                .position(|line| {
                    line.starts_with("pub struct ") || line.starts_with("pub enum ")
                })
                .map(|offset| index + 1 + offset)
                .unwrap_or_else(|| panic!("module {module}: {shape} declares no Rust item"));
            let fields = lines[item].starts_with("pub struct ").then(|| {
                lines[item + 1..]
                    .iter()
                    .map(|line| line.trim())
                    .take_while(|line| *line != "}")
                    .filter(|line| line.starts_with("pub "))
                    .map(|line| {
                        line["pub ".len()..]
                            .split_once(':')
                            .unwrap_or_else(|| panic!("module {module}: a field on {line:?}"))
                            .0
                            .trim()
                            .to_string()
                    })
                    .collect()
            });
            found.push(Declaration {
                module: module.clone(),
                shape,
                model_file: models[0].clone(),
                generated,
                fields,
            });
        }
    }
    assert!(
        !found.is_empty(),
        "this crate's type modules must declare at least one shape"
    );
    found
}

/// RULE: each shape is declared exactly once across this crate's type modules.
#[test]
fn each_shape_is_declared_exactly_once_across_the_type_modules() {
    let mut by_shape: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for declaration in declarations() {
        by_shape
            .entry(declaration.shape.clone())
            .or_default()
            .push(declaration.module.clone());
    }
    let duplicated: Vec<(&String, &Vec<String>)> = by_shape
        .iter()
        .filter(|(_, modules)| modules.len() > 1)
        .collect();
    assert!(
        duplicated.is_empty(),
        "every shape is declared once; these are declared in more than one module: \
         {duplicated:?}"
    );
}

/// RULE: a declaration is generated from a model that DECLARES the shape, and one generated
/// from this crate's overlay model lives in a module no refresh rewrites.
#[test]
fn each_declaration_names_the_model_that_declares_its_shape() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);

    for declaration in declarations() {
        let Declaration {
            module,
            shape,
            model_file,
            generated,
            ..
        } = &declaration;
        let model = match model_file.as_str() {
            SNAPSHOT_FILE => &snapshot,
            OVERLAY_FILE => &overlay,
            other => panic!(
                "module {module} generates its declarations from {other}, which is neither \
                 this crate's model snapshot nor its overlay"
            ),
        };
        assert!(
            model.contains_key(shape),
            "module {module} declares {shape} from {model_file}, which does not declare it"
        );
        if model_file == OVERLAY_FILE {
            assert!(
                !generated,
                "module {module} declares {shape} from the overlay, so it must be a \
                 hand-written module a refresh leaves alone, but it carries the generator's \
                 marker"
            );
        }
    }
}

/// RULE: a structure's declared fields are exactly the members of the shape in the model it is
/// generated from — no member the model declares left off the wire, and no field the model has
/// no member for.
///
/// Compared with case and separators dropped on both sides, so the rule is the member LIST
/// rather than the generator's spelling of a name.
#[test]
fn each_structure_declares_exactly_the_members_of_its_modelled_shape() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);

    for declaration in declarations() {
        let Some(fields) = &declaration.fields else {
            continue;
        };
        let module = &declaration.module;
        let shape = &declaration.shape;
        let model = if declaration.model_file == OVERLAY_FILE {
            &overlay
        } else {
            &snapshot
        };
        let modelled_members: Option<&Map<String, Value>> = model
            .get(shape)
            .and_then(|declared| declared["members"].as_object());
        let mut declared: Vec<String> = fields.iter().map(|field| normalised(field)).collect();
        let mut modelled: Vec<String> = modelled_members
            .map(|members| members.keys().map(|member| normalised(member)).collect())
            .unwrap_or_default();
        declared.sort();
        modelled.sort();
        assert_eq!(
            declared, modelled,
            "module {module}: {shape} declares the fields {fields:?}, which are not the \
             members {:?} its model declares",
            modelled_members
                .map(|members| members.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default()
        );
    }
}
