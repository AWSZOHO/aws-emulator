// SPDX-License-Identifier: CC0-1.0

//! The PostgreSQL JSON EXTRACTION OPERATORS the Data API serves, the TYPE each of them
//! answers in, and the operands each of them is defined over — over the real wire.
//!
//! Every call goes through the router, so routing, restJson1 deserialization, the handler
//! and serialization are all exercised; the client harness is the one `sql_data_api` builds.

use serde_json::{json, Value};

use crate::sql_data_api::{error_code, list, parameter, DataApi};

/// The document every row below reads: an object carrying a number, a string, a nested
/// object and an array, so a read can address each kind of value a document holds.
const DOCUMENT: &str = r#"{"n":12067620,"s":"w12067620","a":{"b":"deep"},"items":[{"name":"first"},{"name":"second"}]}"#;

/// Create the table every case reads and store one row of it.
async fn given_a_document(api: &DataApi) {
    api.run(json!({
        "sql": "CREATE TABLE docs (id INT PRIMARY KEY, doc JSONB)",
    }))
    .await;
    api.run(json!({
        "sql": "INSERT INTO docs (id, doc) VALUES (1, :doc)",
        "parameters": [{
            "name": "doc",
            "value": {"stringValue": DOCUMENT},
            "typeHint": "JSON",
        }],
    }))
    .await;
}

