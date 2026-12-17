// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the PROPERTY members every lineage entity's update carries.
//!
//! RULE: `Properties` and `PropertiesToRemove` stand side by side in one request, so an
//! update MERGES the keys it supplies into the stored property map and then deletes the
//! keys it names — a key the request mentions in NEITHER member is left exactly as it was.
//! The rule belongs to the pair of members, not to one entity, so the three entities whose
//! update carries it (`UpdateAction`, `UpdateArtifact`, `UpdateContext`) apply it
//! identically; and because the merge GROWS the stored map, the map each entity ends up
//! holding is bounded by the same maximum the model puts on one request's map.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`, and every result is read
//! back through the entity's own `Describe*`.

use serde_json::{json, Map, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// One lineage entity under this rule: what its create needs, how its update addresses it,
/// and how its describe is asked.
struct Entity {
    /// The entity as a case name spells it.
    kind: &'static str,
    /// `Create<Entity>`, `Update<Entity>` and `Describe<Entity>`.
    create: &'static str,
    update: &'static str,
    describe: &'static str,
    /// The member the create names the entity by, and the member every later call
    /// addresses it by (an artifact is addressed by the ARN the create minted, the other
    /// two by their name).
    create_name_member: &'static str,
    addressed_by: Addressed,
    /// The members the create carries beside its name and its properties.
    required: fn(&str) -> Value,
    /// The member the create's answer carries the entity's ARN in.
    arn_member: &'static str,
}

/// How an update and a describe address the entity: by the name the create gave, or by the
/// ARN the create minted.
#[derive(Clone, Copy)]
enum Addressed {
    Name(&'static str),
    Arn(&'static str),
}

/// The three entities whose update carries the `Properties`/`PropertiesToRemove` pair
/// (`smithy_query(query="operation",operation="UpdateAction,UpdateArtifact,UpdateContext")`).
fn entities() -> [Entity; 3] {
    [
        Entity {
            kind: "action",
            create: "CreateAction",
            update: "UpdateAction",
            describe: "DescribeAction",
            create_name_member: "ActionName",
            addressed_by: Addressed::Name("ActionName"),
            required: |name| {
                json!({
                    "ActionType": "ModelDeployment",
                    "Source": { "SourceUri": format!("https://example.test/actions/{name}") },
                })
            },
            arn_member: "ActionArn",
        },
        Entity {
            kind: "artifact",
            create: "CreateArtifact",
            update: "UpdateArtifact",
            describe: "DescribeArtifact",
            create_name_member: "ArtifactName",
            addressed_by: Addressed::Arn("ArtifactArn"),
            required: |name| {
                json!({
                    "ArtifactType": "DataSet",
                    "Source": { "SourceUri": format!("s3://bucket/{name}.csv") },
                })
            },
            arn_member: "ArtifactArn",
        },
        Entity {
            kind: "context",
            create: "CreateContext",
            update: "UpdateContext",
            describe: "DescribeContext",
            create_name_member: "ContextName",
            addressed_by: Addressed::Name("ContextName"),
            required: |name| {
                json!({
                    "ContextType": "DemoType",
                    "Source": { "SourceUri": format!("https://example.test/contexts/{name}") },
                })
            },
            arn_member: "ContextArn",
        },
    ]
}

/// One row of the property table: the stored map, the two members the update carries, and
/// the map the describe must then report.
struct Row {
    case: &'static str,
    stored: Value,
    supplied: Option<Value>,
    to_remove: Option<Value>,
    expected: Value,
}

/// The rows every entity is driven through. They differ along what the rule generalises
/// over: which of the two members the request carries, whether a supplied key is new or an
/// overwrite, whether a removed key is held at all, a key named by BOTH members, and the
/// entry count — up to the 30 entries the property maps are modelled at
/// (`LineageEntityParameters` / `ArtifactProperties`, `len 0..30`).
fn rows() -> Vec<Row> {
    let thirty: Map<String, Value> = (0..30)
        .map(|index| (format!("key{index}"), json!(format!("value{index}"))))
        .collect();
    let thirty_expected = thirty.clone();
    vec![
        Row {
            case: "overwrite-add-remove-and-keep",
            stored: json!({ "owner": "team-a", "stage": "raw", "keep": "yes" }),
            supplied: Some(json!({ "stage": "deploy", "added": "new" })),
            to_remove: Some(json!(["owner"])),
            expected: json!({ "stage": "deploy", "added": "new", "keep": "yes" }),
        },
        Row {
            case: "merge-without-any-removal",
            stored: json!({ "stage": "raw", "owner": "team-a" }),
            supplied: Some(json!({ "stage": "curated", "tier": "gold" })),
            to_remove: None,
            expected: json!({ "owner": "team-a", "stage": "curated", "tier": "gold" }),
        },
        Row {
            case: "removal-without-any-merge",
            stored: json!({ "owner": "team-a", "stage": "raw" }),
            supplied: None,
            to_remove: Some(json!(["owner"])),
            expected: json!({ "stage": "raw" }),
        },
        Row {
            case: "neither-member-leaves-every-key",
            stored: json!({ "owner": "team-a", "stage": "raw" }),
            supplied: None,
            to_remove: None,
            expected: json!({ "owner": "team-a", "stage": "raw" }),
        },
        Row {
            case: "an-empty-supplied-map-removes-nothing",
            stored: json!({ "owner": "team-a" }),
            supplied: Some(json!({})),
            to_remove: None,
            expected: json!({ "owner": "team-a" }),
        },
        Row {
            case: "removing-a-key-the-entity-does-not-hold",
            stored: json!({ "owner": "team-a" }),
            supplied: None,
            to_remove: Some(json!(["absent"])),
            expected: json!({ "owner": "team-a" }),
        },
        Row {
            case: "a-key-named-by-both-members-ends-up-removed",
            stored: json!({ "owner": "team-a" }),
            supplied: Some(json!({ "owner": "team-b", "stage": "raw" })),
            to_remove: Some(json!(["owner"])),
            expected: json!({ "stage": "raw" }),
        },
        Row {
            case: "merging-into-an-entity-that-holds-nothing",
            stored: json!({}),
            supplied: Some(json!({ "stage": "raw" })),
            to_remove: Some(json!(["owner"])),
            expected: json!({ "stage": "raw" }),
        },
        Row {
            case: "merging-up-to-the-modelled-maximum-entry-count",
            stored: json!({}),
            supplied: Some(Value::Object(thirty)),
            to_remove: None,
            expected: Value::Object(thirty_expected),
        },
    ]
}

/// RULE (see the module docs): a supplied `Properties` map is MERGED into the stored one
/// and `PropertiesToRemove` deletes the keys it names, for every lineage entity whose
/// update carries the pair.
#[tokio::test]
async fn an_update_merges_the_properties_it_supplies_on_every_lineage_entity() {
    for entity in entities() {
        for row in rows() {
            // A fresh store per case, so each row reads only what its own create wrote.
            let emulator = Emulator::new();
            let case = format!("{}/{}", entity.kind, row.case);
            let name = format!("{}-{}", entity.kind, row.case);

            let mut create = (entity.required)(&name)
                .as_object()
                .expect("the required members are an object")
                .clone();
            create.insert(entity.create_name_member.to_string(), json!(name));
            if row.stored.as_object().is_some_and(|map| !map.is_empty()) {
                create.insert("Properties".to_string(), row.stored.clone());
            }
            let created = emulator.ok(entity.create, &Value::Object(create)).await;
            let arn = str_field(&created, entity.arn_member);
            assert!(
                !arn.is_empty(),
                "case {case}: the create must answer {}, got {created:?}",
                entity.arn_member
            );

            let (address_member, address_value) = match entity.addressed_by {
                Addressed::Name(member) => (member, name.clone()),
                Addressed::Arn(member) => (member, arn.clone()),
            };
            let mut update = Map::new();
            update.insert(address_member.to_string(), json!(address_value));
            if let Some(supplied) = &row.supplied {
                update.insert("Properties".to_string(), supplied.clone());
            }
            if let Some(to_remove) = &row.to_remove {
                update.insert("PropertiesToRemove".to_string(), to_remove.clone());
            }
            emulator.ok(entity.update, &Value::Object(update)).await;

            // Round trip: the merged map is read back through the entity's own reader.
            let mut read = Map::new();
            read.insert(address_member.to_string(), json!(address_value));
            let described = emulator.ok(entity.describe, &Value::Object(read)).await;
            assert_eq!(
                described.get("Properties"),
                Some(&row.expected),
                "case {case}: the properties after the update, got {described:?}"
            );
        }
    }
}

/// RULE: because the supplied map is MERGED, the map the entity ends up HOLDING is bounded
/// by the same maximum the model puts on one request's map (`LineageEntityParameters` /
/// `ArtifactProperties`, `len 0..30`) — otherwise a caller repeating the call with fresh
/// keys would grow one stored record without end. An update whose merged map would pass the
/// bound is refused with HTTP 400 `ValidationException` and stores nothing at all, while
/// one that rewrites the keys a full map already holds is not growth and is applied.
#[tokio::test]
async fn the_merged_property_map_is_bounded_for_every_lineage_entity() {
    // The maximum the model puts on the property maps of these three entities.
    const MAXIMUM: usize = 30;

    /// A property map of `count` entries whose keys start at `from`.
    fn properties(from: usize, count: usize) -> Value {
        Value::Object(
            (from..from + count)
                .map(|index| (format!("key{index}"), json!(format!("value{index}"))))
                .collect::<Map<String, Value>>(),
        )
    }

    for entity in entities() {
        let emulator = Emulator::new();
        let name = format!("{}-at-the-bound", entity.kind);
        let mut create = (entity.required)(&name)
            .as_object()
            .expect("the required members are an object")
            .clone();
        create.insert(entity.create_name_member.to_string(), json!(name));
        create.insert("Properties".to_string(), properties(0, MAXIMUM));
        let created = emulator.ok(entity.create, &Value::Object(create)).await;
        let arn = str_field(&created, entity.arn_member);
        let (address_member, address_value) = match entity.addressed_by {
            Addressed::Name(member) => (member, name.clone()),
            Addressed::Arn(member) => (member, arn),
        };

        // Rows differ along how far past the bound the merged map would land, and whether
        // the request also names a removal — which cannot buy room for a new key, because
        // the bound is on what the entity ends up holding.
        let refused: [(&str, Value, Option<Value>); 3] = [
            ("one-key-past-the-bound", properties(MAXIMUM, 1), None),
            (
                "a-removal-makes-no-room",
                properties(MAXIMUM, 1),
                Some(json!(["key0"])),
            ),
            ("the-bound-doubled", properties(MAXIMUM, MAXIMUM), None),
        ];

        for (case, supplied, to_remove) in refused {
            let case = format!("{}/{case}", entity.kind);
            let mut update = Map::new();
            update.insert(address_member.to_string(), json!(address_value));
            update.insert("Properties".to_string(), supplied);
            if let Some(to_remove) = to_remove {
                update.insert("PropertiesToRemove".to_string(), to_remove);
            }
            let (status, refusal) = emulator.call(entity.update, &Value::Object(update)).await;
            assert_eq!(
                (status, error_code(&refusal).as_str()),
                (400, "ValidationException"),
                "case {case}: a merged map past the bound must be refused, got {status} {refusal}"
            );
            assert!(
                message(&refusal).contains(&MAXIMUM.to_string()),
                "case {case}: the refusal must name the maximum, got {refusal:?}"
            );

            // Nothing the refused update named was written.
            let mut read = Map::new();
            read.insert(address_member.to_string(), json!(address_value));
            let described = emulator.ok(entity.describe, &Value::Object(read)).await;
            assert_eq!(
                described.get("Properties"),
                Some(&properties(0, MAXIMUM)),
                "case {case}: a refused update must store nothing, got {described:?}"
            );
        }

        // Rewriting every key a full map holds leaves it exactly as full, so it is applied.
        let mut update = Map::new();
        update.insert(address_member.to_string(), json!(address_value));
        update.insert("Properties".to_string(), properties(0, MAXIMUM));
        emulator.ok(entity.update, &Value::Object(update)).await;
        let mut read = Map::new();
        read.insert(address_member.to_string(), json!(address_value));
        let described = emulator.ok(entity.describe, &Value::Object(read)).await;
        assert_eq!(
            described.get("Properties"),
            Some(&properties(0, MAXIMUM)),
            "case {}/rewritten-whole: a full map rewritten is not growth, got {described:?}",
            entity.kind
        );
    }
}
