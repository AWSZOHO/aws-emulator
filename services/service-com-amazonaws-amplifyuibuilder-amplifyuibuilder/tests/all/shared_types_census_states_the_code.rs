// SPDX-License-Identifier: CC0-1.0

//! The census block at the top of `src/ops/types/shared_types.rs` against the code it
//! counts.
//!
//! The RULE: prose that states a census of the code immediately under it states as many
//! items as that code declares, names the same items, and credits a behaviour to the item
//! that implements it — and the census it is held against is DERIVED from the source rather
//! than written out beside the check. A census kept by hand holds nothing to the code: a
//! shape the module gains, a macro an extraction splits off, or a resident the module's own
//! placement rule sends elsewhere is then counted nowhere, and a removal instruction written
//! against the stale count strands the items it does not name. That is the one direction of
//! drift that leaves an editor no rule at all for a workaround the wire form depends on.
//!
//! [`drift`] is the whole reading: handed a types module's source, it answers every
//! disagreement between that block and the code below it — the counted statements against
//! the shapes the module writes out by hand, the shapes the block lists against the shapes
//! the invocations name (in BOTH directions), the split of the two reasons and the removal
//! instruction against the same total, the residents the module's placement rule would send
//! to an operation's own types module against the shapes whose declarations cite one
//! operation, the credit for the format call against the macro whose body makes that call,
//! and every macro the module declares against the call sites it has.
//!
//! Nothing here is restated from the block: the shapes come from the
//! `schema_and_codec_for!` invocations, the macros from the `macro_rules!` declarations and
//! their bodies, the operations from this crate's `OPERATIONS.md`, and the types module a
//! single-operation resident would live in from the operation its own declaration cites.
//!
//! The rows span what the rule generalises over: [`drift`] is applied to this crate's own
//! `src/ops/types/shared_types.rs`, which must answer none, and to a table of fabricated
//! modules that each differ from an agreeing one in ONE way — a count stated too low, too
//! high, a shape written out that the block does not list, a name listed that nothing
//! writes out, a resident the single-operation sentence omits, that sentence's own count
//! disagreeing with the names under it, the two reasons no longer adding up to the census,
//! a removal instruction that does not cover every shape written out, the format credited to
//! a macro that does not attach it, the credit omitting the macro that does, a macro left
//! with no call site, and a module with no census block at all.
//!
//! The suite reads source text only: it drives no request, so it owns no harness.

use std::collections::BTreeSet;

/// The module under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const SHARED_TYPES_SOURCE: &str = include_str!("../../src/ops/types/shared_types.rs");

/// The path the assertions name, so a failure says which file to edit.
const SHARED_TYPES_PATH: &str = "src/ops/types/shared_types.rs";

/// The crate's operation contract, rendered from this service's Smithy model. Embedded at
/// compile time, so the operations a declaration can cite are DERIVED from the contract
/// rather than copied out of it.
const OPERATION_CONTRACT: &str = include_str!("../../OPERATIONS.md");

/// How a counted statement is read: the number-word table
/// [`super::seam_list_states_the_code`] holds a counted header to its bullets with, reached
/// rather than copied, so a third census suite makes no third copy of it. `one` is
/// deliberately absent from it: it is a quantifier these statements also use as a word
/// ("reached by one operation only"), and a census of one item needs no number word.
use crate::seam_list_states_the_code::NUMBER_WORDS;

/// The macro whose invocations ARE the census: one per shape whose schema this module
/// writes out by hand instead of letting the attribute emit it.
const WRITTEN_OUT_MACRO: &str = "schema_and_codec_for";

/// The chain call the vendored codegen omits, which exactly one macro of the module makes.
const FORMAT_CALL: &str = ".with_timestamp_format(";

/// The statement that counts the shapes the module writes out and names them.
const CENSUS_PHRASE: &str = "shapes in this module whose schemas are written out";

/// The statement that counts the shapes written out for the first of the two reasons.
const FIRST_REASON_PHRASE: &str = "the reason is a single trait";

