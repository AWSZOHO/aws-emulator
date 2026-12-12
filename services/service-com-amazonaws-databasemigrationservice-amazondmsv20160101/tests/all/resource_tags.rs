// SPDX-License-Identifier: CC0-1.0

//! The TAG path of this service, end to end over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.<Op>`): `AddTagsToResource`,
//! `RemoveTagsFromResource`, the tags a create attaches, and `ListTagsForResource`, which
//! is the only way a caller reads any of them back.
//!
//! The rules under test:
//!
//! 1. A tag a request attaches to a DMS resource — on the create that mints it or by the
//!    tag write afterwards — is kept on that resource and reported back by the tag read
//!    with the key and the value exactly as attached, for every kind of DMS resource a tag
//!    can be attached to. A resource that carries no tags answers with an empty list, which
//!    is a different fact from an ARN the account holds no resource under: that one is the
//!    modelled `ResourceNotFoundFault`.
//! 2. A tag is a key-value pair on ONE resource, so a key names at most one tag of it: the
//!    tag write attaches a key the resource does not carry yet and replaces the value of one
//!    it does, in place, so the resource keeps the order its keys were first attached in,
//!    and the tag removal takes exactly the keys it names off it. Both are therefore the
//!    same resource when the same call is made twice, and a key the resource does not carry
//!    takes nothing off it.
//! 3. Which resource a tag belongs to is reported, as the tag's own `ResourceArn`, for a
//!    read that names resources through `ResourceArnList`: "This returns a list of keys
//!    (tag names) and their associated tag values. It ALSO returns each tag's associated
//!    ResourceArn value" (`ListTagsForResource$ResourceArnList`), because one such answer
//!    can carry the tags of several resources. The one-resource member publishes "a list of
//!    keys (names of tags) created for the resource and their associated tag values"
//!    (`ListTagsForResource$ResourceArn`) and nothing more, so that answer is the keys and
//!    the values alone.
//!
//! The rows span what the rules generalise over: which kind of resource carries the tags
//! (both ways this service's store holds one — keyed by its own ARN, and keyed by its
//! identifier with the ARN on the record), how many tags are attached or removed (none,
//! one, several, and the whole bound this emulator holds a caller-sized list and a
//! resource's own tag set to), what the
//! keys and values are made of (the punctuation and the lengths the `Tag$Key` and
//! `Tag$Value` docs publish, a value that is empty, a value outside ASCII), whether the
//! tags arrive at create time or afterwards, and whether the read names one resource or
//! several.

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::MAX_REQUEST_LIST_ENTRIES;

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};
use crate::subnet_group_handle::create_network;

/// The error code DMS answers an ARN that names no resource of the account with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The error code DMS answers a parameter whose value it does not accept with — text that
/// is not written as an ARN of this service among them.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code the framework answers a request that breaks a rule the model does not
/// express with — a caller-sized list past this emulator's bound among them.
const VALIDATION: &str = "ValidationException";

/// The kinds of DMS resource the tag rules are asserted over.
///
/// The four span both layouts this service's store uses: an endpoint, a replication
/// instance and a data provider are held under their own ARN, while a replication subnet
/// group is held under its identifier with the ARN on the record — so a tag write and the
/// tag read that follows it have to resolve an ARN through either.
#[derive(Clone, Copy, Debug)]
enum Family {
    Endpoint,
    ReplicationInstance,
    SubnetGroup,
    DataProvider,
}

/// Every family, so a table can walk them in order.
const FAMILIES: &[Family] = &[
    Family::Endpoint,
    Family::ReplicationInstance,
    Family::SubnetGroup,
    Family::DataProvider,
];

