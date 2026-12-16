// SPDX-License-Identifier: CC0-1.0

//! The tag round trip — `TagResource`, `UntagResource` and the tag read — end to end over
//! HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a QuickSight SDK client would see: the
//! route, the status, and a body the handler computed from the shared store.
//!
//! The rule under test: a tag write lands on the resource its `ResourceArn` addresses, so
//! a later tag read of that same ARN reports every key/value pair the resource currently
//! carries — a key new to it appended, a key it already carried keeping its place with the
//! new value, and the keys an untag named gone. So the tables below span what the rule
//! generalises over: the kind of resource addressed, the number of pairs written, whether
//! a key is new or already held, the order the writes arrive in, and the sizes the model
//! admits — rather than re-running one recorded pair.
//!
//! The create-side half of the same stored list — a resource reporting the tags its own
//! create persisted — and the refusals a tag READ renders are `super::resource_tags`;
//! this suite reuses its creates and its reads so that both halves address the very same
//! resources by the very same ARNs.
//!
//! The last suite is the other half of what a write may say: a key in a namespace the
//! service keeps for itself is refused, and the rows span how that namespace can be
//! spelled against keys that merely resemble it.

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use serde_json::{json, Value};

use super::data_source_data_set_lifecycle::Harness;
use super::resource_tags::{
    create_data_source, create_resource, list_tags, relational_table_map, reported_arn, Kind, Row,
    ACCOUNT, DEFAULT_NAMESPACE, MAX_TAG_KEY_LEN, MAX_TAG_VALUE_LEN, OTHER_ACCOUNT, OTHER_REGION,
    REGION, RESOURCE_ARN_LABEL,
};
use super::user_lifecycle::sign_up_for_quicksight_identities;

/// How many tags one resource may carry, which bounds what a write may leave on it.
/// Source: smithy_query(query="doc", shape="TagResource") — "You can associate as many as
/// 50 tags with a resource".
const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The bytes a `TagKeys` entry is percent-encoded over when it travels in the query string
/// `UntagResource` binds it to.
/// Source: smithy_query(query="operation", operation="UntagResource") — `TagKeys` is
/// `@httpQuery("keys")`.
const TAG_KEY_QUERY: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'%')
    .add(b'&')
    .add(b'=')
    .add(b'+')
    .add(b'#')
    .add(b'?');

/// `TagResource`: `POST /resources/{ResourceArn}/tags` with `Tags` in the body.
/// Source: smithy_query(query="operation", operation="TagResource").
async fn tag_resource(harness: &Harness, resource_arn: &str, tags: &Value) -> (u16, Value) {
    harness
        .call(
            "POST",
            &format!(
                "/resources/{}/tags",
                utf8_percent_encode(resource_arn, RESOURCE_ARN_LABEL)
            ),
            Some(json!({ "Tags": tags })),
        )
        .await
}

/// `UntagResource`: `DELETE /resources/{ResourceArn}/tags?keys=...`, one `keys` parameter
/// per entry of `TagKeys`.
/// Source: smithy_query(query="operation", operation="UntagResource").
async fn untag_resource(harness: &Harness, resource_arn: &str, keys: &[&str]) -> (u16, Value) {
    let query = keys
        .iter()
        .map(|key| format!("keys={}", utf8_percent_encode(key, TAG_KEY_QUERY)))
        .collect::<Vec<String>>()
        .join("&");
    harness
        .call(
            "DELETE",
            &format!(
                "/resources/{}/tags?{query}",
                utf8_percent_encode(resource_arn, RESOURCE_ARN_LABEL)
            ),
            None,
        )
        .await
}

/// Require the tag read of `arn` to report exactly `expected` — `None` for a resource that
/// currently carries no tags, which the read reports as an EMPTY list.
async fn assert_tags(harness: &Harness, case: &str, arn: &str, expected: Option<&Value>) {
    let (status, body) = list_tags(harness, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the tag read of {arn:?} expected 200, got {status} with {body}"
    );
    let expected = expected.cloned().unwrap_or_else(|| json!([]));
    assert_eq!(
        body["Tags"], expected,
        "case {case:?}: expected the tags {expected} the writes left on {arn:?}, got {body}"
    );
}

