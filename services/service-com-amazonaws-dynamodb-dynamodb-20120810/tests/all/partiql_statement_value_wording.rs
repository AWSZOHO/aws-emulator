// SPDX-License-Identifier: CC0-1.0

//! What the PartiQL statement surface refuses, and how it words it.
//!
//! The rules under test, each over a SET of inputs rather than one statement:
//!
//! 1. A key attribute value a statement SPELLS must be of a type a key attribute can have
//!    (`S`, `N` or `B` — the three `AttributeDefinition$AttributeType` names) and, for `S`
//!    and `B`, must not be empty ("Attribute values of type String and Binary must have a
//!    length greater than zero if the attribute is used as a key attribute for a table or
//!    index", the `PutItem$Item` doc). Both rules hold for every statement kind and on every
//!    surface that runs a statement, each in the statement surface's own sentence — which
//!    names no attribute for the empty value, because a statement spells its key values in
//!    its text instead of carrying them in a member.
//! 2. `Parameters` fills the statement's `?` markers in order: a list LONGER than the
//!    statement has markers for is served (the surplus entries fill nothing), while a marker
//!    the list has no entry for is refused.
//! 3. A value a marker stands for is stored as the value the request sent, so a number read
//!    back is the number submitted.
//! 4. `VALUES` is the language's row-value-constructor clause, so a `(` is the only thing
//!    that may follow it, and the several-item insert it states is served for no table — and
//!    a statement refused for either reason writes nothing.
//! 5. One batch addresses each item at most once, whatever its statements do with it.
//! 6. A statement that spells negative zero in a non-integer form is refused, naming the key
//!    the literal stands under; the integer `-0` spells the integer zero and is stored.
//! 7. A set a statement carries names its members BARE where a refusal echoes the collection,
//!    the parameters its markers stand for as much as the literals its text spells.
//! 8. A reserved word standing where an item of a `SELECT` list belongs is refused for that
//!    position, naming the keyword.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The sentence a statement earns for an empty key attribute value, over the word the rule
/// names the KIND of the value by.
fn empty_key_value(kind: &str) -> String {
    format!(
        "One or more key attribute values are not valid: The AttributeValue for a key \
         attribute cannot contain an empty {kind} value."
    )
}

/// The sentence a statement earns for a key attribute value whose type is none a key may
/// have, over the attribute and the type the statement spelled.
fn key_value_type(attribute: &str, supplied: &str) -> String {
    format!("Key value must be of type S, N, or B. Key name: {attribute}, Key type: {supplied}")
}

/// Run one `ExecuteStatement` and answer its status, error code and message.
async fn statement(router: &smithy_server_runtime::MultiServiceRouter, body: Value) -> (u16, String, String) {
    let (status, answered) = call(router, "ExecuteStatement", body).await;
    (status, error_code(&answered), message(&answered))
}