/// Create one resource of `family` under `name` with `tags` attached, and answer the ARN it
/// reports for itself. Nothing here reaches into the store: a resource exists only because
/// its own create operation answered for it.
async fn create_tagged(
    emulator: &Emulator,
    subnet_ids: &[String],
    family: Family,
    name: &str,
    tags: &Value,
) -> String {
    match family {
        Family::Endpoint => {
            let created = emulator
                .ok(
                    name,
                    "CreateEndpoint",
                    &json!({
                        "EndpointIdentifier": name,
                        "EndpointType": "source",
                        "EngineName": "mysql",
                        "Tags": tags,
                    }),
                )
                .await;
            text(&created, "/Endpoint/EndpointArn")
        }
        Family::ReplicationInstance => {
            let created = emulator
                .ok(
                    name,
                    "CreateReplicationInstance",
                    &json!({
                        "ReplicationInstanceIdentifier": name,
                        "ReplicationInstanceClass": "dms.t3.medium",
                        "Tags": tags,
                    }),
                )
                .await;
            text(&created, "/ReplicationInstance/ReplicationInstanceArn")
        }
        Family::SubnetGroup => {
            let created = emulator
                .ok(
                    name,
                    "CreateReplicationSubnetGroup",
                    &json!({
                        "ReplicationSubnetGroupIdentifier": name,
                        "ReplicationSubnetGroupDescription": format!("subnets for {name}"),
                        "SubnetIds": subnet_ids,
                        "Tags": tags,
                    }),
                )
                .await;
            text(&created, "/ReplicationSubnetGroup/ReplicationSubnetGroupArn")
        }
        Family::DataProvider => {
            let created = emulator
                .ok(
                    name,
                    "CreateDataProvider",
                    &json!({
                        "DataProviderName": name,
                        "Engine": "postgres",
                        "Settings": {
                            "PostgreSqlSettings": {
                                "ServerName": format!("{name}.data.example.com"),
                                "Port": 5432,
                                "DatabaseName": "appdb",
                            },
                        },
                        "Tags": tags,
                    }),
                )
                .await;
            text(&created, "/DataProvider/DataProviderArn")
        }
    }
}

/// The tags `pairs` names, as a request attaches them: a key and a value each.
fn attached(pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// The same tags as the many-resource read reports them for the resource `arn`: each tag
/// also carrying the ARN of the resource it is attached to.
fn attached_to(arn: &str, pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value, "ResourceArn": arn }))
            .collect(),
    )
}

/// `(key, value)` pairs from string literals, so a row reads as the tags it attaches.
fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The `TagList` a read reported, or `Value::Null` when it reported no member at all —
/// which is a different answer from the empty list a resource with no tags gets.
fn tag_list(response: &Value) -> Value {
    response
        .pointer("/TagList")
        .cloned()
        .unwrap_or(Value::Null)
}

/// Read the tags of the one resource `arn` names, asserting a 200.
async fn read_tags(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let response = emulator
        .ok(case, "ListTagsForResource", &json!({ "ResourceArn": arn }))
        .await;
    tag_list(&response)
}

/// Attach `tags` to the resource `arn` names, answering the status and the body.
async fn add_tags(emulator: &Emulator, arn: &str, tags: &Value) -> (u16, Value) {
    emulator
        .call(
            "AddTagsToResource",
            &json!({ "ResourceArn": arn, "Tags": tags }),
        )
        .await
}

/// Take the tags `keys` names off the resource `arn` names, answering the status and the
/// body.
async fn remove_tags(emulator: &Emulator, arn: &str, keys: &[&str]) -> (u16, Value) {
    emulator
        .call(
            "RemoveTagsFromResource",
            &json!({ "ResourceArn": arn, "TagKeys": keys }),
        )
        .await
}