/// The status a successful `TagResource` answers with: `Status` is `@httpResponseCode`-
/// bound, and QuickSight ACCEPTS a tag write rather than reporting it as already done.
const TAG_WRITE_STATUS: u16 = 202;

/// The status a successful `UntagResource` answers with: a removal leaves nothing to
/// report, so it carries no content.
const UNTAG_WRITE_STATUS: u16 = 204;

/// Require `status` and `body` to be a successful tag write: `expected_status`, and no
/// `Status` member — `Status` is `@httpResponseCode`-bound, so it IS the HTTP status.
fn assert_write_accepted(case: &str, expected_status: u16, status: u16, body: &Value) {
    assert_eq!(
        status, expected_status,
        "case {case:?}: a tag write expected {expected_status}, got {status} with {body}"
    );
    assert_eq!(
        body["Status"],
        Value::Null,
        "case {case:?}: Status is bound to the HTTP status, so it is not a body member: \
         {body}"
    );
}

/// [`assert_write_accepted`] for a `TagResource` answer, which reports a `RequestId` in a
/// document of its own.
fn assert_tag_accepted(case: &str, status: u16, body: &Value) {
    assert_write_accepted(case, TAG_WRITE_STATUS, status, body);
    assert!(
        body["RequestId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: the tag write reported no RequestId: {body}"
    );
}

/// [`assert_write_accepted`] for an `UntagResource` answer, which carries NO content.
fn assert_untag_accepted(case: &str, status: u16, body: &Value) {
    assert_write_accepted(case, UNTAG_WRITE_STATUS, status, body);
    assert_eq!(
        body.get("RequestId"),
        None,
        "case {case:?}: a removal answers with no content, so it carries no document: \
         {body}"
    );
}

/// One step of a row's write sequence, as the client sends it.
enum Step {
    /// `TagResource` with this `Tags` list.
    Tag(Value),
    /// `UntagResource` with these `TagKeys`.
    Untag(Vec<&'static str>),
}

/// One row of the write-sequence table: what the create persisted, the writes that follow,
/// and the tags the resource carries afterwards.
struct SequenceRow {
    case: &'static str,
    /// The `Tags` the create submits, or `None` for a create that submits none.
    created_with: Option<Value>,
    steps: Vec<Step>,
    /// The tags the read must report afterwards, in order; `None` for none at all.
    expected: Option<Value>,
}

/// The rows: the sequences a tag write and a tag removal can arrive in — a first key, a
/// key new to the resource, a key it already carries, several at once, a key repeated in
/// one request, two writes in a row, a removal of some keys, of a key it never had and of
/// all of them, a key reinstated after removal, and the longest key and value the model
/// admits.
fn sequence_rows() -> Vec<SequenceRow> {
    vec![
        SequenceRow {
            case: "a-first-tag-onto-a-resource-created-with-none",
            created_with: None,
            steps: vec![Step::Tag(json!([{ "Key": "env", "Value": "probe" }]))],
            expected: Some(json!([{ "Key": "env", "Value": "probe" }])),
        },
        SequenceRow {
            case: "a-key-new-to-the-resource-is-appended",
            created_with: Some(json!([{ "Key": "team", "Value": "analytics" }])),
            steps: vec![Step::Tag(json!([{ "Key": "env", "Value": "probe" }]))],
            expected: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "probe" },
            ])),
        },
        SequenceRow {
            case: "a-key-already-held-keeps-its-place-and-takes-the-new-value",
            created_with: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "dev" },
                { "Key": "tier", "Value": "gold" },
            ])),
            steps: vec![Step::Tag(json!([{ "Key": "env", "Value": "prod" }]))],
            expected: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "prod" },
                { "Key": "tier", "Value": "gold" },
            ])),
        },
        SequenceRow {
            case: "one-write-mixing-a-held-key-and-a-new-one",
            created_with: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "dev" },
            ])),
            steps: vec![Step::Tag(json!([
                { "Key": "env", "Value": "prod" },
                { "Key": "cost-centre", "Value": "4711" },
            ]))],
            expected: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "prod" },
                { "Key": "cost-centre", "Value": "4711" },
            ])),
        },
        SequenceRow {
            case: "a-key-repeated-in-one-write-takes-the-later-value",
            created_with: None,
            steps: vec![Step::Tag(json!([
                { "Key": "env", "Value": "dev" },
                { "Key": "env", "Value": "prod" },
            ]))],
            expected: Some(json!([{ "Key": "env", "Value": "prod" }])),
        },
        SequenceRow {
            case: "two-writes-in-a-row-accumulate",
            created_with: None,
            steps: vec![
                Step::Tag(json!([{ "Key": "env", "Value": "probe" }])),
                Step::Tag(json!([{ "Key": "team", "Value": "analytics" }])),
            ],
            expected: Some(json!([
                { "Key": "env", "Value": "probe" },
                { "Key": "team", "Value": "analytics" },
            ])),
        },
        SequenceRow {
            case: "an-untag-removes-only-the-keys-it-names",
            created_with: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "dev" },
                { "Key": "tier", "Value": "gold" },
            ])),
            steps: vec![Step::Untag(vec!["env"])],
            expected: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "tier", "Value": "gold" },
            ])),
        },
        SequenceRow {
            case: "an-untag-of-a-key-the-resource-never-carried-changes-nothing",
            created_with: Some(json!([{ "Key": "team", "Value": "analytics" }])),
            steps: vec![Step::Untag(vec!["env", "tier"])],
            expected: Some(json!([{ "Key": "team", "Value": "analytics" }])),
        },
        SequenceRow {
            case: "an-untag-of-every-key-leaves-the-resource-with-no-tags",
            created_with: Some(json!([{ "Key": "team", "Value": "analytics" }])),
            steps: vec![
                Step::Tag(json!([{ "Key": "env", "Value": "probe" }])),
                Step::Untag(vec!["team", "env"]),
            ],
            expected: None,
        },
        SequenceRow {
            case: "a-key-written-again-after-its-removal-is-appended-afresh",
            created_with: Some(json!([
                { "Key": "team", "Value": "analytics" },
                { "Key": "env", "Value": "dev" },
            ])),
            steps: vec![
                Step::Untag(vec!["team"]),
                Step::Tag(json!([{ "Key": "team", "Value": "finance" }])),
            ],
            expected: Some(json!([
                { "Key": "env", "Value": "dev" },
                { "Key": "team", "Value": "finance" },
            ])),
        },
        SequenceRow {
            // The published bounds of a tag: the longest key and the longest value a write
            // may carry.
            case: "the-longest-key-and-value-the-model-admits-round-trip",
            created_with: None,
            steps: vec![Step::Tag(json!([{
                "Key": "k".repeat(MAX_TAG_KEY_LEN),
                "Value": "v".repeat(MAX_TAG_VALUE_LEN),
            }]))],
            expected: Some(json!([{
                "Key": "k".repeat(MAX_TAG_KEY_LEN),
                "Value": "v".repeat(MAX_TAG_VALUE_LEN),
            }])),
        },
    ]
}

