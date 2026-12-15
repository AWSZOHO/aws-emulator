// SPDX-License-Identifier: CC0-1.0

//! How the APPSYNC_JS runtime converts a value to TEXT where a string is composed out of it.
//!
//! The runtime renders an ABSENT value as nothing at all: a value that is `undefined`
//! contributes the empty string to the string being composed, while `typeof` still reports it
//! as `undefined`. Every other value contributes the text the language renders it as. So a
//! handler composing a key, a path or a sentence out of a value it may not have — a helper that
//! answered no verdict, a member the arguments do not carry, an entry nothing put in the stash —
//! composes it out of nothing rather than out of a nine-character word, which is what a guard
//! written against the runtime (`if (!text)`, `text === ''`) reads.
//!
//! The engine embedded in this process ([`crate::ops::evaluate_code::appsync_js`]) renders that
//! value as the word `undefined`, and nothing of its conversion is reachable from the host, so
//! the conversion is installed in the engine instead, as the two halves of one mechanism:
//!
//! 1. [`INTERPOLATION_SOURCE`], a function of the runtime's own, installed before any of the
//!    caller's code is compiled, which answers the text a value contributes;
//! 2. this READ of the code, which hands each value the code INTERPOLATES to that function —
//!    every substitution of a template literal, which is the conversion recorded behaviour covers
//!    and the construct written for composing a string out of values.
//!
//! What the read leaves alone: the conversions the language performs as part of ANOTHER operation
//! — `String(value)`, the `+` that concatenates, the join a list renders itself with — which stay
//! the engine's own, so `` `${absent}` `` contributes nothing while `'x' + absent` still
//! contributes the word. Nothing recorded covers those, and rewriting an operator that computes
//! would change what it computes; so the limitation is known and stated here rather than guessed
//! at.
//!
//! The read is over the SYNTAX TREE the compile built ([`super::read_module`], the same compile
//! every read of a definition goes through, made ONCE where the caller's own read already built
//! the module — [`super::Evaluable::Read`] carries this beside the call sites), so a backquote
//! inside a string, a comment or a regular expression is not taken for a template, and a template
//! a TAG is applied to is left as written: a tag is handed the substitution VALUES rather than
//! their text, so nothing of such a template is converted to a string at all.
//!
//! Nothing but those calls is added: every character the code was written with stays where it
//! was, on the line it was written on, and the positions the rewrite's own characters occupy are
//! carried beside the source ([`Positions`]) so a position the ENGINE states in what it ran is
//! reported as the position it names in the code as WRITTEN.

use ::std::ops::Range;

use ::swc_common::Spanned;
use ::swc_ecma_ast::{Expr, Module, Pat, Stmt, TaggedTpl, Tpl};
use ::swc_ecma_visit::{Visit, VisitWith};

use crate::ops::evaluate_code::appsync_js::{in_sandbox, Entered};

/// The runtime's own value-to-text conversion, installed in the global scope before any of the
/// caller's code is compiled.
///
/// `undefined` contributes nothing; every other value contributes exactly what the language
/// renders it as, which is why the conversion renders it by interpolating it itself rather than
/// by reading anything off the value.
///
/// Installed as a property the running code can neither write nor redefine, so code that assigns
/// to the name cannot change what ITS own interpolations convert through — the reason the console
/// and the runtime globals beside it are installed before any caller code is compiled.
pub const INTERPOLATION_SOURCE: &str = r#"
(function () {
    const convert = function (value) {
        return value === undefined ? "" : `${value}`;
    };
    Object.defineProperty(globalThis, "__appsyncInterpolated", {
        value: convert,
        writable: false,
        enumerable: false,
        configurable: false,
    });
})()
"#;

/// The call [`INTERPOLATION_SOURCE`] publishes, as the read writes it around an interpolated
/// value.
///
/// The value keeps a bracket of its OWN inside the call, so an expression whose own form would
/// read as a second argument — a sequence of expressions, which is one value and the last of them
/// — is handed over as the one value it is.
const CONVERSION_OPENS: &str = "__appsyncInterpolated((";

