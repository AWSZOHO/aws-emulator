// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH ERROR a Glue request outside a modelled constraint is refused
//! with, and for the published bounds and value sets those refusals state.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test, each over a table of inputs rather than one request:
//!
//! * the CLAUSE a modelled constraint is refused with is one sentence whichever layer states
//!   it — AWS's `N validation error(s) detected: …` envelope over
//!   `Value '<the value as submitted>' at '<the member as a parameter>' failed to satisfy
//!   constraint: <requirement>` — and the value half is the value the REQUEST carried,
//!   whatever shape it had: a list is quoted as its bracketed elements and not as a count;
//! * WHICH error carries that clause is a property of the SURFACE: the surfaces whose
//!   recordings show Glue's own class answer it in their modelled `InvalidInputException`,
//!   whose capital-`Message` member carries it, and every other operation keeps the
//!   cross-service constraint validator's `ValidationException` and its lowercase `message`.
//!   One refusal is never both;
//! * a constraint broken by an ELEMENT of a list is stated at the LIST member, quoting the
//!   whole list and nesting every requirement the element shape declares, so two offending
//!   elements are one validation error about one member;
//! * a bound or a value set the service PUBLISHES is the one it holds a request to: the page
//!   sizes a listing serves and the languages a code generator accepts are listed in a
//!   refusal and admitted by the check, so a caller is never offered a value the service
//!   refuses nor refused one the list offered.
//!
//! The rows differ along what the rules generalise over: which operation read the member,
//! which member carried the value, which constraint class the value broke (a `@length`
//! maximum and minimum, a `@range` maximum and minimum, a `@pattern`, an enumerated value
//! set), and whether the value is a scalar or a collection.

use serde_json::{json, Value};

use crate::refusal_classification::one_clause;
use crate::wire::{call, emulator, error_code, ok};

/// `NameString`'s and `HashString`'s modelled `@length` bounds ("length 1..255",
/// `smithy_query(query="shape",shape="NameString")`), which the name and id members below
/// target. Written here independently of the service, so the suite pins the bounds and not
/// the code.
const MAX_NAME_CHARS: usize = 255;
const MIN_NAME_CHARS: usize = 1;

/// `NameString`'s modelled `@pattern`, as the model writes it
/// (`smithy_query(query="shape",shape="NameString")`) — the expression every element of a
/// name list has to satisfy. A clause quotes it without the anchoring pair.
const NAME_PATTERN: &str = r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$";

/// The most names one `BatchGetCustomEntityTypes` may address: `CustomEntityTypeNames`,
/// `length 1..50` (`smithy_query(query="operation",operation="BatchGetCustomEntityTypes")`).
const MAX_NAMES: usize = 50;

/// The most context words one custom pattern may carry: `ContextWords`, `length 1..20`
/// (`smithy_query(query="operation",operation="CreateCustomEntityType")`).
const MAX_CONTEXT_WORDS: usize = 20;

/// The most public keys one `UpdateDevEndpoint` may add: `PublicKeysList`, `length 0..5`
/// (`smithy_query(query="operation",operation="UpdateDevEndpoint")`).
const MAX_PUBLIC_KEYS: usize = 5;

/// The page sizes `GetSecurityConfigurations` serves, which are NOT the range its shared
/// `PageSize` type declares (1..1000): the live service refuses a page size of 201 at that
/// member stating 200 as the bound, so the surface publishes its own ceiling.
const MAX_PAGE_SIZE: i32 = 200;
const MIN_PAGE_SIZE: i32 = 1;

/// Every language a Glue code generator accepts, in the order a refusal lists them.
///
/// The model snapshot declares `PYTHON` and `SCALA`
/// (`smithy_query(query="shape",shape="Language")`); the live service's own refusal of a
/// value outside the type also lists the query language, and a value set a refusal lists is
/// the set the member accepts. The ORDER is the one the layer in front of this service
/// enumerates a value set in, which is derived from the values themselves.
const LANGUAGE_VALUE_SET: &str = "[SCALA, SQL, PYTHON]";

/// Which of the two errors a surface states a constraint refusal in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatedIn {
    /// The operation's own modelled `InvalidInputException`, whose capital-`Message` member
    /// carries the clause.
    ModelledError,
    /// The cross-service constraint validator's `ValidationException`, whose lowercase
    /// `message` member carries it.
    Validator,
}

