// SPDX-License-Identifier: CC0-1.0

//! Validating a metadata record's `properties` against the columns of the dataset it is
//! being put into.
//!
//! `Item$properties` / `User$properties` / `Action$properties` are each "a string map of
//! <entity>-specific metadata" whose "keys use camel case names that match the fields in
//! the schema for the <...> dataset" (`smithy_query(query="doc", shape="User",
//! member="properties")`), so a record's properties are the dataset's own COLUMNS written
//! in another spelling — which is what makes them checkable at all: the dataset's schema
//! says which columns exist, which of them a record must carry and what each one holds.
//! A record that does not fit those columns is not a record of this dataset, and Amazon
//! Personalize refuses the batch as the input fault it is (`InvalidInputException`, 400)
//! rather than admitting a row no import would ever have admitted.
//!
//! The schema is the Avro record document the control plane holds for the dataset
//! ([`super::Dataset::schema`]); this service never mints one. Two rules are read off it,
//! both stated per column and both reported with the same sentence class
//! ([`SCHEMA_VALIDATION_PREFIX`]):
//!
//! * a column whose declared type does not admit `null` must have a value in every
//!   record — a column declared as a union with `"null"` is the optional one;
//! * a value a record does carry must be one the column's declared Avro type holds — the
//!   JSON type that Avro type is written as, and equally the JSON STRING that spells a
//!   value of it, since a record's metadata is documented as a string map whose numeric
//!   fields are written quoted ([`type_admits`]).
//!
//! ONE column is exempt from the first rule, because no `properties` map carries it: the
//! column named by the one member the record being put carries its identifier in
//! ([`super::MetadataKind::record_id_member`] — `itemId` for an item, `userId` for a user,
//! `actionId` for an action), which Amazon Personalize fills from that member rather than
//! from the properties, so leaving it out of a properties map is not leaving it unset.
//! Nothing else is exempt: a metadata record carries no member but its own id and its
//! `properties`, so every other column of the dataset — whatever it is NAMED, a column
//! named after ANOTHER kind's identifier and the keywords an event's properties map
//! reserves included ([`super::RESERVED_PROPERTY_KEYS`], documented on `Event$properties` /
//! `ActionInteraction$properties` because an EVENT carries those fields as its own
//! members) — can only be filled from the properties map, and is read off the schema by
//! both rules like any other.
//!
//! The exemption is from the FIRST rule only. A record that does write a key naming its
//! own identifier column states a value OF that column, and the second rule is asked of
//! every value a record carries, so that value is type-checked like any other.
//!
//! Both rules are asked of the COLUMN, so they are asked about every key of the map that
//! names it: a key and the schema field it names are two spellings of one name
//! ([`super::names_same_field`]), and a free-form JSON map may spell one column's name more
//! than once, so a column can have several values in one record and each of them is a value
//! of that column.
//!
//! A column whose declared type this module cannot judge is not judged: the point is to
//! refuse what certainly does not fit, never to invent a constraint the document does not
//! state. That covers both ways a declared type can be unjudgeable — an Avro type NAME
//! this module does not match on, and a `type` member it cannot read a name off at all
//! ([`DeclaredType::Unreadable`]) — so such a column is neither required of a record nor
//! checked against the value one carries for it.

use serde_json::Value;

use super::{field_characters, names_same_field};

/// How Amazon Personalize opens the sentence it refuses a record that does not fit its
/// dataset's schema with. The whole class reads
/// `Schema validation failed with <column>: <what is wrong with it>`, where `<column>` is
/// the field's name in the one normal form both of its spellings fold to
/// ([`column_in_message`]) — so the sentence states the column and never a value from the
/// record (every `properties` member is `@sensitive`).
pub const SCHEMA_VALIDATION_PREFIX: &str = "Schema validation failed with ";

/// What a record missing a value for a column its schema requires is refused with.
pub fn missing_required_attribute_message(column: &str) -> String {
    format!(
        "{SCHEMA_VALIDATION_PREFIX}{}: missing required attribute",
        column_in_message(column)
    )
}

/// What a value whose JSON type the column's declared type does not hold is refused with.
pub fn property_type_mismatch_message(column: &str) -> String {
    format!(
        "{SCHEMA_VALIDATION_PREFIX}{}: type mismatch",
        column_in_message(column)
    )
}

