// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `DescribeFeatureMetadata`: "shows the metadata for a feature
//! within a feature group".
//!
//! The rule the rows assert: the metadata of a feature is read from the SCHEMA of the group
//! it is asked of — the `FeatureDefinitions` `CreateFeatureGroup` declared and the ones
//! `UpdateFeatureGroup`'s `FeatureAdditions` added — so every declared feature is reported
//! with the type its definition states and the instant it became a feature of that group,
//! and a name outside that schema is a feature of nothing and is refused with the modelled
//! `ResourceNotFound`.
//!
//! The second rule: the DESCRIBED half of a feature's metadata — `Description` and
//! `Parameters` — is what `UpdateFeatureMetadata` wrote against that feature, read back
//! member for member, with the collection member reported as the empty collection it is
//! until something describes the feature.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `inference_deployment_lifecycle` declares.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, f64_field, message, str_field, Emulator};

/// The group most rows read a feature of.
const GROUP: &str = "metadata-group";

/// A SECOND group, declaring a feature the first does not: what counts as a feature is
/// decided by the group the read names.
const OTHER_GROUP: &str = "metadata-other";

/// The features [`GROUP`] is created with, as `(FeatureName, FeatureType, CollectionType)`
/// — one of each member of the model's `FeatureType` enum (`Fractional | Integral |
/// String`, `smithy_query(query="shape",shape="FeatureType")`) and one declared with a
/// `CollectionType`, so no row is served by guessing a single type.
const DECLARED: &[(&str, &str, Option<&str>)] = &[
    ("customer-id", "String", None),
    ("event-time", "String", None),
    ("basket_total", "Fractional", None),
    ("visits", "Integral", None),
    ("tags", "String", Some("List")),
];

/// The `FeatureDefinitions` of [`GROUP`], built from [`DECLARED`].
fn feature_definitions() -> Value {
    Value::Array(
        DECLARED
            .iter()
            .map(|(name, feature_type, collection)| {
                let mut definition = json!({ "FeatureName": name, "FeatureType": feature_type });
                if let Some(collection) = collection {
                    definition
                        .as_object_mut()
                        .expect("a JSON object definition")
                        .insert("CollectionType".to_string(), json!(collection));
                }
                definition
            })
            .collect(),
    )
}

/// Create `name` with `definitions` and answer the `FeatureGroupArn` the create minted.
///
/// No wait: a feature is a feature of the group as soon as the create that declared it is
/// accepted, so nothing here depends on the group's provisioning status.
async fn create_group(emulator: &Emulator, name: &str, definitions: Value) -> String {
    let created = emulator
        .ok(
            "CreateFeatureGroup",
            &json!({
                "FeatureGroupName": name,
                "RecordIdentifierFeatureName": "customer-id",
                "EventTimeFeatureName": "event-time",
                "FeatureDefinitions": definitions,
                "OnlineStoreConfig": { "EnableOnlineStore": true },
            }),
        )
        .await;
    str_field(&created, "FeatureGroupArn")
}

/// `DescribeFeatureMetadata` of `feature` in `group`.
async fn describe(emulator: &Emulator, group: &str, feature: &str) -> (u16, Value) {
    emulator
        .call(
            "DescribeFeatureMetadata",
            &json!({ "FeatureGroupName": group, "FeatureName": feature }),
        )
        .await
}

/// How SageMaker words a feature group this account does not hold, spelled out here so the
/// wording itself is under test.
fn group_not_found(name: &str) -> String {
    format!("Resource Not Found: Amazon SageMaker can't find a FeatureGroup with name {name}")
}

/// How this service words a feature the group it was asked of holds no feature under —
/// terminating period included, which the group's own sentence does not carry.
fn feature_not_found(feature: &str, group: &str) -> String {
    format!(
        "Resource Not Found: Amazon SageMaker can't find a Feature with name {feature} in \
         FeatureGroup {group}."
    )
}

/// `UpdateFeatureMetadata` of `feature` in `group`, with `members` carrying whatever the
/// write states.
async fn update(emulator: &Emulator, group: &str, feature: &str, members: &Value) -> (u16, Value) {
    let mut body = json!({ "FeatureGroupName": group, "FeatureName": feature });
    let object = body.as_object_mut().expect("a JSON object request");
    for (member, value) in members.as_object().expect("a JSON object of members") {
        object.insert(member.clone(), value.clone());
    }
    emulator.call("UpdateFeatureMetadata", &body).await
}

