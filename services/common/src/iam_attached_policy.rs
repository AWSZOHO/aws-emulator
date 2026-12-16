// SPDX-License-Identifier: CC0-1.0

//! The ONE document a service reports for an IAM resource-based policy ATTACHED to one of
//! its resources: the text the caller submitted, PARSED and settled into the forms that
//! service's policy engine holds its elements in.
//!
//! A service whose write and whose read answer with the same stored document in two
//! DIFFERENT layouts cannot be echoing the caller's bytes: it parses the document and
//! serializes it again. What it reports is therefore the parsed document, and every spelling
//! the policy language admits for an element comes back in the ONE form the parsed document
//! holds that element in:
//!
//! * `Statement` holds the LIST of statements the language reads it as, so a document that
//!   wrote its single statement as the statement object alone is reported as the one-element
//!   list of it;
//! * a statement that names NO resource — neither `Resource` nor its complement
//!   `NotResource` — is scoped to the resource the policy is ATTACHED to, that being the
//!   implicit resource of a resource-based policy, and is reported carrying that resource as
//!   its `Resource`, written where the language orders the element: after the actions the
//!   statement names and before the condition it holds them under;
//! * a `Principal`/`NotPrincipal` written as the bare string the language admits is reported
//!   as the typed object that string stands for ([`ACCOUNT_PRINCIPAL_TYPE`]);
//! * an element the language types as "a string or an array of strings"
//!   ([`STRING_OR_ARRAY_ELEMENTS`]) holding exactly one value is reported as that value
//!   alone;
//! * every value inside a statement's `Condition` is reported as a string, which is what the
//!   language defines a condition's values as.
//!
//! Its elements are written in the order the policy language states them
//! ([`super::iam_policy::POLICY_ELEMENTS`], [`super::iam_policy::STATEMENT_ELEMENTS`], both
//! in the policy reference's own order), which is the order the recorded documents of the
//! services that report one are written in — a re-serialization writes the elements of the
//! document it parsed, not the bytes it was handed. Beyond that the caller's document stays
//! the caller's: the number of statements, the values of every element and the text of every
//! string all survive. What a re-serialization does NOT keep, deliberately, is the SPELLING
//! of a token the parse settles: an escape is written as the character it names and a number
//! as the parsed value, because what is reported here is the parsed document rather than the
//! submitted text. A service whose recorded reads show the caller's own spellings is
//! reporting its bytes re-laid-out, and takes [`super::iam_policy::canonical_document`]
//! instead; one that re-orders those bytes without parsing them states the same two element
//! orders over the submitted text (the IAM service's own `policy_element_order`), so the two
//! readings must stay in step.
//!
//! The two LAYOUTS the same settled document is reported in differ in the whitespace between
//! its tokens and in nothing else, so [`attached_document`] settles once and renders both: a
//! WRITE reports [`AttachedDocument::minified`], with no whitespace between the tokens at
//! all, and a READ reports [`AttachedDocument::indented`], the one indented layout an
//! attached policy is reported in ([`super::iam_policy::canonical_document`]) — which is why
//! that layout lives there and only the settling lives here.
//!
//! Whether the text is a policy AT ALL is [`super::iam_policy`]'s reading, and it runs
//! first: text this cannot parse is handed back as it came, because this is a rendering and
//! not a validation.

use ::serde_json::{Map, Value};

use super::iam_policy::REQUIRED_POLICY_ELEMENT as STATEMENT_ELEMENT;
use super::iam_policy::{CONDITION_ELEMENT, POLICY_ELEMENTS, STATEMENT_ELEMENTS};
use super::iam_policy_principals::{PRINCIPAL_STATEMENT_ELEMENTS, PRINCIPAL_TYPES};
use super::iam_policy_rendering::STRING_OR_ARRAY_ELEMENTS;

/// The principal TYPE a principal written as a bare string stands for: the policy language
/// keys an account, a user and a role principal under the FIRST of the types it defines
/// ([`PRINCIPAL_TYPES`]), which is the type the untyped shorthand names.
pub const ACCOUNT_PRINCIPAL_TYPE: &str = PRINCIPAL_TYPES[0];

