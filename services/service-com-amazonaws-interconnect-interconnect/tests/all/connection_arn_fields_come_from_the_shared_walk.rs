// SPDX-License-Identifier: CC0-1.0

//! Suite for the ONE reading of an `AmazonResourceName`'s fields this crate does.
//!
//! RULE under test: the six colon-separated fields of a caller-supplied ARN are read by
//! the workspace's shared ARN module, and this service adds on top only what its own
//! member states — a partition of the `aws[a-z-]*` shape, the `interconnect` vendor, a
//! non-empty Region, a twelve-digit account and a resource field of
//! `connection/<id>` with a non-empty id — so every path that addresses a connection by
//! ARN resolves exactly the same fields out of the same value, whichever operation
//! carried it. The `resource` field keeps every colon and slash it carries, so the
//! resource TYPE is what stands before its LAST `/` and a resource field carrying any
//! further separator names no connection.
//!
//! Nothing about any response changes with that reading: the rows below pin the verdict
//! and the fields, and then drive the same value through an operation of each path that
//! reads them — the tag operations, which address their resource BY the ARN
//! (`ListTagsForResource`, `TagResource`, `UntagResource`), and `CreateConnection`,
//! whose `attachPoint.arn` is judged in the handler.
//!
//! The rows differ along what the rule generalises over: which field is at fault
//! (the literal first field, the partition, the vendor, the Region, the account, the
//! resource type, the id), the value that field carries (three partitions, four Region
//! labels, three account fields, two resource types), the FORM of the resource field
//! (`type/id`, `type:id`, a type carrying a further slash or colon, an empty id) and the
//! number of fields the value carries at all. The fields themselves come from the
//! member's own pattern
//! (`smithy_query(query="shape",shape="AmazonResourceName")` -> `@pattern
//! ^arn:aws[a-z-]*:interconnect:[^:]+:[0-9]{12}:connection/(mcc|lmcc)-[a-z0-9]{8}$`,
//! `@length(min: 59, max: 150)`).

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::{
    connection_id_from_arn, not_a_connection_arn_message, parse_connection_arn, ARN_NAMESPACE,
    ARN_RESOURCE_TYPE, ATTACH_POINT_ARN_LENGTH,
};

use crate::arn_scope_refusals::{arn_operations, assert_answers_fault, Fault};
use crate::emulator::{
    code, create_with_tags, message, placements, remote_account_for, tags_of, text, Emulator,
    DEFAULT_SIGNING_REGION,
};

/// The account id every ARN this emulator mints carries, and so the account every
/// request it serves is for.
const ACCOUNT_ID: &str = engine::EMULATOR_ACCOUNT_ID;

/// Another account id of the twelve digits the member's pattern writes, so the only
/// thing a row built with it changes is whose account the ARN names.
const OTHER_ACCOUNT_ID: &str = "123456789012";

/// The modelled error code this service refuses a value its member cannot hold with.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// An ARN written field by field, so a row can put anything at all in any one field.
fn arn_of(partition: &str, vendor: &str, region: &str, account: &str, resource: &str) -> String {
    format!("arn:{partition}:{vendor}:{region}:{account}:{resource}")
}

/// A connection ARN of this service with every field the one this emulator mints
/// carries except the ones the row names.
fn connection_arn_of(partition: &str, region: &str, account: &str, id: &str) -> String {
    arn_of(
        partition,
        ARN_NAMESPACE,
        region,
        account,
        &format!("{ARN_RESOURCE_TYPE}/{id}"),
    )
}

/// One row: the value, and the four fields the rule says are read out of it — `None`
/// for a value that names no connection of this service at all.
struct ArnCase {
    name: &'static str,
    arn: String,
    /// `(partition, region, account, id)`.
    fields: Option<(&'static str, &'static str, &'static str, &'static str)>,
}

fn accepts(
    name: &'static str,
    arn: String,
    fields: (&'static str, &'static str, &'static str, &'static str),
) -> ArnCase {
    ArnCase {
        name,
        arn,
        fields: Some(fields),
    }
}

fn rejects(name: &'static str, arn: String) -> ArnCase {
    ArnCase {
        name,
        arn,
        fields: None,
    }
}