/// The statement that counts the shapes written out for the second reason.
const SECOND_REASON_PHRASE: &str = "for a second reason";

/// The statement that counts the shapes again where it says none of them is an input.
const OUTPUT_ONLY_PHRASE: &str = "shapes are output-only";

/// The statement that names the residents this module's own placement rule would send to an
/// operation's types module.
const SINGLE_OPERATION_PHRASE: &str = "reached by one operation only";

/// The statement that credits the format call to the macro that makes it.
const CREDIT_PHRASE: &str = "attaches";

/// The removal instruction's first half: how many shapes the attribute can take back.
const RETURN_PHRASE: &str = "can go back to";

/// Its second half: the shapes that stay written out whatever the codegen learns.
const STAY_PHRASE: &str = "stay written out";

/// The suffix a per-operation types module's name carries, so the module a single-operation
/// resident would live in is derived from the operation that reaches it.
const TYPES_MODULE_SUFFIX: &str = "_types";

/// Every operation this service serves, from the contract's own headings: a heading whose
/// text is one bare word is an operation, the prose headings around it are not.
fn operations_in_contract() -> BTreeSet<String> {
    OPERATION_CONTRACT
        .lines()
        .filter_map(|line| line.trim().strip_prefix("## "))
        .map(str::trim)
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_string)
        .collect()
}

/// Whether a backticked token reads as a shape name: a bare identifier that opens with a
/// capital. A path, an attribute or a member reference is none, and is skipped rather than
/// read as a shape the block lists.
fn reads_as_a_shape(token: &str) -> bool {
    token.chars().all(|c| c.is_ascii_alphanumeric())
        && token.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The census block of a types module: the longest run of plain `//` comment lines before
/// the module's first `macro_rules!`, joined into one text so a sentence wrapped over
/// several lines is one sentence again. `None` when the module carries no such run.
///
/// Doc comments (`//!`, `///`) are not part of it: the generated module doc and each shape's
/// own declaration doc are prose about something else.
fn census_block(source: &str) -> Option<String> {
    let mut best: Vec<&str> = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        let is_plain_comment =
            trimmed.starts_with("//") && !trimmed.starts_with("//!") && !trimmed.starts_with("///");
        if trimmed.starts_with("macro_rules! ") {
            break;
        }
        if is_plain_comment {
            run.push(trimmed.trim_start_matches('/').trim());
            continue;
        }
        if run.len() > best.len() {
            best = std::mem::take(&mut run);
        } else {
            run.clear();
        }
    }
    if run.len() > best.len() {
        best = run;
    }
    (best.len() > 1).then(|| best.join(" "))
}

/// The sentences of a text: what a counted statement is read out of, so a count in one
/// statement is never read as the count of its neighbour.
fn sentences(text: &str) -> Vec<String> {
    text.split(". ")
        .map(|sentence| sentence.trim().trim_end_matches('.').to_string())
        .filter(|sentence| !sentence.is_empty())
        .collect()
}

/// The one sentence carrying `phrase`, or `None` when no sentence does.
fn sentence_with<'a>(sentences: &'a [String], phrase: &str) -> Option<&'a str> {
    sentences
        .iter()
        .find(|sentence| sentence.contains(phrase))
        .map(String::as_str)
}

/// The count a statement states, from the first number word in it.
fn counted(sentence: &str) -> Option<usize> {
    sentence.split_whitespace().find_map(|word| {
        let word: String = word
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_lowercase();
        NUMBER_WORDS
            .iter()
            .find(|(spelled, _)| *spelled == word)
            .map(|(_, count)| *count)
    })
}

/// The backticked tokens of a text, in order: what a statement names.
fn quoted(text: &str) -> Vec<&str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect()
}

/// The shape names a statement names: its backticked tokens that read as a shape.
fn shapes_named(sentence: &str) -> Vec<&str> {
    quoted(sentence)
        .into_iter()
        .filter(|token| reads_as_a_shape(token))
        .collect()
}