/// The elements a statement names the resources its grant applies to under. A statement
/// carrying NEITHER names no resource of its own, and so is the one the attached resource is
/// written into.
const RESOURCE_ELEMENTS: [&str; 2] = ["Resource", "NotResource"];

/// The element the resource a policy is attached to is written as.
const RESOURCE_ELEMENT: &str = RESOURCE_ELEMENTS[0];

/// The document a service reports on the WRITE that attached it: the settled document (see
/// the module docs) written MINIFIED — no whitespace between its JSON tokens at all, so no
/// space after a `:` and none after a `,`.
///
/// `attached_to` is the resource the policy is attached to, which is what a statement naming
/// no resource of its own is scoped to. Text that is not JSON is returned as it came.
///
/// The rendering is a FIXED POINT: settling what was settled changes nothing, so a client
/// that puts back the document it was reported sees the same text again.
fn minified_attached_document(document: &str, attached_to: &str) -> String {
    let Some(settled) = settled(document, attached_to) else {
        return document.to_string();
    };
    let mut written = String::with_capacity(document.len());
    write_value(&settled, Scope::Document, &mut written);
    written
}

/// ONE attached policy document in the two layouts the operations of the service holding it
/// report it in — the write's and the read's — which differ in the whitespace between the
/// document's tokens and in nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachedDocument {
    /// What the WRITE that attached the document reports: no whitespace between its tokens at
    /// all, so no space after a `:` and none after a `,`.
    pub minified: String,
    /// What a READ of the attached policy reports: the same document in the one indented
    /// layout an attached policy is reported in
    /// ([`super::iam_policy::canonical_document`]).
    pub indented: String,
}

/// `document` settled as the module docs state, in both layouts.
///
/// `attached_to` is the resource the policy is attached to, which is what a statement naming
/// no resource of its own is scoped to. Text that is not JSON is rendered as it came, this
/// being a rendering and not a validation.
///
/// The document is settled ONCE and laid out twice, so the two renderings cannot disagree
/// about the document; and each is a FIXED POINT, so a client that puts back either of them
/// is answered the same pair again.
#[must_use]
pub fn attached_document(document: &str, attached_to: &str) -> AttachedDocument {
    let minified = minified_attached_document(document, attached_to);
    let indented = super::iam_policy::canonical_document(&minified);
    AttachedDocument { minified, indented }
}

/// The parsed document with every element settled into the form a policy engine holds it in,
/// or `None` for text that is not JSON at all.
fn settled(document: &str, attached_to: &str) -> Option<Value> {
    let mut parsed: Value = ::serde_json::from_str(document).ok()?;
    let elements = parsed.as_object_mut()?;
    // The statements are a LIST however the document wrote them: "either one statement object
    // or an array of them" is what the language reads under this element.
    if let Some(statements) = elements.get(STATEMENT_ELEMENT) {
        let written = match statements {
            Value::Array(many) => many.clone(),
            one => vec![one.clone()],
        };
        let settled = written
            .iter()
            .map(|statement| settled_statement(statement, attached_to))
            .collect();
        // Where the element is written is the writing order's business, not this one's.
        elements.insert(STATEMENT_ELEMENT.to_string(), Value::Array(settled));
    }
    Some(parsed)
}

/// One statement with its elements settled, and with the attached resource written in where
/// the statement names no resource of its own.
fn settled_statement(statement: &Value, attached_to: &str) -> Value {
    let Some(elements) = statement.as_object() else {
        return statement.clone();
    };
    let mut settled: Map<String, Value> = elements
        .iter()
        .map(|(element, value)| (element.clone(), settled_element(element, value)))
        .collect();
    if !elements
        .keys()
        .any(|element| RESOURCE_ELEMENTS.contains(&element.as_str()))
    {
        settled.insert(
            RESOURCE_ELEMENT.to_string(),
            Value::String(attached_to.to_string()),
        );
    }
    Value::Object(settled)
}

/// Where in a document the walk that writes it out is: which elements the policy language
/// defines there, and so the order their member names are written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// The document's own elements ([`POLICY_ELEMENTS`]).
    Document,
    /// One statement's elements ([`STATEMENT_ELEMENTS`]).
    Statement,
    /// Anything the language defines no element order for — a condition block, the types a
    /// principal is keyed by, an element's own value — which `serde_json` writes whole.
    Inner,
}