/// RULE: PostgreSQL's four JSON extraction operators read a value out of a document — `->`
/// and `->>` by one key or array index, `#>` and `#>>` by the text-array path to it — and
/// each answers in the type the OPERATOR names, whatever the document holds at that place:
/// the `->` forms a document (so `columnMetadata` reports `jsonb` and the value comes back as
/// the JSON text in `stringValue`) and the `->>` forms `text` (so the value comes back as its
/// own characters in `stringValue`, a number included). A path that reads nothing is a NULL.
///
/// The rows differ along what the rule generalises over: which operator it is, the kind of
/// value at the place it reads (a number, a string, a sub-object, an element of an array),
/// how long the path is, whether an element is an object field or an array index, the form
/// the path is written in, and a path the document does not carry.
#[tokio::test]
async fn each_json_extraction_operator_answers_in_the_type_it_names() {
    let api = DataApi::new();
    given_a_document(&api).await;

    // (case, the expression, the type the column reports, the field the value comes back in)
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "a key read as a sub-object, whose value is a number",
            "doc -> 'n'",
            "jsonb",
            json!({"stringValue": "12067620"}),
        ),
        (
            "the same key read as text",
            "doc ->> 'n'",
            "text",
            json!({"stringValue": "12067620"}),
        ),
        (
            "a key whose value is a string, read as a sub-object",
            "doc -> 's'",
            "jsonb",
            json!({"stringValue": "\"w12067620\""}),
        ),
        (
            "the same key read as text",
            "doc ->> 's'",
            "text",
            json!({"stringValue": "w12067620"}),
        ),
        (
            "a key the document does not carry",
            "doc ->> 'missing'",
            "text",
            json!({"isNull": true}),
        ),
        (
            "a path of two keys, read as a sub-object",
            "doc #> '{a,b}'",
            "jsonb",
            json!({"stringValue": "\"deep\""}),
        ),
        (
            "the same path, read as text",
            "doc #>> '{a,b}'",
            "text",
            json!({"stringValue": "deep"}),
        ),
        (
            "a path of one key, read as a sub-object",
            "doc #> '{a}'",
            "jsonb",
            json!({"stringValue": "{\"b\":\"deep\"}"}),
        ),
        (
            "a path through an array index",
            "doc #>> '{items,1,name}'",
            "text",
            json!({"stringValue": "second"}),
        ),
        (
            "the same path written as an array the statement constructs",
            "doc #>> ARRAY['items','1','name']",
            "text",
            json!({"stringValue": "second"}),
        ),
        (
            "a path the document does not carry",
            "doc #>> '{a,nothing}'",
            "text",
            json!({"isNull": true}),
        ),
        (
            "a read of a document an expression computed",
            "(doc -> 'a') ->> 'b'",
            "text",
            json!({"stringValue": "deep"}),
        ),
    ];

    for (case, expression, type_name, expected) in rows {
        let (status, body) = api
            .execute(json!({
                "sql": format!("SELECT {expression} AS read FROM docs WHERE id = 1"),
                "includeResultMetadata": true,
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {expression} to be served, got {status} {body}"
        );
        assert_eq!(
            body["records"],
            json!([[expected]]),
            "case {case:?}: expected {expression} to read {expected}, got {body}"
        );
        let reported = list(&body, "columnMetadata")
            .first()
            .and_then(|column| column.get("typeName").cloned())
            .unwrap_or(Value::Null);
        assert_eq!(
            reported,
            json!(type_name),
            "case {case:?}: expected {expression} to be typed {type_name}, got {reported}"
        );
    }
}

/// RULE: those operators are defined on a DOCUMENT, so a statement applying one to a value
/// of a type the catalog names and that is not a document is refused as PostgreSQL refuses an
/// operator nothing defines — `operator does not exist: <left type> <operator> <right type>`
/// under SQLSTATE 42883 — and nothing of the statement is carried out. The type the value
/// REACHED the database as is what decides: the type its `Field` member names, or, for a
/// `stringValue`, the type its `typeHint` names, so a document sent as a string WITHOUT the
/// hint that casts it is text and the statement is refused.
///
/// The rows differ along the type the operand arrives as (each unhinted member, the hint that
/// sends a document, a hinted value of another type), along where the operand comes from (a
/// parameter, a literal the statement casts, a column the schema declares) and along which
/// operator is applied to it.
#[tokio::test]
async fn a_json_extraction_operator_is_defined_over_a_document_and_nothing_else() {
    let api = DataApi::new();
    api.run(json!({
        "sql": "CREATE TABLE held (id INT PRIMARY KEY, doc JSONB, label TEXT, size INT)",
    }))
    .await;
    api.run(json!({
        "sql": "INSERT INTO held (id, doc, label, size) VALUES (1, :doc, 'plain', 7)",
        "parameters": [{
            "name": "doc",
            "value": {"stringValue": DOCUMENT},
            "typeHint": "JSON",
        }],
    }))
    .await;

    // (case, the expression, the parameter it binds, the type the left operand arrives as —
    //  `None` where the operator is defined over it)
    let rows: &[(&str, &str, Option<Value>, Option<&str>)] = &[
        (
            "a document sent as a string with the hint that casts it",
            "SELECT :doc ->> 'n' AS read",
            Some(json!({
                "name": "doc",
                "value": {"stringValue": DOCUMENT},
                "typeHint": "JSON",
            })),
            None,
        ),
        (
            "the same document sent with no hint at all",
            "SELECT :doc ->> 'n' AS read",
            Some(parameter("doc", json!({"stringValue": DOCUMENT}))),
            Some("text"),
        ),
        (
            "the same document sent with no hint, read by the path operator",
            "SELECT :doc #>> '{a,b}' AS read",
            Some(parameter("doc", json!({"stringValue": DOCUMENT}))),
            Some("text"),
        ),
        (
            "a number sent as a number",
            "SELECT :doc ->> 'n' AS read",
            Some(parameter("doc", json!({"longValue": 7}))),
            Some("bigint"),
        ),
        (
            "a truth value",
            "SELECT :doc -> 'n' AS read",
            Some(parameter("doc", json!({"booleanValue": true}))),
            Some("boolean"),
        ),
        (
            "a string sent with the hint that makes it a date",
            "SELECT :doc ->> 'n' AS read",
            Some(json!({
                "name": "doc",
                "value": {"stringValue": "2026-10-22"},
                "typeHint": "DATE",
            })),
            Some("date"),
        ),
        (
            "a literal the statement casts to the document type",
            "SELECT ('{\"n\":1}'::jsonb) ->> 'n' AS read",
            None,
            None,
        ),
        (
            "a literal the statement casts to text",
            "SELECT ('{\"n\":1}'::text) ->> 'n' AS read",
            None,
            Some("text"),
        ),
        (
            "a column the schema declares as a document",
            "SELECT doc ->> 'n' AS read FROM held",
            None,
            None,
        ),
        (
            "a column the schema declares as text",
            "SELECT label ->> 'n' AS read FROM held",
            None,
            Some("text"),
        ),
        (
            "a column the schema declares as a number",
            "SELECT size ->> 'n' AS read FROM held",
            None,
            Some("integer"),
        ),
    ];

    for (case, statement, bound, refused_as) in rows {
        let mut members = json!({"sql": statement});
        if let Some(bound) = bound {
            members["parameters"] = json!([bound]);
        }
        let (status, body) = api.execute(members).await;
        let Some(arrived_as) = refused_as else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {statement} to be served, got {status} {body}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&body)),
            (400, "DatabaseErrorException"),
            "case {case:?}: expected the database's refusal, got {status} {body}"
        );
        // The operator is written at the place the engine RECEIVES it: a Data API statement
        // names its parameters and what the engine is handed is a positional parameter for
        // each of them, so a place after one falls where the shorter spelling leaves it.
        let operator = ["#>>", "->>", "->"]
            .into_iter()
            .find(|operator| statement.contains(operator))
            .expect("every refused case writes one of the operators");
        let written_at = statement
            .find(operator)
            .expect("the operator is in the statement")
            + 1;
        let bound_at = match bound {
            Some(_) => written_at - (":doc".len() - "$1".len()),
            None => written_at,
        };
        assert_eq!(
            body["message"],
            json!(format!(
                "ERROR: operator does not exist: {arrived_as} {operator} unknown; Hint: No \
                 operator matches the given name and argument types. You might need to add \
                 explicit type casts.; Position: {bound_at}; SQLState: 42883"
            )),
            "case {case:?}: expected the undefined-operator diagnostic, got {body}"
        );
    }

    // Nothing the refused statements carried was stored: the table still holds the one row
    // the setup wrote.
    let held = api
        .run(json!({"sql": "SELECT count(*) AS rows FROM held"}))
        .await;
    assert_eq!(
        held["records"],
        json!([[{"longValue": 1}]]),
        "a refused statement stores nothing: got {held}"
    );

    // And where the statement applies the SAME operator more than once, the refusal is about
    // the application that is not defined over its operand, reported at the place THAT
    // operator is written: the second one here, not the first.
    let statement = "SELECT doc ->> 'n' AS held, label ->> 'n' AS sent FROM held";
    let (status, body) = api.execute(json!({"sql": statement})).await;
    let second = statement
        .rfind("->>")
        .expect("the statement writes the operator twice")
        + 1;
    assert_eq!(
        (status, error_code(&body), body["message"].clone()),
        (
            400,
            "DatabaseErrorException",
            json!(format!(
                "ERROR: operator does not exist: text ->> unknown; Hint: No operator matches \
                 the given name and argument types. You might need to add explicit type \
                 casts.; Position: {second}; SQLState: 42883"
            ))
        ),
        "case \"the second application of one operator\": expected the refusal to report the \
         place that application is written, got {status} {body}"
    );

    // A path read is the CHAIN of single-key reads along its path, so a statement chaining
    // more of them than one call's tree may carry is refused as the request it is — before
    // anything is parsed, whatever the paths themselves turn out to hold.
    let chained = format!(
        "SELECT doc{} FROM held",
        " #> '{a}'".repeat(CHAINED_PATH_READS)
    );
    let (status, body) = api.execute(json!({"sql": chained})).await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ValidationException"),
        "case \"more chained path reads than one call runs\": expected the call to be refused, \
         got {status} {body}"
    );
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|message| message.contains("one level deeper")),
        "case \"more chained path reads than one call runs\": expected the statement-size \
         refusal, got {body}"
    );
}

