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

/// How this service words a feature the group it was asked of holds no feature under.
fn feature_not_found(feature: &str, group: &str) -> String {
    format!(
        "Resource Not Found: Amazon SageMaker can't find a Feature with name {feature} in \
         FeatureGroup {group}"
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

        // "The description you added to describe the feature" / "the key-value pairs that
        // you added to describe the feature": nothing has added either, so neither member
        // is reported at all.
        assert_eq!(
            (body.get("Description"), body.get("Parameters")),
            (None, None),
            "case {case:?}: expected no description and no parameters, got {body}"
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
