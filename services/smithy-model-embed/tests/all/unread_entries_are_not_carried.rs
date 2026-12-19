// SPDX-License-Identifier: CC0-1.0

//! The entries a build leaves OUT of an embedded model because nothing reads them, read over
//! the real corpus of shipped models.
//!
//! RULE under test: **a trait entry that programs a generated CLIENT around a call (the
//! decision tree it resolves an endpoint host with, the polling loops it offers) or describes
//! the service's IAM policy surface (the action an operation is authorized by, the resources,
//! condition keys and principal types it names) states nothing a served request is answered
//! from, so a crate that embeds a model for its wire facts does not carry it — and the removal
//! takes that entry and nothing else: the copy still declares every shape the model declares,
//! and still carries the wire traits a request IS bound by.**
//!
//! Why it matters: these are the largest entries left in a published AWS model once its prose
//! is gone — the endpoint programs alone are megabytes across this workspace — and every byte
//! of an embedded copy is read-only data in each binary the crate is linked into, including the
//! one test target that links every service crate at once.
//!
//! The cases are every key of the two sets, each driven over every shipped model that holds it,
//! so a key no model carries is reported as such rather than passing silently.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// A trait a request IS bound by, of each kind a wire depends on: it must survive the removal
/// wherever a model states it.
const KEPT: [&str; 6] = [
    "smithy.api#http",
    "smithy.api#required",
    "smithy.api#enumValue",
    "smithy.api#jsonName",
    "smithy.api#length",
    "smithy.api#error",
];

/// Every model a service crate of this workspace ships and is generated from.
fn shipped_models() -> Vec<PathBuf> {
    let services = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("this crate sits under services/");
    let mut held = Vec::new();
    for entry in std::fs::read_dir(services).expect("services/ is readable") {
        let crate_dir = entry.expect("an entry of services/").path();
        let Ok(models) = std::fs::read_dir(crate_dir.join("smithy-model")) else {
            continue;
        };
        for model in models {
            let path = model.expect("an entry of a smithy-model/").path();
            if path.extension().is_some_and(|name| name == "json")
                && path
                    .file_name()
                    .is_some_and(|name| name != "local-additions.json")
            {
                held.push(path);
            }
        }
    }
    held.sort();
    assert!(
        held.len() > 100,
        "expected the shipped models, got {} files",
        held.len()
    );
    held
}

/// The shape ids `model` declares, whatever their kind.
fn shape_ids(model: &Value) -> BTreeSet<String> {
    model
        .get("shapes")
        .and_then(Value::as_object)
        .map(|shapes| shapes.keys().cloned().collect())
        .unwrap_or_default()
}

#[test]
fn no_embedded_model_carries_an_entry_nothing_reads() {
    let keys = smithy_model_embed::dropped_for_wire_facts();
    let unread: Vec<&str> = smithy_model_embed::CLIENT_PROGRAMS
        .iter()
        .chain(smithy_model_embed::POLICY_SURFACE.iter())
        .copied()
        .collect();
    for key in &unread {
        assert!(
            keys.contains(key),
            "case {key:?}: expected the facts-only set to drop an entry nothing reads, got \
             {keys:?}"
        );
    }

    // Each key, over every shipped model that states it: the entry goes, every shape stays,
    // and the copy really is smaller than the model it was made from.
    let mut carried: Vec<&str> = Vec::new();
    for key in &unread {
        let quoted = format!("\"{key}\":");
        let mut models_holding_it = 0usize;
        for model in shipped_models() {
            let text = std::fs::read_to_string(&model).expect("a shipped model is readable");
            if !text.contains(&quoted) {
                continue;
            }
            models_holding_it += 1;
            let case = format!("{key} in {}", model.display());
            let copy = smithy_model_embed::without(&text, &keys)
                .unwrap_or_else(|error| panic!("case {case:?}: the model must be read: {error}"));
            assert!(
                !copy.contains(&quoted),
                "case {case:?}: expected no {key} entry in the facts-only copy"
            );
            assert!(
                copy.len() < text.len(),
                "case {case:?}: expected a copy smaller than the model's {} bytes, got {}",
                text.len(),
                copy.len()
            );
            let shipped: Value =
                serde_json::from_str(&text).expect("a shipped model is a document");
            let read: Value = serde_json::from_str(&copy)
                .unwrap_or_else(|error| panic!("case {case:?}: the copy must parse: {error}"));
            assert_eq!(
                shape_ids(&read),
                shape_ids(&shipped),
                "case {case:?}: expected every shape the model declares to survive the removal"
            );
            for kept in KEPT {
                let kept_quoted = format!("\"{kept}\":");
                if text.contains(&kept_quoted) {
                    assert!(
                        copy.contains(&kept_quoted),
                        "case {case:?}: expected the wire trait {kept} to survive the removal"
                    );
                }
            }
        }
        if models_holding_it == 0 {
            carried.push(key);
        }
    }
    assert!(
        carried.len() < unread.len(),
        "expected the shipped corpus to state the entries this rule drops, got none of {carried:?}"
    );
}