#[tokio::test]
async fn the_tag_read_reports_what_the_tag_writes_left_on_the_resource() {
    let harness = Harness::new();

    for (index, row) in sequence_rows().iter().enumerate() {
        let case = row.case;
        // One data source per row, created through its own create so the ARN every call
        // below addresses is the one the service itself reported.
        let arn = create_resource(
            &harness,
            &Row {
                case,
                kind: Kind::DataSource,
                tags: row.created_with.clone(),
            },
            1_000 + index,
        )
        .await;

        for step in &row.steps {
            match step {
                Step::Tag(tags) => {
                    let (status, body) = tag_resource(&harness, &arn, tags).await;
                    assert_tag_accepted(case, status, &body);
                }
                Step::Untag(keys) => {
                    let (status, body) = untag_resource(&harness, &arn, keys).await;
                    assert_untag_accepted(case, status, &body);
                }
            }
        }

        assert_tags(&harness, case, &arn, row.expected.as_ref()).await;
        // The read reports stored state, so reading again reports the same list.
        assert_tags(&harness, case, &arn, row.expected.as_ref()).await;
    }
}

/// The kinds of resource whose tags this store holds, each created by its own create and
/// then tagged through the one tag write.
fn tagged_kinds() -> Vec<(&'static str, Kind)> {
    vec![
        ("data-source", Kind::DataSource),
        ("data-set", Kind::DataSet),
        ("theme", Kind::Theme),
        ("folder", Kind::Folder),
        ("topic", Kind::Topic),
        ("namespace", Kind::Namespace),
        ("user", Kind::User),
    ]
}

