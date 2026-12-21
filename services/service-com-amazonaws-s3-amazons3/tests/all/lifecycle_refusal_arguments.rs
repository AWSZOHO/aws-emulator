// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a refused `PutBucketLifecycleConfiguration` names — the member
//! under constraint, the scope of the rule, and the `<ArgumentName>` / `<ArgumentValue>` pair
//! beside the sentence — and for the two rules whose judgement depends on WHICH clock the rule
//! is written against.
//!
//! The rules under test, each stated over the class rather than over one request:
//!
//! * Two transitions of one rule that name ONE storage class are refused naming the member
//!   they have to differ in, the ACTION that carries them, and the set of objects the rule
//!   applies to — nothing of the class named twice, so every rule that repeats one is refused
//!   with the same sentence.
//! * An `Expiration` due no later than the rule's last `Transition` is refused naming the
//!   member the rule states both due times in: `Days` for a rule written against a day count
//!   and `Date` for one written against a calendar date, with the comparison worded as that
//!   member's units are read. The `<ArgumentValue>` beside it is the EXPIRATION's own value —
//!   a day count as sent, and a date in milliseconds since the epoch.
//! * An object-size predicate is judged against the range its own member states: a minimum may
//!   be zero and may not pass the largest object size, a maximum must be at least one byte, and
//!   a maximum PAST the largest object selects every object, which is a predicate S3 carries
//!   out.
//! * The minimum storage duration separates two transitions stated as DAY COUNTS, both measured
//!   from the same instant; two stated as DATES are absolute instants that say nothing about how
//!   long an object was held in a class, so S3 requires only that a dated chain runs in the one
//!   direction it supports — and the dated chain it accepts reads back with the dates and the
//!   classes it was written with.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour a client sees — status, code, message, the error document's own members and what a
//! later read reports — rather than any handler's internals.