/// The `Parameters` a describe reported, as `(Key, Value)` pairs in the order the body
/// carries them, or `None` when the member is absent from the body altogether.
///
/// The ORDER is part of what is asserted, so the pairs are read as a sequence rather than
/// a set.
fn reported_parameters(body: &Value) -> Option<Vec<(String, String)>> {
    Some(
        body.get("Parameters")?
            .as_array()
            .expect("Parameters is a list")
            .iter()
            .map(|parameter| {
                (
                    str_field(parameter, "Key"),
                    str_field(parameter, "Value"),
                )
            })
            .collect(),
    )
}

/// The `(Key, Value)` pairs `rows` states, as a `ParameterAdditions` list.
fn parameter_additions(rows: &[(&str, &str)]) -> Value {
    Value::Array(
        rows.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

#[tokio::test]
async fn every_declared_feature_is_reported_with_its_declared_type() {
    let emulator = Emulator::new();
    let arn = create_group(&emulator, GROUP, feature_definitions()).await;

    // The rows span the schema: each member of the modelled `FeatureType` enum, a feature
    // declared with a `CollectionType`, the group's record-identifier and event-time
    // features, and both spellings `FeatureGroupNameOrArn` admits for the group.
    for (index, (feature, feature_type, _)) in DECLARED.iter().enumerate() {
        // Every other row addresses the group by its ARN rather than its bare name: the two
        // spellings read the one group.
        let addressed = if index % 2 == 0 { GROUP } else { arn.as_str() };
        let case = format!("{feature} addressed through {addressed}");

        let (status, body) = describe(&emulator, addressed, feature).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the metadata to be reported, got {status} with {body}"
        );
        assert_eq!(
            (
                str_field(&body, "FeatureName").as_str(),
                str_field(&body, "FeatureType").as_str(),
                str_field(&body, "FeatureGroupName").as_str(),
                str_field(&body, "FeatureGroupArn").as_str()
            ),
            (*feature, *feature_type, GROUP, arn.as_str()),
            "case {case:?}: expected the feature's declared type and its group, got {body}"
        );

        // "A timestamp indicating when the feature was created" and "a timestamp indicating
        // when the metadata for the feature was modified": nothing has modified this
        // feature's metadata since the create declared it, so the two instants are the one
        // instant, and both are real instants rather than the epoch.
        let created = f64_field(&body, "CreationTime");
        let modified = f64_field(&body, "LastModifiedTime");
        assert!(
            (created - modified).abs() < f64::EPSILON && created > 0.0,
            "case {case:?}: expected one real instant for both timestamps, got \
             CreationTime {created} and LastModifiedTime {modified}"
        );

        // "The description you added to describe the feature": nothing has added one, and
        // the member is a string rather than a collection, so it is not reported at all.
        // "The key-value pairs that you added to describe the feature" is a COLLECTION,
        // which every feature has one of, so the member IS reported — as the empty list a
        // feature nothing has described carries.
        assert_eq!(
            (body.get("Description"), reported_parameters(&body)),
            (None, Some(Vec::new())),
            "case {case:?}: expected no description and an empty parameter list, got {body}"
        );
    }
}

#[tokio::test]
async fn a_feature_added_after_the_create_is_reported_as_a_feature_of_the_group() {
    let emulator = Emulator::new();
    let arn = create_group(&emulator, GROUP, feature_definitions()).await;
    let (_, declared) = describe(&emulator, GROUP, "customer-id").await;
    let declared_at = f64_field(&declared, "CreationTime");

    // "You can add features for your feature group using the FeatureAdditions request
    // parameter" (`UpdateFeatureGroup`): an added feature is a feature of the group, so its
    // metadata is reported like any other — and each addition carries the type it was
    // added with.
    let additions = [("coupon_code", "String"), ("discount", "Fractional")];
    for (feature, feature_type) in additions {
        let (status, body) = describe(&emulator, GROUP, feature).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFound"),
            "case {feature:?}: expected no such feature before it is added, got {status} \
             with {body}"
        );

        emulator
            .ok(
                "UpdateFeatureGroup",
                &json!({
                    "FeatureGroupName": GROUP,
                    "FeatureAdditions": [
                        { "FeatureName": feature, "FeatureType": feature_type }
                    ],
                }),
            )
            .await;

        let (status, body) = describe(&emulator, GROUP, feature).await;
        assert_eq!(
            status, 200,
            "case {feature:?}: expected the added feature's metadata to be reported, got \
             {status} with {body}"
        );
        assert_eq!(
            (
                str_field(&body, "FeatureName").as_str(),
                str_field(&body, "FeatureType").as_str(),
                str_field(&body, "FeatureGroupArn").as_str()
            ),
            (feature, feature_type, arn.as_str()),
            "case {feature:?}: expected the type the addition stated, got {body}"
        );

        // A feature's `CreationTime` is the feature's own: the addition that introduced it
        // happened no earlier than the create that declared the rest, so the added
        // feature's instant is at or after theirs.
        let added_at = f64_field(&body, "CreationTime");
        assert!(
            added_at >= declared_at,
            "case {feature:?}: expected the addition's instant ({added_at}) to be at or \
             after the create's ({declared_at})"
        );
    }
}