/// The table: every row is one value of the member, with the fields the rule reads out
/// of it or the statement that it names no connection.
fn arn_table() -> Vec<ArnCase> {
    let id = "mcc-00000000";
    vec![
        // Accepted: the fields vary, the form does not.
        accepts(
            "the ARN this emulator mints",
            connection_arn_of("aws", "us-east-1", ACCOUNT_ID, id),
            ("aws", "us-east-1", ACCOUNT_ID, id),
        ),
        accepts(
            "another partition of the aws[a-z-]* shape",
            connection_arn_of("aws-cn", "cn-north-1", ACCOUNT_ID, id),
            ("aws-cn", "cn-north-1", ACCOUNT_ID, id),
        ),
        accepts(
            "the partition with the longest published suffix",
            connection_arn_of("aws-us-gov", "us-gov-west-1", ACCOUNT_ID, id),
            ("aws-us-gov", "us-gov-west-1", ACCOUNT_ID, id),
        ),
        accepts(
            "another account of twelve digits",
            connection_arn_of("aws", "eu-west-1", OTHER_ACCOUNT_ID, "lmcc-zzzzzzzz"),
            ("aws", "eu-west-1", OTHER_ACCOUNT_ID, "lmcc-zzzzzzzz"),
        ),
        accepts(
            "a Region field the pattern's [^:]+ admits that is no Region label",
            connection_arn_of("aws", "Not A Region", ACCOUNT_ID, id),
            ("aws", "Not A Region", ACCOUNT_ID, id),
        ),
        accepts(
            "an id outside the ConnectionId spelling, which the walk does not judge",
            connection_arn_of("aws", "ap-southeast-2", ACCOUNT_ID, "whatever"),
            ("aws", "ap-southeast-2", ACCOUNT_ID, "whatever"),
        ),
        accepts(
            "an id carrying a colon, which the resource field keeps",
            connection_arn_of("aws", "us-east-1", ACCOUNT_ID, "mcc-00000000:extra"),
            ("aws", "us-east-1", ACCOUNT_ID, "mcc-00000000:extra"),
        ),
        // Rejected: one field of the form at a time.
        rejects("a value that is not an ARN at all", "not-an-arn".to_string()),
        rejects("an empty value", String::new()),
        rejects(
            "a value carrying fewer than the six fields an ARN has",
            format!("arn:aws:{ARN_NAMESPACE}:us-east-1:{ARN_RESOURCE_TYPE}/{id}"),
        ),
        rejects(
            "a value whose first field is not the literal arn",
            format!("urn:aws:{ARN_NAMESPACE}:us-east-1:{ACCOUNT_ID}:{ARN_RESOURCE_TYPE}/{id}"),
        ),
        rejects(
            "a partition that is not of the aws[a-z-]* shape",
            connection_arn_of("awz", "us-east-1", ACCOUNT_ID, id),
        ),
        rejects(
            "a partition carrying a digit",
            connection_arn_of("aws1", "us-east-1", ACCOUNT_ID, id),
        ),
        rejects(
            "an upper-cased partition",
            connection_arn_of("AWS", "us-east-1", ACCOUNT_ID, id),
        ),
        rejects(
            "an empty partition",
            connection_arn_of("", "us-east-1", ACCOUNT_ID, id),
        ),
        rejects(
            "an ARN of another service's resource",
            arn_of(
                "aws",
                "directconnect",
                "us-east-1",
                ACCOUNT_ID,
                &format!("{ARN_RESOURCE_TYPE}/{id}"),
            ),
        ),
        rejects(
            "an upper-cased vendor",
            arn_of(
                "aws",
                "Interconnect",
                "us-east-1",
                ACCOUNT_ID,
                &format!("{ARN_RESOURCE_TYPE}/{id}"),
            ),
        ),
        rejects(
            "an empty Region field",
            connection_arn_of("aws", "", ACCOUNT_ID, "lmcc-aaaaaaaa"),
        ),
        rejects(
            "an account field of five digits",
            connection_arn_of("aws", "us-east-1", "12345", id),
        ),
        rejects(
            "an account field carrying a letter",
            connection_arn_of("aws", "us-east-1", "00000000000a", id),
        ),
        rejects(
            "an empty account field",
            connection_arn_of("aws", "us-east-1", "", id),
        ),
        rejects(
            "an ARN of another resource type",
            arn_of(
                "aws",
                ARN_NAMESPACE,
                "us-east-1",
                ACCOUNT_ID,
                &format!("environment/{id}"),
            ),
        ),
        rejects(
            "a resource field written in the type:id form",
            arn_of(
                "aws",
                ARN_NAMESPACE,
                "us-east-1",
                ACCOUNT_ID,
                &format!("{ARN_RESOURCE_TYPE}:{id}"),
            ),
        ),
        rejects(
            "a resource type carrying a further slash",
            connection_arn_of("aws", "us-east-1", ACCOUNT_ID, &format!("{id}/segment")),
        ),
        rejects(
            "a resource type carrying a colon",
            arn_of(
                "aws",
                ARN_NAMESPACE,
                "us-east-1",
                ACCOUNT_ID,
                &format!("{ARN_RESOURCE_TYPE}:x/{id}"),
            ),
        ),
        rejects(
            "a resource field naming the type and no id",
            connection_arn_of("aws", "us-east-1", ACCOUNT_ID, ""),
        ),
        rejects(
            "an empty resource field",
            arn_of("aws", ARN_NAMESPACE, "us-east-1", ACCOUNT_ID, ""),
        ),
    ]
}