impl Scope {
    /// The element names this scope defines, in the order the policy reference states them.
    fn element_order(self) -> &'static [&'static str] {
        match self {
            Self::Document => &POLICY_ELEMENTS,
            Self::Statement => &STATEMENT_ELEMENTS,
            Self::Inner => &[],
        }
    }

    /// The scope the value of the member `element` is written in: the statements a document's
    /// `Statement` element holds are statements, and nothing else opens a scope of its own.
    fn inside(self, element: &str) -> Self {
        match (self, element) {
            (Self::Document, STATEMENT_ELEMENT) => Self::Statement,
            _ => Self::Inner,
        }
    }
}

/// Write one value of the settled document, minified.
///
/// Every TOKEN here is `serde_json`'s own — a value the language orders no elements inside is
/// written whole by it, and so are every string literal and every number. What this walk adds
/// is the ORDER of the elements at the two levels the policy language names elements for,
/// which cannot be asked of a serializer: the parsed document holds an object's members under
/// a map that does not keep the order they were written in, so the order has to be stated.
///
/// It recurses once per level of the PARSED document, whose nesting the JSON parser that
/// produced it has already bounded, so a caller-supplied run of opening brackets never
/// reaches this.
fn write_value(value: &Value, scope: Scope, written: &mut String) {
    match (scope, value) {
        (Scope::Document | Scope::Statement, Value::Object(members)) => {
            written.push('{');
            for (index, (element, member)) in ordered_members(members, scope).enumerate() {
                if index > 0 {
                    written.push(',');
                }
                written.push_str(&Value::String(element.clone()).to_string());
                written.push(':');
                write_value(member, scope.inside(element), written);
            }
            written.push('}');
        }
        // The statements a document's `Statement` element holds are each a statement.
        (Scope::Statement, Value::Array(statements)) => {
            written.push('[');
            for (index, statement) in statements.iter().enumerate() {
                if index > 0 {
                    written.push(',');
                }
                write_value(statement, scope, written);
            }
            written.push(']');
        }
        (_, whole) => written.push_str(&whole.to_string()),
    }
}

/// An object's members in writing order: the elements `scope` defines, in the policy
/// reference's order and only where the object carries them, then every other member the
/// object holds.
fn ordered_members(
    members: &Map<String, Value>,
    scope: Scope,
) -> impl Iterator<Item = (&String, &Value)> {
    let order = scope.element_order();
    let defined = order
        .iter()
        .filter_map(move |element| members.get_key_value(*element));
    let rest = members
        .iter()
        .filter(move |(element, _)| !order.contains(&element.as_str()));
    defined.chain(rest)
}

/// One element's value, settled: a principal in its typed form, a condition's values as the
/// strings the language defines them as, a one-value list as that value alone, and anything
/// else as the caller wrote it.
fn settled_element(element: &str, value: &Value) -> Value {
    if PRINCIPAL_STATEMENT_ELEMENTS.contains(&element) {
        return settled_principal(value);
    }
    if element == CONDITION_ELEMENT {
        return settled_condition(value);
    }
    if STRING_OR_ARRAY_ELEMENTS.contains(&element) {
        return collapsed(value);
    }
    value.clone()
}

/// A principal element in the form the parsed document holds it: the bare string the
/// language admits (and the one-value list that says the same) stands for the typed object
/// keyed by [`ACCOUNT_PRINCIPAL_TYPE`], and a typed object keeps its types, each type's
/// one-value list written as that value alone.
fn settled_principal(value: &Value) -> Value {
    match collapsed(value) {
        Value::String(named) => {
            let mut typed = Map::new();
            typed.insert(ACCOUNT_PRINCIPAL_TYPE.to_string(), Value::String(named));
            Value::Object(typed)
        }
        Value::Object(types) => Value::Object(
            types
                .iter()
                .map(|(kind, named)| (kind.clone(), collapsed(named)))
                .collect(),
        ),
        other => other,
    }
}