/// The shapes a module writes out by hand, in file order: the first argument of each
/// top-level [`WRITTEN_OUT_MACRO`] invocation. This is the census, derived here and nowhere
/// else.
fn written_out_shapes(source: &str) -> Vec<String> {
    let opening = format!("{WRITTEN_OUT_MACRO}!(");
    let mut shapes: Vec<String> = Vec::new();
    let mut expecting = false;
    for line in source.lines() {
        if expecting {
            let argument = line.trim().trim_end_matches(',').trim();
            if argument.is_empty() {
                continue;
            }
            shapes.push(argument.to_string());
            expecting = false;
            continue;
        }
        // A top-level invocation only: the declaration of the macro itself is indented
        // nowhere near column 0 past its first line, and nothing inside a body invokes it.
        let Some(rest) = line.strip_prefix(&opening) else {
            continue;
        };
        let first = rest.split(',').next().unwrap_or_default().trim();
        if first.is_empty() {
            expecting = true;
        } else {
            shapes.push(first.to_string());
        }
    }
    shapes
}

/// One macro a module declares: its name and the lines of its body.
#[derive(Debug)]
struct Macro {
    name: String,
    body: Vec<String>,
}

/// The macros a module declares, in file order, each with the body it expands to — read off
/// the `macro_rules!` declarations themselves, so a macro an extraction splits off later is
/// in the census without a new row here.
fn declared_macros(source: &str) -> Vec<Macro> {
    let mut macros: Vec<Macro> = Vec::new();
    let mut current: Option<Macro> = None;
    for line in source.lines() {
        if let Some(open) = line.strip_prefix("macro_rules! ") {
            let name = open.split_whitespace().next().unwrap_or_default();
            current = Some(Macro {
                name: name.to_string(),
                body: Vec::new(),
            });
            continue;
        }
        let Some(open) = current.as_mut() else {
            continue;
        };
        // A `macro_rules!` block closes with the one `}` back at column 0.
        if line == "}" {
            macros.push(current.take().expect("the macro opened above"));
            continue;
        }
        open.body.push(line.to_string());
    }
    macros
}

/// Whether a macro has a call site: its name invoked anywhere in the module outside its own
/// declaration line. A macro without one is what a removal instruction written against a
/// stale census strands.
fn is_invoked(source: &str, name: &str) -> bool {
    let invocation = format!("{name}!");
    let declaration = format!("macro_rules! {name}");
    source.lines().any(|line| {
        let trimmed = line.trim_start();
        !trimmed.starts_with(&declaration)
            && !trimmed.starts_with("//")
            && line.contains(&invocation)
    })
}

/// The declaration doc of one shape: the `///` lines immediately above its `pub struct`,
/// joined into one text. `None` when the module declares no such struct.
fn declaration_doc(source: &str, shape: &str) -> Option<String> {
    let header = format!("pub struct {shape} {{");
    let lines: Vec<&str> = source.lines().collect();
    let at = lines.iter().position(|line| line.trim() == header)?;
    let mut doc: Vec<&str> = Vec::new();
    for line in lines[..at].iter().rev() {
        let trimmed = line.trim();
        if let Some(text) = trimmed.strip_prefix("///") {
            doc.push(text.trim());
            continue;
        }
        if trimmed.starts_with("#[") || trimmed.starts_with("#![") {
            continue;
        }
        break;
    }
    doc.reverse();
    Some(doc.join(" "))
}

/// The operations one shape's declaration cites, as a set: the backticked tokens of its doc
/// that the contract names as operations.
fn operations_cited(doc: &str, operations: &BTreeSet<String>) -> BTreeSet<String> {
    quoted(doc)
        .into_iter()
        .filter(|token| operations.contains(*token))
        .map(str::to_string)
        .collect()
}