/// One tag set the attach-and-read rule is asserted over.
///
/// The keys and values are built from what the member docs publish: a key is "1-128 Unicode
/// characters ... can only contain only the set of Unicode letters, digits, white-space,
/// '_', '.', '/', '=', '+', '-'" and a value "1-256 Unicode characters" in the same set
/// (`Tag$Key`, `Tag$Value`), so the rows carry that punctuation, both published length
/// ceilings, a value outside ASCII and a value that is empty.
fn tag_set_rows() -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        ("no tags at all", Vec::new()),
        ("one tag", pairs(&[("owner", "platform-team")])),
        (
            "several tags",
            pairs(&[
                ("owner", "platform-team"),
                ("cost-center", "migrations-lab"),
                ("stage", "test"),
            ]),
        ),
        (
            "keys and values made of the punctuation the docs publish",
            pairs(&[
                ("cost_center", "team=platform"),
                ("app.tier", "data/plane"),
                ("release+channel", "fast-ring"),
                ("owner name", "the migrations team"),
            ]),
        ),
        (
            "a value outside ASCII, and a value that is empty",
            pairs(&[("équipe", "migrations-データ"), ("note", "")]),
        ),
        (
            "the longest key and value the docs publish",
            pairs(&[("k".repeat(128).as_str(), "v".repeat(256).as_str())]),
        ),
    ]
}

#[tokio::test]
async fn tags_attached_by_a_create_are_reported_by_the_tag_read() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;
    let subnet_ids: Vec<String> = network
        .ipv4_only
        .iter()
        .take(2)
        .map(|subnet| subnet.id.clone())
        .collect();

    for (index, (case, tags)) in tag_set_rows().into_iter().enumerate() {
        // Each tag set on a different kind of resource, so the rule is asserted over both
        // store layouts rather than over one family's records.
        let family = FAMILIES[index % FAMILIES.len()];
        let name = format!("tag-create-{index}");
        let arn = create_tagged(&emulator, &subnet_ids, family, &name, &attached(&tags)).await;

        let expected = attached(&tags);
        let reported = read_tags(&emulator, case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?} on {family:?}: expected the tags the create attached, got \
             {reported}"
        );

        // The read is reporting only: a second read of an untouched resource answers the
        // same tags.
        let again = read_tags(&emulator, case, &arn).await;
        assert_eq!(
            again, expected,
            "case {case:?} on {family:?}: expected a second read to report the same tags, \
             got {again}"
        );
    }
}

/// One tag write the merge rule is asserted over: what the resource was created with, the
/// writes made on it in order, and the tags it must then report.
struct Write {
    case: &'static str,
    created_with: Vec<(String, String)>,
    writes: Vec<Vec<(String, String)>>,
    expected: Vec<(String, String)>,
}

/// Every row of the merge rule.
fn write_rows() -> Vec<Write> {
    vec![
        Write {
            case: "tags attached to a resource that carries none",
            created_with: Vec::new(),
            writes: vec![pairs(&[("owner", "AnyCompany"), ("cost-center", "migrations-lab")])],
            expected: pairs(&[("owner", "AnyCompany"), ("cost-center", "migrations-lab")]),
        },
        Write {
            case: "a new key beside the ones the create attached",
            created_with: pairs(&[("owner", "AnyCompany")]),
            writes: vec![pairs(&[("stage", "test")])],
            expected: pairs(&[("owner", "AnyCompany"), ("stage", "test")]),
        },
        Write {
            case: "the value of a key the resource already carries",
            created_with: pairs(&[("owner", "AnyCompany"), ("stage", "test")]),
            writes: vec![pairs(&[("stage", "production")])],
            expected: pairs(&[("owner", "AnyCompany"), ("stage", "production")]),
        },
        Write {
            case: "a replacement and two new keys in one write",
            created_with: pairs(&[("owner", "AnyCompany")]),
            writes: vec![pairs(&[
                ("owner", "another-team"),
                ("stage", "test"),
                ("note", ""),
            ])],
            expected: pairs(&[
                ("owner", "another-team"),
                ("stage", "test"),
                ("note", ""),
            ]),
        },
        Write {
            case: "the same write twice, which is the same resource",
            created_with: Vec::new(),
            writes: vec![
                pairs(&[("owner", "AnyCompany")]),
                pairs(&[("owner", "AnyCompany")]),
            ],
            expected: pairs(&[("owner", "AnyCompany")]),
        },
        Write {
            case: "three writes, each adding a key, over a create that attached one",
            created_with: pairs(&[("owner", "AnyCompany")]),
            writes: vec![
                pairs(&[("stage", "test")]),
                pairs(&[("cost-center", "migrations-lab")]),
                pairs(&[("owner", "the-other-team")]),
            ],
            expected: pairs(&[
                ("owner", "the-other-team"),
                ("stage", "test"),
                ("cost-center", "migrations-lab"),
            ]),
        },
    ]
}