/// The per-entry error one slot of a batch carries: its `Code` and `Message`.
fn slot_error(answered: &Value, at: usize) -> (String, String) {
    let slot = &answered["Responses"][at];
    (
        slot["Error"]["Code"].as_str().unwrap_or_default().to_string(),
        slot["Error"]["Message"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// RULE 1: an empty `S`/`B` key value is refused in the statement surface's own sentence, in
/// every statement kind and on both the single-statement and the batched surface — and
/// nothing is written.
///
/// The rows differ in the statement KIND (the empty value stands in an item, in a `WHERE`
/// clause of a write and in a `WHERE` clause of a read), and in HOW the statement came by the
/// value (a literal its text spells, and a `?` marker one `Parameters` entry fills).
#[tokio::test]
async fn an_empty_key_value_is_refused_in_every_statement() {
    let router = emulator();
    create_active_table(&router, "strings", &[("pk", "HASH", "S")]).await;
    create_active_table(&router, "blobs", &[("pk", "HASH", "B")]).await;

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "an INSERT whose item spells the empty key",
            json!({"Statement": "INSERT INTO \"strings\" VALUE {'pk': '', 'v': 1}"}),
            "string",
        ),
        (
            "an INSERT whose item binds the empty key from a parameter",
            json!({"Statement": "INSERT INTO \"strings\" VALUE {'pk': ?, 'v': 1}",
                   "Parameters": [{"S": ""}]}),
            "string",
        ),
        (
            "an UPDATE whose clause pins the empty key",
            json!({"Statement": "UPDATE \"strings\" SET v = 1 WHERE pk = ''"}),
            "string",
        ),
        (
            "a DELETE whose clause pins the empty key",
            json!({"Statement": "DELETE FROM \"strings\" WHERE pk = ''"}),
            "string",
        ),
        (
            "a SELECT whose clause pins the empty key",
            json!({"Statement": "SELECT * FROM \"strings\" WHERE pk = ''"}),
            "string",
        ),
        (
            "a SELECT whose clause binds the empty key from a parameter",
            json!({"Statement": "SELECT * FROM \"strings\" WHERE pk = ?",
                   "Parameters": [{"S": ""}]}),
            "string",
        ),
        (
            // The rule is about the key attribute whatever type the table declared for it, so
            // a table keyed on BINARY earns the same sentence over the other kind word.
            "an INSERT whose item binds an empty binary key",
            json!({"Statement": "INSERT INTO \"blobs\" VALUE {'pk': ?, 'v': 1}",
                   "Parameters": [{"B": ""}]}),
            "binary",
        ),
        (
            "a SELECT whose clause binds an empty binary key",
            json!({"Statement": "SELECT * FROM \"blobs\" WHERE pk = ?", "Parameters": [{"B": ""}]}),
            "binary",
        ),
    ];

    for (case, body, kind) in rows {
        let expected = empty_key_value(kind);
        let (status, code, stated) = statement(&router, body.clone()).await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {status} {code} \
             {stated:?}"
        );

        // The same statement inside a batch reports the same sentence in ITS OWN slot, with
        // the call still answering HTTP 200.
        let batched = ok(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": [body]}),
        )
        .await;
        let (code, stated) = slot_error(&batched, 0);
        assert_eq!(
            (code.as_str(), stated.as_str()),
            ("ValidationError", expected.as_str()),
            "case {case:?} batched: expected the slot to carry ValidationError {expected:?}, \
             got {batched}"
        );
    }

    // Nothing of any of it was written: a key the refused statements could have landed holds
    // no item on either table, read back through a value of the type each table declares.
    for (table, probe) in [("strings", json!({"S": "x"})), ("blobs", json!({"B": "eA=="}))] {
        let read = ok(
            &router,
            "ExecuteStatement",
            json!({"Statement": format!("SELECT * FROM \"{table}\" WHERE pk = ?"),
                   "Parameters": [probe]}),
        )
        .await;
        assert_eq!(
            read["Items"],
            json!([]),
            "case the refused statements wrote nothing to {table}: got {read}"
        );
    }
}

/// RULE 1, the other half: a key attribute value whose TYPE is none a key may have is refused
/// naming the three types and the type the statement spelled.
///
/// The rows span the types outside `S`/`N`/`B` the model declares for an `AttributeValue` —
/// `NULL`, `BOOL`, `L`, `M`, `SS`, `NS`, `BS` (from
/// `smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeValue")`) — each as a
/// `?` marker's value, plus the two forms the statement text can spell itself.
#[tokio::test]
async fn a_key_value_of_a_type_no_key_can_have_is_refused() {
    let router = emulator();
    create_active_table(&router, "typed", &[("pk", "HASH", "S")]).await;

    let parameters: Vec<(&str, Value, &str)> = vec![
        ("a null", json!({"NULL": true}), "NULL"),
        ("a boolean", json!({"BOOL": true}), "BOOL"),
        ("a list", json!({"L": [{"S": "a"}]}), "L"),
        ("a document", json!({"M": {"a": {"S": "b"}}}), "M"),
        ("a string set", json!({"SS": ["a"]}), "SS"),
        ("a number set", json!({"NS": ["1"]}), "NS"),
        ("a binary set", json!({"BS": ["YWJj"]}), "BS"),
    ];
    for (case, value, named) in parameters {
        let expected = key_value_type("pk", named);
        let (status, code, stated) = statement(
            &router,
            json!({"Statement": "SELECT * FROM \"typed\" WHERE pk = ?", "Parameters": [value]}),
        )
        .await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} as a key value: expected 400 ValidationException {expected:?}, got \
             {status} {code} {stated:?}"
        );
    }

    // The same rule over the values the statement TEXT spells, in both the clause of a read
    // and the item of a write.
    for (case, text, named) in [
        (
            "a null literal in a clause",
            "SELECT * FROM \"typed\" WHERE pk = NULL",
            "NULL",
        ),
        (
            "a boolean literal in a clause",
            "SELECT * FROM \"typed\" WHERE pk = true",
            "BOOL",
        ),
        (
            "a list literal in an item",
            "INSERT INTO \"typed\" VALUE {'pk': ['a']}",
            "L",
        ),
        (
            "a document literal in an item",
            "INSERT INTO \"typed\" VALUE {'pk': {'a': 'b'}}",
            "M",
        ),
    ] {
        let expected = key_value_type("pk", named);
        let (status, code, stated) = statement(&router, json!({"Statement": text})).await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {status} {code} \
             {stated:?}"
        );
    }
}