/// The types module a per-operation shape would live in: the operation's name in snake case
/// with the module suffix, which is how this crate names those modules.
fn types_module_of(operation: &str) -> String {
    let mut snake = String::new();
    for (position, letter) in operation.chars().enumerate() {
        if letter.is_ascii_uppercase() && position > 0 {
            snake.push('_');
        }
        snake.extend(letter.to_lowercase());
    }
    format!("{snake}{TYPES_MODULE_SUFFIX}")
}

/// Every disagreement between a types module's census block and the code under it, one
/// message per disagreement, each naming its case. Empty means the block states the code.
fn drift(source: &str, operations: &BTreeSet<String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    let shapes = written_out_shapes(source);
    if shapes.len() < 2 {
        found.push(format!(
            "case \"the census\": the shapes are derived from the module's \
             `{WRITTEN_OUT_MACRO}!` invocations, and it has {} of them",
            shapes.len()
        ));
        return found;
    }
    let total = shapes.len();
    let written_out: BTreeSet<&str> = shapes.iter().map(String::as_str).collect();

    let Some(block) = census_block(source) else {
        found.push(format!(
            "case \"the census block\": the module writes out {total} shape(s) by hand \
             ({written_out:?}), so it must carry the comment block that states why"
        ));
        return found;
    };
    let block = sentences(&block);

    // The census itself: how many shapes the block counts, and which ones it names.
    match sentence_with(&block, CENSUS_PHRASE) {
        None => found.push(format!(
            "case \"the census sentence\": the block must state the shapes it writes out \
             ({CENSUS_PHRASE:?}), so the count can be held to the {total} invocation(s) of \
             `{WRITTEN_OUT_MACRO}!`"
        )),
        Some(sentence) => {
            let listed: BTreeSet<&str> = shapes_named(sentence).into_iter().collect();
            if counted(sentence) != Some(total) {
                found.push(format!(
                    "case \"the census sentence\": it counts {:?} shapes but the module \
                     writes out {total} ({written_out:?})",
                    counted(sentence)
                ));
            }
            if listed.len() != shapes_named(sentence).len() {
                found.push(format!(
                    "case \"the census sentence\": it names one of {listed:?} more than \
                     once, so its list is no census of the {total} shape(s) written out"
                ));
            }
            for shape in written_out.difference(&listed) {
                found.push(format!(
                    "case {shape:?}: the module writes its schema out, so the census \
                     sentence must name it; it names {listed:?}"
                ));
            }
            for shape in listed.difference(&written_out) {
                found.push(format!(
                    "case {shape:?}: the census sentence names it, but no \
                     `{WRITTEN_OUT_MACRO}!` invocation writes it out (the module writes out \
                     {written_out:?})"
                ));
            }
        }
    }

    // The two reasons, and the removal instruction: each splits the same census in two, so
    // each half pair has to add up to it.
    for (about, first_phrase, second_phrase, second_names_them) in [
        (
            "the two reasons",
            FIRST_REASON_PHRASE,
            SECOND_REASON_PHRASE,
            false,
        ),
        ("the removal instruction", RETURN_PHRASE, STAY_PHRASE, true),
    ] {
        let Some(first_sentence) = sentence_with(&block, first_phrase) else {
            found.push(format!(
                "case {about:?}: the block must state its first half ({first_phrase:?}), \
                 which with the second covers all {total} shape(s) written out"
            ));
            continue;
        };
        let Some(second_sentence) = sentence_with(&block, second_phrase) else {
            found.push(format!(
                "case {about:?}: the block must state its second half ({second_phrase:?}), \
                 which with the first covers all {total} shape(s) written out"
            ));
            continue;
        };
        let first_count = counted(first_sentence);
        let second_count = if second_names_them {
            let named: BTreeSet<&str> = shapes_named(second_sentence).into_iter().collect();
            for shape in named.difference(&written_out) {
                found.push(format!(
                    "case {about:?}: it names {shape:?}, which no `{WRITTEN_OUT_MACRO}!` \
                     invocation writes out (the module writes out {written_out:?})"
                ));
            }
            Some(named.len())
        } else {
            counted(second_sentence)
        };
        if first_count.zip(second_count).map(|(a, b)| a + b) != Some(total) {
            found.push(format!(
                "case {about:?}: its halves state {first_count:?} and {second_count:?} \
                 shapes, which must add up to the {total} the module writes out \
                 ({written_out:?})"
            ));
        }
    }

    // The shapes none of them is an input, counted a third time.
    match sentence_with(&block, OUTPUT_ONLY_PHRASE) {
        None => found.push(format!(
            "case \"the output-only statement\": the block must state that the shapes it \
             writes out carry no input constraint ({OUTPUT_ONLY_PHRASE:?})"
        )),
        Some(sentence) => {
            if counted(sentence) != Some(total) {
                found.push(format!(
                    "case \"the output-only statement\": it counts {:?} shapes but the \
                     module writes out {total} ({written_out:?})",
                    counted(sentence)
                ));
            }
        }
    }

    // The residents this module's own placement rule would send elsewhere: the shapes whose
    // declaration cites exactly one operation.
    let mut single_operation: Vec<(&str, String)> = Vec::new();
    for shape in &shapes {
        let Some(doc) = declaration_doc(source, shape) else {
            found.push(format!(
                "case {shape:?}: the module writes its schema out, so it must declare the \
                 struct with the doc stating why"
            ));
            continue;
        };
        let cited = operations_cited(&doc, operations);
        if cited.len() == 1 {
            let operation = cited.into_iter().next().expect("the one cited above");
            single_operation.push((shape.as_str(), operation));
        }
    }
    match sentence_with(&block, SINGLE_OPERATION_PHRASE) {
        None => {
            if !single_operation.is_empty() {
                found.push(format!(
                    "case \"the single-operation residents\": {} shape(s) written out here \
                     are reached by one operation each ({single_operation:?}), so the block \
                     must state why they are here ({SINGLE_OPERATION_PHRASE:?})",
                    single_operation.len()
                ));
            }
        }
        Some(sentence) => {
            let named: BTreeSet<&str> = shapes_named(sentence).into_iter().collect();
            let reached: BTreeSet<&str> =
                single_operation.iter().map(|(shape, _)| *shape).collect();
            // A count the sentence states must be the number derived, whatever that number
            // is; a census of one resident may state none, since the table carries no word
            // for it.
            let stated = counted(sentence);
            let needs_a_count = stated.is_some() || single_operation.len() > 1;
            if needs_a_count && stated != Some(single_operation.len()) {
                found.push(format!(
                    "case \"the single-operation residents\": the block counts {stated:?} of \
                     them but {} shape(s) written out here cite one operation each \
                     ({single_operation:?})",
                    single_operation.len()
                ));
            }
            for shape in reached.difference(&named) {
                found.push(format!(
                    "case {shape:?}: its declaration cites one operation, so the block must \
                     name it among the residents this module's rule would send elsewhere; it \
                     names {named:?}"
                ));
            }
            for shape in named.difference(&reached) {
                found.push(format!(
                    "case {shape:?}: the block states it is reached by one operation only, \
                     but its declaration cites no single operation (the ones that do are \
                     {reached:?})"
                ));
            }
            for (shape, operation) in &single_operation {
                let module = types_module_of(operation);
                if !sentence.contains(&module) {
                    found.push(format!(
                        "case {shape:?}: `{operation}` is the one operation its declaration \
                         cites, so the block must name `{module}` as the module it would \
                         otherwise live in"
                    ));
                }
            }
        }
    }

    // The credit for the one chain call: the macro whose body makes it, and no other.
    let macros = declared_macros(source);
    let attaching: BTreeSet<&str> = macros
        .iter()
        .filter(|declared| declared.body.iter().any(|line| line.contains(FORMAT_CALL)))
        .map(|declared| declared.name.as_str())
        .collect();
    match sentence_with(&block, CREDIT_PHRASE) {
        None => found.push(format!(
            "case \"the format credit\": {attaching:?} attach(es) `{FORMAT_CALL}`, so the \
             block must credit it there ({CREDIT_PHRASE:?})"
        )),
        Some(sentence) => {
            let credited: BTreeSet<&str> = quoted(sentence)
                .into_iter()
                .filter(|token| macros.iter().any(|declared| declared.name == *token))
                .collect();
            if credited != attaching {
                found.push(format!(
                    "case \"the format credit\": the block credits {credited:?} with \
                     attaching `{FORMAT_CALL}`, which {attaching:?} does"
                ));
            }
        }
    }

    // Nothing the block's removal instruction can strand: every macro has a call site.
    for declared in &macros {
        if !is_invoked(source, &declared.name) {
            found.push(format!(
                "case {:?}: every macro this module declares is invoked in it, so removing \
                 the shapes the block names leaves none behind; this one has no call site",
                declared.name
            ));
        }
    }

    found
}