#[tokio::test]
async fn a_feature_outside_the_groups_schema_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let arn = create_group(&emulator, GROUP, feature_definitions()).await;
    create_group(
        &emulator,
        OTHER_GROUP,
        json!([
            { "FeatureName": "customer-id", "FeatureType": "String" },
            { "FeatureName": "event-time", "FeatureType": "String" },
            { "FeatureName": "weight", "FeatureType": "Fractional" },
        ]),
    )
    .await;

    // The rows span the two absences this read distinguishes: a name no live feature group
    // answers to, and a feature the group it names declares nothing under — including a
    // near-miss of a declared name, a name only ANOTHER group declares, and a name the
    // group was asked for through its ARN.
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a feature group that was never created",
            "no-such-group",
            "customer-id",
            group_not_found("no-such-group"),
        ),
        (
            "a feature nothing declares",
            GROUP,
            "colour",
            feature_not_found("colour", GROUP),
        ),
        (
            "a near-miss of a declared feature name",
            GROUP,
            "visit",
            feature_not_found("visit", GROUP),
        ),
        (
            "a feature only the other group declares",
            GROUP,
            "weight",
            feature_not_found("weight", GROUP),
        ),
        (
            "a feature only the first group declares, asked of the other",
            OTHER_GROUP,
            "visits",
            feature_not_found("visits", OTHER_GROUP),
        ),
        (
            "a feature nothing declares, asked through the group's ARN",
            arn.as_str(),
            "colour",
            feature_not_found("colour", GROUP),
        ),
    ];

    for (case, group, feature, expected) in rows {
        let (status, body) = describe(&emulator, group, feature).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                message(&body).as_str()
            ),
            (400, "ResourceNotFound", expected.as_str()),
            "case {case:?}: expected the modelled ResourceNotFound stating the absence, got \
             {status} with {body}"
        );
    }
}

/// One `UpdateFeatureMetadata` of the sequence [`written_metadata_is_read_back_member_for_member`]
/// applies, with the metadata the feature must report once it has been applied.
struct Write {
    /// What the row exercises, named in every assertion it makes.
    case: &'static str,
    /// The members the write states beside the group and the feature.
    members: Value,
    /// The `Description` the feature must report afterwards, or `None` for a feature that
    /// must report the member not at all.
    description: Option<&'static str>,
    /// The `(Key, Value)` pairs the feature must report afterwards, IN ORDER.
    parameters: &'static [(&'static str, &'static str)],
}