/// A statement's condition block with every value written as the string the policy language
/// defines a condition's values as.
fn settled_condition(value: &Value) -> Value {
    let Value::Object(comparisons) = value else {
        return value.clone();
    };
    Value::Object(
        comparisons
            .iter()
            .map(|(operator, keyed)| {
                let settled = match keyed {
                    Value::Object(keys) => Value::Object(
                        keys.iter()
                            .map(|(key, values)| (key.clone(), condition_values(values)))
                            .collect(),
                    ),
                    other => other.clone(),
                };
                (operator.clone(), settled)
            })
            .collect(),
    )
}

/// One condition key's values: each written as its string form, and a one-value list of them
/// written as that value alone, like any other value list.
fn condition_values(values: &Value) -> Value {
    let written = match values {
        Value::Array(many) => Value::Array(many.iter().map(condition_value).collect()),
        one => condition_value(one),
    };
    collapsed(&written)
}

/// One condition value as the string the policy language defines a condition's values as: a
/// number and a boolean name the same value in their string form. `null` is left as it was
/// written, the language giving it no string form.
fn condition_value(value: &Value) -> Value {
    match value {
        Value::Bool(flag) => Value::String(flag.to_string()),
        Value::Number(number) => Value::String(number.to_string()),
        other => other.clone(),
    }
}