/// RULE 2 and RULE 3: surplus `Parameters` entries fill nothing and the statement is served,
/// while a marker the list has no entry for is refused — and the value a marker DOES stand
/// for is stored as the request sent it.
///
/// The rows differ in how many entries the list carries beyond the markers, in the statement
/// kind the surplus is sent with, and in the type of the entry that filled a marker.
#[tokio::test]
async fn surplus_parameters_fill_nothing_and_bound_values_round_trip() {
    let router = emulator();
    create_active_table(&router, "spare", &[("pk", "HASH", "S")]).await;

    // Served: every row states fewer markers than the list carries entries.
    let served: Vec<(&str, &str, Value, Value)> = vec![
        (
            "a read with one spare entry",
            "ExecuteStatement",
            json!({"Statement": "SELECT * FROM \"spare\" WHERE pk = 'absent'",
                   "Parameters": [{"S": "spare"}]}),
            json!({"Items": []}),
        ),
        (
            "a read with several spare entries",
            "ExecuteStatement",
            json!({"Statement": "SELECT * FROM \"spare\" WHERE pk = ?",
                   "Parameters": [{"S": "absent"}, {"N": "1"}, {"BOOL": true}]}),
            json!({"Items": []}),
        ),
        (
            "a transaction with a spare entry",
            "ExecuteTransaction",
            json!({"TransactStatements": [
                {"Statement": "SELECT * FROM \"spare\" WHERE pk = 'absent'",
                 "Parameters": [{"S": "spare"}]},
            ]}),
            json!({"Responses": [{}]}),
        ),
    ];
    for (case, operation, body, expected) in served {
        let answered = ok(&router, operation, body).await;
        for (member, value) in expected.as_object().into_iter().flatten() {
            assert_eq!(
                &answered[member], value,
                "case {case:?}: expected {member} {value}, got {answered}"
            );
        }
    }

    // Refused: a marker the list runs out before stands for a value the request never sent.
    for (case, body) in [
        (
            "a marker with no entry at all",
            json!({"Statement": "SELECT * FROM \"spare\" WHERE pk = ?"}),
        ),
        (
            "one entry short of the markers",
            json!({"Statement": "SELECT * FROM \"spare\" WHERE pk = ? AND v = ?",
                   "Parameters": [{"S": "a"}]}),
        ),
    ] {
        let (status, code, stated) = statement(&router, body).await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (
                400,
                "ValidationException",
                "Number of parameters in request and statement don't match."
            ),
            "case {case:?}: expected the arity refusal, got {status} {code} {stated:?}"
        );
    }

    // A value a marker stood for is stored as the request sent it, surplus entries beside it.
    let stored: Vec<(&str, Value, Value)> = vec![
        ("a small integer", json!({"N": "3"}), json!({"N": "3"})),
        ("a larger integer", json!({"N": "150"}), json!({"N": "150"})),
        ("a negative fraction", json!({"N": "-0.5"}), json!({"N": "-0.5"})),
        (
            "a number at the documented precision",
            json!({"N": "1".repeat(38)}),
            json!({"N": "1".repeat(38)}),
        ),
        ("a string", json!({"S": "text"}), json!({"S": "text"})),
        ("a blob", json!({"B": "YWJj"}), json!({"B": "YWJj"})),
    ];
    for (case, parameter, expected) in stored {
        ok(
            &router,
            "ExecuteStatement",
            json!({"Statement": format!("INSERT INTO \"spare\" VALUE {{'pk': '{case}', 'v': ?}}"),
                   "Parameters": [parameter.clone(), {"S": "spare"}]}),
        )
        .await;
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": "spare", "Key": {"pk": {"S": case}}, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read["Item"]["v"], expected,
            "case {case:?}: the stored value is the one the parameter carried, got {read}"
        );
        let selected = ok(
            &router,
            "ExecuteStatement",
            json!({"Statement": format!("SELECT * FROM \"spare\" WHERE pk = '{case}'")}),
        )
        .await;
        assert_eq!(
            selected["Items"][0]["v"], expected,
            "case {case:?}: a SELECT reports the same stored value, got {selected}"
        );
    }
}