/// Whether `arn` is inside the length `AttachPoint$arn` is modelled with, so a refusal
/// of it through that member is the FIELD reading's verdict and not the length's.
fn within_modelled_length(arn: &str) -> bool {
    let (min, max) = ATTACH_POINT_ARN_LENGTH;
    (min..=max).contains(&arn.chars().count())
}

/// RULE: the fields this service reads out of a connection ARN are the shared ARN
/// module's six, with this service's own constraints on top — so a value is read as a
/// connection ARN exactly when all six fields are there, the first is the literal
/// `arn`, the partition is of the `aws[a-z-]*` shape, the vendor is this service's, the
/// Region field is non-empty, the account is twelve digits and the resource field is
/// this service's resource type followed by `/` and a non-empty id, and the fields it
/// reports are the ones that walk reports.
#[test]
fn a_connection_arn_is_read_through_the_shared_field_walk() {
    for ArnCase { name, arn, fields } in arn_table() {
        let parsed = parse_connection_arn(&arn);
        let Some((partition, region, account, id)) = fields else {
            assert!(
                parsed.is_none(),
                "case {name:?}: expected {arn:?} to name no connection of this service, got {parsed:?}"
            );
            assert_eq!(
                connection_id_from_arn(&arn),
                None,
                "case {name:?}: expected {arn:?} to name no connection id, got {:?}",
                connection_id_from_arn(&arn)
            );
            continue;
        };
        let parsed = parsed.unwrap_or_else(|| {
            panic!("case {name:?}: expected {arn:?} to name a connection, got None")
        });
        assert_eq!(
            (parsed.partition, parsed.region, parsed.account, parsed.id),
            (partition, region, account, id),
            "case {name:?}: expected those four fields of {arn:?}, got {parsed:?}"
        );
        assert_eq!(
            connection_id_from_arn(&arn),
            Some(id),
            "case {name:?}: expected the id reader to agree with the walk, got {:?}",
            connection_id_from_arn(&arn)
        );

        // The same four fields the workspace's shared ARN reading reports for the same
        // value, so this service cannot disagree with another about what an ARN is.
        let shared = service_common::arn::parse(&arn).unwrap_or_else(|| {
            panic!("case {name:?}: expected {arn:?} to be a well-formed resource ARN")
        });
        assert_eq!(
            (shared.partition, shared.region, shared.account),
            (parsed.partition, parsed.region, parsed.account),
            "case {name:?}: expected the shared walk's fields, got {shared:?}"
        );
        assert_eq!(
            shared.vendor, ARN_NAMESPACE,
            "case {name:?}: expected the vendor of this service, got {:?}",
            shared.vendor
        );
        assert_eq!(
            shared.resource,
            format!("{ARN_RESOURCE_TYPE}/{id}"),
            "case {name:?}: expected the resource field to carry the type and the id, got {:?}",
            shared.resource
        );
        assert_eq!(
            shared.resource_type(),
            ARN_RESOURCE_TYPE,
            "case {name:?}: expected the resource type of this service, got {:?}",
            shared.resource_type()
        );
    }
}

/// `CreateConnection` on `placement` with `attach_point`, as a `(status, body)` pair so
/// a refusal is readable. The `remoteAccount` is taken from the Environment's own
/// record, so a case about the attach point is not also a case about the identifying
/// information.
async fn create_with_attach_point(
    emulator: &Emulator,
    placement: &(String, String),
    attach_point: &Value,
) -> (u16, Value) {
    let mut request = Map::new();
    request.insert("environmentId".to_string(), json!(placement.0));
    request.insert("bandwidth".to_string(), json!(placement.1));
    request.insert("attachPoint".to_string(), attach_point.clone());
    if let Some(remote_account) = remote_account_for(&emulator.environment(&placement.0).await) {
        request.insert("remoteAccount".to_string(), remote_account);
    }
    emulator
        .ic("CreateConnection", Value::Object(request))
        .await
}