/// A column's name as a refusal states it: the one normal form the schema's spelling
/// (`MEMBER_SINCE`) and the properties key's (`memberSince`) both fold to
/// ([`field_characters`]), lower-cased and without the word separators. The two spellings
/// are two renderings of one name, so the refusal states that name once instead of
/// echoing whichever rendering the request happened to use.
pub fn column_in_message(column: &str) -> String {
    field_characters(column).collect()
}

/// One type a schema field declares: the Avro type name, when the document states it in a
/// form this module can read one off, and [`DeclaredType::Unreadable`] for a `type` member
/// — or one branch of a union — it cannot.
///
/// The unreadable case is kept rather than dropped because dropping it would turn "this
/// module cannot say" into "nothing fits": a column left with no declared type at all
/// would admit neither an absent value nor a present one, and so refuse every record of
/// the dataset for a rule the document never stated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclaredType {
    /// An Avro type the document names, whether or not [`type_admits`] matches on it.
    Named(String),
    /// A `type` member this module could not read a name off: absent, a number, a boolean,
    /// a null, an empty union, or a nested type object carrying no `type` of its own.
    Unreadable,
}

impl DeclaredType {
    /// Whether this declared type admits no value: the Avro `null` does, and a type this
    /// module could not read is left unjudged rather than made to require one.
    fn admits_null(&self) -> bool {
        match self {
            DeclaredType::Named(name) => name == "null",
            DeclaredType::Unreadable => true,
        }
    }

    /// Whether this declared type holds the value `value` states ([`type_admits`]); a type
    /// this module could not read is left unjudged rather than made to refuse every value.
    fn admits(&self, value: &Value) -> bool {
        match self {
            DeclaredType::Named(name) => type_admits(name, value),
            DeclaredType::Unreadable => true,
        }
    }
}

/// One column of a dataset schema: the field's name as the document declares it, and the
/// Avro types it admits (a union is flattened, so `["null","string"]` is two).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaColumn {
    pub name: String,
    pub types: Vec<DeclaredType>,
}

impl SchemaColumn {
    /// Whether the column admits no value — an Avro union that includes `"null"`, which is
    /// how a Personalize schema declares a column a record need not carry, or a declared
    /// type this module cannot read, which states no requirement at all.
    pub fn admits_null(&self) -> bool {
        self.types.iter().any(DeclaredType::admits_null)
    }

    /// Whether `value` states a value one of this column's declared type(s) holds.
    pub fn admits(&self, value: &Value) -> bool {
        self.types.iter().any(|declared| declared.admits(value))
    }
}

