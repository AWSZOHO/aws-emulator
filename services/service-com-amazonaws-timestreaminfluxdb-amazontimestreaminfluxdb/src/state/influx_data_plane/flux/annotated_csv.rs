// SPDX-License-Identifier: CC0-1.0

//! The annotated CSV an InfluxDB v2 query answers with.
//!
//! The v2 query API's default dialect carries three annotation rows before the header —
//! `#group`, `#datatype` and `#default` — and an empty leading column that those
//! annotations name themselves in. The columns of a read are `result`, `table`, `_start`,
//! `_stop`, `_time`, `_value`, `_field`, `_measurement` and then the series' tag columns,
//! in key order; a row of a table carries the table's index and its own cells. Tables whose
//! columns differ (another tag set, another field type) begin a new annotation block, as
//! the dialect writes them, separated by an empty row.
//!
//! Every cell is a value read out of the result ([`super::eval`]); this module only writes
//! them in the dialect's own shape.

use super::eval::Table;
use super::instants;

/// The content type the dialect is answered with.
pub const CONTENT_TYPE: &str = "text/csv; charset=utf-8";

/// What one row of the dialect ends with.
const LINE_END: &str = "\r\n";

/// The columns every table of a read carries, before its tag columns.
const FIXED_COLUMNS: [&str; 8] = [
    "result",
    "table",
    "_start",
    "_stop",
    "_time",
    "_value",
    "_field",
    "_measurement",
];

/// Which of [`FIXED_COLUMNS`] are part of a table's group key, in the same order.
const FIXED_GROUP: [bool; 8] = [false, false, true, true, false, false, true, true];

/// The `#datatype` of each of [`FIXED_COLUMNS`] but `_value`, whose datatype is the stored
/// field's.
const FIXED_DATATYPES: [&str; 8] = [
    "string",
    "long",
    "dateTime:RFC3339",
    "dateTime:RFC3339",
    "dateTime:RFC3339",
    "",
    "string",
    "string",
];

/// One annotation block: the tag columns and the `_value` datatype its tables share, and
/// the tables themselves beside the index each is reported under.
struct Block<'a> {
    /// The tag columns the block's tables carry, in key order.
    tags: Vec<String>,
    /// The `#datatype` of its `_value` column.
    datatype: &'static str,
    /// Its tables, each with the index the result reports it under.
    tables: Vec<(usize, &'a Table)>,
}

/// Render `tables` as annotated CSV, with `result_name` as the `result` column's default.
///
/// A read that matched nothing renders as no rows at all, which is what the API answers for
/// an empty result. The rows are written by the `csv` crate's writer, so the quoting of a
/// cell is the format's own rather than this emulator's.
#[must_use]
pub fn render(tables: &[Table], result_name: &str) -> String {
    let mut blocks: Vec<Block<'_>> = Vec::new();
    for (index, table) in tables.iter().enumerate() {
        let tags: Vec<String> = table.key.tags.keys().cloned().collect();
        let datatype = table.key.datatype;
        match blocks
            .iter_mut()
            .find(|block| block.tags == tags && block.datatype == datatype)
        {
            Some(block) => block.tables.push((index, table)),
            None => blocks.push(Block {
                tags,
                datatype,
                tables: vec![(index, table)],
            }),
        }
    }
    let mut rendered: Vec<String> = Vec::new();
    for block in blocks {
        let tags = &block.tags;
        // CRLF, as the dialect writes its rows, and flexible because a block whose series
        // carry no tags has fewer columns than one whose series do. One writer per block, so
        // the empty row that separates two blocks is a row of no columns at all rather than
        // a row of one empty cell.
        let mut writer = ::csv::WriterBuilder::new()
            .terminator(::csv::Terminator::CRLF)
            .flexible(true)
            .from_writer(Vec::new());
        written(&mut writer, &annotation("#group", &group_flags(tags)));
        written(
            &mut writer,
            &annotation("#datatype", &datatypes(block.datatype, tags)),
        );
        written(
            &mut writer,
            &annotation("#default", &defaults(result_name, tags)),
        );
        let mut header = vec![String::new()];
        header.extend(FIXED_COLUMNS.iter().map(|name| (*name).to_string()));
        header.extend(tags.iter().cloned());
        written(&mut writer, &header);
        for (index, table) in block.tables {
            for data in &table.rows {
                let mut cells = vec![
                    String::new(),
                    String::new(),
                    index.to_string(),
                    instants::rendered(table.key.start_ns),
                    instants::rendered(table.key.stop_ns),
                    instants::rendered(data.time_ns),
                    data.value.rendered(),
                    table.key.field.clone(),
                    table.key.measurement.clone(),
                ];
                cells.extend(
                    tags.iter()
                        .map(|tag| table.key.tags.get(tag).cloned().unwrap_or_default()),
                );
                written(&mut writer, &cells);
            }
        }
        let rows = writer.into_inner().unwrap_or_default();
        rendered.push(String::from_utf8(rows).unwrap_or_default());
    }
    rendered.join(LINE_END)
}