/// RULE: every path of this service that addresses a connection by ARN reads the same
/// fields out of it — the tag operations resolve the record the id field names and
/// judge the scope the account field carries, and `CreateConnection` resolves its
/// `attachPoint.arn` through the same reading, refusing a value whose fields name no
/// connection of this service as invalid input and accepting the ARN of a connection
/// that provides connectivity.
#[tokio::test]
async fn every_arn_addressed_path_reads_the_same_fields() {
    let emulator = Emulator::new();
    let placements = placements(&emulator).await;
    let placement = &placements[0];

    // The tag operations: the ARN the create minted carries the fields the walk reads,
    // and the record it resolves to is the one the create returned.
    let connection = create_with_tags(&emulator, placement, 1300, &BTreeMap::new()).await;
    let arn = text(&connection, "arn");
    let id = text(&connection, "id");
    let parsed = parse_connection_arn(&arn)
        .unwrap_or_else(|| panic!("setup: expected {arn:?} to name a connection, got None"));
    assert_eq!(
        (parsed.partition, parsed.region, parsed.account, parsed.id),
        ("aws", DEFAULT_SIGNING_REGION, ACCOUNT_ID, id.as_str()),
        "case \"the minted ARN\": expected the request's own scope and the created id, got {parsed:?}"
    );

    let written: BTreeMap<String, String> =
        BTreeMap::from([("env".to_string(), "test".to_string())]);
    let (status, body) = emulator
        .ic("TagResource", json!({ "arn": arn, "tags": written }))
        .await;
    assert_eq!(
        status, 200,
        "case \"TagResource on the minted ARN\": expected HTTP 200, got {status} with {body:?}"
    );
    let listed = emulator
        .ic_ok("ListTagsForResource", json!({ "arn": arn }))
        .await;
    assert_eq!(
        tags_of(&listed),
        written,
        "case \"ListTagsForResource on the minted ARN\": expected the written tag set, got {:?}",
        tags_of(&listed)
    );
    let (untag_status, untag_body) = emulator
        .ic("UntagResource", json!({ "arn": arn, "tagKeys": ["env"] }))
        .await;
    assert_eq!(
        untag_status, 200,
        "case \"UntagResource on the minted ARN\": expected HTTP 200, got {untag_status} with {untag_body:?}"
    );
    let emptied = emulator
        .ic_ok("ListTagsForResource", json!({ "arn": arn }))
        .await;
    assert!(
        tags_of(&emptied).is_empty(),
        "case \"UntagResource on the minted ARN\": expected the tag set to be empty, got {:?}",
        tags_of(&emptied)
    );

    // The same value with the ACCOUNT field another twelve digits is out of the
    // request's scope on all three, worded with the field the walk read.
    let foreign = arn.replace(ACCOUNT_ID, OTHER_ACCOUNT_ID);
    for (operation, request) in arn_operations() {
        let (status, body) = emulator.ic(operation, request(&foreign)).await;
        assert_answers_fault(
            "an ARN whose account field is another account's",
            operation,
            Fault::OutOfScope,
            &foreign,
            status,
            &body,
        );
    }

    // `CreateConnection$attachPoint`: the ARN of a connection that provides
    // connectivity resolves through the same reading and is read back.
    let provisioned = emulator
        .provisioned_connection(DEFAULT_SIGNING_REGION, &id)
        .await;
    let provisioned_arn = text(&provisioned, "arn");
    let (status, body) =
        create_with_attach_point(&emulator, placement, &json!({ "arn": provisioned_arn })).await;
    assert_eq!(
        status, 200,
        "case \"an attach point ARN that names a provisioned connection\": expected HTTP 200, got {status} with {body:?}"
    );
    assert_eq!(
        body["connection"]["attachPoint"],
        json!({ "arn": provisioned_arn }),
        "case \"an attach point ARN that names a provisioned connection\": expected the ARN attach point to be read back, got {:?}",
        body["connection"]["attachPoint"]
    );

    // And every value whose fields name no connection of this service is refused by
    // that member as invalid input, inside the length the member is modelled with so
    // the verdict is the field reading's.
    let mut refused = 0;
    for ArnCase { name, arn, fields } in arn_table() {
        if fields.is_some() || !within_modelled_length(&arn) {
            continue;
        }
        let (status, body) =
            create_with_attach_point(&emulator, placement, &json!({ "arn": arn })).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected HTTP 400 for an attach point ARN naming no connection, got {status} with {body:?}"
        );
        assert!(
            code(&body).contains(VALIDATION_CODE),
            "case {name:?}: expected {VALIDATION_CODE}, got {:?} with {body:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            not_a_connection_arn_message(&arn),
            "case {name:?}: expected the invalid-value wording for the member, got {:?}",
            message(&body)
        );
        refused += 1;
    }
    assert!(
        refused >= 2,
        "case \"the table\": expected the attach-point member to be driven over several of \
         the rejected rows, got {refused}"
    );
}