#[tokio::test]
async fn written_metadata_is_read_back_member_for_member() {
    let emulator = Emulator::new();
    create_group(&emulator, GROUP, feature_definitions()).await;
    let feature = "basket_total";
    let (_, before) = describe(&emulator, GROUP, feature).await;
    let created = f64_field(&before, "CreationTime");

    // The rows are applied IN ORDER to the one feature, each stating one more thing about
    // what a write does: the members it states are the only ones it changes, additions are
    // key-value pairs that keep the order they were written in, a key stated again keeps
    // its place and takes the new value, and removals drop the keys they name.
    let writes: Vec<Write> = vec![
        Write {
            case: "a description alone",
            members: json!({ "Description": "sensor reading in degrees" }),
            description: Some("sensor reading in degrees"),
            parameters: &[],
        },
        Write {
            case: "parameters alone, reported in the order written",
            members: json!({
                "ParameterAdditions": parameter_additions(&[
                    ("unit", "celsius"),
                    ("source", "probe-a"),
                ]),
            }),
            description: Some("sensor reading in degrees"),
            parameters: &[("unit", "celsius"), ("source", "probe-a")],
        },
        Write {
            case: "a key already described takes the new value in the place it holds",
            members: json!({ "ParameterAdditions": parameter_additions(&[("unit", "fahrenheit")]) }),
            description: Some("sensor reading in degrees"),
            parameters: &[("unit", "fahrenheit"), ("source", "probe-a")],
        },
        Write {
            case: "a key described for the first time is appended",
            members: json!({ "ParameterAdditions": parameter_additions(&[("accuracy", "0.5")]) }),
            description: Some("sensor reading in degrees"),
            parameters: &[
                ("unit", "fahrenheit"),
                ("source", "probe-a"),
                ("accuracy", "0.5"),
            ],
        },
        Write {
            case: "a removal drops the key it names and leaves the rest in order",
            members: json!({ "ParameterRemovals": ["source"] }),
            description: Some("sensor reading in degrees"),
            parameters: &[("unit", "fahrenheit"), ("accuracy", "0.5")],
        },
        Write {
            case: "a removal of a key nothing described changes nothing",
            members: json!({ "ParameterRemovals": ["colour"] }),
            description: Some("sensor reading in degrees"),
            parameters: &[("unit", "fahrenheit"), ("accuracy", "0.5")],
        },
        Write {
            case: "a description, an addition and a removal stated together",
            members: json!({
                "Description": "temperature of the basket",
                "ParameterAdditions": parameter_additions(&[("source", "probe-b")]),
                "ParameterRemovals": ["accuracy"],
            }),
            description: Some("temperature of the basket"),
            parameters: &[("unit", "fahrenheit"), ("source", "probe-b")],
        },
        Write {
            // `FeatureDescription` is `@length 0..255`
            // (`smithy_query(query="shape",shape="FeatureDescription")`), so the empty
            // string is a description a client may write, and it is reported as written.
            case: "an empty description is a description",
            members: json!({ "Description": "" }),
            description: Some(""),
            parameters: &[("unit", "fahrenheit"), ("source", "probe-b")],
        },
        Write {
            case: "a write that states nothing leaves the metadata exactly as it is",
            members: json!({}),
            description: Some(""),
            parameters: &[("unit", "fahrenheit"), ("source", "probe-b")],
        },
        Write {
            case: "every parameter removed leaves the member empty, never absent",
            members: json!({ "ParameterRemovals": ["unit", "source"] }),
            description: Some(""),
            parameters: &[],
        },
    ];

    for write in writes {
        let case = write.case;
        let (status, body) = update(&emulator, GROUP, feature, &write.members).await;
        assert_eq!(
            (status, &body),
            (200, &json!({})),
            "case {case:?}: expected the write to be accepted, got {status} with {body}"
        );

        let (status, body) = describe(&emulator, GROUP, feature).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the metadata to be reported, got {status} with {body}"
        );
        let expected: Vec<(String, String)> = write
            .parameters
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            (
                body.get("Description").and_then(Value::as_str),
                reported_parameters(&body)
            ),
            (write.description, Some(expected)),
            "case {case:?}: expected the metadata this write leaves, got {body}"
        );

        // "A timestamp indicating when the feature was created" is a fact about the feature
        // and no write of its metadata moves it, while "if you add a parameter describing
        // the feature, the timestamp changes to reflect the last time you [updated it]" is
        // what `LastModifiedTime` reports, so it is at or after the creation instant.
        let (reported_created, modified) = (
            f64_field(&body, "CreationTime"),
            f64_field(&body, "LastModifiedTime"),
        );
        assert!(
            (reported_created - created).abs() < f64::EPSILON && modified >= created,
            "case {case:?}: expected the creation instant {created} to stand and the \
             modification instant to be at or after it, got CreationTime \
             {reported_created} and LastModifiedTime {modified}"
        );
    }
}