/// A value list holding exactly one string, written as that string alone; every other value
/// as it was written.
fn collapsed(value: &Value) -> Value {
    match value {
        Value::Array(many) => match many.as_slice() {
            [Value::String(one)] => Value::String(one.clone()),
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The resource every document below is attached to — the implicit resource of a
    /// statement that names none of its own.
    const ATTACHED_TO: &str = "arn:aws:svc:us-east-1:000000000000:thing/one";

    #[test]
    fn every_element_is_reported_in_the_form_the_parsed_document_holds_it() {
        // The rows differ along what the settling generalises over: which element carries a
        // spelling the language admits beside the settled one (`Statement` as an object, a
        // bare-string principal, a one-value list, a condition value written as another JSON
        // type), which principal type is named, whether the statement names a resource at all
        // and by which of the two elements, the number of statements, the whitespace the
        // document was submitted with, and a member of an element's NAME inside a condition
        // block, where it keys no element.
        let rows: [(&str, String, String); 12] = [
            (
                "a principal written as the bare string the language admits",
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":\"*\",\"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"AWS\":\"*\"},\"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
            ),
            (
                "the same principal as the one-value list that says the same thing",
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":[\"*\"],\"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"AWS\":\"*\"},\"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
            ),
            (
                "a principal already written as the typed object the shorthand stands for",
                "{\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"},\
                 \"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
                "{\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"},\
                 \"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
            ),
            (
                "a principal naming another type, whose one-value list collapses too",
                "{\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"Service\":[\"svc.amazonaws.com\"]},\
                 \"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
                "{\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"Service\":\"svc.amazonaws.com\"},\
                 \"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
            ),
            (
                "a statement that names no resource, which the attached one is written into",
                "{\"Statement\":[{\"Effect\":\"Deny\",\"Principal\":\"*\",\
                 \"Action\":\"svc:DoThing\"}]}"
                    .to_string(),
                format!(
                    "{{\"Statement\":[{{\"Effect\":\"Deny\",\"Principal\":{{\"AWS\":\"*\"}},\
                     \"Action\":\"svc:DoThing\",\"Resource\":\"{ATTACHED_TO}\"}}]}}"
                ),
            ),
            (
                "the same statement with a condition, before which the resource is written",
                "{\"Statement\":[{\"Sid\":\"One\",\"Effect\":\"Deny\",\"Principal\":\"*\",\
                 \"Action\":\"svc:DoThing\",\
                 \"Condition\":{\"StringEquals\":{\"svc:Tag\":\"red\"}}}]}"
                    .to_string(),
                format!(
                    "{{\"Statement\":[{{\"Sid\":\"One\",\"Effect\":\"Deny\",\
                     \"Principal\":{{\"AWS\":\"*\"}},\"Action\":\"svc:DoThing\",\
                     \"Resource\":\"{ATTACHED_TO}\",\
                     \"Condition\":{{\"StringEquals\":{{\"svc:Tag\":\"red\"}}}}}}]}}"
                ),
            ),
            (
                "a statement naming resources by the complement element, which names its own",
                "{\"Statement\":[{\"Effect\":\"Deny\",\"Principal\":\"*\",\
                 \"Action\":\"svc:DoThing\",\"NotResource\":[\"arn:aws:svc:::other\"]}]}"
                    .to_string(),
                "{\"Statement\":[{\"Effect\":\"Deny\",\"Principal\":{\"AWS\":\"*\"},\
                 \"Action\":\"svc:DoThing\",\"NotResource\":\"arn:aws:svc:::other\"}]}"
                    .to_string(),
            ),
            (
                "one statement written as the object the language reads as a list of one",
                "{\"Version\":\"2012-10-17\",\"Statement\":{\"Effect\":\"Allow\",\
                 \"Principal\":\"*\",\"Action\":\"svc:DoThing\",\"Resource\":\"*\"}}"
                    .to_string(),
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"AWS\":\"*\"},\"Action\":\"svc:DoThing\",\"Resource\":\"*\"}]}"
                    .to_string(),
            ),
            (
                "two statements, one of which names no resource",
                "{\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":\"*\",\
                 \"Action\":[\"svc:A\"],\"Resource\":\"*\"},{\"Effect\":\"Deny\",\
                 \"NotPrincipal\":\"*\",\"Action\":[\"svc:A\",\"svc:B\"]}]}"
                    .to_string(),
                format!(
                    "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":{{\"AWS\":\"*\"}},\
                     \"Action\":\"svc:A\",\"Resource\":\"*\"}},{{\"Effect\":\"Deny\",\
                     \"NotPrincipal\":{{\"AWS\":\"*\"}},\"Action\":[\"svc:A\",\"svc:B\"],\
                     \"Resource\":\"{ATTACHED_TO}\"}}]}}"
                ),
            ),
            (
                "a condition value written as the JSON boolean naming it, in a list of one",
                "{\"Statement\":[{\"Effect\":\"Deny\",\"Principal\":\"*\",\
                 \"Action\":\"svc:A\",\"Resource\":\"*\",\
                 \"Condition\":{\"Bool\":{\"aws:SecureTransport\":[false]},\
                 \"NumericLessThan\":{\"svc:Count\":3}}}]}"
                    .to_string(),
                "{\"Statement\":[{\"Effect\":\"Deny\",\"Principal\":{\"AWS\":\"*\"},\
                 \"Action\":\"svc:A\",\"Resource\":\"*\",\
                 \"Condition\":{\"Bool\":{\"aws:SecureTransport\":\"false\"},\
                 \"NumericLessThan\":{\"svc:Count\":\"3\"}}}]}"
                    .to_string(),
            ),
            (
                "a condition key spelled like an element, which keys no element",
                "{\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":\"*\",\
                 \"Action\":\"svc:A\",\"Resource\":\"*\",\
                 \"Condition\":{\"StringEquals\":{\"Principal\":\"Statement\"}}}]}"
                    .to_string(),
                "{\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":{\"AWS\":\"*\"},\
                 \"Action\":\"svc:A\",\"Resource\":\"*\",\
                 \"Condition\":{\"StringEquals\":{\"Principal\":\"Statement\"}}}]}"
                    .to_string(),
            ),
            (
                "the same document submitted with whitespace of the caller's own",
                "{\n    \"Statement\" : [\n        {\n            \"Effect\": \"Allow\",\n\
                 \"Principal\": \"*\",\n            \"Action\": \"svc:A\",\n            \
                 \"Resource\": \"*\"\n        }\n    ]\n}"
                    .to_string(),
                "{\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":{\"AWS\":\"*\"},\
                 \"Action\":\"svc:A\",\"Resource\":\"*\"}]}"
                    .to_string(),
            ),
        ];

        for (case, submitted, expected) in rows {
            let reported = attached_document(&submitted, ATTACHED_TO);
            let AttachedDocument { minified, indented } = &reported;
            assert_eq!(
                *minified, expected,
                "case {case:?}: expected the minified document {expected:?}, got {minified:?}"
            );
            // Settling what was settled changes nothing, in either layout, so a client that
            // puts back what it was reported sees no drift.
            assert_eq!(
                attached_document(minified, ATTACHED_TO),
                reported,
                "case {case:?}: expected re-rendering the minified document to change nothing"
            );
            assert_eq!(
                attached_document(indented, ATTACHED_TO),
                reported,
                "case {case:?}: expected re-rendering the indented document to change nothing"
            );
            // The two layouts are ONE document: both parse to the same value, and only the
            // whitespace between the tokens tells them apart.
            let read: Value = ::serde_json::from_str(indented)
                .unwrap_or_else(|error| panic!("case {case:?}: the rendering is JSON: {error}"));
            let written: Value = ::serde_json::from_str(minified)
                .unwrap_or_else(|error| panic!("case {case:?}: the rendering is JSON: {error}"));
            assert_eq!(
                written, read,
                "case {case:?}: expected one document in two layouts, got {minified:?} and \
                 {indented:?}"
            );
            assert!(
                !minified.contains('\n') && !minified.contains(": ") && !minified.contains(", "),
                "case {case:?}: expected no whitespace between the minified tokens, got \
                 {minified:?}"
            );
        }
    }

    #[test]
    fn the_read_reports_the_settled_document_in_the_indented_layout() {
        // The layout, token for token: each member of an object on its own line, two spaces
        // per enclosing object, a space on BOTH sides of the key/value colon, an array inline
        // so the statement list reads `[ {` … `} ]`, and the typed principal nested inside
        // the statement. The rows differ along the spelling the SAME document was submitted
        // in: minified with the shorthand principal and no resource, the caller's own
        // indentation, and the statement written as the object the language reads as a list.
        let expected = [
            "{",
            "  \"Version\" : \"2012-10-17\",",
            "  \"Statement\" : [ {",
            "    \"Sid\" : \"DenyUnlessTagged\",",
            "    \"Effect\" : \"Deny\",",
            "    \"Principal\" : {",
            "      \"AWS\" : \"*\"",
            "    },",
            "    \"Action\" : \"svc:DoThing\",",
            "    \"Resource\" : \"arn:aws:svc:us-east-1:000000000000:thing/one\",",
            "    \"Condition\" : {",
            "      \"StringEquals\" : {",
            "        \"svc:Tag\" : \"red\"",
            "      }",
            "    }",
            "  } ]",
            "}",
        ]
        .join("\n");
        let statement = "\"Sid\":\"DenyUnlessTagged\",\"Effect\":\"Deny\",\"Principal\":\"*\",\
                         \"Action\":\"svc:DoThing\",\
                         \"Condition\":{\"StringEquals\":{\"svc:Tag\":\"red\"}}";
        let rows: [(&str, String); 3] = [
            (
                "the minified document carrying the shorthand principal",
                format!("{{\"Version\":\"2012-10-17\",\"Statement\":[{{{statement}}}]}}"),
            ),
            (
                "the same document the caller indented four spaces",
                format!(
                    "{{\n    \"Version\": \"2012-10-17\",\n    \"Statement\": [\n        \
                     {{{statement}}}\n    ]\n}}"
                ),
            ),
            (
                "the statement written as the object the language reads as a list of one",
                format!("{{\"Version\":\"2012-10-17\",\"Statement\":{{{statement}}}}}"),
            ),
        ];

        for (case, submitted) in rows {
            let actual = attached_document(&submitted, ATTACHED_TO).indented;
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the indented rendering {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn text_that_is_not_a_json_document_is_handed_back_as_it_came() {
        // A rendering, not a validation: whether the text is a policy at all is the policy
        // grammar's reading, which runs before this.
        for (case, submitted) in [
            ("text that is not JSON at all", "this is not a policy"),
            ("a JSON scalar", "5"),
            ("a JSON array", "[{\"Effect\":\"Allow\"}]"),
            ("a truncated document", "{\"Statement\":["),
        ] {
            assert_eq!(
                attached_document(submitted, ATTACHED_TO).minified,
                submitted,
                "case {case:?}: expected the text as it came"
            );
        }
    }
}