#[tokio::test]
async fn a_tag_write_round_trips_for_every_kind_of_resource_this_store_tags() {
    let harness = Harness::new();
    // The user row registers a user QuickSight manages itself, which needs the account
    // signed up for an identity store of its own.
    sign_up_for_quicksight_identities(&harness, ACCOUNT).await;

    let written = json!([
        { "Key": "env", "Value": "probe" },
        { "Key": "team", "Value": "analytics" },
    ]);
    let after_untag = json!([{ "Key": "team", "Value": "analytics" }]);

    for (index, (case, kind)) in tagged_kinds().into_iter().enumerate() {
        let arn = create_resource(
            &harness,
            &Row {
                case,
                kind,
                tags: None,
            },
            2_000 + index,
        )
        .await;

        // Created with no tags, so the read reports none until a write lands.
        assert_tags(&harness, case, &arn, None).await;

        let (status, body) = tag_resource(&harness, &arn, &written).await;
        assert_tag_accepted(case, status, &body);
        assert_tags(&harness, case, &arn, Some(&written)).await;

        let (status, body) = untag_resource(&harness, &arn, &["env"]).await;
        assert_untag_accepted(case, status, &body);
        assert_tags(&harness, case, &arn, Some(&after_untag)).await;
    }
}

#[tokio::test]
async fn the_namespace_every_account_has_carries_the_tags_written_to_it() {
    let harness = Harness::new();

    // No create minted this namespace, so it starts out with no tags — and it exists, so
    // a write to it is a write to a resource that is there.
    let arn = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:namespace/{DEFAULT_NAMESPACE}");
    assert_tags(&harness, "default-namespace", &arn, None).await;

    let written = json!([{ "Key": "env", "Value": "probe" }]);
    let (status, body) = tag_resource(&harness, &arn, &written).await;
    assert_tag_accepted("default-namespace", status, &body);
    assert_tags(&harness, "default-namespace", &arn, Some(&written)).await;

    let (status, body) = untag_resource(&harness, &arn, &["env"]).await;
    assert_untag_accepted("default-namespace", status, &body);
    assert_tags(&harness, "default-namespace", &arn, None).await;
}

/// One row of the refusal table: the resource portion written into the ARN, and what the
/// refusal has to name.
struct MissRow {
    case: &'static str,
    /// The resource portion of the ARN, after `arn:aws:quicksight:<region>:<account>:`.
    resource: String,
    /// The resource kind the message names.
    kind: &'static str,
    /// The `ExceptionResourceType` the refusal reports, and `None` for a kind the model's
    /// enum has no member for.
    /// Source: smithy_query(query="shape", shape="ExceptionResourceType").
    resource_type: Option<&'static str>,
}

/// The rows: an ARN of this service whose resource portion addresses nothing the store
/// holds — an id nothing created, a user without a namespace, and a kind this store holds
/// no tags for at all.
fn miss_rows() -> Vec<MissRow> {
    vec![
        MissRow {
            case: "data-set-nothing-created",
            resource: "dataset/absent".to_string(),
            kind: "DataSet",
            resource_type: Some("DATA_SET"),
        },
        MissRow {
            case: "topic-nothing-created",
            resource: "topic/absent".to_string(),
            kind: "Topic",
            resource_type: None,
        },
        MissRow {
            case: "user-nothing-registered",
            resource: format!("user/{DEFAULT_NAMESPACE}/absent"),
            kind: "User",
            resource_type: Some("USER"),
        },
        MissRow {
            case: "namespace-nothing-created",
            resource: "namespace/absent".to_string(),
            kind: "Namespace",
            resource_type: Some("NAMESPACE"),
        },
        MissRow {
            // A kind of QuickSight resource this store holds no record of at all.
            case: "analysis-this-store-holds-none-of",
            resource: "analysis/absent".to_string(),
            kind: "Resource",
            resource_type: None,
        },
    ]
}