/// Write one row into `writer`.
///
/// Writing into an in-memory buffer cannot fail; a writer that reported a failure has
/// nothing further to write either, so the row is dropped rather than taking the answer down
/// with it.
fn written(writer: &mut ::csv::Writer<Vec<u8>>, cells: &[String]) {
    let _ = writer.write_record(cells);
}

/// The `#group` flags of a block's columns.
fn group_flags(tags: &[String]) -> Vec<String> {
    let mut flags: Vec<String> = FIXED_GROUP.iter().map(ToString::to_string).collect();
    flags.extend(tags.iter().map(|_| "true".to_string()));
    flags
}

/// The `#datatype` of a block's columns, with `_value`'s taken from the stored field.
fn datatypes(value_datatype: &str, tags: &[String]) -> Vec<String> {
    let mut types: Vec<String> = FIXED_DATATYPES
        .iter()
        .map(|datatype| (*datatype).to_string())
        .collect();
    types[5] = value_datatype.to_string();
    types.extend(tags.iter().map(|_| "string".to_string()));
    types
}

/// The `#default` of a block's columns: the result name, and nothing for the rest, which
/// every row states for itself.
fn defaults(result_name: &str, tags: &[String]) -> Vec<String> {
    let mut values = vec![result_name.to_string()];
    values.extend((1..FIXED_COLUMNS.len()).map(|_| String::new()));
    values.extend(tags.iter().map(|_| String::new()));
    values
}

/// One annotation row's cells: its name in the leading column, then one cell per column.
fn annotation(name: &str, values: &[String]) -> Vec<String> {
    let mut cells = vec![name.to_string()];
    cells.extend(values.iter().cloned());
    cells
}

#[cfg(test)]
mod tests {
    use super::super::eval::{GroupKey, Row};
    use super::super::Value;
    use super::*;
    use ::std::collections::BTreeMap;

    /// One table of a result, over the window `0..1s`.
    fn table(
        measurement: &str,
        tags: &[(&str, &str)],
        field: &str,
        values: &[Value],
    ) -> Table {
        let first = values.first().cloned().unwrap_or(Value::Null);
        Table {
            key: GroupKey {
                start_ns: 0,
                stop_ns: instants::NANOS_PER_SECOND,
                measurement: measurement.to_string(),
                tags: tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect::<BTreeMap<String, String>>(),
                field: field.to_string(),
                datatype: first.datatype(),
            },
            rows: values
                .iter()
                .enumerate()
                .map(|(index, value)| Row {
                    time_ns: i64::try_from(index).unwrap_or(0),
                    value: value.clone(),
                })
                .collect(),
        }
    }