#[tokio::test]
async fn the_tag_write_attaches_new_keys_and_replaces_the_value_of_one_already_held() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;
    let subnet_ids: Vec<String> = network
        .ipv4_only
        .iter()
        .take(2)
        .map(|subnet| subnet.id.clone())
        .collect();

    for (index, row) in write_rows().into_iter().enumerate() {
        let family = FAMILIES[index % FAMILIES.len()];
        let name = format!("tag-write-{index}");
        let arn = create_tagged(
            &emulator,
            &subnet_ids,
            family,
            &name,
            &attached(&row.created_with),
        )
        .await;

        for write in &row.writes {
            let (status, response) = add_tags(&emulator, &arn, &attached(write)).await;
            assert_eq!(
                (status, &response),
                (200, &json!({})),
                "case {:?} on {family:?}: expected the tag write to be answered with no \
                 members, got {status} {response}",
                row.case
            );
        }

        let expected = attached(&row.expected);
        let reported = read_tags(&emulator, row.case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {:?} on {family:?}: expected the tags the writes left on the resource, \
             got {reported}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_read_that_names_several_resources_reports_each_tag_own_resource_arn() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;
    let subnet_ids: Vec<String> = network
        .ipv4_only
        .iter()
        .take(2)
        .map(|subnet| subnet.id.clone())
        .collect();

    // Three resources of three kinds: two carrying tags and one carrying none, so the
    // answer has to say which resource each tag came from and the untagged one contributes
    // nothing to it.
    let endpoint_tags = pairs(&[("owner", "platform-team"), ("stage", "test")]);
    let group_tags = pairs(&[("cost-center", "migrations-lab")]);
    let endpoint = create_tagged(
        &emulator,
        &subnet_ids,
        Family::Endpoint,
        "tag-many-endpoint",
        &attached(&endpoint_tags),
    )
    .await;
    let group = create_tagged(
        &emulator,
        &subnet_ids,
        Family::SubnetGroup,
        "tag-many-group",
        &attached(&group_tags),
    )
    .await;
    let untagged = create_tagged(
        &emulator,
        &subnet_ids,
        Family::DataProvider,
        "tag-many-provider",
        &attached(&[]),
    )
    .await;

    // The resources in each order the read can name them, so the answer follows the
    // request rather than the store.
    for (case, named) in [
        (
            "the tagged resources, then the untagged one",
            vec![endpoint.clone(), group.clone(), untagged.clone()],
        ),
        (
            "the same resources, named in the other order",
            vec![untagged.clone(), group.clone(), endpoint.clone()],
        ),
        ("one resource through the many-resource member", vec![endpoint.clone()]),
    ] {
        let response = emulator
            .ok(
                case,
                "ListTagsForResource",
                &json!({ "ResourceArnList": named }),
            )
            .await;
        let mut expected: Vec<Value> = Vec::new();
        for arn in &named {
            let own = if *arn == endpoint {
                attached_to(arn, &endpoint_tags)
            } else if *arn == group {
                attached_to(arn, &group_tags)
            } else {
                Value::Array(Vec::new())
            };
            expected.extend(own.as_array().cloned().unwrap_or_default());
        }
        assert_eq!(
            tag_list(&response),
            Value::Array(expected),
            "case {case:?}: expected every named resource's tags, in request order, each \
             carrying the ARN of the resource it is attached to, got {response}"
        );
    }

    // The one-resource read of the same resource answers the keys and the values alone.
    let reported = read_tags(&emulator, "the one-resource read", &endpoint).await;
    assert_eq!(
        reported,
        attached(&endpoint_tags),
        "case \"the one-resource read\": expected the keys and values alone, got {reported}"
    );

    // An ARN the account holds no resource under is the resource the operation models as
    // not found, even when the other ARNs of the same read resolve.
    let absent = format!("arn:aws:dms:{REGION}:{ACCOUNT}:endpoint:TAGSNOBODYHOLDSTHISONE1234");
    let (status, response) = emulator
        .call(
            "ListTagsForResource",
            &json!({ "ResourceArnList": [endpoint.clone(), absent.clone()] }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            RESOURCE_NOT_FOUND.to_string(),
            format!("Resource ARN:{absent} does not exist")
        ),
        "case \"an ARN naming nothing among resolvable ones\": expected the read to be \
         refused, got {status} {response}"
    );
}

#[tokio::test]
async fn a_tag_write_an_arn_does_not_resolve_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let held = pairs(&[("owner", "platform-team")]);
    let endpoint = create_tagged(
        &emulator,
        &[],
        Family::Endpoint,
        "tag-refusal-endpoint",
        &attached(&held),
    )
    .await;

    let absent = format!("arn:aws:dms:{REGION}:{ACCOUNT}:endpoint:TAGSREFUSALNOSUCHENDPOINT1");
    let other_service = format!("arn:aws:sns:{REGION}:{ACCOUNT}:tag-refusal-endpoint");
    for (case, arn, expected_code, expected_message) in [
        (
            "a dms ARN the account holds no resource under",
            absent.clone(),
            RESOURCE_NOT_FOUND,
            format!("Resource ARN:{absent} does not exist"),
        ),
        (
            "another service's ARN",
            other_service.clone(),
            INVALID_PARAMETER_VALUE,
            format!("Invalid value {other_service} for ResourceArn"),
        ),
        (
            "text that is not an ARN",
            "tag-refusal-endpoint".to_string(),
            INVALID_PARAMETER_VALUE,
            "Invalid value tag-refusal-endpoint for ResourceArn".to_string(),
        ),
    ] {
        // Both tag writes read the ARN the same way, so each is held to the same verdict.
        let attempts = [
            (
                "attach",
                add_tags(&emulator, &arn, &attached(&pairs(&[("owner", "x")]))).await,
            ),
            ("remove", remove_tags(&emulator, &arn, &["owner"]).await),
        ];
        for (write, (status, response)) in attempts {
            assert_eq!(
                (status, error_code(&response), text(&response, "/message")),
                (400, expected_code.to_string(), expected_message.clone()),
                "case {case:?} on the {write}: expected the tag write to be refused, got \
                 {status} {response}"
            );
        }
    }

    // The refused writes left the resource that does exist exactly as its create made it.
    let reported = read_tags(&emulator, "the resource that does exist", &endpoint).await;
    assert_eq!(
        reported,
        attached(&held),
        "expected the refused writes to change nothing anywhere, got {reported}"
    );
}

