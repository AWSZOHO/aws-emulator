// SPDX-License-Identifier: CC0-1.0

//! The object an `UNLOAD … FORMAT AS PARQUET` writes: the query's rows in the
//! columnar Apache Parquet format.
//!
//! "UNLOAD can write data in … Apache Parquet format", and what it writes is a
//! real Parquet object: the rows are handed to the Apache implementation of the
//! format ([`::parquet`]) column by column, so a reader that fetches the object
//! from Amazon S3 and opens it with any Parquet reader gets the rows the query
//! produced. Nothing here renders a format of its own.
//!
//! Two things the format decides are this module's own:
//!
//! * the LEAF each column is written as. Parquet is typed and the engine's
//!   result is not declared, so the leaf is read off the values the column
//!   really carries — the widest one that holds every value of it, and the
//!   character form for a column that mixes kinds.
//! * the COMPRESSION of the pages: "UNLOAD automatically compresses Parquet
//!   files with the SNAPPY compression", so the pages are written compressed
//!   with it rather than stored plain.
//!
//! Bounded exactly as the text form beside it is ([`super::unload_export`]): the
//! rows are charged against the same per-statement byte and row budgets as they
//! are read, so a query producing more than one statement of this emulator
//! writes is refused rather than buffered whole first.

use ::parquet::basic::{Compression, ConvertedType, Repetition, Type as PhysicalType};
use ::parquet::data_type::{ByteArray, ByteArrayType, DoubleType, Int64Type};
use ::parquet::file::properties::WriterProperties;
use ::parquet::file::writer::SerializedFileWriter;
use ::parquet::schema::types::Type as SchemaType;
use ::rusqlite::types::{Value, ValueRef};

use super::unload_export::{exported_row_bound, oversized, value_bytes, ExportFailure};
use super::warehouse_statements::UnloadStatement;

/// The file extension Amazon Redshift writes a Parquet object's name with when
/// the statement names none itself: "if the EXTENSION parameter isn't
/// specified, … Parquet files are written with the `.parquet` extension".
pub(super) const PARQUET_EXTENSION: &str = ".parquet";

/// The media type a Parquet object carries: the type the format registers,
/// which is what a reader of the object is told it is.
pub(super) const PARQUET_CONTENT_TYPE: &str = "application/vnd.apache.parquet";

/// The leaf one column is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leaf {
    /// Every value of the column is a whole number.
    Integer,
    /// Every value is a number, at least one of them not whole.
    Double,
    /// The column carries binary values, written as they stand.
    Binary,
    /// Anything else, written as the characters the value renders as.
    Text,
}

/// Run the query `statement` unloads and answer the Parquet object carrying its
/// rows, with how many rows that is.
pub(super) fn object(
    connection: &rusqlite::Connection,
    statement: &UnloadStatement,
) -> Result<(Vec<u8>, i64), ExportFailure> {
    let held = held_columns(connection, statement)?;
    let leaves: Vec<Leaf> = held.columns.iter().map(|values| leaf_of(values)).collect();
    let body = write_object(&held.names, &held.columns, &leaves)?;
    Ok((body, held.rows))
}

/// The query's rows as a COLUMNAR format is written from: one vector of values
/// per column rather than one per row.
struct HeldColumns {
    /// The column names, in the order the query answers them.
    names: Vec<String>,
    /// The values of each of those columns, in that same order.
    columns: Vec<Vec<Value>>,
    /// How many rows those columns hold between them.
    rows: i64,
}

/// Read the query's rows into one vector of values PER COLUMN — the shape a
/// columnar format is written from — with the names of those columns and how
/// many rows they hold.
///
/// Charged as the values are read, against the same budgets the text form is
/// bounded by: one value is measured off the engine's own buffer before it is
/// copied, so a value that cannot fit in what is left is refused rather than
/// materialised, and a query producing rows without end is stopped by the row
/// bound.
fn held_columns(
    connection: &rusqlite::Connection,
    statement: &UnloadStatement,
) -> Result<HeldColumns, ExportFailure> {
    let mut prepared = connection.prepare(statement.query.trim())?;
    let names: Vec<String> = prepared
        .columns()
        .map(|column| column.name().to_string())
        .collect();
    let width = names.len();
    let mut columns: Vec<Vec<Value>> = vec![Vec::new(); width];
    let mut written = 0_i64;
    let mut held = 0_usize;
    let mut answered = prepared.query([])?;
    while let Some(row) = answered.next()? {
        if written >= exported_row_bound() {
            return Err(super::unload_export::too_many_rows());
        }
        for (index, values) in columns.iter_mut().enumerate() {
            let value = row.get_ref(index)?;
            held = held.saturating_add(value_bytes(value)).saturating_add(1);
            if held > super::object_store::MAX_TRANSFER_BYTES {
                return Err(oversized());
            }
            values.push(owned(value));
        }
        written = written.saturating_add(1);
    }
    Ok(HeldColumns {
        names,
        columns,
        rows: written,
    })
}