/// RULE 4: `VALUES` opens a row value constructor, so a `(` is the only thing that may follow
/// it, and the several-item insert a constructor states is served for no table — and neither
/// statement writes anything.
#[tokio::test]
async fn the_values_clause_states_an_insert_this_surface_serves_for_no_table() {
    let router = emulator();
    create_active_table(&router, "rows", &[("pk", "HASH", "S")]).await;

    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a tuple where the row value constructor's parenthesis belongs",
            "INSERT INTO \"rows\" VALUES {'pk': 'a'}",
            "Statement wasn't well formed, can't be processed: Expected LEFT_PAREN for row \
             value constructor",
        ),
        (
            "a bag where the parenthesis belongs",
            "INSERT INTO \"rows\" VALUES <<{'pk': 'b'}>>",
            "Statement wasn't well formed, can't be processed: Expected LEFT_PAREN for row \
             value constructor",
        ),
        (
            "a row value constructor with one row",
            "INSERT INTO \"rows\" VALUES ({'pk': 'c'})",
            "Unsupported operation: Inserting multiple items in a single statement is not \
             supported, use \"INSERT INTO tableName VALUE item\" instead",
        ),
        (
            "a row value constructor with two rows",
            "INSERT INTO \"rows\" VALUES ({'pk': 'd'}), ({'pk': 'e'})",
            "Unsupported operation: Inserting multiple items in a single statement is not \
             supported, use \"INSERT INTO tableName VALUE item\" instead",
        ),
    ];

    for (case, text, expected) in rows {
        let (status, code, stated) = statement(&router, json!({"Statement": text})).await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {status} {code} \
             {stated:?}"
        );
        // The batched surface reports the same refusal in the slot, and the call answers 200.
        let batched = ok(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": [{"Statement": text}]}),
        )
        .await;
        let (code, slot) = slot_error(&batched, 0);
        assert_eq!(
            (code.as_str(), slot.as_str()),
            ("ValidationError", expected),
            "case {case:?} batched: expected the slot to carry the same refusal, got {batched}"
        );
    }

    // The singular `VALUE` writes the item, which is what tells the refusals above from a
    // statement this surface serves.
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": "INSERT INTO \"rows\" VALUE {'pk': 'served'}"}),
    )
    .await;
    let read = ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": "SELECT * FROM \"rows\" WHERE pk = 'served'"}),
    )
    .await;
    assert_eq!(
        read["Items"],
        json!([{"pk": {"S": "served"}}]),
        "case the singular VALUE: the item is stored, got {read}"
    );
    // ...and none of the keys the refused statements named holds an item.
    for key in ["a", "b", "c", "d", "e"] {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": "rows", "Key": {"pk": {"S": key}}, "ConsistentRead": true}),
        )
        .await;
        assert!(
            read.get("Item").is_none(),
            "case the refused insert of {key:?}: nothing was written, got {read}"
        );
    }
}