/// And the brackets that close it.
const CONVERSION_CLOSES: &str = "))";

/// The character a template literal is written with, which is what tells code that composes a
/// string out of values apart from code that cannot: a read of the tree is worth making only for
/// code that carries one.
const TEMPLATE_MARK: char = '`';

/// The code the engine is given, and where this read's own characters sit in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Interpolated {
    /// The source to compile: the code as written, with each interpolated value handed to the
    /// runtime's conversion.
    pub source: String,
    /// Where the characters this read added sit in that source.
    pub positions: Positions,
}

impl Interpolated {
    /// The code as written, which is what runs where this read found nothing to convert and
    /// where it could not be made at all.
    #[must_use]
    pub fn unchanged(code: String) -> Self {
        Self {
            source: code,
            positions: Positions::default(),
        }
    }
}

/// Where the characters this read added sit in the source the engine ran.
///
/// The engine states the position of a frame and of a raise in the source it was given, and what
/// a caller is told about is the code it WROTE: no character of this read ends a line, so a
/// position names the line it was written on, and the column it names is this one less the
/// characters the read added before it on that line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Positions {
    /// One entry per stretch of characters the read added, in the order they sit in the source.
    inserts: Vec<Insert>,
}

/// One stretch of characters the read added: where it sits in the source the engine ran, and how
/// many characters it occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Insert {
    line: i32,
    column: i32,
    characters: i32,
}

impl Positions {
    /// The position in the code as WRITTEN that `line` and `column` name in the source the engine
    /// ran, both counted from one the way a diagnostic counts them.
    ///
    /// A position naming a character this read itself added is the interpolated value that
    /// character was added around, which is where the code the caller wrote sits.
    #[must_use]
    pub fn written_at(&self, line: i32, column: i32) -> (i32, i32) {
        let mut added: i32 = 0;
        for insert in &self.inserts {
            if insert.line != line {
                continue;
            }
            if insert.column.saturating_add(insert.characters) <= column {
                added = added.saturating_add(insert.characters);
            } else if insert.column <= column {
                return (line, insert.column.saturating_sub(added).max(1));
            }
        }
        (line, column.saturating_sub(added).max(1))
    }
}

/// Read `code` the way the runtime that RUNS it reads it, on a thread of the sandbox's own and
/// under its bounds.
///
/// The read walks into the code as deeply as the code nests, so it happens on the thread a read
/// of caller-supplied code is given ([`super::READ_THREAD_STACK_BYTES`]) rather than on the
/// engine's own or on the executor serving the request — the one thread in this service sized for
/// the deepest structure a definition can describe. Code carrying no template literal composes no
/// string out of values, so it is answered as written without a read at all; so is code the host
/// did not wait for, which runs as the caller wrote it.
pub async fn interpolated_code(code: String) -> Interpolated {
    if !code.contains(TEMPLATE_MARK) {
        return Interpolated::unchanged(code);
    }
    let read = code.clone();
    match in_sandbox(super::READ_THREAD_STACK_BYTES, move || interpolated(&read)).await {
        Entered::Answered(interpolated) => interpolated,
        Entered::GaveUp(_reason) => Interpolated::unchanged(code),
    }
}

/// Read `code` on THIS thread and answer the source the engine is to run.
///
/// Code the compile could not read is answered as written: what a definition that does not
/// compile is reported with is the engine's own reading of it
/// ([`crate::ops::evaluate_code::appsync_js`]), not this one.
fn interpolated(code: &str) -> Interpolated {
    let Ok(module) = super::read_module(code) else {
        return Interpolated::unchanged(code.to_string());
    };
    interpolated_from(code, &module)
}

