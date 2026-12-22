// SPDX-License-Identifier: CC0-1.0

//! What a resource model's TAG ENTRIES are held to before the request is admitted.
//!
//! The rule every case here holds the service to: **the validation of a resource model against
//! the type's registry schema does not stop at the document's root — a schema states
//! requirements at every level it defines, and a tag entry is an object whose `Key` and `Value`
//! that schema's `Tag` definition both declares `required` and declares `string`. So a model
//! whose tag entry carries no string for one of them is refused at the front door, with
//! `ValidationException` naming the member the tag is missing, and NOTHING is provisioned: an
//! entry that names the member with nothing in it is refused exactly as one that does not name
//! it at all, because neither carries the string a tag is made of.**
//!
//! A malformed desired state that is admitted provisions a resource whose tags are not what the
//! caller described, and the divergence surfaces only when something reads the tags back.
//!
//! The rows differ along what the rule generalises over: which member is missing, HOW it is
//! missing (absent, null, a value of another JSON type), which entry of the list carries the
//! fault, which operation carries the model (a create's desired state, the model a patch
//! leaves behind) and which resource type the model is of. The controls are the same models
//! with both members carried, which are provisioned and read back.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_SUCCESS};

/// A type whose schema carries `Tags` as a list of those objects, whose resources live in the
/// CloudWatch Logs service's own store.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// A second such type, whose resources live in this service's own store — so what a row pins is
/// the tag definition rather than one owning service's own reading of a tag set.
const TIMESTREAM_TABLE: &str = "AWS::Timestream::Table";

/// How the refusal names a member the tag carries no string for.
fn tag_member_refusal(member: &str) -> String {
    format!("'{member}' in tag must be a non-null string.")
}

/// One row of the malformed-tag table: what it is about, and the tag list the model carries.
struct MalformedTags {
    case: &'static str,
    tags: Value,
    /// The member the refusal must name.
    member: &'static str,
}

fn malformed_rows() -> Vec<MalformedTags> {
    vec![
        MalformedTags {
            case: "an entry carrying no Key at all",
            tags: json!([{ "Value": "x" }]),
            member: "Key",
        },
        MalformedTags {
            case: "an entry whose Key is null",
            tags: json!([{ "Key": null, "Value": "x" }]),
            member: "Key",
        },
        MalformedTags {
            case: "an entry whose Key is a number",
            tags: json!([{ "Key": 7, "Value": "x" }]),
            member: "Key",
        },
        MalformedTags {
            case: "an entry carrying no Value at all",
            tags: json!([{ "Key": "team" }]),
            member: "Value",
        },
        MalformedTags {
            case: "an entry whose Value is null",
            tags: json!([{ "Key": "team", "Value": null }]),
            member: "Value",
        },
        MalformedTags {
            case: "the SECOND entry of the list carrying the fault",
            tags: json!([{ "Key": "team", "Value": "orders" }, { "Value": "x" }]),
            member: "Key",
        },
    ]
}

#[tokio::test]
async fn a_tag_entry_missing_a_member_is_refused_and_provisions_nothing() {
    let emulator = Emulator::with_cloudwatch_logs();

    for (index, row) in malformed_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("tag-entry-refused-{index}");
        let (status, body) = emulator
            .create(
                LOG_GROUP,
                &json!({ "LogGroupName": &name, "Tags": row.tags }),
                None,
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?} with message {:?}",
            code(&body),
            message(&body)
        );
        let expected = tag_member_refusal(row.member);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
        // Nothing was provisioned: neither this service nor the owning one holds a group.
        let (status, read) = emulator.get(LOG_GROUP, &name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create must leave no resource, got {status} with body \
             {read:?}"
        );
        let (status, described) = emulator
            .logs(
                "DescribeLogGroups",
                json!({ "logGroupNamePrefix": &name }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: the owning service must answer");
        assert_eq!(
            described["logGroups"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: the owning service must hold no group, got {described:?}"
        );
    }

    // The control: the same model with both members carried is provisioned, and the tags read
    // back as the caller described them.
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "tag-entry-admitted",
                "Tags": [{ "Key": "team", "Value": "orders" }],
            }),
        )
        .await;
    let reported = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        reported["Tags"],
        json!([{ "Key": "team", "Value": "orders" }]),
        "case \"a well-formed tag entry\": expected the tags the create described, got \
         {reported:?}"
    );
}

#[tokio::test]
async fn the_rule_holds_for_the_model_a_patch_leaves_behind() {
    // The same validation on the UPDATE path, and on a type of another owning plane: the model
    // a patch leaves behind is validated exactly as a create's desired state is.
    let emulator = Emulator::new();
    let identifier = emulator
        .provision(
            TIMESTREAM_TABLE,
            &json!({
                "TableName": "tag-entry-table",
                "DatabaseName": "metrics",
                "Tags": [{ "Key": "team", "Value": "orders" }],
            }),
        )
        .await;
    let before = emulator.properties(TIMESTREAM_TABLE, &identifier).await;

    // (case, the patch, the member the refusal names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "removing the Key of a tag the resource carries",
            json!([{ "op": "remove", "path": "/Tags/0/Key" }]),
            "Key",
        ),
        (
            "replacing it with null",
            json!([{ "op": "replace", "path": "/Tags/0/Key", "value": null }]),
            "Key",
        ),
        (
            "appending an entry with no Value",
            json!([{ "op": "add", "path": "/Tags/-", "value": { "Key": "owner" } }]),
            "Value",
        ),
    ];
    for (case, patch, member) in rows {
        let (status, body) = emulator
            .update(TIMESTREAM_TABLE, &identifier, &patch, None)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            code(&body)
        );
        let expected = tag_member_refusal(member);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
        let after = emulator.properties(TIMESTREAM_TABLE, &identifier).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused patch must leave the resource as it was, got {after:?}"
        );
    }

    // The control: a patch that leaves every entry whole applies.
    let (status, body) = emulator
        .update(
            TIMESTREAM_TABLE,
            &identifier,
            &json!([{ "op": "add", "path": "/Tags/-", "value": { "Key": "owner", "Value": "platform" } }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a patch leaving every entry whole\": expected HTTP 200, got {status} with body \
         {body:?}"
    );
    let settled = emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "case \"a patch leaving every entry whole\": expected the patch to apply, got {settled:?}"
    );
    let after = emulator.properties(TIMESTREAM_TABLE, &identifier).await;
    assert_eq!(
        after["Tags"],
        json!([
            { "Key": "team", "Value": "orders" },
            { "Key": "owner", "Value": "platform" },
        ]),
        "case \"a patch leaving every entry whole\": expected both tags, got {after:?}"
    );
}