/// RULE 5: one batch addresses each item at most once, whatever its statements do with it,
/// and a batch that names one twice is refused as a whole.
///
/// The rows differ in WHAT the two statements do with the item (two writes, two reads, a read
/// and a read of the same key spelled differently) and in how they address it (literals and
/// `?` markers), beside a batch that names two different items and is served.
#[tokio::test]
async fn a_batch_addresses_each_item_at_most_once() {
    let router = emulator();
    create_active_table(&router, "once", &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": "INSERT INTO \"once\" VALUE {'pk': 'held', 'v': 1}"}),
    )
    .await;

    let refused: Vec<(&str, Value)> = vec![
        (
            "two writes of one item",
            json!([{"Statement": "INSERT INTO \"once\" VALUE {'pk': 'twice'}"},
                   {"Statement": "UPDATE \"once\" SET v = 2 WHERE pk = 'twice'"}]),
        ),
        (
            "two reads of one item",
            json!([{"Statement": "SELECT * FROM \"once\" WHERE pk = 'held'"},
                   {"Statement": "SELECT * FROM \"once\" WHERE pk = 'held'"}]),
        ),
        (
            "two reads of one item, one addressed by a marker",
            json!([{"Statement": "SELECT * FROM \"once\" WHERE pk = 'held'"},
                   {"Statement": "SELECT * FROM \"once\" WHERE pk = ?",
                    "Parameters": [{"S": "held"}]}]),
        ),
        (
            "a read repeated behind another read",
            json!([{"Statement": "SELECT * FROM \"once\" WHERE pk = 'other'"},
                   {"Statement": "SELECT * FROM \"once\" WHERE pk = 'held'"},
                   {"Statement": "SELECT * FROM \"once\" WHERE pk = 'other'"}]),
        ),
    ];
    for (case, statements) in refused {
        let (status, answered) = call(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": statements}),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                message(&answered).as_str()
            ),
            (
                400,
                "ValidationException",
                "Provided list of item keys contains duplicates"
            ),
            "case {case:?}: expected the duplicate-keys refusal, got {status} with {answered}"
        );
    }

    // A refused batch applies nothing.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": "once", "Key": {"pk": {"S": "twice"}}, "ConsistentRead": true}),
    )
    .await;
    assert!(
        read.get("Item").is_none(),
        "case the refused batch: none of its statements was applied, got {read}"
    );

    // Two statements naming two items are served, which is what tells the rule from a batch
    // being refused for its statements.
    let served = ok(
        &router,
        "BatchExecuteStatement",
        json!({"Statements": [
            {"Statement": "SELECT * FROM \"once\" WHERE pk = 'held'"},
            {"Statement": "SELECT * FROM \"once\" WHERE pk = 'other'"},
        ]}),
    )
    .await;
    assert_eq!(
        served["Responses"][0]["Item"],
        json!({"pk": {"S": "held"}, "v": {"N": "1"}}),
        "case two items in one batch: each slot reports its own item, got {served}"
    );
    assert_eq!(
        served["Responses"][0]["TableName"],
        json!("once"),
        "case two items in one batch: each slot names the table it ran against, got {served}"
    );
}

/// RULE 6: a statement that spells negative zero in a NON-INTEGER form is refused, naming the
/// key the literal stands under; the integer `-0` denotes the integer zero and is stored.
///
/// The rows span the spellings of a negative zero (a fraction, an exponent, both, a padded
/// mantissa) and the places one can stand (the statement's own document, a nested one, a list
/// element, a bag member, a clause of a read and of an update).
#[tokio::test]
async fn negative_zero_is_refused_in_every_non_integer_spelling() {
    let router = emulator();
    create_active_table(&router, "zeroes", &[("pk", "HASH", "S")]).await;

    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a fraction in the statement's own document",
            "INSERT INTO \"zeroes\" VALUE {'pk': 'a', 'v': -0.0}".to_string(),
            "root",
        ),
        (
            "an exponent with no point",
            "INSERT INTO \"zeroes\" VALUE {'pk': 'b', 'v': -0e0}".to_string(),
            "root",
        ),
        (
            "a fraction with an exponent",
            "INSERT INTO \"zeroes\" VALUE {'pk': 'c', 'v': -0.00e5}".to_string(),
            "root",
        ),
        (
            "a member of a nested document",
            "INSERT INTO \"zeroes\" VALUE {'pk': 'd', 'm': {'x': -0.0}}".to_string(),
            "root.x",
        ),
        (
            "the second element of a list",
            "INSERT INTO \"zeroes\" VALUE {'pk': 'e', 'l': [1, -0.0]}".to_string(),
            "root[1]",
        ),
        (
            // A bag spells a SET, which holds its members in no order, so a member of one
            // stands under the key the bag itself stands under.
            "a member of a bag",
            "INSERT INTO \"zeroes\" VALUE {'pk': 'f', 's': <<-0.0>>}".to_string(),
            "root",
        ),
        (
            "the value a SET clause assigns",
            "UPDATE \"zeroes\" SET v = -0.0 WHERE pk = 'kept'".to_string(),
            "root",
        ),
        (
            "an operand of a read's clause",
            "SELECT * FROM \"zeroes\" WHERE v = -0.0".to_string(),
            "root",
        ),
    ];

    for (case, text, key) in rows {
        let (status, code, stated) = statement(&router, json!({"Statement": text.clone()})).await;
        let opens = format!("Negative zero decimal is not supported under key {key} at 1:");
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code} {stated:?}"
        );
        assert!(
            stated.starts_with(&opens),
            "case {case:?}: expected a message opening {opens:?}, got {stated:?}"
        );
    }

    // The integer `-0` spells the integer zero, which is stored and reads back canonical.
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": "INSERT INTO \"zeroes\" VALUE {'pk': 'integer', 'v': -0}"}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": "zeroes", "Key": {"pk": {"S": "integer"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["v"],
        json!({"N": "0"}),
        "case the integer -0: zero is stored, got {read}"
    );
}