/// How many chained path reads the case above writes: enough that the chains they expand into
/// pass the levels one call's statement tree may carry (the front end charges each path read
/// the keys a path may have, and a statement may ask for 1024 levels).
const CHAINED_PATH_READS: usize = 40;

/// RULE: the `Field` member a value comes back in is chosen by its COLUMN's declared type and
/// not by the storage class the engine happens to hold the value in, so a column that holds a
/// value written as characters — a character type, either spelling of a document, a UUID —
/// comes back in `stringValue` even when its content is a number. The same value in the
/// `formatRecordsAs=JSON` form of the result set is a JSON string, for the same reason.
///
/// The rows differ along the declared type and along the content stored in it.
#[tokio::test]
async fn a_column_that_holds_characters_comes_back_as_a_string() {
    let api = DataApi::new();

    // (case, the column's declaration, the value stored, the string it comes back as)
    let rows: &[(&str, &str, &str, &str)] = &[
        ("a document whose content is a number", "JSONB", "12067620", "12067620"),
        (
            "the other spelling of a document, whose content is a number",
            "JSON",
            "4",
            "4",
        ),
        (
            "a document whose content is a fraction",
            "JSONB",
            "1.5",
            "1.5",
        ),
        (
            "a document whose content is an object",
            "JSONB",
            r#"{"a":1}"#,
            r#"{"a":1}"#,
        ),
        ("text that reads as a number", "TEXT", "42", "42"),
        (
            "a UUID, which is no number at all",
            "UUID",
            "123e4567-e89b-12d3-a456-426614174000",
            "123e4567-e89b-12d3-a456-426614174000",
        ),
    ];

    for (index, (case, declared, stored, expected)) in rows.iter().enumerate() {
        let table = format!("characters_{index}");
        api.run(json!({
            "sql": format!("CREATE TABLE {table} (id INT PRIMARY KEY, held {declared})"),
        }))
        .await;
        let mut held = parameter("held", json!({"stringValue": stored}));
        if let Some(hint) = type_hint_for(declared) {
            held["typeHint"] = json!(hint);
        }
        api.run(json!({
            "sql": format!("INSERT INTO {table} (id, held) VALUES (1, :held)"),
            "parameters": [held],
        }))
        .await;
        let read = api
            .run(json!({"sql": format!("SELECT held FROM {table}")}))
            .await;
        assert_eq!(
            read["records"],
            json!([[{"stringValue": expected}]]),
            "case {case:?}: expected {expected:?} in stringValue, got {read}"
        );
        let as_json = api
            .run(json!({
                "sql": format!("SELECT held FROM {table}"),
                "formatRecordsAs": "JSON",
            }))
            .await;
        assert_eq!(
            as_json["formattedRecords"],
            json!(format!(
                "[{{{}:{}}}]",
                Value::String("held".to_string()),
                Value::String((*expected).to_string())
            )),
            "case {case:?}: expected the JSON form to carry a string, got {as_json}"
        );
    }
}