use service_com_amazonaws_s3_amazons3::state::{
    INVALID_ARGUMENT_CODE, INVALID_REQUEST_CODE, MAX_LIFECYCLE_OBJECT_SIZE_BYTES,
    MIN_OBJECT_SIZE_GREATER_THAN_BYTES, MIN_OBJECT_SIZE_LESS_THAN_BYTES,
    NONCURRENT_VERSION_TRANSITION_ACTION, TRANSITION_ACTION,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_lifecycle_configuration::{configuration, put_lifecycle, rule};
use super::object_and_tagging_roundtrip::{bucket, text};

/// `GET /<bucket>?lifecycle` — `GetBucketLifecycleConfiguration`.
async fn get_lifecycle(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?lifecycle"), &[], "").await
}

/// Assert that `answer` is the refusal `code` carries with the sentence `message`.
fn assert_refused(case: &str, answer: &Answer, code: &str, message: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
}

/// The `<Message>` S3 refuses two transitions of one rule naming one storage class with, built
/// here the way S3 builds it: the member they must differ in and the `Rule` element are fixed
/// text, and the action and the rule's scope come from the document.
fn repeated_class(action: &str, scope: &str) -> String {
    format!("'StorageClass' must be different for '{action}' actions in same 'Rule' with {scope}")
}

#[tokio::test]
async fn two_transitions_naming_one_storage_class_name_the_member_and_the_rules_scope() {
    let router = router();
    let name = "lifecycle-repeated-class";
    bucket(&router, name).await;

    // (case, the rule body, the action the sentence names, the scope it describes). The rows
    // differ along what the rule generalises over: the ACTION carrying the two transitions, the
    // class named twice, the day counts they state, and the FORM of the filter the sentence has
    // to describe — a prefix, a tag, a conjunction of both, and a filter that selects every
    // object.
    let rows: [(&str, String, &str, &str); 5] = [
        (
            "two transitions to GLACIER under a prefix",
            "<ID>twice-glacier</ID><Filter><Prefix>logs/</Prefix></Filter>\
             <Status>Enabled</Status>\
             <Transition><Days>30</Days><StorageClass>GLACIER</StorageClass></Transition>\
             <Transition><Days>120</Days><StorageClass>GLACIER</StorageClass></Transition>"
                .to_string(),
            TRANSITION_ACTION.0,
            "filter '(prefix=logs/)'",
        ),
        (
            "two transitions to STANDARD_IA under a tag",
            "<ID>twice-ia</ID><Filter><Tag><Key>team</Key><Value>data</Value></Tag></Filter>\
             <Status>Enabled</Status>\
             <Transition><Days>1</Days><StorageClass>STANDARD_IA</StorageClass></Transition>\
             <Transition><Days>2</Days><StorageClass>STANDARD_IA</StorageClass></Transition>"
                .to_string(),
            TRANSITION_ACTION.0,
            "filter '(tag: key=team, value=data)'",
        ),
        (
            "two transitions to DEEP_ARCHIVE under a conjunction",
            "<ID>twice-deep</ID><Filter><And><Prefix>cold/</Prefix>\
             <Tag><Key>team</Key><Value>data</Value></Tag></And></Filter>\
             <Status>Enabled</Status>\
             <Transition><Days>200</Days><StorageClass>DEEP_ARCHIVE</StorageClass></Transition>\
             <Transition><Days>400</Days><StorageClass>DEEP_ARCHIVE</StorageClass></Transition>"
                .to_string(),
            TRANSITION_ACTION.0,
            "filter '(prefix=cold/ and tag: key=team, value=data)'",
        ),
        (
            "two transitions to GLACIER_IR over every object",
            "<ID>twice-ir</ID><Filter></Filter><Status>Enabled</Status>\
             <Transition><Days>5</Days><StorageClass>GLACIER_IR</StorageClass></Transition>\
             <Transition><Days>95</Days><StorageClass>GLACIER_IR</StorageClass></Transition>"
                .to_string(),
            TRANSITION_ACTION.0,
            "filter '()'",
        ),
        (
            // The NONCURRENT-version action, whose transitions are measured on a scale of
            // their own: the same rule, named by its own action.
            "two noncurrent transitions to ONEZONE_IA",
            "<ID>twice-noncurrent</ID><Filter><Prefix>logs/</Prefix></Filter>\
             <Status>Enabled</Status><NoncurrentVersionTransition>\
             <NoncurrentDays>1</NoncurrentDays><StorageClass>ONEZONE_IA</StorageClass>\
             </NoncurrentVersionTransition><NoncurrentVersionTransition>\
             <NoncurrentDays>60</NoncurrentDays><StorageClass>ONEZONE_IA</StorageClass>\
             </NoncurrentVersionTransition>"
                .to_string(),
            NONCURRENT_VERSION_TRANSITION_ACTION.0,
            "filter '(prefix=logs/)'",
        ),
    ];

    for (case, body, action, scope) in rows {
        let refused = put_lifecycle(&router, name, &[], &configuration(&[rule(&body)])).await;
        assert_refused(
            case,
            &refused,
            INVALID_REQUEST_CODE,
            &repeated_class(action, scope),
        );
    }

    // Nothing was stored: every configuration above was refused before the bucket was touched.
    let read = get_lifecycle(&router, name).await;
    assert_eq!(
        read.status,
        404,
        "the refused configurations must leave the bucket carrying none, got {} with body {:?}",
        read.status,
        text(&read)
    );
}

/// One row of the EXPIRATION-ORDER table: the case, the rule body, the member the rule states
/// its due times in, and the `<ArgumentValue>` the refusal must echo.
struct ExpirationRow {
    case: &'static str,
    body: String,
    member: &'static str,
    value: String,
}

/// A midnight UTC as a request spells it, from the whole number of SECONDS since the epoch —
/// so each row states one instant once and the expected `<ArgumentValue>` is derived from the
/// same number rather than written twice.
fn midnight(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a midnight UTC renders as a date-time")
}

/// The same instant as a READ reports it: the document a read serves writes a lifecycle date
/// with its fraction, which is the form every other read of this service reports one in.
fn reported_midnight(secs: i64) -> String {
    midnight(secs).replace('Z', ".000Z")
}

/// The sentence S3 refuses an expiration due no later than the rule's last transition with,
/// built here the way S3 builds it: the member the rule states both due times in, the comparison
/// that member's units are read under, and the rule's scope.
fn expiration_not_after(member: &str, scope: &str) -> String {
    let comparison = match member {
        "Date" => "later than",
        _ => "greater than",
    };
    format!(
        "'{member}' in the Expiration action for {scope} must be {comparison} '{member}' in \
         the Transition action"
    )
}

#[tokio::test]
async fn an_expiration_not_after_the_last_transition_names_the_member_the_rule_states_it_in() {
    let router = router();
    let name = "lifecycle-expiration-order";
    bucket(&router, name).await;

    // Two instants a dated rule is written against, each stated once as seconds since the
    // epoch: the ARGUMENT value is that instant in milliseconds, which is how S3's document
    // writes a lifecycle date down.
    let first_midnight: i64 = 1_893_456_000;
    let second_midnight: i64 = 1_893_456_000 + 86_400;

    // The rows differ along the clock the rule is written against (a day count, a date), how
    // the two due times compare (the same instant, the expiration before the transition) and
    // the value the refusal echoes.
    let rows: Vec<ExpirationRow> = vec![
        ExpirationRow {
            case: "an expiration due on the same day as the transition",
            body: "<ID>tied-days</ID><Filter><Prefix>logs/</Prefix></Filter>\
                   <Status>Enabled</Status>\
                   <Transition><Days>90</Days><StorageClass>GLACIER</StorageClass></Transition>\
                   <Expiration><Days>90</Days></Expiration>"
                .to_string(),
            member: "Days",
            value: "90".to_string(),
        },
        ExpirationRow {
            case: "an expiration due before the transition",
            body: "<ID>early-days</ID><Filter><Prefix>logs/</Prefix></Filter>\
                   <Status>Enabled</Status>\
                   <Transition><Days>90</Days><StorageClass>GLACIER</StorageClass></Transition>\
                   <Expiration><Days>60</Days></Expiration>"
                .to_string(),
            member: "Days",
            value: "60".to_string(),
        },
        ExpirationRow {
            case: "a dated expiration on the transition's own date",
            body: format!(
                "<ID>tied-dates</ID><Filter><Prefix>logs/</Prefix></Filter>\
                 <Status>Enabled</Status><Transition><Date>{}</Date>\
                 <StorageClass>GLACIER</StorageClass></Transition>\
                 <Expiration><Date>{}</Date></Expiration>",
                midnight(first_midnight),
                midnight(first_midnight)
            ),
            member: "Date",
            value: (first_midnight * 1_000).to_string(),
        },
        ExpirationRow {
            case: "a dated expiration before the transition's date",
            body: format!(
                "<ID>early-dates</ID><Filter><Prefix>logs/</Prefix></Filter>\
                 <Status>Enabled</Status><Transition><Date>{}</Date>\
                 <StorageClass>GLACIER</StorageClass></Transition>\
                 <Expiration><Date>{}</Date></Expiration>",
                midnight(second_midnight),
                midnight(first_midnight)
            ),
            member: "Date",
            value: (first_midnight * 1_000).to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let refused = put_lifecycle(&router, name, &[], &configuration(&[rule(&row.body)])).await;
        assert_refused(
            case,
            &refused,
            INVALID_ARGUMENT_CODE,
            &expiration_not_after(row.member, "filter '(prefix=logs/)'"),
        );
        assert_eq!(
            refused.element("ArgumentName").as_deref(),
            Some(row.member),
            "case {case:?}: the refusal must name the member the rule states its due times \
             in, got {:?} in {:?}",
            refused.element("ArgumentName"),
            text(&refused)
        );
        assert_eq!(
            refused.element("ArgumentValue").as_deref(),
            Some(row.value.as_str()),
            "case {case:?}: the refusal must echo the expiration's own value, got {:?} in {:?}",
            refused.element("ArgumentValue"),
            text(&refused)
        );
    }

    // And the accepted control, on each clock: an expiration AFTER the rule's last transition
    // is a configuration S3 stores.
    let accepted: [(&str, String); 2] = [
        (
            "an expiration a day after the transition",
            "<ID>late-days</ID><Filter><Prefix>logs/</Prefix></Filter><Status>Enabled</Status>\
             <Transition><Days>90</Days><StorageClass>GLACIER</StorageClass></Transition>\
             <Expiration><Days>91</Days></Expiration>"
                .to_string(),
        ),
        (
            "a dated expiration a day after the transition's date",
            format!(
                "<ID>late-dates</ID><Filter><Prefix>logs/</Prefix></Filter>\
                 <Status>Enabled</Status><Transition><Date>{}</Date>\
                 <StorageClass>GLACIER</StorageClass></Transition>\
                 <Expiration><Date>{}</Date></Expiration>",
                midnight(first_midnight),
                midnight(second_midnight)
            ),
        ),
    ];
    for (case, body) in accepted {
        let put = put_lifecycle(&router, name, &[], &configuration(&[rule(&body)])).await;
        assert_eq!(
            put.status,
            200,
            "case {case:?}: the configuration must be stored, got {} with body {:?}",
            put.status,
            text(&put)
        );
    }
}

/// One row of the OBJECT-SIZE table: the case, the predicate as the filter states it, and the
/// member the refusal names — `None` for a bound the member admits.
struct ObjectSizeRow {
    case: String,
    predicate: String,
    refused_member: Option<&'static str>,
}

/// The `<Message>` S3 refuses an object-size bound outside the range its member states with:
/// the member, the floor that member admits and the largest object size, as fixed text.
fn outside_the_range(member: &str, floor: i64) -> String {
    format!("'{member}' should be between {floor} and {MAX_LIFECYCLE_OBJECT_SIZE_BYTES}.")
}

/// The bounds each object-size member admits, as the service publishes them
/// (`service_com_amazonaws_s3_amazons3::state::MIN_OBJECT_SIZE_GREATER_THAN_BYTES` and its two
/// siblings are the one place they live): every row below is built from those numbers, so the
/// table cannot drift from the judgement.
fn object_size_rows() -> Vec<ObjectSizeRow> {
    let mut rows: Vec<ObjectSizeRow> = Vec::new();
    // Each member at its own published floor, one byte below it, at the largest object size and
    // one byte past it — and the same bound inside a conjunction, which states the predicate in
    // the other place a filter may state it.
    for (member, floor) in [
        ("ObjectSizeGreaterThan", MIN_OBJECT_SIZE_GREATER_THAN_BYTES),
        ("ObjectSizeLessThan", MIN_OBJECT_SIZE_LESS_THAN_BYTES),
    ] {
        rows.push(ObjectSizeRow {
            case: format!("{member} at its own floor"),
            predicate: format!("<{member}>{floor}</{member}>"),
            refused_member: None,
        });
        rows.push(ObjectSizeRow {
            case: format!("{member} one byte below its floor"),
            predicate: format!("<{member}>{}</{member}>", floor - 1),
            refused_member: Some(member),
        });
        rows.push(ObjectSizeRow {
            case: format!("{member} below its floor inside a conjunction"),
            predicate: format!(
                "<And><Prefix>sized/</Prefix><{member}>{}</{member}></And>",
                floor - 1
            ),
            refused_member: Some(member),
        });
        rows.push(ObjectSizeRow {
            case: format!("{member} at the largest object size"),
            predicate: format!("<{member}>{MAX_LIFECYCLE_OBJECT_SIZE_BYTES}</{member}>"),
            refused_member: None,
        });
    }
    // A MINIMUM past the largest object selects no object at all, so it is refused; a MAXIMUM
    // past it selects every object, which is a predicate S3 carries out.
    rows.push(ObjectSizeRow {
        case: "ObjectSizeGreaterThan one byte past the largest object size".to_string(),
        predicate: format!(
            "<ObjectSizeGreaterThan>{}</ObjectSizeGreaterThan>",
            MAX_LIFECYCLE_OBJECT_SIZE_BYTES + 1
        ),
        refused_member: Some("ObjectSizeGreaterThan"),
    });
    rows.push(ObjectSizeRow {
        case: "ObjectSizeLessThan one byte past the largest object size".to_string(),
        predicate: format!(
            "<ObjectSizeLessThan>{}</ObjectSizeLessThan>",
            MAX_LIFECYCLE_OBJECT_SIZE_BYTES + 1
        ),
        refused_member: None,
    });
    rows
}

#[tokio::test]
async fn an_object_size_bound_is_judged_against_the_range_its_member_states() {
    let router = router();
    let name = "lifecycle-object-sizes";
    bucket(&router, name).await;

    for row in object_size_rows() {
        let case = row.case.as_str();
        let body = format!(
            "<ID>sized</ID><Filter>{}</Filter><Status>Enabled</Status>\
             <Expiration><Days>30</Days></Expiration>",
            row.predicate
        );
        let answer = put_lifecycle(&router, name, &[], &configuration(&[rule(&body)])).await;
        match row.refused_member {
            None => assert_eq!(
                answer.status,
                200,
                "case {case:?}: the bound must be stored, got {} with body {:?}",
                answer.status,
                text(&answer)
            ),
            Some(member) => assert_refused(
                case,
                &answer,
                INVALID_REQUEST_CODE,
                &outside_the_range(member, floor_of(member)),
            ),
        }
    }
}

/// The floor the object-size `member` admits, read from the service's own constants.
fn floor_of(member: &str) -> i64 {
    match member {
        "ObjectSizeLessThan" => MIN_OBJECT_SIZE_LESS_THAN_BYTES,
        _ => MIN_OBJECT_SIZE_GREATER_THAN_BYTES,
    }
}

#[tokio::test]
async fn a_dated_chain_is_not_bound_by_the_duration_a_counted_chain_is() {
    let router = router();
    let name = "lifecycle-dated-chains";
    bucket(&router, name).await;

    // The two instants the dated chain is written against: nine days apart, which is well
    // inside the thirty-day minimum storage duration a COUNTED chain out of STANDARD_IA is
    // separated by.
    let first = 1_893_456_000;
    let second = first + 9 * 86_400;

    // A counted chain inside that duration is refused …
    let counted = "<ID>counted</ID><Filter><Prefix>t/</Prefix></Filter><Status>Enabled</Status>\
                   <Transition><Days>1</Days><StorageClass>STANDARD_IA</StorageClass>\
                   </Transition><Transition><Days>10</Days><StorageClass>GLACIER</StorageClass>\
                   </Transition>";
    let refused = put_lifecycle(&router, name, &[], &configuration(&[rule(counted)])).await;
    assert_eq!(
        refused.status,
        400,
        "a counted chain inside the warmer class's minimum storage duration must be refused, \
         got {} with body {:?}",
        refused.status,
        text(&refused)
    );

    // … while the same chain stated as DATES is stored, and reads back with the dates and the
    // classes it was written with.
    let dated = format!(
        "<ID>dated</ID><Filter><Prefix>t/</Prefix></Filter><Status>Enabled</Status>\
         <Transition><Date>{}</Date><StorageClass>STANDARD_IA</StorageClass></Transition>\
         <Transition><Date>{}</Date><StorageClass>GLACIER</StorageClass></Transition>",
        midnight(first),
        midnight(second)
    );
    let put = put_lifecycle(&router, name, &[], &configuration(&[rule(&dated)])).await;
    assert_eq!(
        put.status,
        200,
        "a dated chain is bound by its ORDER alone, so it must be stored, got {} with body {:?}",
        put.status,
        text(&put)
    );
    assert_eq!(
        put.header("x-amz-transition-default-minimum-object-size")
            .as_deref(),
        Some("all_storage_classes_128K"),
        "the put must report which default minimum-object-size behaviour it applied, got {:?}",
        put.header("x-amz-transition-default-minimum-object-size")
    );

    let read = get_lifecycle(&router, name).await;
    let stored = text(&read);
    for expected in [
        format!("<Date>{}</Date>", reported_midnight(first)),
        format!("<Date>{}</Date>", reported_midnight(second)),
        "<StorageClass>STANDARD_IA</StorageClass>".to_string(),
        "<StorageClass>GLACIER</StorageClass>".to_string(),
    ] {
        assert!(
            stored.contains(&expected),
            "the stored configuration must report {expected:?}, got {stored:?}"
        );
    }

    // And the ORDER is still judged: a dated chain that moves an object to a WARMER class than
    // one it has already been moved to is refused whatever the gap between the two dates.
    let backwards = format!(
        "<ID>backwards</ID><Filter><Prefix>t/</Prefix></Filter><Status>Enabled</Status>\
         <Transition><Date>{}</Date><StorageClass>GLACIER</StorageClass></Transition>\
         <Transition><Date>{}</Date><StorageClass>STANDARD_IA</StorageClass></Transition>",
        midnight(first),
        midnight(second)
    );
    let refused = put_lifecycle(&router, name, &[], &configuration(&[rule(&backwards)])).await;
    assert_eq!(
        refused.status,
        400,
        "a dated chain running to a warmer class must be refused, got {} with body {:?}",
        refused.status,
        text(&refused)
    );
    assert_eq!(
        refused.element("ArgumentName").as_deref(),
        Some("Date"),
        "the refusal of a dated chain must name the member the transitions state, got {:?} in \
         {:?}",
        refused.element("ArgumentName"),
        text(&refused)
    );
    assert_eq!(
        refused.element("ArgumentValue").as_deref(),
        Some((second * 1_000).to_string().as_str()),
        "the refusal must echo the warmer transition's own date in milliseconds, got {:?} in \
         {:?}",
        refused.element("ArgumentValue"),
        text(&refused)
    );
}