/// The same, for a caller that has already built the module from `code`: the read every call that
/// EVALUATES code makes ([`super::Evaluable`]) builds it once and answers this beside the call
/// sites, so one compile serves both.
pub(super) fn interpolated_from(code: &str, module: &Module) -> Interpolated {
    converted(code, &interpolations(code, module))
}

/// Where every value `module` interpolates sits, in the order the values sit in the code.
fn interpolations(code: &str, module: &Module) -> Vec<Range<usize>> {
    let mut walked = Interpolations {
        values: Vec::new(),
        code,
    };
    module.visit_with(&mut walked);
    walked.values
}

/// The source that hands each of `values` to the runtime's conversion, and where the characters
/// that adds sit in it.
///
/// Written in ONE pass over the code, so what is recorded is what was written: the source and the
/// positions cannot drift apart. A stretch the code does not hold where it is stated would leave
/// a call half written, so the whole read answers the code AS WRITTEN instead — the positions the
/// compile states are the code's own, so that is a read this module did not make rather than one
/// it made badly.
fn converted(code: &str, values: &[Range<usize>]) -> Interpolated {
    let mut points: Vec<(usize, &'static str)> = Vec::with_capacity(values.len() * 2);
    for value in values {
        points.push((value.start, CONVERSION_OPENS));
        points.push((value.end, CONVERSION_CLOSES));
    }
    points.sort_by_key(|(at, _)| *at);
    let mut source = String::with_capacity(code.len() + points.len() * CONVERSION_OPENS.len());
    let mut inserts = Vec::with_capacity(points.len());
    let mut written = 0;
    for (at, text) in &points {
        let Some(stretch) = code.get(written..*at) else {
            return Interpolated::unchanged(code.to_string());
        };
        source.push_str(stretch);
        // Where this call's own characters sit in the source being written, which is where the
        // code written after them on that line sits that many characters later.
        let (line, column) = super::position(&source, source.len());
        inserts.push(Insert {
            line,
            column,
            characters: i32::try_from(text.chars().count()).unwrap_or(i32::MAX),
        });
        source.push_str(text);
        written = *at;
    }
    let Some(rest) = code.get(written..) else {
        return Interpolated::unchanged(code.to_string());
    };
    source.push_str(rest);
    Interpolated {
        source,
        positions: Positions { inserts },
    }
}

/// One pass over one module, finding the values it interpolates.
struct Interpolations<'a> {
    /// The values found so far, as the stretches of the code they occupy.
    values: Vec<Range<usize>>,
    /// The code the module was built from, which every position is counted in.
    code: &'a str,
}

impl Visit for Interpolations<'_> {
    // The nodes a definition nests THROUGH, each level of the walk taken onto the HEAP where the
    // thread's own stack runs low — the rule set's own handling of a nested definition
    // (`super::appsync_js_rules`), for the same reason.
    fn visit_expr(&mut self, node: &Expr) {
        ::stacker::maybe_grow(WALK_RED_ZONE, WALK_STACK_GROWTH, || {
            node.visit_children_with(self)
        });
    }

    fn visit_stmt(&mut self, node: &Stmt) {
        ::stacker::maybe_grow(WALK_RED_ZONE, WALK_STACK_GROWTH, || {
            node.visit_children_with(self)
        });
    }

    fn visit_pat(&mut self, node: &Pat) {
        ::stacker::maybe_grow(WALK_RED_ZONE, WALK_STACK_GROWTH, || {
            node.visit_children_with(self)
        });
    }

    fn visit_tpl(&mut self, node: &Tpl) {
        for value in &node.exprs {
            let span = value.span();
            let stretch = super::offset(span.lo)..super::offset(span.hi);
            // A stretch the code does not hold is no value of it: the positions are the
            // compile's, and what is written at them is this module's own reading.
            if stretch.start < stretch.end && self.code.len() >= stretch.end {
                self.values.push(stretch);
            }
        }
        node.visit_children_with(self);
    }

    fn visit_tagged_tpl(&mut self, node: &TaggedTpl) {
        // A TAG is handed the substitution values themselves rather than the text they
        // contribute, so nothing of such a template is converted to a string: its own values are
        // left as written. Both halves are still walked, for a template written INSIDE one.
        node.tag.visit_with(self);
        for value in &node.tpl.exprs {
            value.visit_with(self);
        }
    }
}