/// Whether the Avro type `declared` holds the value `value` states.
///
/// The Avro primitive names a Personalize schema declares its fields with, each matched to
/// the value the record writes for it: a whole number within the type's own range for the
/// two integer types (`int` is 32-bit and `long` 64-bit, both signed), any number for the
/// two floating-point ones, a JSON string for `string` and a boolean for `boolean`.
///
/// A value of any of those types may be written as a JSON STRING, because that is the form
/// the member documents: a record's metadata is "a string map ... Each element in the map
/// consists of a key-value pair. For example, `{"value": "100"}` ... the `value` matches
/// the 'VALUE' field defined in the Actions schema" (`smithy_query(query="doc",
/// shape="Action", member="properties")`, and the same on `Item$properties` /
/// `User$properties`). A field the schema declares numeric is therefore written `"100"`
/// just as readily as `100`, exactly as the column's value is written as text in the
/// bulk-import file the same schema describes, so the string that SPELLS a value of the
/// declared type is a value of it. What the string spells still has to be such a value:
/// a string spelling no number at all states nothing the column holds.
///
/// Any other declared type — a nested record, an Avro type this emulator cannot judge — is
/// left unchecked rather than refused, so no record is rejected for a rule the document
/// does not state.
fn type_admits(declared: &str, value: &Value) -> bool {
    match declared {
        "null" => value.is_null(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean() || spells(value, |text| text.parse::<bool>().is_ok()),
        "int" => {
            value
                .as_i64()
                .is_some_and(|number| i32::try_from(number).is_ok())
                || spells(value, |text| text.parse::<i32>().is_ok())
        }
        "long" => value.is_i64() || spells(value, |text| text.parse::<i64>().is_ok()),
        "float" | "double" => {
            value.is_number() || spells(value, |text| text.parse::<f64>().is_ok_and(f64::is_finite))
        }
        _ => true,
    }
}

/// Whether `value` is written as a JSON string whose text `spelled` accepts — the string
/// form of a column's value, read with the same parser the type it is declared as is read
/// with elsewhere.
///
/// A value of any other JSON type spells nothing: this asks only what a STRING states, and
/// each caller has already asked what its own JSON type states.
fn spells(value: &Value, spelled: impl Fn(&str) -> bool) -> bool {
    value.as_str().is_some_and(spelled)
}

/// The columns `schema_document` declares, in the order it declares them.
///
/// The document is the Avro record a dataset's schema is written as, parsed with
/// `serde_json` rather than by hand: its `fields` are the dataset's columns, and a field's
/// `type` is either one type name, a union of them, or a nested object naming one. A
/// document that is not such a record declares no columns, so it constrains nothing.
pub fn schema_columns(schema_document: &str) -> Vec<SchemaColumn> {
    let Ok(parsed) = serde_json::from_str::<Value>(schema_document) else {
        return Vec::new();
    };
    let Some(fields) = parsed.get("fields").and_then(Value::as_array) else {
        return Vec::new();
    };
    fields
        .iter()
        .filter_map(|field| {
            let name = field.get("name").and_then(Value::as_str)?;
            Some(SchemaColumn {
                name: name.to_string(),
                types: declared_types(field.get("type")),
            })
        })
        .collect()
}

/// The types a field's `type` member declares, flattened: one name, the types of a union,
/// or the type a nested type object carries.
///
/// Never empty: a member this module cannot read a name off declares
/// [`DeclaredType::Unreadable`], so the column carries "this module cannot say" instead of
/// carrying nothing — which is what keeps it unjudged rather than unsatisfiable.
fn declared_types(declared: Option<&Value>) -> Vec<DeclaredType> {
    let declared = match declared {
        Some(Value::String(name)) => vec![DeclaredType::Named(name.clone())],
        Some(Value::Array(members)) => members
            .iter()
            .flat_map(|member| declared_types(Some(member)))
            .collect(),
        Some(Value::Object(object)) => declared_types(object.get("type")),
        _ => vec![DeclaredType::Unreadable],
    };
    if declared.is_empty() {
        // An empty union names no type, so it states no rule either.
        vec![DeclaredType::Unreadable]
    } else {
        declared
    }
}

/// Validate one record's `properties` against `columns`, the columns of the dataset it is
/// being put into ([`schema_columns`]). `Ok(())` when the record fits; otherwise the
/// sentence the caller's `InvalidInputException` carries.
///
/// `properties` is the parsed object the record submitted, or `None` for a record that
/// sent none at all — which is a record carrying no column, not a record exempt from the
/// schema. An empty column list constrains nothing, and neither does a column whose
/// declared type this module cannot read ([`DeclaredType::Unreadable`]): both of its rules
/// are read off the declared type, so a column that declares none states neither.
///
/// `record_id_member` is the ONE member the record being put carries its identifier in
/// ([`super::MetadataKind::record_id_member`]): the column that member names is the only
/// one the required-value rule does not ask of the properties map, because the service
/// fills it from the member instead. Every other column — a column named after another
/// kind's identifier included, since this record carries no such member — is asked for,
/// and even that one column is type-checked against a value the record does write for it.
///
/// The columns are walked in the order the document declared them, so a record breaking
/// two rules is always reported for the same one: the first column of the dataset it does
/// not fit.
///
/// EVERY value the record carries for a column is judged, not one of them. A key and the
/// field it names are two spellings of ONE name ([`names_same_field`]), while a
/// `properties` map is free-form JSON, so a record may write one column's name more than
/// once (`MEMBER_SINCE` beside `memberSince`): each of those keys names that one column,
/// so each of their values is a value OF it and each has to fit it. Judging one of them
/// would leave the others stored — and readable, since a reader matches a stored key to a
/// column by the same correspondence — without ever being checked against the column they
/// name, and which one got judged would be decided by the order the map holds its keys in.
pub fn validate_properties(
    columns: &[SchemaColumn],
    record_id_member: &str,
    properties: Option<&Value>,
) -> Result<(), String> {
    for column in columns {
        // The required-value rule, asked of this column: a column whose declared type
        // admits no null needs a value, unless it is the one column the record states
        // outside its properties.
        let requires_a_value = !column.admits_null()
            && !filled_from_the_records_own_member(record_id_member, &column.name);
        let values = property_values(properties, &column.name);
        if values.is_empty() {
            // The record carries no key naming the column: having no value at all is a
            // value the column has to admit.
            if requires_a_value {
                return Err(missing_required_attribute_message(&column.name));
            }
            continue;
        }
        for value in values {
            match value {
                // The explicit JSON `null` says the same as an absent key.
                Value::Null => {
                    if requires_a_value {
                        return Err(missing_required_attribute_message(&column.name));
                    }
                }
                value => {
                    if !column.admits(value) {
                        return Err(property_type_mismatch_message(&column.name));
                    }
                }
            }
        }
    }
    Ok(())
}

/// EVERY value `properties` carries for the schema column `column`: one per key naming
/// that column, in whichever of the column's spellings the key is written
/// ([`names_same_field`]), in the order the map holds them.
///
/// Empty when the record sent no `properties` at all, when what it sent is not an object,
/// and when no key of it names the column.
fn property_values<'a>(properties: Option<&'a Value>, column: &str) -> Vec<&'a Value> {
    properties
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .filter(|(key, _)| names_same_field(key, column))
                .map(|(_, value)| value)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the column `name` is the one Amazon Personalize fills from the record's OWN
