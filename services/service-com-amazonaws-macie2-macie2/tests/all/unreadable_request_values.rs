// SPDX-License-Identifier: CC0-1.0

//! Which class of refusal a bad request body earns from this service, end to end over the
//! production router: a value that never BECAME a value against one that was read and then
//! broke a rule the model declares.
//!
//! The rule under test has two halves, and the halves answer in different error classes:
//!
//! * a body value whose JSON class the modelled type of the member it is bound to admits no
//!   reading of is refused by the protocol's own deserialization layer — HTTP 400 under an
//!   error type that is NOT the modelled `ValidationException`, with the reason in the
//!   capitalised `Message` member. WHICH sentence it states follows the member's modelled
//!   KIND: an aggregate member (a list, a map, or the object a structure travels as) is
//!   framed rather than coerced, so its refusal names the JSON form that member is read from
//!   and that it may be null; a scalar member is coerced, so its refusal names the CLASS of
//!   value the caller sent and the modelled type that value could not become — never the
//!   value itself;
//! * a value that WAS read and then broke a modelled rule keeps the modelled
//!   `ValidationException` and the constraint envelope, in the lowercase `message` member —
//!   with the admissible values of an enumerated type listed in the order the front door walks
//!   its own table of them rather than in the order the model declares them.
//!
//! Each case dispatches a real `restJson1` request through the harness
//! `macie_session_and_custom_data_identifiers` builds, so what is pinned is the HTTP behaviour
//! and the response body rather than a function called directly.

use super::macie_session_and_custom_data_identifiers::{
    call_reporting_error_type, emulator, error_code, error_message,
};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// The error type a request whose body could not be deserialized is refused under: the
/// protocol's own class, not one of this service's modelled shapes. Spelled out here rather
/// than read from the crate, so this expectation can fail.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The modelled error this service refuses a value that WAS read and then broke a rule with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A Macie resource ARN of the signing region, for the routes that address one.
fn resource_arn() -> String {
    format!(
        "arn:aws:macie2:{REGION}:{}:custom-data-identifier/227efdf0-148e-4858-839b-30b9a4d4cf77",
        ::engine::emulator_account_id()
    )
}