#[tokio::test]
async fn a_feature_is_described_by_no_more_parameters_than_a_read_may_carry() {
    let emulator = Emulator::new();
    create_group(&emulator, GROUP, feature_definitions()).await;
    let feature = "visits";

    // `FeatureParameters`, the list every reader reports a feature's parameters in, is
    // `@length 0..25` (`smithy_query(query="shape",shape="FeatureParameters")`), so 25
    // pairs is the bound and the 26th is one past it.
    let filled: Vec<(String, String)> = (0..25)
        .map(|index| (format!("key-{index}"), format!("value-{index}")))
        .collect();
    let additions: Vec<(&str, &str)> = filled
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let (status, body) = update(
        &emulator,
        GROUP,
        feature,
        &json!({ "ParameterAdditions": parameter_additions(&additions) }),
    )
    .await;
    assert_eq!(
        (status, &body),
        (200, &json!({})),
        "case \"the bound itself\": expected 25 parameters to be accepted, got {status} \
         with {body}"
    );

    // One past the bound: refused, and nothing of the refused write is left behind.
    let (status, body) = update(
        &emulator,
        GROUP,
        feature,
        &json!({ "ParameterAdditions": parameter_additions(&[("one-too-many", "x")]) }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case \"one past the bound\": expected the write to be refused, got {status} with \
         {body}"
    );
    let refusal = message(&body);
    assert!(
        refusal.contains(feature) && refusal.contains("26"),
        "case \"one past the bound\": expected the refusal to name the feature and the \
         count it would leave, got {refusal:?}"
    );

    let (_, body) = describe(&emulator, GROUP, feature).await;
    let expected: Vec<(String, String)> = filled.clone();
    assert_eq!(
        reported_parameters(&body),
        Some(expected),
        "case \"one past the bound\": expected the refused write to leave the 25 \
         parameters exactly as they were, got {body}"
    );

    // A key already described is not a 26th parameter: it takes the new value in the place
    // it already holds, so the bound is not reached by restating one.
    let (status, body) = update(
        &emulator,
        GROUP,
        feature,
        &json!({ "ParameterAdditions": parameter_additions(&[("key-0", "restated")]) }),
    )
    .await;
    assert_eq!(
        (status, &body),
        (200, &json!({})),
        "case \"a key already described\": expected restating a key to be accepted, got \
         {status} with {body}"
    );
}

#[tokio::test]
async fn a_metadata_write_outside_the_schema_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let arn = create_group(&emulator, GROUP, feature_definitions()).await;

    // The two absences a write distinguishes, worded exactly as the READ of the same
    // absence words it: a name no live feature group answers to, and a feature the group it
    // names declares nothing under — including one addressed through the group's ARN.
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a feature group that was never created",
            "no-such-group",
            "customer-id",
            group_not_found("no-such-group"),
        ),
        (
            "a feature nothing declares",
            GROUP,
            "colour",
            feature_not_found("colour", GROUP),
        ),
        (
            "a feature nothing declares, addressed through the group's ARN",
            arn.as_str(),
            "colour",
            feature_not_found("colour", GROUP),
        ),
    ];

    for (case, group, feature, expected) in rows {
        let (status, body) = update(
            &emulator,
            group,
            feature,
            &json!({ "Description": "written to nothing" }),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                message(&body).as_str()
            ),
            (400, "ResourceNotFound", expected.as_str()),
            "case {case:?}: expected the modelled ResourceNotFound stating the absence, got \
             {status} with {body}"
        );
    }

    // Nothing of a refused write reaches the group: the feature the first row named is
    // declared by no group, and the features that ARE declared carry no description.
    let (_, body) = describe(&emulator, GROUP, "customer-id").await;
    assert_eq!(
        (body.get("Description"), reported_parameters(&body)),
        (None, Some(Vec::new())),
        "case \"a refused write\": expected the group's features to stay undescribed, got \
         {body}"
    );
}
