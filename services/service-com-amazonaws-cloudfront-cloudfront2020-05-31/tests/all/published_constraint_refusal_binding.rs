// SPDX-License-Identifier: CC0-1.0

//! A value outside a constraint this API publishes for the member that carried it, in every
//! BINDING a member travels in, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the request boundary and serialization — the same path a client takes.
//!
//! RULE: a request naming a value outside a constraint this API publishes for the member it
//! travelled in — outside its `@length`, outside its `@pattern` — is a request this API cannot
//! read, so it is refused HTTP 400 `MalformedXML` under the sentence that counts the
//! violations and names, for each, the value, the member and the requirement it broke. A
//! constraint is part of the schema this API publishes for the request, so the binding the
//! value travelled in says nothing about the defect: a member of the request's document, a
//! label of the URI and a member nested inside the payload are all the same schema.
//! `ValidationException` is no error this service's model declares, so a client catching
//! CloudFront's own errors would fall through to a generic failure instead of its
//! input-correction path. A `@pattern` is reported as the pattern the SERVICE enforces —
//! unanchored, since a pattern constraint is a containment test — rather than as the anchored
//! text the model spells.
//!
//! The rows span what the rule generalises over: the BINDING (a member of the request
//! document, a label of the URI, a `@sensitive` member whose value is never echoed), the
//! CONSTRAINT broken (a `@length` maximum, a `@length` minimum, a `@pattern`, and one member
//! breaking two at once), the operation and the method (`POST`, `PUT`, `DELETE`), and the
//! VALUE (at each published bound, one past it, and far past it). The sentences are LITERALS
//! here, so a wrong constant in the crate cannot make this suite pass.
//!
//! The harness (the router and the request helpers) is [`crate::distribution_lifecycle`]'s,
//! reused rather than copied.

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::response_headers_policy_lifecycle::escape;

/// The code CloudFront answers a request it cannot read with.
const MALFORMED_XML: &str = "MalformedXML";

/// The code the FRAMEWORK names a request it refused before any handler ran. Not a shape this
/// service's model declares, so no response of this service may carry it for a value outside a
/// published constraint.
const FRAMEWORK_REFUSAL_CODE: &str = "ValidationException";

/// The pattern `AnycastIpListName`, `KeyValueStoreName` and `FunctionName` all carry, as the
/// SERVICE states it: the model spells it `^[a-zA-Z0-9-_]{1,64}$`
/// (`smithy_query(query="operation",operation="CreateAnycastIpList,CreateKeyValueStore,\
/// CreateConnectionFunction")`), and a `@pattern` is a containment test, so the anchors are no
/// part of what a caller has to satisfy.
const STATED_NAME_PATTERN: &str = "[a-zA-Z0-9-_]{1,64}";

/// The published bounds the rows sit at, from the model: `KeyValueStoreName`,
/// `AnycastIpListName` and `FunctionName` are `@length` 1..64, `ResourceId` 1..64,
/// `KeyValueStoreComment` 0..128 and `FunctionEventObject` 0..40960.
const MIN_NAME: usize = 1;
const MAX_NAME: usize = 64;
const MAX_RESOURCE_ID: usize = 64;
const MAX_COMMENT: usize = 128;
const MAX_CONNECTION_OBJECT: usize = 40_960;

/// A version token: every row addressing a resource carries one, because `If-Match` is a
/// required member of those inputs and a request missing it would be refused for THAT instead
/// of for the value under test. Its value is never reached — the boundary decides first.
const IF_MATCH: &str = "E2QWRUHEXAMPLE";

/// One request whose value is outside a constraint this API publishes, and the sentence this
/// service refuses it with.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<String>,
    if_match: Option<&'static str>,
    /// The whole `Message` the refusal carries.
    message: String,
}