/// The `typeHint` that sends a string as a value of the column's declared type, for the
/// declarations the table above writes: a document takes the JSON hint and a UUID the UUID
/// one, and a character type takes a string as it is, with no hint at all.
fn type_hint_for(declared: &str) -> Option<&'static str> {
    match declared {
        "JSONB" | "JSON" => Some("JSON"),
        "UUID" => Some("UUID"),
        _ => None,
    }
}

/// RULE: `pg_typeof(<expression>)` answers the TYPE of its argument — PostgreSQL's "the data
/// type of the argument", written as that type's own SQL name — which is the same type
/// `columnMetadata` reports for a column of that expression.
///
/// The rows differ along where the type comes from: a column the schema declares, a cast the
/// statement writes, a literal, a JSON read of either kind, and a parameter, whose type the
/// request settles.
#[tokio::test]
async fn the_type_of_an_expression_is_the_type_the_catalog_holds_for_it() {
    let api = DataApi::new();
    given_a_document(&api).await;

    // (case, the expression, the type it is of, the parameter it binds)
    let rows: &[(&str, &str, &str, Option<Value>)] = &[
        (
            "a column the schema declares as a document",
            "pg_typeof(doc)",
            "jsonb",
            None,
        ),
        (
            "a column the schema declares as an integer",
            "pg_typeof(id)",
            "integer",
            None,
        ),
        (
            "a read as a sub-object",
            "pg_typeof(doc -> 'n')",
            "jsonb",
            None,
        ),
        (
            "a read as text",
            "pg_typeof(doc ->> 'n')",
            "text",
            None,
        ),
        (
            "a path read as text",
            "pg_typeof(doc #>> '{a,b}')",
            "text",
            None,
        ),
        (
            "a cast the statement writes",
            "pg_typeof('x'::varchar(8))",
            "character varying",
            None,
        ),
        (
            "a parameter sent as a document",
            "pg_typeof(:sent)",
            "jsonb",
            Some(json!({
                "name": "sent",
                "value": {"stringValue": "{}"},
                "typeHint": "JSON",
            })),
        ),
        (
            "the same parameter sent with no hint",
            "pg_typeof(:sent)",
            "text",
            Some(parameter("sent", json!({"stringValue": "{}"}))),
        ),
    ];

    for (case, expression, expected, bound) in rows {
        let mut members = json!({
            "sql": format!("SELECT CAST({expression} AS TEXT) AS named FROM docs WHERE id = 1"),
        });
        if let Some(bound) = bound {
            members["parameters"] = json!([bound]);
        }
        let answered = api.run(members).await;
        assert_eq!(
            answered["records"],
            json!([[{"stringValue": expected}]]),
            "case {case:?}: expected {expression} to be of type {expected:?}, got {answered}"
        );
    }
}