#[tokio::test]
async fn tag_writes_are_bounded_by_what_one_request_and_one_resource_may_carry() {
    let emulator = Emulator::new();
    let endpoint = create_tagged(
        &emulator,
        &[],
        Family::Endpoint,
        "tag-bound-endpoint",
        &attached(&[]),
    )
    .await;

    // `MAX_REQUEST_LIST_ENTRIES` keys, and one key past it: the published bound of a
    // caller-sized list this emulator stores, and the first count outside it.
    let entries = |count: usize| -> Vec<(String, String)> {
        (0..count)
            .map(|index| (format!("key-{index:03}"), format!("value-{index:03}")))
            .collect()
    };

    let at_bound = entries(MAX_REQUEST_LIST_ENTRIES);
    let (status, response) = add_tags(&emulator, &endpoint, &attached(&at_bound)).await;
    assert_eq!(
        (status, &response),
        (200, &json!({})),
        "case \"the whole bound in one write\": expected the write to be answered, got \
         {status} {response}"
    );
    let reported = read_tags(&emulator, "the whole bound in one write", &endpoint).await;
    assert_eq!(
        reported,
        attached(&at_bound),
        "case \"the whole bound in one write\": expected every tag the write attached, got \
         {reported}"
    );

    let past_bound = entries(MAX_REQUEST_LIST_ENTRIES + 1);
    let (status, response) = add_tags(&emulator, &endpoint, &attached(&past_bound)).await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            VALIDATION.to_string(),
            format!(
                "Tags must carry at most {MAX_REQUEST_LIST_ENTRIES} entries, and this \
                 request carries {}",
                MAX_REQUEST_LIST_ENTRIES + 1
            )
        ),
        "case \"one entry past the bound\": expected the write to be refused, got {status} \
         {response}"
    );
    let reported = read_tags(&emulator, "one entry past the bound", &endpoint).await;
    assert_eq!(
        reported,
        attached(&at_bound),
        "case \"one entry past the bound\": expected the refused write to attach nothing, \
         got {reported}"
    );

    // The resource's OWN tag set is held to the same ceiling, so a sequence of writes
    // cannot grow it past the bound either: one more key is refused, while a write that
    // only replaces the value of a key it already carries leaves the count where it is and
    // is answered.
    let (status, response) = add_tags(
        &emulator,
        &endpoint,
        &attached(&pairs(&[("one-key-too-many", "refused")])),
    )
    .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            VALIDATION.to_string(),
            format!(
                "a resource may carry at most {MAX_REQUEST_LIST_ENTRIES} tags, and this \
                 request would leave it carrying {}",
                MAX_REQUEST_LIST_ENTRIES + 1
            )
        ),
        "case \"one key past what the resource may carry\": expected the write to be \
         refused, got {status} {response}"
    );
    let reported = read_tags(&emulator, "one key past what the resource may carry", &endpoint).await;
    assert_eq!(
        reported,
        attached(&at_bound),
        "case \"one key past what the resource may carry\": expected the refused write to \
         attach nothing, got {reported}"
    );

    let mut replaced = at_bound.clone();
    if let Some((_, value)) = replaced.first_mut() {
        *value = "replaced-at-the-bound".to_string();
    }
    let (status, response) = add_tags(
        &emulator,
        &endpoint,
        &attached(&pairs(&[("key-000", "replaced-at-the-bound")])),
    )
    .await;
    assert_eq!(
        (status, &response),
        (200, &json!({})),
        "case \"a replacement at the bound\": expected the write to be answered, got \
         {status} {response}"
    );
    let reported = read_tags(&emulator, "a replacement at the bound", &endpoint).await;
    assert_eq!(
        reported,
        attached(&replaced),
        "case \"a replacement at the bound\": expected the new value in place, got \
         {reported}"
    );

    // The removal's own caller-sized list is held to the same bound, and is refused naming
    // the member that carried it.
    let keys: Vec<String> = past_bound.iter().map(|(key, _)| key.clone()).collect();
    let named: Vec<&str> = keys.iter().map(String::as_str).collect();
    let (status, response) = remove_tags(&emulator, &endpoint, &named).await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            VALIDATION.to_string(),
            format!(
                "TagKeys must carry at most {MAX_REQUEST_LIST_ENTRIES} entries, and this \
                 request carries {}",
                MAX_REQUEST_LIST_ENTRIES + 1
            )
        ),
        "case \"one key past the bound\": expected the removal to be refused, got {status} \
         {response}"
    );
    let (status, response) = remove_tags(&emulator, &endpoint, &named[..named.len() - 1]).await;
    assert_eq!(
        (status, &response),
        (200, &json!({})),
        "case \"the whole bound in one removal\": expected the removal to be answered, got \
         {status} {response}"
    );
    let reported = read_tags(&emulator, "the whole bound in one removal", &endpoint).await;
    assert_eq!(
        reported,
        attached(&[]),
        "case \"the whole bound in one removal\": expected every tag to be gone, got \
         {reported}"
    );
}