impl StatedIn {
    /// The wire error code this error is answered under.
    fn code(self) -> &'static str {
        match self {
            Self::ModelledError => "InvalidInputException",
            Self::Validator => "ValidationException",
        }
    }

    /// The member the clause is carried in, and the one it must NOT be carried in.
    fn members(self) -> (&'static str, &'static str) {
        match self {
            Self::ModelledError => ("Message", "message"),
            Self::Validator => ("message", "Message"),
        }
    }
}

/// One refused request: the operation that read it, the body it sent, the clause it must be
/// refused with and the error that clause travels in.
struct Refused {
    case: &'static str,
    operation: &'static str,
    request: Value,
    clause: String,
    stated_in: StatedIn,
}

/// `elements` as a clause quotes a list: the elements in order, comma-separated, in brackets.
fn rendered_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The requirement a clause nests when a constraint of a NAME list's element shape was broken:
/// the element shape's whole declared set, in the order AWS states one — the `@length`
/// maximum, its minimum, then the `@pattern`.
fn name_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to \
         {MAX_NAME_CHARS}, Member must have length greater than or equal to {MIN_NAME_CHARS}, \
         Member must satisfy regular expression pattern: {}]",
        ::service_common::validation::unanchored(NAME_PATTERN)
    )
}

/// Submit each row and assert it is refused with exactly its clause, in exactly its error, and
/// that the other spelling of a message member is absent — one refusal is never both.
async fn assert_each_refusal(rows: &[Refused]) {
    let router = emulator();
    for row in rows {
        let (status, body) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: a value outside a modelled constraint is refused with 400, got \
             {status} with {body}",
            row.case
        );
        assert!(
            error_code(&body).ends_with(row.stated_in.code()),
            "case {:?}: expected {}, got {} in {body}",
            row.case,
            row.stated_in.code(),
            error_code(&body)
        );
        let (carries, absent) = row.stated_in.members();
        assert_eq!(
            body.get(carries).and_then(Value::as_str),
            Some(row.clause.as_str()),
            "case {:?}: the clause must be carried in {carries:?}, got {body}",
            row.case
        );
        assert!(
            body.get(absent).is_none(),
            "case {:?}: a refusal stated in {carries:?} carries no {absent:?}, got {body}",
            row.case
        );
    }
}