/// One value as a non-greedy `@httpLabel`: a Macie ARN carries both `:` and `/`, so every
/// character outside the unreserved set is percent-encoded.
fn label(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// One refused request: the call it makes and the sentence the deserialization layer states.
struct Unreadable {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: &'static str,
    message: &'static str,
}

/// A body value the modelled member it is bound to cannot be read from is refused in the
/// protocol's own class, stating the form an aggregate member is read from or the coercion a
/// scalar one could not make.
///
/// The rows differ along what the rule generalises over: the operation and the route it is
/// bound to, the modelled KIND of the member the value was bound to (list, map, structure,
/// integer, string), and the CLASS of value sent (string, number, boolean, array, object).
/// Two rows send two different strings to the same integer member, which is what pins the
/// sentence on the value's CLASS rather than on the value. None of them needs a Macie session:
/// the refusal is settled before any handler runs.
#[tokio::test]
async fn an_unreadable_body_value_is_refused_in_the_protocols_own_class() {
    let arn = resource_arn();
    let rows: Vec<Unreadable> = vec![
        Unreadable {
            case: "a string where a list of identifier ids is modelled",
            method: "POST",
            uri: "/custom-data-identifiers/get".to_string(),
            body: r#"{"ids":"227efdf0-148e-4858-839b-30b9a4d4cf77"}"#,
            message: "Expected list or null",
        },
        Unreadable {
            case: "a number where that same list is modelled",
            method: "POST",
            uri: "/custom-data-identifiers/get".to_string(),
            body: r#"{"ids":7}"#,
            message: "Expected list or null",
        },
        Unreadable {
            case: "a string where a list of account ids is modelled",
            method: "POST",
            uri: "/invitations".to_string(),
            body: r#"{"accountIds":"000000000000"}"#,
            message: "Expected list or null",
        },
        Unreadable {
            case: "a list where a map of tags is modelled",
            method: "POST",
            uri: format!("/tags/{}", label(&arn)),
            body: r#"{"tags":["owner"]}"#,
            message: "Expected map or null",
        },
        Unreadable {
            case: "a string where the sort criteria structure is modelled",
            method: "POST",
            uri: "/datasources/search-resources".to_string(),
            body: r#"{"sortCriteria":"ACCOUNT_ID"}"#,
            message: "Expected structure or null",
        },
        Unreadable {
            case: "a string where a page size is modelled",
            method: "POST",
            uri: "/datasources/search-resources".to_string(),
            body: r#"{"maxResults":"STRING_VALUE"}"#,
            message: "STRING_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "another string where that same page size is modelled",
            method: "POST",
            uri: "/datasources/search-resources".to_string(),
            body: r#"{"maxResults":"twenty five"}"#,
            message: "STRING_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a flag where a page size is modelled",
            method: "POST",
            uri: "/datasources/search-resources".to_string(),
            body: r#"{"maxResults":true}"#,
            message: "BOOLEAN_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a list where a page size is modelled",
            method: "POST",
            uri: "/datasources/search-resources".to_string(),
            body: r#"{"maxResults":[25]}"#,
            message: "ARRAY_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "an object where a page token is modelled",
            method: "POST",
            uri: "/datasources/search-resources".to_string(),
            body: r#"{"nextToken":{"page":2}}"#,
            message: "OBJECT_VALUE can not be converted to a String",
        },
    ];

    let router = emulator();
    for row in &rows {
        let (status, error_type, reply) =
            call_reporting_error_type(&router, REGION, row.method, &row.uri, row.body).await;
        assert_eq!(
            status, 400,
            "case {:?}: a value that cannot be read must be refused 400, got {status} \
             with {reply:?}",
            row.case
        );
        let stated = reply["Message"].as_str().unwrap_or_default();
        assert_eq!(
            stated, row.message,
            "case {:?}: expected {:?}, got {stated:?} in {reply:?}",
            row.case, row.message
        );
        // The reason travels in the capitalised member the protocol-level refusal names,
        // and in no other: a client reading this class finds nothing under the lowercase
        // one the modelled errors carry.
        assert_eq!(
            error_message(&reply),
            "",
            "case {:?}: the reason belongs in `Message` alone, got {reply:?}",
            row.case
        );
        let named = error_type.as_deref().unwrap_or_default();
        assert_ne!(
            named, VALIDATION_EXCEPTION,
            "case {:?}: a value that never became a value is not a constraint violation, \
             got {named:?}",
            row.case
        );
        assert_eq!(
            named, SERIALIZATION_EXCEPTION,
            "case {:?}: expected the protocol's own error type, got {named:?}",
            row.case
        );
        assert_eq!(
            error_code(&reply),
            SERIALIZATION_EXCEPTION,
            "case {:?}: the body must name the same shape as the header, got {reply:?}",
            row.case
        );
    }
}

/// A value that READS into its member and then breaks a rule the model declares keeps the
/// modelled `ValidationException` and the framework's constraint envelope — with an
/// enumerated type's admissible values listed in the order the front door walks its own
/// table of them.
///
/// The rows differ along what the rule generalises over: which operation carries the
/// enumerated member, how many values the type declares, how deep in the request the member
/// sits (a member of the body against one nested inside a structure the body carried), and
/// which value the caller sent — three rows send three different rejected values to the same
/// member, which pins the value half on the request and the set half on the type.
#[tokio::test]
async fn an_enumerated_value_set_is_listed_in_the_front_doors_order() {
    // (case, method, uri, body, the rejected value, the member path, the listed set)
    let rows: Vec<(&str, &str, &str, String, &str, &str, &str)> = vec![
        (
            "a resource search sorted by an attribute no resource carries",
            "POST",
            "/datasources/search-resources",
            r#"{"sortCriteria":{"attributeName":"BUCKET_NAME"}}"#.to_string(),
            "BUCKET_NAME",
            "sortCriteria.attributeName",
            "[S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, \
             S3_CLASSIFIABLE_SIZE_IN_BYTES]",
        ),
        (
            "the same sort attribute spelled in another case",
            "POST",
            "/datasources/search-resources",
            r#"{"sortCriteria":{"attributeName":"account_id"}}"#.to_string(),
            "account_id",
            "sortCriteria.attributeName",
            "[S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, \
             S3_CLASSIFIABLE_SIZE_IN_BYTES]",
        ),
        (
            "an empty sort attribute",
            "POST",
            "/datasources/search-resources",
            r#"{"sortCriteria":{"attributeName":""}}"#.to_string(),
            "",
            "sortCriteria.attributeName",
            "[S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, \
             S3_CLASSIFIABLE_SIZE_IN_BYTES]",
        ),
        (
            "a session enabled at a publication frequency Macie does not publish at",
            "POST",
            "/macie",
            r#"{"findingPublishingFrequency":"DAILY"}"#.to_string(),
            "DAILY",
            "findingPublishingFrequency",
            "[SIX_HOURS, ONE_HOUR, FIFTEEN_MINUTES]",
        ),
        (
            "a classification job moved to a status no job holds",
            "PATCH",
            "/jobs/abcdefghij0123456789ab",
            r#"{"jobStatus":"STOPPED"}"#.to_string(),
            "STOPPED",
            "jobStatus",
            "[USER_PAUSED, PAUSED, CANCELLED, IDLE, COMPLETE, RUNNING]",
        ),
    ];

    let router = emulator();
    for (case, method, uri, body, value, path, listed) in &rows {
        let (status, error_type, reply) =
            call_reporting_error_type(&router, REGION, method, uri, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside its enumerated set must be refused 400, \
             got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            VALIDATION_EXCEPTION,
            "case {case:?}: a value that WAS read is a constraint violation, got {reply:?}"
        );
        assert_eq!(
            error_type.as_deref().unwrap_or_default(),
            VALIDATION_EXCEPTION,
            "case {case:?}: the header must name the same shape as the body, got {error_type:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
             constraint: Member must satisfy enum value set: {listed}"
        );
        let stated = error_message(&reply);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A body that leaves out a property the modelled input requires keeps the front door's own
/// missing-properties finding, which is a different message family from the constraint
/// clause above: a client that tells "required member absent" from "member value invalid" by
/// the text is answered as AWS answers it.
///
/// Here beside the two halves above because the three families share one seam, so a change to
/// any of them has to keep the other two: the rows are an absence, and the same operation
/// served once a readable value is supplied.
#[tokio::test]
async fn an_absent_required_property_keeps_the_front_doors_own_finding() {
    let arn = resource_arn();
    let router = emulator();

    let (status, error_type, reply) = call_reporting_error_type(
        &router,
        REGION,
        "POST",
        &format!("/tags/{}", label(&arn)),
        "{}",
    )
    .await;
    assert_eq!(
        status, 400,
        "case {:?}: a body missing a required property must be refused 400, got {status} \
         with {reply:?}",
        "a tag write that names no tags"
    );
    assert_eq!(
        error_type.as_deref().unwrap_or_default(),
        VALIDATION_EXCEPTION,
        "case {:?}: an absent property is a constraint refusal, got {error_type:?}",
        "a tag write that names no tags"
    );
    let stated = error_message(&reply);
    assert_eq!(
        stated, r#"[object has missing required properties (["tags"])]"#,
        "case {:?}: expected the front door's own finding, got {stated:?}",
        "a tag write that names no tags"
    );

    // The same call carrying a READABLE map of tags is not refused by any of the three
    // families, which is what makes the refusals above about the body and not about the
    // route.
    let (status, _error_type, reply) = call_reporting_error_type(
        &router,
        REGION,
        "POST",
        &format!("/tags/{}", label(&arn)),
        r#"{"tags":{"owner":"records"}}"#,
    )
    .await;
    assert_ne!(
        status, 400,
        "case {:?}: a readable body must reach the operation, got {status} with {reply:?}",
        "a tag write that names a tag"
    );
}