/// One value of the engine's own buffer, taken as a value this module owns — a
/// character value as the characters it carries, exactly as the text form of an
/// export reads one.
fn owned(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => Value::Integer(number),
        ValueRef::Real(number) => Value::Real(number),
        ValueRef::Text(text) => Value::Text(String::from_utf8_lossy(text).into_owned()),
        ValueRef::Blob(bytes) => Value::Blob(bytes.to_vec()),
    }
}

/// The leaf a column's values are written as: the BINARY leaf for a column any
/// value of which is binary, since its bytes are written as they stand and no
/// character annotation would hold for them; otherwise the widest numeric leaf
/// that holds every value of it, and the character leaf for everything else — a
/// column that mixes kinds included, so no value is dropped for the sake of a
/// narrower type. A column whose values contradict no kind — one holding nothing
/// but NULLs, and one holding nothing at all — is written as the whole-number
/// leaf, which carries exactly the nothing it holds.
fn leaf_of(values: &[Value]) -> Leaf {
    if values
        .iter()
        .any(|value| matches!(value, Value::Blob(_)))
    {
        return Leaf::Binary;
    }
    let mut leaf = Leaf::Integer;
    for value in values {
        leaf = match (leaf, value) {
            (_, Value::Null) => leaf,
            (Leaf::Integer, Value::Integer(_)) => Leaf::Integer,
            (Leaf::Integer | Leaf::Double, Value::Integer(_) | Value::Real(_)) => Leaf::Double,
            _ => return Leaf::Text,
        };
    }
    leaf
}

/// Write the object itself: one OPTIONAL leaf per column, because a row need
/// not carry a value for every column, and SNAPPY-compressed pages.
fn write_object(
    names: &[String],
    columns: &[Vec<Value>],
    leaves: &[Leaf],
) -> Result<Vec<u8>, ExportFailure> {
    let mut fields = Vec::with_capacity(names.len());
    for (name, leaf) in names.iter().zip(leaves) {
        let mut builder = SchemaType::primitive_type_builder(
            name,
            match leaf {
                Leaf::Integer => PhysicalType::INT64,
                Leaf::Double => PhysicalType::DOUBLE,
                Leaf::Binary | Leaf::Text => PhysicalType::BYTE_ARRAY,
            },
        )
        .with_repetition(Repetition::OPTIONAL);
        if *leaf == Leaf::Text {
            builder = builder.with_converted_type(ConvertedType::UTF8);
        }
        fields.push(::std::sync::Arc::new(
            builder.build().map_err(refusal)?,
        ));
    }
    let schema = SchemaType::group_type_builder(SCHEMA_NAME)
        .with_fields(fields)
        .build()
        .map_err(refusal)?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut writer = SerializedFileWriter::new(
        Vec::new(),
        ::std::sync::Arc::new(schema),
        ::std::sync::Arc::new(properties),
    )
    .map_err(refusal)?;
    // A result with no rows is still an object: the schema is written and the
    // file carries no row group, which is what a reader of an empty export
    // reads back.
    if columns.iter().any(|values| !values.is_empty()) {
        let mut group = writer.next_row_group().map_err(refusal)?;
        let mut index = 0usize;
        while let Some(mut column) = group.next_column().map_err(refusal)? {
            let values = columns.get(index).map(Vec::as_slice).unwrap_or_default();
            let leaf = leaves.get(index).copied().unwrap_or(Leaf::Text);
            write_column(&mut column, values, leaf)?;
            column.close().map_err(refusal)?;
            index += 1;
        }
        group.close().map_err(refusal)?;
    }
    writer.into_inner().map_err(refusal)
}