#[tokio::test]
async fn a_tag_write_to_an_arn_addressing_no_held_resource_is_a_miss_named_by_that_arn() {
    let harness = Harness::new();

    for row in miss_rows() {
        let arn = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:{}", row.resource);
        let tags = json!([{ "Key": "env", "Value": "probe" }]);
        for (operation, (status, body)) in [
            ("TagResource", tag_resource(&harness, &arn, &tags).await),
            ("UntagResource", untag_resource(&harness, &arn, &["env"]).await),
        ] {
            let case = format!("{}/{operation}", row.case);
            assert_eq!(
                status, 404,
                "case {case:?}: an ARN addressing no held resource expected 404, got \
                 {status} with {body}"
            );
            assert_eq!(
                body["__type"],
                json!("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {body}"
            );
            let expected = format!("{} {arn} is not found", row.kind);
            assert_eq!(
                body["Message"],
                json!(expected),
                "case {case:?}: expected Message {expected:?}, got {body}"
            );
            assert_eq!(
                body.get("ResourceType").and_then(Value::as_str),
                row.resource_type,
                "case {case:?}: expected ResourceType {:?}, got {body}",
                row.resource_type
            );
        }
    }
}

#[tokio::test]
async fn a_tag_write_naming_a_value_that_is_no_arn_of_this_service_is_a_bad_parameter() {
    let harness = Harness::new();

    // A value that is no ARN at all, an ARN of another vendor, one missing fields, and one
    // whose vendor differs only in case — none of them names anything in this service's
    // namespace, whatever the store holds.
    let values = [
        "not-an-arn".to_string(),
        "arn:aws:s3:::a-bucket".to_string(),
        format!("arn:aws:athena:{REGION}:{ACCOUNT}:workgroup/primary"),
        "arn:aws:quicksight:dataset".to_string(),
        format!("arn:aws:QuickSight:{REGION}:{ACCOUNT}:dataset/held"),
    ];

    for value in &values {
        let tags = json!([{ "Key": "env", "Value": "probe" }]);
        for (operation, (status, body)) in [
            ("TagResource", tag_resource(&harness, value, &tags).await),
            (
                "UntagResource",
                untag_resource(&harness, value, &["env"]).await,
            ),
        ] {
            let case = format!("{value}/{operation}");
            assert_eq!(
                status, 400,
                "case {case:?}: a value that is no ARN of this service expected 400, got \
                 {status} with {body}"
            );
            assert_eq!(
                body["__type"],
                json!("InvalidParameterValueException"),
                "case {case:?}: expected InvalidParameterValueException, got {body}"
            );
            let expected = format!(
                "Invalid ResourceArn. It must be the ARN of an Amazon Quick Sight resource: \
                 {value}"
            );
            assert_eq!(
                body["Message"],
                json!(expected),
                "case {case:?}: expected Message {expected:?}, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_tag_write_reaches_only_the_resource_its_own_arn_names() {
    let harness = Harness::new();

    // Two data sets of the same account, each created through its own create.
    let source_arn = create_data_source(&harness, "isolation", "src-isolation").await;
    let mut arns = Vec::new();
    for id in ["isolated-a", "isolated-b"] {
        let (status, body) = harness
            .call(
                "POST",
                &format!("/accounts/{ACCOUNT}/data-sets"),
                Some(json!({
                    "DataSetId": id,
                    "Name": "a set to tag",
                    "ImportMode": "DIRECT_QUERY",
                    "PhysicalTableMap": relational_table_map(&source_arn),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "the data-set create {id:?} expected 200, got {status} with {body}"
        );
        arns.push(reported_arn(id, &body, "/Arn"));
    }

    let written = json!([{ "Key": "env", "Value": "probe" }]);
    let (status, body) = tag_resource(&harness, &arns[0], &written).await;
    assert_tag_accepted("isolated-a", status, &body);
    assert_tags(&harness, "isolated-a", &arns[0], Some(&written)).await;
    // The write landed on that one resource, not on its sibling.
    assert_tags(&harness, "isolated-b", &arns[1], None).await;

    // The same id under another account and in another Region are different resources, so
    // a write addressed to either reaches nothing — and leaves the held one as it was.
    for (case, arn) in [
        (
            "same-id-another-account",
            format!("arn:aws:quicksight:{REGION}:{OTHER_ACCOUNT}:dataset/isolated-a"),
        ),
        (
            "same-id-another-region",
            format!("arn:aws:quicksight:{OTHER_REGION}:{ACCOUNT}:dataset/isolated-a"),
        ),
    ] {
        let other = json!([{ "Key": "env", "Value": "elsewhere" }]);
        let (status, body) = tag_resource(&harness, &arn, &other).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a write to an ARN naming another resource expected 404, got \
             {status} with {body}"
        );
    }
    assert_tags(&harness, "isolated-a-after-misses", &arns[0], Some(&written)).await;
}

/// The tags a resource at its allowance carries: [`MAX_TAGS_PER_RESOURCE`] distinct keys.
fn tags_filling_the_allowance() -> Value {
    Value::Array(
        (0..MAX_TAGS_PER_RESOURCE)
            .map(|index| json!({ "Key": format!("key-{index:02}"), "Value": format!("v{index}") }))
            .collect(),
    )
}

#[tokio::test]
async fn a_resource_carries_no_more_tags_than_the_allowance_and_a_refused_write_changes_nothing() {
    let harness = Harness::new();
    let arn = create_data_source(&harness, "allowance", "src-allowance").await;

    // Exactly the allowance is accepted, and every pair of it is reported back.
    let filled = tags_filling_the_allowance();
    let (status, body) = tag_resource(&harness, &arn, &filled).await;
    assert_tag_accepted("at-the-allowance", status, &body);
    assert_tags(&harness, "at-the-allowance", &arn, Some(&filled)).await;

    // One key beyond it is refused, and the resource keeps exactly the tags it had.
    let (status, body) = tag_resource(
        &harness,
        &arn,
        &json!([{ "Key": "one-too-many", "Value": "probe" }]),
    )
    .await;
    assert_eq!(
        status, 409,
        "case \"past-the-allowance\": a write past the allowance expected 409, got {status} \
         with {body}"
    );
    assert_eq!(
        body["__type"],
        json!("LimitExceededException"),
        "case \"past-the-allowance\": expected LimitExceededException, got {body}"
    );
    let expected = format!("Reached max limit of {MAX_TAGS_PER_RESOURCE} tags for resource {arn}");
    assert_eq!(
        body["Message"],
        json!(expected),
        "case \"past-the-allowance\": expected Message {expected:?}, got {body}"
    );
    assert_tags(&harness, "past-the-allowance", &arn, Some(&filled)).await;

    // A key the resource already carries replaces a value rather than adding a tag, so it
    // is accepted even at the allowance.
    let replaced = json!([{ "Key": "key-00", "Value": "replaced" }]);
    let (status, body) = tag_resource(&harness, &arn, &replaced).await;
    assert_tag_accepted("replacing-at-the-allowance", status, &body);
    let mut expected_tags = filled.clone();
    expected_tags[0] = replaced[0].clone();
    assert_tags(
        &harness,
        "replacing-at-the-allowance",
        &arn,
        Some(&expected_tags),
    )
    .await;

    // And once a key is removed there is room for another one.
    let (status, body) = untag_resource(&harness, &arn, &["key-00"]).await;
    assert_untag_accepted("room-after-a-removal", status, &body);
    let (status, body) = tag_resource(
        &harness,
        &arn,
        &json!([{ "Key": "one-too-many", "Value": "probe" }]),
    )
    .await;
    assert_tag_accepted("room-after-a-removal", status, &body);
    let (status, body) = list_tags(&harness, &arn).await;
    assert_eq!(
        status, 200,
        "case \"room-after-a-removal\": the tag read expected 200, got {status} with {body}"
    );
    let reported = body["Tags"].as_array().map(Vec::len);
    assert_eq!(
        reported,
        Some(MAX_TAGS_PER_RESOURCE),
        "case \"room-after-a-removal\": expected {MAX_TAGS_PER_RESOURCE} tags, got {body}"
    );
}

/// The refusal a tag write naming a key in a reserved namespace reports, as the service
/// words it — fixed text naming the two namespaces and whose they are.
const RESERVED_TAG_KEY_MESSAGE: &str = "Tag key should not start with aws: or quicksight:, \
                                        which is reserved for AWS and QuickSight use.";

/// One row of the reserved-key table: the key written, and whether a caller may write it.
struct KeyRow {
    case: &'static str,
    key: &'static str,
    /// Whether the write is accepted; `false` for a key in a namespace the service keeps
    /// for itself.
    admitted: bool,
}

/// The rows: the two reserved namespaces, spelled as the service spells them, in another
/// letter case, with nothing after the colon and with a whole system tag's name after it —
/// against keys that merely resemble them, which are a caller's own.
fn key_rows() -> Vec<KeyRow> {
    vec![
        KeyRow {
            case: "a key AWS itself mints",
            key: "aws:cloudformation:stack-name",
            admitted: false,
        },
        KeyRow {
            case: "the AWS namespace with nothing after it",
            key: "aws:",
            admitted: false,
        },
        KeyRow {
            case: "the AWS namespace in upper case",
            key: "AWS:created-by",
            admitted: false,
        },
        KeyRow {
            case: "the service's own namespace",
            key: "quicksight:owner",
            admitted: false,
        },
        KeyRow {
            case: "the service's own namespace in mixed case",
            key: "QuickSight:owner",
            admitted: false,
        },
        KeyRow {
            // The namespace is the prefix WITH its colon, so the word alone is a caller's
            // own key.
            case: "the namespace word without its colon",
            key: "aws",
            admitted: true,
        },
        KeyRow {
            case: "the service's namespace word without its colon",
            key: "quicksight",
            admitted: true,
        },
        KeyRow {
            // The namespace is matched at the START of the key only.
            case: "a key carrying the namespace somewhere other than its start",
            key: "team:aws:owner",
            admitted: true,
        },
        KeyRow {
            case: "a key whose first segment merely ends in the namespace word",
            key: "myaws:thing",
            admitted: true,
        },
    ]
}

#[tokio::test]
async fn a_tag_key_in_a_reserved_namespace_is_refused_and_lands_nothing() {
    let harness = Harness::new();
    let arn = create_data_source(&harness, "reserved-keys", "src-reserved").await;

    // A key of the caller's own, written first, so every row below can show that a
    // refused write leaves the resource exactly as it was.
    let held = json!([{ "Key": "team", "Value": "analytics" }]);
    let (status, body) = tag_resource(&harness, &arn, &held).await;
    assert_tag_accepted("the-caller's-own-key", status, &body);

    for row in key_rows() {
        let case = row.case;
        let written = json!([{ "Key": row.key, "Value": "probe" }]);
        let (status, body) = tag_resource(&harness, &arn, &written).await;
        if row.admitted {
            assert_tag_accepted(case, status, &body);
            // Accepted, so it is reported back beside the key the resource already held.
            assert_tags(
                &harness,
                case,
                &arn,
                Some(&json!([
                    { "Key": "team", "Value": "analytics" },
                    { "Key": row.key, "Value": "probe" },
                ])),
            )
            .await;
            // Removed again, so the next row starts from the same one held key.
            let (status, body) = untag_resource(&harness, &arn, &[row.key]).await;
            assert_untag_accepted(case, status, &body);
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a key in a reserved namespace expected 400, got {status} \
                 with {body}"
            );
            assert_eq!(
                body["__type"],
                json!("InvalidParameterValueException"),
                "case {case:?}: expected InvalidParameterValueException, got {body}"
            );
            assert_eq!(
                body["Message"],
                json!(RESERVED_TAG_KEY_MESSAGE),
                "case {case:?}: expected Message {RESERVED_TAG_KEY_MESSAGE:?}, got {body}"
            );
        }
        // Either way the resource carries the one key the caller wrote itself.
        assert_tags(&harness, case, &arn, Some(&held)).await;
    }
}

#[tokio::test]
async fn a_write_carrying_one_reserved_key_beside_admissible_ones_lands_none_of_them() {
    let harness = Harness::new();
    let arn = create_data_source(&harness, "mixed-keys", "src-mixed").await;

    // The refusal is about the request, so no pair of it lands — not even the keys a
    // caller may write.
    let (status, body) = tag_resource(
        &harness,
        &arn,
        &json!([
            { "Key": "team", "Value": "analytics" },
            { "Key": "aws:created-by", "Value": "probe" },
            { "Key": "env", "Value": "probe" },
        ]),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"mixed-keys\": a write carrying a reserved key expected 400, got {status} \
         with {body}"
    );
    assert_eq!(
        body["Message"],
        json!(RESERVED_TAG_KEY_MESSAGE),
        "case \"mixed-keys\": expected Message {RESERVED_TAG_KEY_MESSAGE:?}, got {body}"
    );
    assert_tags(&harness, "mixed-keys", &arn, None).await;
}