/// How little of the walk's own stack may be left before the next level of it is taken on the
/// HEAP instead, and how much is taken at a time ([`WALK_STACK_GROWTH`]) — the rule set's own
/// handling of a nested definition, for the same reason.
const WALK_RED_ZONE: usize = 128 * 1024;
/// See [`WALK_RED_ZONE`].
const WALK_STACK_GROWTH: usize = 2 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    /// The code a case reads, as a resolver's response half writes it.
    fn response(body: &str) -> String {
        format!("export function response(ctx) {{ {body} }}\n")
    }

    #[test]
    fn every_value_a_template_interpolates_is_handed_to_the_conversion() {
        let cases: Vec<(&str, &str, usize)> = vec![
            ("one value", "return `a${x}b`;", 1),
            ("two values", "return `${a}:${b}`;", 2),
            ("a value that is itself a call", "return `${f(1)}`;", 1),
            ("a value carrying an object literal", "return `${ {a: 1} }`;", 1),
            ("a value that is a sequence of expressions", "return `${(a, b)}`;", 1),
            ("a template with no value at all", "return `plain`;", 0),
            ("a backquote inside a string", "return '`${x}`';", 0),
            ("no template at all", "return 'a' + x;", 0),
            ("a template a tag is applied to", "return tag`${x}`;", 0),
            (
                "a template written inside a tagged one",
                "return tag`${ `${x}` }`;",
                1,
            ),
        ];
        for (case, body, expected) in cases {
            let code = response(body);
            let read = interpolated(&code);
            let calls = read.source.matches(CONVERSION_OPENS).count();
            assert_eq!(
                calls, expected,
                "case {case:?}: expected {expected} converted values, got {calls} in {:?}",
                read.source
            );
        }
    }

    #[test]
    fn a_position_in_the_read_source_is_reported_where_the_code_was_written() {
        let code = response("const text = `${a}${b}`; return util.error(text);");
        let read = interpolated(&code);
        let written = |needle: &str, source: &str| {
            let at = source.find(needle).expect("the source carries the call");
            i32::try_from(source[..at].chars().count() + 1).expect("a column")
        };
        // The call written AFTER the conversions on that line sits that many characters later in
        // the source the engine runs, and is reported at the column the code was written at.
        let in_source = written("util.error", &read.source);
        let in_code = written("util.error", &code);
        assert!(
            in_source > in_code,
            "case {:?}: the read source holds the call later than the code, got {in_source} and {in_code}",
            "a call after an interpolation"
        );
        assert_eq!(
            read.positions.written_at(1, in_source),
            (1, in_code),
            "case {:?}: expected the column the code was written at, got {:?}",
            "a call after an interpolation",
            read.positions.written_at(1, in_source)
        );
        // A position BEFORE every conversion of the line names the same column in both.
        let opens = written("const", &read.source);
        assert_eq!(
            read.positions.written_at(1, opens),
            (1, written("const", &code)),
            "case {:?}: a position before the first conversion is unmoved",
            "a declaration before an interpolation"
        );
    }

    #[test]
    fn code_with_no_template_is_answered_as_written() {
        let code = response("return 'a' + 'b';");
        let read = interpolated(&code);
        assert_eq!(
            read.source, code,
            "case {:?}: expected the code as written, got {:?}",
            "no template at all", read.source
        );
        assert_eq!(
            read.positions.written_at(3, 7),
            (3, 7),
            "case {:?}: expected the position as stated",
            "no template at all"
        );
    }
}