/// Write ONE column's values into the object.
///
/// The definition level of a value an OPTIONAL leaf carries is 1 and of one it
/// does not 0, which is how a NULL is written; only the values that are there
/// are handed to the writer.
fn write_column(
    column: &mut ::parquet::file::writer::SerializedColumnWriter<'_>,
    values: &[Value],
    leaf: Leaf,
) -> Result<(), ExportFailure> {
    let levels: Vec<i16> = values
        .iter()
        .map(|value| i16::from(!matches!(value, Value::Null)))
        .collect();
    let present = values.iter().filter(|value| !matches!(value, Value::Null));
    match leaf {
        Leaf::Integer => {
            let written: Vec<i64> = present.map(whole_number).collect();
            column
                .typed::<Int64Type>()
                .write_batch(&written, Some(&levels), None)
                .map_err(refusal)?;
        }
        Leaf::Double => {
            let written: Vec<f64> = present.map(real_number).collect();
            column
                .typed::<DoubleType>()
                .write_batch(&written, Some(&levels), None)
                .map_err(refusal)?;
        }
        Leaf::Binary | Leaf::Text => {
            let written: Vec<ByteArray> = present.map(bytes_of).collect();
            column
                .typed::<ByteArrayType>()
                .write_batch(&written, Some(&levels), None)
                .map_err(refusal)?;
        }
    }
    Ok(())
}

/// The whole number a value of an integer column carries.
fn whole_number(value: &Value) -> i64 {
    match value {
        Value::Integer(number) => *number,
        _ => 0,
    }
}

/// The number a value of a numeric column carries.
fn real_number(value: &Value) -> f64 {
    match value {
        Value::Integer(number) => *number as f64,
        Value::Real(number) => *number,
        _ => 0.0,
    }
}

/// The bytes a value of a binary or character column is written as: a blob as it
/// stands, and everything else as the characters it renders as — the same text
/// the delimited form of the export writes for it.
fn bytes_of(value: &Value) -> ByteArray {
    match value {
        Value::Blob(bytes) => ByteArray::from(bytes.as_slice()),
        Value::Text(text) => ByteArray::from(text.as_bytes()),
        Value::Integer(number) => ByteArray::from(number.to_string().as_bytes()),
        Value::Real(number) => ByteArray::from(number.to_string().as_bytes()),
        Value::Null => ByteArray::from(Vec::new()),
    }
}

/// The name the written schema carries. Amazon Redshift names the schema of an
/// unloaded Parquet object after the format's own root, which a reader reads the
/// columns out of by name rather than by this.
const SCHEMA_NAME: &str = "schema";

/// What the columnar writer refusing to write an object reports: this
/// emulator's doing rather than the statement's, since the rows are the query's
/// and what could not be written is the writer's business.
fn refusal(error: ::parquet::errors::ParquetError) -> ExportFailure {
    ExportFailure::Objects(super::object_store::S3Failure::TooMuch(format!(
        "this emulator could not write this export as a Parquet object: {error}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a column any value of which is binary is written as the binary
    /// leaf; otherwise it is written as the widest leaf that holds every value
    /// it carries, and as characters as soon as it mixes kinds.
    ///
    /// The rows span the kinds a column of an engine result can hold and the
    /// mixtures of them.
    #[test]
    fn a_columns_leaf_is_the_widest_one_that_holds_its_values() {
        let rows: [(&str, Vec<Value>, Leaf); 9] = [
            ("whole numbers", vec![Value::Integer(1), Value::Integer(2)], Leaf::Integer),
            ("whole numbers and a NULL", vec![Value::Null, Value::Integer(7)], Leaf::Integer),
            ("nothing but NULLs", vec![Value::Null, Value::Null], Leaf::Integer),
            ("no values at all", Vec::new(), Leaf::Integer),
            ("reals", vec![Value::Real(1.5)], Leaf::Double),
            ("a whole number and a real", vec![Value::Integer(1), Value::Real(1.5)], Leaf::Double),
            ("blobs", vec![Value::Blob(vec![0, 1, 2])], Leaf::Binary),
            (
                "a blob beside a character value",
                vec![Value::Blob(vec![0, 159, 2]), Value::Text("x".to_string())],
                Leaf::Binary,
            ),
            (
                "a number and a character value",
                vec![Value::Integer(1), Value::Text("x".to_string())],
                Leaf::Text,
            ),
        ];
        for (case, values, expected) in rows {
            let read = leaf_of(&values);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