/// The `Message` a refusal carries.
fn message_of(answer: &Answer) -> String {
    answer
        .root()
        .find_text("Message")
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal of ONE violation states.
fn one_violation(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// One clause: the value echoed, the member named and the requirement broken.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement a `@length` maximum states.
fn length_max(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement a `@length` minimum states.
fn length_min(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a `@pattern` states, as the service states the pattern.
fn pattern_requirement() -> String {
    format!("Member must satisfy regular expression pattern: {STATED_NAME_PATTERN}")
}

/// The `CreateAnycastIpListRequest` document naming `name`, with an `IpCount` every bound
/// admits, so the row is about the NAME.
fn anycast_xml(name: &str) -> String {
    format!(
        "<CreateAnycastIpListRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{}</Name><IpCount>3</IpCount></CreateAnycastIpListRequest>",
        escape(name)
    )
}

/// The `CreateKeyValueStoreRequest` document naming `name` and `comment`.
fn key_value_store_xml(name: &str, comment: &str) -> String {
    format!(
        "<CreateKeyValueStoreRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{}</Name><Comment>{}</Comment></CreateKeyValueStoreRequest>",
        escape(name),
        escape(comment)
    )
}

/// The `UpdateKeyValueStoreRequest` document carrying `comment`.
fn key_value_store_update_xml(comment: &str) -> String {
    format!(
        "<UpdateKeyValueStoreRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Comment>{}</Comment></UpdateKeyValueStoreRequest>",
        escape(comment)
    )
}

/// The `TestConnectionFunctionRequest` document carrying `object` as the event object a test
/// run is given, in the padded standard base64 a restXml blob member travels as.
fn test_connection_function_xml(object: &[u8]) -> String {
    format!(
        "<TestConnectionFunctionRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <ConnectionObject>{}</ConnectionObject></TestConnectionFunctionRequest>",
        ::aws_smithy_types::base64::encode(object)
    )
}

/// The `CreateConnectionFunctionRequest` document naming `name`, with a configuration and code
/// every bound admits, so the row is about the NAME.
fn connection_function_xml(name: &str) -> String {
    format!(
        "<CreateConnectionFunctionRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{}</Name>\
         <ConnectionFunctionConfig><Comment>a connection function</Comment>\
         <Runtime>cloudfront-js-2.0</Runtime></ConnectionFunctionConfig>\
         <ConnectionFunctionCode>{}</ConnectionFunctionCode>\
         </CreateConnectionFunctionRequest>",
        escape(name),
        ::aws_smithy_types::base64::encode(b"function handler(event) { return event.request; }")
    )
}

/// Every row under test.
fn rows() -> Vec<Row> {
    // A name drawing a character its pattern excludes, inside the length bound: the one
    // constraint broken is the pattern.
    let dotted_name = "anycast.ip.list".to_string();
    // A name one character past the length bound that the pattern still admits: the one
    // constraint broken is the length.
    let long_name = "n".repeat(MAX_NAME + 1);
    // A name both past the length bound and outside the pattern: TWO violations, one message.
    let long_dotted_name = format!("{}.tail", "s".repeat(MAX_NAME));
    // A comment one character past its bound, and one far past it.
    let long_comment = "c".repeat(MAX_COMMENT + 1);
    let longer_comment = "c".repeat(MAX_COMMENT * 2);
    // An identifier one character past the bound `ResourceId` carries.
    let long_id = "f".repeat(MAX_RESOURCE_ID + 1);

    vec![
        Row {
            case: "CreateAnycastIpList with a name outside the pattern of its member",
            method: "POST",
            uri: format!("/{API_VERSION}/anycast-ip-list"),
            body: Some(anycast_xml(&dotted_name)),
            if_match: None,
            message: one_violation(&clause(
                &dotted_name,
                "name",
                &pattern_requirement(),
            )),
        },
        Row {
            // The pattern these names carry is itself bounded at the same length, so a name
            // one character past the bound breaks the length AND the pattern: two violations,
            // one message, counted in the plural.
            case: "CreateKeyValueStore with a name one character past its length bound",
            method: "POST",
            uri: format!("/{API_VERSION}/key-value-store"),
            body: Some(key_value_store_xml(&long_name, "within every bound")),
            if_match: None,
            message: format!(
                "2 validation errors detected: {}; {}",
                clause(&long_name, "name", &length_max(MAX_NAME)),
                clause(&long_name, "name", &pattern_requirement()),
            ),
        },
        Row {
            case: "CreateKeyValueStore with the empty name its length bound excludes",
            method: "POST",
            uri: format!("/{API_VERSION}/key-value-store"),
            body: Some(key_value_store_xml("", "within every bound")),
            if_match: None,
            message: format!(
                "2 validation errors detected: {}; {}",
                clause("", "name", &length_min(MIN_NAME)),
                clause("", "name", &pattern_requirement()),
            ),
        },
        Row {
            case: "CreateKeyValueStore with a name far past its length bound AND outside its \
                   pattern",
            method: "POST",
            uri: format!("/{API_VERSION}/key-value-store"),
            body: Some(key_value_store_xml(&long_dotted_name, "within every bound")),
            if_match: None,
            message: format!(
                "2 validation errors detected: {}; {}",
                clause(&long_dotted_name, "name", &length_max(MAX_NAME)),
                clause(&long_dotted_name, "name", &pattern_requirement()),
            ),
        },
        Row {
            case: "CreateKeyValueStore with a comment one character past its length bound",
            method: "POST",
            uri: format!("/{API_VERSION}/key-value-store"),
            body: Some(key_value_store_xml("within-every-bound", &long_comment)),
            if_match: None,
            message: one_violation(&clause(
                &long_comment,
                "comment",
                &length_max(MAX_COMMENT),
            )),
        },
        Row {
            case: "UpdateKeyValueStore with a comment far past its length bound",
            method: "PUT",
            uri: format!("/{API_VERSION}/key-value-store/within-every-bound"),
            body: Some(key_value_store_update_xml(&longer_comment)),
            if_match: Some(IF_MATCH),
            message: one_violation(&clause(
                &longer_comment,
                "comment",
                &length_max(MAX_COMMENT),
            )),
        },
        Row {
            case: "DeleteConnectionFunction with an identifier past the bound its label \
                   carries",
            method: "DELETE",
            uri: format!("/{API_VERSION}/connection-function/{long_id}"),
            body: None,
            if_match: Some(IF_MATCH),
            message: one_violation(&clause(&long_id, "id", &length_max(MAX_RESOURCE_ID))),
        },
        Row {
            case: "PublishConnectionFunction with an identifier past the bound its label \
                   carries",
            method: "POST",
            uri: format!("/{API_VERSION}/connection-function/{long_id}/publish"),
            body: None,
            if_match: Some(IF_MATCH),
            message: one_violation(&clause(&long_id, "id", &length_max(MAX_RESOURCE_ID))),
        },
        Row {
            case: "TestConnectionFunction with an identifier past the bound its label carries",
            method: "POST",
            uri: format!("/{API_VERSION}/connection-function/{long_id}/test"),
            body: Some(test_connection_function_xml(b"{\"request\":{}}")),
            if_match: Some(IF_MATCH),
            message: one_violation(&clause(&long_id, "id", &length_max(MAX_RESOURCE_ID))),
        },
        Row {
            // `FunctionEventObject` is `@sensitive`, so the refusal names the member and the
            // requirement and echoes NO value.
            case: "TestConnectionFunction with an event object past its length bound",
            method: "POST",
            uri: format!("/{API_VERSION}/connection-function/within-every-bound/test"),
            body: Some(test_connection_function_xml(
                &vec![b'x'; MAX_CONNECTION_OBJECT + 1],
            )),
            if_match: Some(IF_MATCH),
            message: one_violation(&format!(
                "Value at 'connectionObject' failed to satisfy constraint: {}",
                length_max(MAX_CONNECTION_OBJECT)
            )),
        },
        Row {
            case: "UpdateConnectionFunction with an identifier past the bound its label \
                   carries",
            method: "PUT",
            uri: format!("/{API_VERSION}/connection-function/{long_id}"),
            body: Some(format!(
                "<UpdateConnectionFunctionRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <ConnectionFunctionConfig><Comment>a connection function</Comment>\
                 <Runtime>cloudfront-js-2.0</Runtime></ConnectionFunctionConfig>\
                 <ConnectionFunctionCode>{}</ConnectionFunctionCode>\
                 </UpdateConnectionFunctionRequest>",
                ::aws_smithy_types::base64::encode(b"function handler(e) { return e.request; }")
            )),
            if_match: Some(IF_MATCH),
            message: one_violation(&clause(&long_id, "id", &length_max(MAX_RESOURCE_ID))),
        },
        Row {
            case: "CreateConnectionFunction with a name past its length bound AND outside its \
                   pattern",
            method: "POST",
            uri: format!("/{API_VERSION}/connection-function"),
            body: Some(connection_function_xml(&long_dotted_name)),
            if_match: None,
            message: format!(
                "2 validation errors detected: {}; {}",
                clause(&long_dotted_name, "name", &length_max(MAX_NAME)),
                clause(&long_dotted_name, "name", &pattern_requirement()),
            ),
        },
    ]
}

/// Every value outside a constraint this API publishes is refused HTTP 400 `MalformedXML`
/// under the sentence that names the member and the requirement it broke — in whatever binding
/// the value travelled, and never with the framework's own `ValidationException`.
#[tokio::test]
async fn a_value_outside_a_published_constraint_is_refused_as_malformed_xml() {
    let router = emulator();

    for row in rows() {
        let answer = call(
            &router,
            row.method,
            &row.uri,
            row.body.as_deref(),
            row.if_match,
        )
        .await;
        let case = row.case;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            MALFORMED_XML,
            "case {case}: expected {MALFORMED_XML}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        assert_ne!(
            answer.error_code(),
            FRAMEWORK_REFUSAL_CODE,
            "case {case}: no response may carry the framework's own code, got {}",
            answer.raw
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, row.message,
            "case {case}: expected the sentence {:?}, got {actual:?}",
            row.message
        );
        assert!(
            !actual.contains('^') && !actual.contains('$'),
            "case {case}: a pattern is reported unanchored, got {actual:?}"
        );
    }
}

/// The control: a value AT each published bound is inside the constraint, so it is read rather
/// than refused — the rule is about values OUTSIDE a bound, not about the bound itself.
#[tokio::test]
async fn a_value_at_a_published_bound_is_read() {
    let router = emulator();

    // (case, the name, the comment) — the longest name the pattern and the length admit, the
    // shortest name the length admits, a comment exactly at its bound and the empty comment
    // the bound's minimum admits.
    let rows: [(&str, String, String); 3] = [
        (
            "the longest admissible name beside the longest admissible comment",
            "n".repeat(MAX_NAME),
            "c".repeat(MAX_COMMENT),
        ),
        (
            "the shortest admissible name beside the empty comment",
            "n".to_string(),
            String::new(),
        ),
        (
            "a name drawing every class the pattern admits",
            "Store-9_name".to_string(),
            "a comment".to_string(),
        ),
    ];

    for (case, name, comment) in rows {
        let answer = call(
            &router,
            "POST",
            &format!("/{API_VERSION}/key-value-store"),
            Some(&key_value_store_xml(&name, &comment)),
            None,
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected HTTP 201, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.root().text_at("Name"),
            Some(name.as_str()),
            "case {case}: expected the store to be stored under {name:?}, got {}",
            answer.raw
        );
    }
}