/// member rather than from its `properties`: the column named by `record_id_member`, the
/// sole member the record being put carries beside its properties.
///
/// That column alone is never required OF a properties map, because the record states it
/// elsewhere. A column named anything else — the identifier member of ANOTHER kind of
/// record included, which this record does not carry — has no member to be filled from, so
/// it is judged against the properties map however the dataset happens to name it.
fn filled_from_the_records_own_member(record_id_member: &str, name: &str) -> bool {
    names_same_field(record_id_member, name)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// One row of the type-admission table: the Avro `type` member a column is declared
    /// with, written as the schema document writes it, the value a record carries for that
    /// column, and whether the column holds it.
    struct Row {
        declared: &'static str,
        value: Value,
        admitted: bool,
    }

    fn row(declared: &'static str, value: Value, admitted: bool) -> Row {
        Row {
            declared,
            value,
            admitted,
        }
    }

    /// The rows, spanning every Avro primitive name a Personalize schema declares a field
    /// with (`null`, `boolean`, `int`, `long`, `float`, `double`, `string` — the primitive
    /// names of the Avro record document a dataset's schema is, the form
    /// `smithy_query(query="doc", shape="Action", member="properties")` ties a record's
    /// properties to), a union of two of them, and a name this module does not judge; and,
    /// for each, both forms a value of it can be written in — the JSON type itself and the
    /// string that spells it — plus the published bounds of the sized integer types and one
    /// value past each.
    fn admission_rows() -> Vec<Row> {
        let past_i32 = i64::from(i32::MAX) + 1;
        vec![
            // A string column holds the text it is written as, and nothing else: the
            // string form is the only form a string has.
            row("\"string\"", json!("gold"), true),
            row("\"string\"", json!("100"), true),
            row("\"string\"", json!(7), false),
            row("\"string\"", json!(true), false),
            // A boolean, written as a boolean or spelled out.
            row("\"boolean\"", json!(true), true),
            row("\"boolean\"", json!(false), true),
            row("\"boolean\"", json!("true"), true),
            row("\"boolean\"", json!("false"), true),
            row("\"boolean\"", json!("yes"), false),
            row("\"boolean\"", json!(1), false),
            // A 32-bit integer: both forms, each bound of the type, and one past each.
            row("\"int\"", json!(12), true),
            row("\"int\"", json!("12"), true),
            row("\"int\"", json!("-12"), true),
            row("\"int\"", json!(i32::MAX), true),
            row("\"int\"", json!(i32::MAX.to_string()), true),
            row("\"int\"", json!(i32::MIN), true),
            row("\"int\"", json!(i32::MIN.to_string()), true),
            row("\"int\"", json!(past_i32), false),
            row("\"int\"", json!(past_i32.to_string()), false),
            row("\"int\"", json!((i64::from(i32::MIN) - 1).to_string()), false),
            row("\"int\"", json!("12.5"), false),
            row("\"int\"", json!("twelve"), false),
            row("\"int\"", json!(""), false),
            row("\"int\"", json!(true), false),
            // A 64-bit integer: the documented string form of the issue's column, each
            // bound of the type, and one past each — Avro's `long` is SIGNED, so a whole
            // number above its range is no value of the column in either form.
            row("\"long\"", json!(1_700_000_000_i64), true),
            row("\"long\"", json!("1700000000"), true),
            row("\"long\"", json!("100"), true),
            row("\"long\"", json!(i64::MAX), true),
            row("\"long\"", json!(i64::MAX.to_string()), true),
            row("\"long\"", json!(i64::MIN), true),
            row("\"long\"", json!(i64::MIN.to_string()), true),
            row("\"long\"", json!(u64::MAX), false),
            row("\"long\"", json!(u64::MAX.to_string()), false),
            row("\"long\"", json!("9223372036854775808"), false),
            row("\"long\"", json!("-9223372036854775809"), false),
            row("\"long\"", json!("1.5"), false),
            row("\"long\"", json!("twelve"), false),
            row("\"long\"", json!(" 12"), false),
            // The floating-point types, in either form; a string stating no finite number
            // states no value of them.
            row("\"double\"", json!(9.99), true),
            row("\"double\"", json!("9.99"), true),
            row("\"double\"", json!("1e3"), true),
            row("\"double\"", json!("-0.5"), true),
            row("\"double\"", json!("45"), true),
            row("\"double\"", json!("NaN"), false),
            row("\"double\"", json!("inf"), false),
            row("\"double\"", json!("nine"), false),
            row("\"float\"", json!(9.99), true),
            row("\"float\"", json!("9.99"), true),
            row("\"float\"", json!("nine"), false),
            // A union is each of its branches, so the string form reaches the numeric one.
            row("[\"null\",\"double\"]", json!("9.99"), true),
            row("[\"null\",\"double\"]", json!("nine"), false),
            row("[\"null\",\"string\"]", json!("north"), true),
            // A type name this module does not judge states no rule, in any form.
            row("\"bytes\"", json!("anything"), true),
            row("\"bytes\"", json!(7), true),
        ]
    }

    /// The schema document of an Items dataset whose one judged column, `NUMBER_OF_RATINGS`,
    /// is declared with `declared` verbatim. `ITEM_ID` is the column the service fills from
    /// the record's own member, so the record is judged against that one column alone.
    fn schema_declaring(declared: &str) -> String {
        format!(
            r#"{{"type":"record","name":"Items",
            "namespace":"com.amazonaws.personalize.schema","fields":[
            {{"name":"ITEM_ID","type":"string"}},
            {{"name":"NUMBER_OF_RATINGS","type":{declared}}}],"version":"1.0"}}"#
        )
    }

    /// RULE: a record's `properties` is a string map, so a column declared with an Avro
    /// primitive holds the JSON string that spells a value of that type just as it holds a
    /// value written as that JSON type; a string spelling no value of the declared type is
    /// still refused, and so is a value of another JSON type.
    #[test]
    fn a_column_holds_its_declared_type_written_as_itself_or_spelled_as_a_string() {
        for Row {
            declared,
            value,
            admitted,
        } in admission_rows()
        {
            let case = format!("column declared {declared} carrying {value}");
            let columns = schema_columns(&schema_declaring(declared));
            let properties = json!({ "numberOfRatings": value });
            let verdict = validate_properties(&columns, "itemId", Some(&properties));

            if admitted {
                assert_eq!(
                    verdict,
                    Ok(()),
                    "case {case:?}: expected the column to hold the value, got {verdict:?}"
                );
            } else {
                assert_eq!(
                    verdict,
                    Err(property_type_mismatch_message("NUMBER_OF_RATINGS")),
                    "case {case:?}: expected the type-mismatch refusal, got {verdict:?}"
                );
            }
        }
    }

    /// The bound of the string form: a column declared `null` alone holds no value at all,
    /// so the string that spells the word is not one either.
    #[test]
    fn a_null_column_holds_no_spelled_value() {
        for value in [json!("null"), json!(0), json!("")] {
            let case = format!("null column carrying {value}");
            let columns = schema_columns(&schema_declaring("\"null\""));
            let properties = json!({ "numberOfRatings": value });
            let verdict = validate_properties(&columns, "itemId", Some(&properties));
            assert_eq!(
                verdict,
                Err(property_type_mismatch_message("NUMBER_OF_RATINGS")),
                "case {case:?}: expected the type-mismatch refusal, got {verdict:?}"
            );
        }
    }
}