/// The census block of this crate's `shared_types.rs` states the code under it: the shapes
/// it writes out, the two reasons, the residents its own placement rule would send
/// elsewhere, the macro that attaches the format call, and the macros it declares.
#[test]
fn the_shared_types_census_states_the_shapes_and_macros_under_it() {
    let operations = operations_in_contract();
    // The derivation's own self-check: a reading that found nothing would hold the block to
    // nothing, which is the defect this suite is about.
    assert!(
        operations.len() > 10,
        "the contract must name this service's operations, got {operations:?} from {} bytes",
        OPERATION_CONTRACT.len()
    );
    let shapes = written_out_shapes(SHARED_TYPES_SOURCE);
    assert!(
        shapes.len() > 3,
        "{SHARED_TYPES_PATH}: expected the census to be derived from its \
         `{WRITTEN_OUT_MACRO}!` invocations, got {shapes:?}"
    );
    let macros = declared_macros(SHARED_TYPES_SOURCE);
    assert!(
        macros.len() > 3,
        "{SHARED_TYPES_PATH}: expected the macros to be derived from its `macro_rules!` \
         declarations, got {:?}",
        macros.iter().map(|m| &m.name).collect::<Vec<_>>()
    );

    let found = drift(SHARED_TYPES_SOURCE, &operations);
    assert!(
        found.is_empty(),
        "case {SHARED_TYPES_PATH:?}: its census block must state the code under it; got {} \
         disagreement(s):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The statements a fabricated module's census block carries, each the one a case departs
/// in.
#[derive(Clone)]
struct Block {
    census: String,
    first_reason: String,
    second_reason: String,
    credit: String,
    single_operation: String,
    output_only: String,
    returnable: String,
    stay: String,
}

/// One shape a fabricated module writes out: its name, and the operation its declaration
/// cites (none for a shape several operations reach).
#[derive(Clone, Copy)]
struct Shape {
    name: &'static str,
    cites: Option<&'static str>,
}

/// The shapes every fabricated module writes out: two several operations reach and two
/// summaries one list each reports. The operations are real ones of this service, read back
/// out of the contract by [`drift`].
const FABRICATED_SHAPES: [Shape; 4] = [
    Shape {
        name: "Widget",
        cites: None,
    },
    Shape {
        name: "Gadget",
        cites: None,
    },
    Shape {
        name: "WidgetSummary",
        cites: Some("ListThemes"),
    },
    Shape {
        name: "GadgetSummary",
        cites: Some("ListForms"),
    },
];

/// A census block whose every statement agrees with [`FABRICATED_SHAPES`] and the macros
/// [`fabricate`] writes.
fn agreeing_block() -> Block {
    Block {
        census: "`Widget`, `Gadget`, `WidgetSummary` and `GadgetSummary` are the FOUR \
                 shapes in this module whose schemas are written out below rather than \
                 produced by `#[smithy_macros::smithy(shape = ...)]`"
            .to_string(),
        first_reason: "For the first two the reason is a single trait the vendored codegen \
                       does not read"
            .to_string(),
        second_reason: "The last two are here for a second reason, stated at each of their \
                        declarations"
            .to_string(),
        credit: "Those schemas differ from the macro's output in one chain call, which \
                 `schema_for` attaches for the `date_time` member kind"
            .to_string(),
        single_operation: "`WidgetSummary` and `GadgetSummary` — the TWO shapes here \
                           reached by one operation only — would by this module's own rule \
                           live in `list_themes_types` and `list_forms_types`"
            .to_string(),
        output_only: "All four shapes are output-only, so the macro's captured constraints \
                      would be inert here"
            .to_string(),
        returnable: "Once the codegen emits it, the two shapes whose members the model DOES \
                     declare can go back to the attribute"
            .to_string(),
        stay: "`WidgetSummary` and `GadgetSummary` stay written out either way".to_string(),
    }
}

/// A fabricated types module: a census block, the macros a hand-written schema needs, and
/// one declaration plus one invocation per shape.
///
/// Every case below is this module with ONE thing changed, so what a case proves is the
/// reading of that one difference and not of the module around it.
fn fabricate(block: &Block, shapes: &[Shape], stranded_macro: bool) -> String {
    let mut source = String::from("//! A fabricated types module, written by this suite.\n\n");
    for statement in [
        &block.census,
        &block.first_reason,
        &block.second_reason,
        &block.credit,
        &block.single_operation,
        &block.output_only,
        &block.returnable,
        &block.stay,
    ] {
        source.push_str(&format!("// {statement}.\n"));
    }
    source.push_str(
        "\nmacro_rules! schema_for {\n    ($kind:tt) => {\n        \
         Schema::new_member($kind).with_timestamp_format(TimestampFormat::DateTime)\n    };\n}\n",
    );
    source.push_str(
        "\nmacro_rules! schema_and_codec_for {\n    ($ty:ident $(, $m:tt)*) => {\n        \
         impl $ty { $( pub const M: Schema = schema_for!($m); )* }\n    };\n}\n",
    );
    if stranded_macro {
        source.push_str(
            "\nmacro_rules! member_value {\n    ($slot:ident) => {\n        $slot\n    };\n}\n",
        );
    }
    for shape in shapes {
        let cited = match shape.cites {
            Some(operation) => format!(" The summary `{operation}` reports."),
            None => String::new(),
        };
        source.push_str(&format!(
            "\n/// A fabricated shape.{cited}\n#[derive(Debug, Clone)]\npub struct {} {{\n    \
             pub created_at: DateTime,\n}}\n\n{WRITTEN_OUT_MACRO}!(\n    {},\n    \
             (M_CREATED_AT, created_at, \"createdAt\", 0, req, date_time),\n);\n",
            shape.name, shape.name
        ));
    }
    source
}

/// One reading of [`drift`] over a fabricated module: what the module does, and the phrases
/// the disagreement it must answer carries. An empty `expected` is a module that agrees.
struct Case {
    about: &'static str,
    source: String,
    expected: &'static [&'static str],
}

/// A fabricated module whose block and code agree, which every other case departs from.
fn agreeing() -> String {
    fabricate(&agreeing_block(), &FABRICATED_SHAPES, false)
}

/// A block with one statement replaced.
fn block_with(change: impl FnOnce(&mut Block)) -> Block {
    let mut block = agreeing_block();
    change(&mut block);
    block
}

/// [`drift`] reports every way a census block and the code under it can disagree, over
/// modules that each depart from an agreeing one in one way.
#[test]
fn the_derived_census_reports_every_way_the_block_and_the_code_can_disagree() {
    let operations = operations_in_contract();
    let cases = vec![
        Case {
            about: "a block that states the shapes and macros under it",
            source: agreeing(),
            expected: &[],
        },
        Case {
            about: "a census counted too low",
            source: fabricate(
                &block_with(|block| block.census = block.census.replace("FOUR", "THREE")),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the census sentence", "counts Some(3) shapes but the module writes out 4"],
        },
        Case {
            about: "a census counted too high",
            source: fabricate(
                &block_with(|block| block.census = block.census.replace("FOUR", "FIVE")),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the census sentence", "counts Some(5) shapes but the module writes out 4"],
        },
        Case {
            about: "a shape written out that the census does not list",
            source: fabricate(
                &block_with(|block| {
                    block.census = block.census.replace("`Gadget`, ", "");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["\"Gadget\"", "the census sentence must name it"],
        },
        Case {
            about: "a name the census lists that nothing writes out",
            source: fabricate(
                &block_with(|block| {
                    block.census = block.census.replace("`Gadget`,", "`Sprocket`, `Gadget`,");
                    block.census = block.census.replace("FOUR", "FIVE");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["\"Sprocket\"", "no `schema_and_codec_for!` invocation writes it out"],
        },
        Case {
            about: "a single-operation resident the block omits",
            source: fabricate(
                &block_with(|block| {
                    block.single_operation = "`WidgetSummary` — the shape here reached by one \
                                              operation only — would by this module's own rule \
                                              live in `list_themes_types`"
                        .to_string();
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["\"GadgetSummary\"", "its declaration cites one operation"],
        },
        Case {
            about: "a single-operation sentence whose count is not the names under it",
            source: fabricate(
                &block_with(|block| {
                    block.single_operation = block.single_operation.replace("TWO", "THREE");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the single-operation residents", "counts Some(3) of them"],
        },
        Case {
            about: "a single-operation resident whose types module the block does not name",
            source: fabricate(
                &block_with(|block| {
                    block.single_operation =
                        block.single_operation.replace("`list_forms_types`", "`form_types`");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["\"GadgetSummary\"", "`list_forms_types`"],
        },
        Case {
            about: "two reasons that no longer cover every shape written out",
            source: fabricate(
                &block_with(|block| {
                    block.second_reason = block.second_reason.replace("last two", "last three");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the two reasons", "must add up to the 4"],
        },
        Case {
            about: "a removal instruction that leaves a shape written out unaccounted for",
            source: fabricate(
                &block_with(|block| {
                    block.stay =
                        "`GadgetSummary` and the rest stay written out either way".to_string();
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the removal instruction", "must add up to the 4"],
        },
        Case {
            about: "the format credited to a macro that does not attach it",
            source: fabricate(
                &block_with(|block| {
                    block.credit = block.credit.replace("`schema_for`", "`schema_and_codec_for`");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the format credit", "schema_and_codec_for"],
        },
        Case {
            about: "a credit naming no macro at all",
            source: fabricate(
                &block_with(|block| {
                    block.credit = block.credit.replace("`schema_for`", "the macro below");
                }),
                &FABRICATED_SHAPES,
                false,
            ),
            expected: &["the format credit", "which {\"schema_for\"} does"],
        },
        Case {
            about: "a macro the module declares with no call site",
            source: fabricate(&agreeing_block(), &FABRICATED_SHAPES, true),
            expected: &["\"member_value\"", "has no call site"],
        },
        Case {
            about: "a module that writes schemas out under no census block",
            source: fabricate(&agreeing_block(), &FABRICATED_SHAPES, false)
                .lines()
                .filter(|line| !line.trim_start().starts_with("// "))
                .collect::<Vec<_>>()
                .join("\n"),
            expected: &["the census block", "must carry the comment block"],
        },
    ];

    for case in cases {
        let found = drift(&case.source, &operations);
        let about = case.about;
        if case.expected.is_empty() {
            assert!(
                found.is_empty(),
                "case {about:?}: expected no disagreement, got {}:\n{}",
                found.len(),
                found.join("\n")
            );
            continue;
        }
        let report = found.join("\n");
        for phrase in case.expected {
            assert!(
                report.contains(phrase),
                "case {about:?}: expected a disagreement carrying {phrase:?}, got {}:\n{report}",
                found.len()
            );
        }
    }
}