    /// RULE: a result renders as the dialect's three annotation rows, its header and one
    /// row per point, with the table's own index and the series' tag columns.
    #[test]
    fn a_table_renders_as_the_dialects_rows() {
        let rendered = render(
            &[table("cpu", &[("host", "a")], "value", &[Value::Float(42.0)])],
            DEFAULT_RESULT,
        );
        let lines: Vec<&str> = rendered.split(LINE_END).collect();
        assert_eq!(
            lines[0], "#group,false,false,true,true,false,false,true,true,true",
            "case \"the group annotation\": got {:?}",
            lines[0]
        );
        assert_eq!(
            lines[1],
            "#datatype,string,long,dateTime:RFC3339,dateTime:RFC3339,dateTime:RFC3339,double,\
             string,string,string",
            "case \"the datatype annotation\": got {:?}",
            lines[1]
        );
        assert_eq!(
            lines[2], "#default,_result,,,,,,,,",
            "case \"the default annotation\": got {:?}",
            lines[2]
        );
        assert_eq!(
            lines[3], ",result,table,_start,_stop,_time,_value,_field,_measurement,host",
            "case \"the header\": got {:?}",
            lines[3]
        );
        assert_eq!(
            lines[4],
            ",,0,1970-01-01T00:00:00Z,1970-01-01T00:00:01Z,1970-01-01T00:00:00Z,42,value,cpu,a",
            "case \"the row\": got {:?}",
            lines[4]
        );
    }

    /// The `result` column's default in the cases above.
    const DEFAULT_RESULT: &str = super::super::DEFAULT_RESULT_NAME;

    /// RULE: tables of one shape share a block and are told apart by their index; a table
    /// of another shape begins a block of its own.
    #[test]
    fn tables_are_blocked_by_the_columns_they_carry() {
        let rendered = render(
            &[
                table("cpu", &[("host", "a")], "value", &[Value::Float(1.0)]),
                table("cpu", &[("host", "b")], "value", &[Value::Float(2.0)]),
                table("mem", &[], "free", &[Value::Integer(3)]),
            ],
            DEFAULT_RESULT,
        );
        let groups: Vec<&str> = rendered
            .split(LINE_END)
            .filter(|line| line.starts_with("#group"))
            .collect();
        assert_eq!(
            groups.len(),
            2,
            "case \"two shapes\": expected two annotation blocks, got {groups:?}"
        );
        let data: Vec<&str> = rendered
            .split(LINE_END)
            .filter(|line| line.starts_with(",,"))
            .collect();
        assert_eq!(
            data,
            vec![
                ",,0,1970-01-01T00:00:00Z,1970-01-01T00:00:01Z,1970-01-01T00:00:00Z,1,value,cpu,a",
                ",,1,1970-01-01T00:00:00Z,1970-01-01T00:00:01Z,1970-01-01T00:00:00Z,2,value,cpu,b",
                ",,2,1970-01-01T00:00:00Z,1970-01-01T00:00:01Z,1970-01-01T00:00:00Z,3,free,mem",
            ],
            "case \"two shapes\": expected each table under its own index, got {data:?}"
        );
    }

    /// RULE: a cell carrying a character the format gives a meaning to is quoted by the
    /// format's own writer, so the row still reads as the cells it is — which is what lets a
    /// tag value or a string field carrying a comma, a quote or a newline be read back.
    #[test]
    fn a_cell_that_needs_quoting_is_quoted() {
        for (case, tag, expected) in [
            ("a plain tag value", "value", "value"),
            ("a tag value with a comma", "a,b", "\"a,b\""),
            ("a tag value with a quote", "a\"b", "\"a\"\"b\""),
            ("a tag value with a newline", "a\nb", "\"a\nb\""),
            ("an empty tag value", "", ""),
        ] {
            let rendered = render(
                &[table("cpu", &[("host", tag)], "value", &[Value::Integer(1)])],
                DEFAULT_RESULT,
            );
            let row = rendered
                .split(LINE_END)
                .find(|line| line.starts_with(",,"))
                .unwrap_or_else(|| panic!("case {case:?}: expected a data row in {rendered:?}"));
            assert!(
                row.ends_with(&format!(",{expected}")) || (expected.is_empty() && row.ends_with(',')),
                "case {case:?}: expected the cell {expected:?} at the end of {row:?}"
            );
        }
    }

    /// RULE: a read that matched nothing renders as no rows at all.
    #[test]
    fn an_empty_result_renders_as_nothing() {
        assert_eq!(
            render(&[], DEFAULT_RESULT),
            "",
            "case \"no tables\": an empty result carries no rows"
        );
    }
}