/// RULE 7: a set a STATEMENT carries names its members bare where a refusal echoes the
/// collection — the literals its text spells and the parameters its markers stand for alike.
#[tokio::test]
async fn a_statement_names_a_duplicate_collection_bare() {
    let router = emulator();
    create_active_table(&router, "sets", &[("pk", "HASH", "S")]).await;

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a bag the item of an INSERT spells",
            json!({"Statement": "INSERT INTO \"sets\" VALUE {'pk': 'a', 's': <<'a', 'a'>>}"}),
            "[a, a]",
        ),
        (
            "a bag a SET clause assigns",
            json!({"Statement": "UPDATE \"sets\" SET s = <<'a', 'a'>> WHERE pk = 'a'"}),
            "[a, a]",
        ),
        (
            "a bag a read's clause compares with",
            json!({"Statement": "SELECT * FROM \"sets\" WHERE s = <<'b', 'b'>>"}),
            "[b, b]",
        ),
        (
            "a set one parameter carries into an item",
            json!({"Statement": "INSERT INTO \"sets\" VALUE {'pk': 'b', 's': ?}",
                   "Parameters": [{"SS": ["c", "c"]}]}),
            "[c, c]",
        ),
        (
            "a set one parameter carries into a clause",
            json!({"Statement": "SELECT * FROM \"sets\" WHERE s = ?",
                   "Parameters": [{"SS": ["d", "d"]}]}),
            "[d, d]",
        ),
    ];

    for (case, body, collection) in rows {
        let expected = format!(
            "One or more parameter values were invalid: Input collection {collection} contains \
             duplicates."
        );
        let (status, code, stated) = statement(&router, body).await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} {code} {stated:?}"
        );
    }
}

/// RULE 8: a reserved word of the dialect standing where an item of a `SELECT` list belongs is
/// refused for that position, naming the keyword in the one spelling the language holds its
/// keywords in.
#[tokio::test]
async fn a_keyword_in_a_select_list_is_refused_for_that_position() {
    let router = emulator();
    create_active_table(&router, "lists", &[("pk", "HASH", "S")]).await;

    for (case, text, keyword) in [
        ("the FROM keyword as the only item", "SELECT FROM \"lists\"", "from"),
        (
            "a clause keyword as the only item",
            "SELECT WHERE \"lists\"",
            "where",
        ),
        (
            "a keyword behind a path the list names",
            "SELECT pk, ORDER FROM \"lists\"",
            "order",
        ),
        (
            "the keyword spelled in lower case",
            "SELECT from \"lists\"",
            "from",
        ),
    ] {
        let expected = format!(
            "Statement wasn't well formed, can't be processed: Expected identifier or an \
             expression but found unexpected keyword '{keyword}' in a select list."
        );
        let (status, code, stated) = statement(&router, json!({"Statement": text})).await;
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} {code} {stated:?}"
        );
    }
}