/// The surfaces whose recordings show Glue's own error class state a constraint refusal in
/// their modelled `InvalidInputException`, carrying the very same clause the validator would
/// have carried.
///
/// The rows differ along the operation, the member, the constraint class broken (a `@length`
/// maximum and minimum, a `@range` maximum and minimum) and whether the value is a scalar or a
/// collection.
#[tokio::test]
async fn a_surface_that_states_its_own_class_carries_the_clause_in_its_modelled_error() {
    let over_long = "d".repeat(MAX_NAME_CHARS + 1);
    let public_keys: Vec<String> = (0..=MAX_PUBLIC_KEYS)
        .map(|index| format!("ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB probe-key-{index}"))
        .collect();

    let rows = vec![
        Refused {
            case: "a result id past its modelled maximum",
            operation: "GetDataQualityResultV2",
            request: json!({ "ResultId": over_long }),
            clause: one_clause(
                &over_long,
                "resultId",
                &format!("Member must have length less than or equal to {MAX_NAME_CHARS}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "a result id below its modelled minimum",
            operation: "GetDataQualityResultV2",
            request: json!({ "ResultId": "" }),
            clause: one_clause(
                "",
                "resultId",
                &format!("Member must have length greater than or equal to {MIN_NAME_CHARS}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "a configuration name below its modelled minimum",
            operation: "GetSecurityConfiguration",
            request: json!({ "Name": "" }),
            clause: one_clause(
                "",
                "name",
                &format!("Member must have length greater than or equal to {MIN_NAME_CHARS}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "a configuration name past its modelled maximum",
            operation: "GetSecurityConfiguration",
            request: json!({ "Name": "n".repeat(MAX_NAME_CHARS + 1) }),
            clause: one_clause(
                &"n".repeat(MAX_NAME_CHARS + 1),
                "name",
                &format!("Member must have length less than or equal to {MAX_NAME_CHARS}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "a configuration name outside the member's expression",
            operation: "GetSecurityConfiguration",
            request: json!({ "Name": "bad\u{1}name" }),
            clause: one_clause(
                "bad\u{1}name",
                "name",
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    ::service_common::validation::unanchored(NAME_PATTERN)
                ),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "one public key too many, quoted as the list the request carried",
            operation: "UpdateDevEndpoint",
            request: json!({
                "EndpointName": "probe-endpoint",
                "AddPublicKeys": public_keys,
            }),
            clause: one_clause(
                &rendered_list(&public_keys),
                "addPublicKeys",
                &format!("Member must have length less than or equal to {MAX_PUBLIC_KEYS}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "a page size past the ceiling the listing publishes",
            operation: "GetSecurityConfigurations",
            request: json!({ "MaxResults": MAX_PAGE_SIZE + 1 }),
            clause: one_clause(
                &(MAX_PAGE_SIZE + 1).to_string(),
                "maxResults",
                &format!("Member must have value less than or equal to {MAX_PAGE_SIZE}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
        Refused {
            case: "a page size below the smallest the listing serves",
            operation: "GetSecurityConfigurations",
            request: json!({ "MaxResults": MIN_PAGE_SIZE - 1 }),
            clause: one_clause(
                &(MIN_PAGE_SIZE - 1).to_string(),
                "maxResults",
                &format!("Member must have value greater than or equal to {MIN_PAGE_SIZE}"),
            ),
            stated_in: StatedIn::ModelledError,
        },
    ];

    assert_each_refusal(&rows).await;
}

/// Every other operation keeps the cross-service validator's error and its lowercase member —
/// the other side of the same rule, so the error class is read off the surface and not off the
/// constraint that fired or the error set the operation models (each operation here models
/// `InvalidInputException` too).
///
/// The rows differ along the operation, the member, and whether the refused value is a
/// collection or an enumerated scalar.
#[tokio::test]
async fn every_other_surface_keeps_the_validators_error_and_its_lowercase_member() {
    let names: Vec<String> = (0..=MAX_NAMES)
        .map(|index| format!("unknown-pattern-{index:02}"))
        .collect();
    let context_words: Vec<String> = (0..=MAX_CONTEXT_WORDS)
        .map(|index| format!("term{index:02}"))
        .collect();

    let rows = vec![
        Refused {
            case: "one name too many, quoted as the list the request carried",
            operation: "BatchGetCustomEntityTypes",
            request: json!({ "Names": names }),
            clause: one_clause(
                &rendered_list(&names),
                "names",
                &format!("Member must have length less than or equal to {MAX_NAMES}"),
            ),
            stated_in: StatedIn::Validator,
        },
        Refused {
            case: "one context word too many, quoted as the list the request carried",
            operation: "CreateCustomEntityType",
            request: json!({
                "Name": "over-long-context",
                "RegexString": "[0-9]+",
                "ContextWords": context_words,
            }),
            clause: one_clause(
                &rendered_list(&context_words),
                "contextWords",
                &format!("Member must have length less than or equal to {MAX_CONTEXT_WORDS}"),
            ),
            stated_in: StatedIn::Validator,
        },
        Refused {
            case: "a language outside the set the generator accepts",
            operation: "CreateScript",
            request: json!({ "Language": "RUBY" }),
            clause: one_clause(
                "RUBY",
                "language",
                &format!("Member must satisfy enum value set: {LANGUAGE_VALUE_SET}"),
            ),
            stated_in: StatedIn::Validator,
        },
    ];

    assert_each_refusal(&rows).await;
}

/// A constraint broken by an ELEMENT of a list is stated at the LIST member: the whole list
/// quoted, every requirement the element shape declares nested inside one clause, and no
/// element position named — so two offending elements of one list are one validation error.
///
/// The rows differ along how the offending element breaks the element shape's set, where it
/// sits in the list, and how many of the list's elements are offending.
#[tokio::test]
async fn a_constraint_broken_by_a_list_element_is_stated_at_the_list_member() {
    let over_long = "n".repeat(MAX_NAME_CHARS + 1);
    let set = name_element_set();

    // (case, the names the batch addresses).
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("an element below the element minimum", vec![String::new()]),
        (
            "an element past the element maximum",
            vec![over_long.clone()],
        ),
        (
            "an offending element after a legal one",
            vec!["stored".to_string(), String::new()],
        ),
        (
            "two offending elements, which are one validation error",
            vec![String::new(), over_long.clone()],
        ),
    ];

    let refusals: Vec<Refused> = rows
        .into_iter()
        .map(|(case, names)| Refused {
            case,
            operation: "BatchGetCustomEntityTypes",
            request: json!({ "Names": names }),
            clause: one_clause(&rendered_list(&names), "names", &set),
            stated_in: StatedIn::Validator,
        })
        .collect();

    assert_each_refusal(&refusals).await;
}

/// The page sizes the configuration listing PUBLISHES are the ones it serves: a page at each
/// end of the published range is served and bounds the page, so the refusals above are
/// decisions at the bound and not a blanket refusal.
///
/// The rows are page sizes: the smallest the listing serves, one in between, the published
/// ceiling, and no page size at all.
#[tokio::test]
async fn the_published_page_size_range_is_served_at_both_its_bounds() {
    let router = emulator();
    let stored = ["alpha-configuration", "beta-configuration", "gamma-configuration"];
    for name in stored {
        ok(
            &router,
            "CreateSecurityConfiguration",
            &json!({
                "Name": name,
                "EncryptionConfiguration": { "S3Encryption": [{ "S3EncryptionMode": "SSE-S3" }] },
            }),
        )
        .await;
    }

    for requested in [Some(MIN_PAGE_SIZE), Some(2), Some(MAX_PAGE_SIZE), None] {
        let mut request = json!({});
        if let Some(size) = requested {
            request["MaxResults"] = json!(size);
        }
        let page = ok(&router, "GetSecurityConfigurations", &request).await;
        let listed = page
            .get("SecurityConfigurations")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        let expected = requested
            .map_or(stored.len(), |size| (size as usize).min(stored.len()));
        assert_eq!(
            listed, expected,
            "case page size {requested:?}: expected {expected} configurations on the page, got \
             {page}"
        );
    }
}

/// A continuation token this store did not issue for this listing names no position, so it is
/// refused rather than resolved against a name that happens to sort somewhere — while a token
/// the listing handed out resolves and continues the walk.
///
/// The rows differ along what the forged value is: a stored configuration's own name, an empty
/// token, a value of no shape at all, and an issued token with a character dropped.
#[tokio::test]
async fn a_continuation_token_the_listing_did_not_issue_is_refused() {
    let router = emulator();
    let stored = ["alpha-configuration", "beta-configuration"];
    for name in stored {
        ok(
            &router,
            "CreateSecurityConfiguration",
            &json!({
                "Name": name,
                "EncryptionConfiguration": { "S3Encryption": [{ "S3EncryptionMode": "SSE-S3" }] },
            }),
        )
        .await;
    }

    // The token the listing itself hands out resolves, and the page it reaches holds the
    // configuration the first page stopped before.
    let first = ok(
        &router,
        "GetSecurityConfigurations",
        &json!({ "MaxResults": 1 }),
    )
    .await;
    let issued = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a page with more to report carries a NextToken, got {first}"))
        .to_string();
    let second = ok(
        &router,
        "GetSecurityConfigurations",
        &json!({ "MaxResults": 1, "NextToken": issued }),
    )
    .await;
    assert_eq!(
        second["SecurityConfigurations"][0]["Name"].as_str(),
        Some(stored[1]),
        "an issued token continues the walk at the next stored configuration, got {second}"
    );

    for (case, forged) in [
        ("a stored configuration's own name", stored[0].to_string()),
        ("an empty token", String::new()),
        ("not a handle at all", "!!!!".to_string()),
        (
            "an issued token with its last character dropped",
            issued[..issued.len() - 1].to_string(),
        ),
    ] {
        let (status, body) = call(
            &router,
            "GetSecurityConfigurations",
            &json!({ "NextToken": forged }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token this listing did not issue is refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some("Invalid marker string"),
            "case {case:?}: unexpected wording, got {body}"
        );
    }
}

/// The languages a refusal LISTS are the ones the generator accepts: each value of the
/// published set is served and answers the code in one of the two members the response models,
/// and every value outside it is refused with the set — at BOTH members of the enumerated type,
/// because the set belongs to the type and not to a member or an operation.
///
/// The rows differ along which published value was asked for — including the one the model
/// snapshot does not declare — along which member carried it, and, for the refusals, along how
/// the value departs from the set (an unknown name, a published value of another case, a value
/// no model declares).
#[tokio::test]
async fn the_published_language_set_is_both_listed_and_accepted() {
    let router = emulator();
    let graph = json!([{ "Id": "source", "NodeType": "DataSource", "Args": [] }]);

    // (the language asked for, the member its code comes back in).
    for (language, member) in [
        ("PYTHON", "PythonScript"),
        ("SCALA", "ScalaCode"),
        // The value the model snapshot does not declare: the response models no member of its
        // own for it, and `PythonScript` is what a request naming no language is answered in.
        ("SQL", "PythonScript"),
    ] {
        let answered = ok(
            &router,
            "CreateScript",
            &json!({ "DagNodes": graph, "Language": language }),
        )
        .await;
        assert!(
            answered
                .get(member)
                .and_then(Value::as_str)
                .is_some_and(|code| !code.is_empty()),
            "case {language:?}: the generated code must come back in {member}, got {answered}"
        );
    }

    let clause = format!("Member must satisfy enum value set: {LANGUAGE_VALUE_SET}");
    for value in ["JAVA", "python", "Scala", "sql"] {
        let (status, body) = call(
            &router,
            "CreateScript",
            &json!({ "DagNodes": graph, "Language": value }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {value:?}: a language outside the published set is refused, got {status} \
             with {body}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(one_clause(value, "language", &clause).as_str()),
            "case {value:?}: the refusal must list the set the generator accepts, got {body}"
        );
    }

    // The OTHER member of the same enumerated type: `GetPlan` is judged against the one
    // accepted set too, which is what the type — rather than a member or an operation — owns.
    // Its language is read before the plan's destination is, so a published value reaches the
    // destination requirement and a value outside the set never does.
    let plan = json!({
        "Mapping": [],
        "Source": { "DatabaseName": "language_db", "TableName": "language_table" },
    });
    for language in ["PYTHON", "SCALA", "SQL"] {
        let mut request = plan.clone();
        request["Language"] = json!(language);
        let (status, body) = call(&router, "GetPlan", &request).await;
        assert_eq!(
            status, 400,
            "case GetPlan {language:?}: the plan states no destination, so it is refused for \
             that, got {status} with {body}"
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some("Either Sinks or Location must be non-empty."),
            "case GetPlan {language:?}: a published language must reach the destination \
             requirement rather than the value set, got {body}"
        );
    }
    for value in ["JAVA", "python"] {
        let mut request = plan.clone();
        request["Language"] = json!(value);
        let (status, body) = call(&router, "GetPlan", &request).await;
        assert_eq!(
            status, 400,
            "case GetPlan {value:?}: a language outside the published set is refused, got \
             {status} with {body}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(one_clause(value, "language", &clause).as_str()),
            "case GetPlan {value:?}: the refusal must list the same set the other member's \
             does, got {body}"
        );
    }
}

/// A `RegexString` that is no regular expression at all describes no detection, so the create
/// is refused and stores nothing — while one the engine reads is stored and read back.
///
/// The rows differ along how the value fails to be an expression, and — on the accepted side —
/// along which constructs the expression uses.
#[tokio::test]
async fn a_regex_string_that_is_no_expression_is_refused() {
    let router = emulator();

    for (case, expression) in [
        ("an unclosed character class", "[0-9"),
        ("an unclosed group", "(abc"),
        ("a character class range that runs backwards", "[z-a]"),
        ("a repetition with nothing to repeat", "*"),
    ] {
        let (status, body) = call(
            &router,
            "CreateCustomEntityType",
            &json!({ "Name": "rejected-pattern", "RegexString": expression }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value that is no expression is refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some("RegexString is not valid"),
            "case {case:?}: unexpected wording, got {body}"
        );
        let (status, read) = call(
            &router,
            "GetCustomEntityType",
            &json!({ "Name": "rejected-pattern" }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create stores nothing, got {status} with {read}"
        );
    }

    for (index, expression) in [
        "[0-9]+",
        r"\d{3}-\d{2}-\d{4}",
        r"(?i)customer[-_]?id",
        "(a|b)+c?",
    ]
    .iter()
    .enumerate()
    {
        let name = format!("stored-pattern-{index}");
        ok(
            &router,
            "CreateCustomEntityType",
            &json!({ "Name": name, "RegexString": expression }),
        )
        .await;
        let read = ok(&router, "GetCustomEntityType", &json!({ "Name": name })).await;
        assert_eq!(
            read["RegexString"].as_str(),
            Some(*expression),
            "case {expression:?}: the read must report the expression the create stored, got \
             {read}"
        );
    }
}