/// One removal the removal rule is asserted over: what the resource holds, the removals
/// made on it in order, and the tags it must then report.
struct Removal {
    case: &'static str,
    held: Vec<(String, String)>,
    removals: Vec<Vec<&'static str>>,
    expected: Vec<(String, String)>,
}

/// Every row of the removal rule.
fn removal_rows() -> Vec<Removal> {
    vec![
        Removal {
            case: "one key of several",
            held: pairs(&[
                ("owner", "AnyCompany"),
                ("cost-center", "migrations-lab"),
                ("stage", "test"),
            ]),
            removals: vec![vec!["cost-center"]],
            expected: pairs(&[("owner", "AnyCompany"), ("stage", "test")]),
        },
        Removal {
            case: "several keys in one call",
            held: pairs(&[
                ("owner", "AnyCompany"),
                ("cost-center", "migrations-lab"),
                ("stage", "test"),
            ]),
            removals: vec![vec!["owner", "stage"]],
            expected: pairs(&[("cost-center", "migrations-lab")]),
        },
        Removal {
            case: "every key the resource carries",
            held: pairs(&[("owner", "AnyCompany"), ("stage", "test")]),
            removals: vec![vec!["stage", "owner"]],
            expected: Vec::new(),
        },
        Removal {
            case: "the same removal twice, which is the same resource",
            held: pairs(&[("owner", "AnyCompany"), ("stage", "test")]),
            removals: vec![vec!["owner"], vec!["owner"]],
            expected: pairs(&[("stage", "test")]),
        },
        Removal {
            case: "a key the resource does not carry",
            held: pairs(&[("owner", "AnyCompany")]),
            removals: vec![vec!["no-such-key"]],
            expected: pairs(&[("owner", "AnyCompany")]),
        },
        Removal {
            case: "no keys at all, and a key beside one the resource carries",
            held: pairs(&[("owner", "AnyCompany"), ("stage", "test")]),
            removals: vec![vec![], vec!["stage", "no-such-key"]],
            expected: pairs(&[("owner", "AnyCompany")]),
        },
    ]
}

#[tokio::test]
async fn the_tag_removal_takes_the_keys_it_names_off_the_resource() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;
    let subnet_ids: Vec<String> = network
        .ipv4_only
        .iter()
        .take(2)
        .map(|subnet| subnet.id.clone())
        .collect();

    for (index, row) in removal_rows().into_iter().enumerate() {
        let family = FAMILIES[index % FAMILIES.len()];
        let name = format!("tag-removal-{index}");
        let arn = create_tagged(&emulator, &subnet_ids, family, &name, &attached(&row.held)).await;

        for keys in &row.removals {
            let (status, response) = remove_tags(&emulator, &arn, keys).await;
            assert_eq!(
                (status, &response),
                (200, &json!({})),
                "case {:?} on {family:?}: expected the removal to be answered with no \
                 members, got {status} {response}",
                row.case
            );
        }

        let expected = attached(&row.expected);
        let reported = read_tags(&emulator, row.case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {:?} on {family:?}: expected the tags the removals left on the resource, \
             got {reported}",
            row.case
        );

        // A removed key is free to be attached again, with a value of its own: the removal
        // took the tag off the resource rather than blocking the key.
        let (status, response) = add_tags(
            &emulator,
            &arn,
            &attached(&pairs(&[("owner", "attached-again")])),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?} on {family:?}: expected a removed key to be attachable again, got \
             {status} {response}",
            row.case
        );
        let reported = read_tags(&emulator, row.case, &arn).await;
        let owner = reported
            .as_array()
            .and_then(|tags| {
                tags.iter()
                    .find(|tag| text(tag, "/Key") == "owner")
                    .map(|tag| text(tag, "/Value"))
            })
            .unwrap_or_else(|| "<no owner tag>".to_string());
        assert_eq!(
            owner, "attached-again",
            "case {:?} on {family:?}: expected the re-attached value, got {reported}",
            row.case
        );
    }
}
