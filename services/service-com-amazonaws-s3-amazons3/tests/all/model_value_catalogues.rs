// SPDX-License-Identifier: CC0-1.0

//! The VALUE CATALOGUES this service enforces, held to the published model snapshot the crate
//! is generated from.
//!
//! RULE: a member whose target is an enum shape admits exactly the values that shape declares,
//! so every catalogue this crate judges such a member against names exactly the value set the
//! snapshot declares for its shape, and every enum shape the snapshot declares has one.
//!
//! Those catalogues are not decoration: they are the sets the handlers refuse against — the
//! server-side encryption algorithm of a `PutObject`, a `CopyObject`, a
//! `CreateMultipartUpload` and a `PutBucketEncryption` rule
//! (`SERVER_SIDE_ENCRYPTION_VALUES`), the class of a `PutBucketDefaultStorageClass`
//! (`BUCKET_DEFAULT_STORAGE_CLASS_VALUES`), the storage class of an object write
//! (`STORAGE_CLASS_VALUES`), the permission of every access control list grant
//! (`PERMISSION_VALUES`) and the event of a notification configuration (`EVENT_VALUES`). A
//! catalogue left behind by a model refresh therefore refuses a value the service admits, or
//! admits one it does not — which is a wire difference, not a cosmetic one.
//!
//! So the agreement is pinned here against the snapshot ITSELF, embedded at compile time
//! rather than copied: the table below maps each enum shape to the catalogue the crate
//! enforces for it, every row is checked against the shape's own declaration, and the snapshot
//! is checked to declare no enum the table leaves out. A refresh that widens, narrows or adds
//! an enum fails this suite instead of silently changing what the service accepts.
//!
//! `super::bucket_logging_target_grant_permissions` pins the ONE member whose admitted set is
//! deliberately not the snapshot's (`TargetGrant$Permission`, declared from the overlay model
//! beside the snapshot); this suite pins everything else. What each catalogue then does on the
//! wire is driven end to end by the suite that owns its operation —
//! `super::bucket_notification_configuration` over `EVENT_VALUES`,
//! `super::bucket_inventory_configuration` over the `INVENTORY_*` catalogues,
//! `super::bucket_lifecycle_configuration` over `TRANSITION_STORAGE_CLASS_VALUES`,
//! `super::object_acl` over `OBJECT_CANNED_A_C_L_VALUES`, and so on.

use std::collections::BTreeMap;

use service_com_amazonaws_s3_amazons3::ops::types::{
    ANALYTICS_S3_EXPORT_FILE_FORMAT_VALUES, ANNOTATION_CONFIGURATION_STATE_VALUES,
    ANNOTATION_DIRECTIVE_VALUES, ARCHIVE_STATUS_VALUES, BUCKET_ABAC_STATUS_VALUES,
    BUCKET_ACCELERATE_STATUS_VALUES, BUCKET_CANNED_A_C_L_VALUES,
    BUCKET_DEFAULT_STORAGE_CLASS_VALUES, BUCKET_LOCATION_CONSTRAINT_VALUES,
    BUCKET_LOGS_PERMISSION_VALUES, BUCKET_NAMESPACE_VALUES, BUCKET_TYPE_VALUES,
    BUCKET_VERSIONING_STATUS_VALUES, CHECKSUM_ALGORITHM_VALUES, CHECKSUM_MODE_VALUES,
    CHECKSUM_TYPE_VALUES, COMPRESSION_TYPE_VALUES, DATA_REDUNDANCY_VALUES,
    DELETE_MARKER_REPLICATION_STATUS_VALUES, ENCODING_TYPE_VALUES, ENCRYPTION_TYPE_VALUES,
    EVENT_VALUES, EXISTING_OBJECT_REPLICATION_STATUS_VALUES, EXPIRATION_STATE_VALUES,
    EXPIRATION_STATUS_VALUES, EXPRESSION_TYPE_VALUES, FILE_HEADER_INFO_VALUES,
    FILTER_RULE_NAME_VALUES, INTELLIGENT_TIERING_ACCESS_TIER_VALUES,
    INTELLIGENT_TIERING_STATUS_VALUES, INVENTORY_CONFIGURATION_STATE_VALUES,
    INVENTORY_FORMAT_VALUES, INVENTORY_FREQUENCY_VALUES,
    INVENTORY_INCLUDED_OBJECT_VERSIONS_VALUES, INVENTORY_OPTIONAL_FIELD_VALUES,
    J_S_O_N_TYPE_VALUES, LOCATION_TYPE_VALUES, METADATA_DIRECTIVE_VALUES, METRICS_STATUS_VALUES,
    MULTIPART_UPLOAD_STATUS_VALUES, M_F_A_DELETE_STATUS_VALUES, M_F_A_DELETE_VALUES,
    OBJECT_ATTRIBUTES_VALUES, OBJECT_CANNED_A_C_L_VALUES, OBJECT_LOCK_ENABLED_VALUES,
    OBJECT_LOCK_EVENT_HOLD_VALUES, OBJECT_LOCK_LEGAL_HOLD_STATUS_VALUES, OBJECT_LOCK_MODE_VALUES,
    OBJECT_LOCK_RETENTION_MODE_VALUES, OBJECT_OWNERSHIP_VALUES, OBJECT_STORAGE_CLASS_VALUES,
    OBJECT_VERSION_STORAGE_CLASS_VALUES, OPTIONAL_OBJECT_ATTRIBUTES_VALUES, OWNER_OVERRIDE_VALUES,
    PARTITION_DATE_SOURCE_VALUES, PAYER_VALUES, PERMISSION_VALUES, PROTOCOL_VALUES,
    QUOTE_FIELDS_VALUES, REPLICATION_RULE_STATUS_VALUES, REPLICATION_STATUS_VALUES,
    REPLICATION_TIME_STATUS_VALUES, REPLICA_MODIFICATIONS_STATUS_VALUES, REQUEST_CHARGED_VALUES,
    REQUEST_PAYER_VALUES, RESTORE_REQUEST_TYPE_VALUES, S3_TABLES_BUCKET_TYPE_VALUES,
    SERVER_SIDE_ENCRYPTION_VALUES, SESSION_MODE_VALUES, SSE_KMS_ENCRYPTED_OBJECTS_STATUS_VALUES,
    STORAGE_CLASS_ANALYSIS_SCHEMA_VERSION_VALUES, STORAGE_CLASS_VALUES, TABLE_SSE_ALGORITHM_VALUES,
    TAGGING_DIRECTIVE_VALUES, TIER_VALUES, TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE_VALUES,
    TRANSITION_STORAGE_CLASS_VALUES, TYPE_VALUES, USE_SOURCE_MULTI_REGION_KEY_STATUS_VALUES,
};

/// The published model snapshot this crate is generated from, embedded at compile time so the
/// catalogues are checked against the model rather than against a copy of it (the same reading
/// [`super::bucket_logging_target_grant_permissions`] makes of it).
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-s3-amazons3.json"
));

/// The namespace every shape of this service is declared in.
const NAMESPACE: &str = "com.amazonaws.s3";

/// Every enum shape of the service, with the catalogue the crate enforces for it.
///
/// The shape names are the snapshot's own and the catalogues the crate's own: nothing here is
/// a hand-written value list, so a row can only drift by naming the wrong pair, and
/// [`every_enum_the_snapshot_declares_has_a_catalogue`] holds the table to the snapshot's full
/// set of enums.
const CATALOGUES: [(&str, &[&str]); 79] = [
    (
        "AnalyticsS3ExportFileFormat",
        ANALYTICS_S3_EXPORT_FILE_FORMAT_VALUES,
    ),
    (
        "AnnotationConfigurationState",
        ANNOTATION_CONFIGURATION_STATE_VALUES,
    ),
    ("AnnotationDirective", ANNOTATION_DIRECTIVE_VALUES),
    ("ArchiveStatus", ARCHIVE_STATUS_VALUES),
    ("BucketAbacStatus", BUCKET_ABAC_STATUS_VALUES),
    ("BucketAccelerateStatus", BUCKET_ACCELERATE_STATUS_VALUES),
    ("BucketCannedACL", BUCKET_CANNED_A_C_L_VALUES),
    (
        "BucketDefaultStorageClass",
        BUCKET_DEFAULT_STORAGE_CLASS_VALUES,
    ),
    ("BucketLocationConstraint", BUCKET_LOCATION_CONSTRAINT_VALUES),
    ("BucketLogsPermission", BUCKET_LOGS_PERMISSION_VALUES),
    ("BucketNamespace", BUCKET_NAMESPACE_VALUES),
    ("BucketType", BUCKET_TYPE_VALUES),
    ("BucketVersioningStatus", BUCKET_VERSIONING_STATUS_VALUES),
    ("ChecksumAlgorithm", CHECKSUM_ALGORITHM_VALUES),
    ("ChecksumMode", CHECKSUM_MODE_VALUES),
    ("ChecksumType", CHECKSUM_TYPE_VALUES),
    ("CompressionType", COMPRESSION_TYPE_VALUES),
    ("DataRedundancy", DATA_REDUNDANCY_VALUES),
    (
        "DeleteMarkerReplicationStatus",
        DELETE_MARKER_REPLICATION_STATUS_VALUES,
    ),
    ("EncodingType", ENCODING_TYPE_VALUES),
    ("EncryptionType", ENCRYPTION_TYPE_VALUES),
    ("Event", EVENT_VALUES),
    (
        "ExistingObjectReplicationStatus",
        EXISTING_OBJECT_REPLICATION_STATUS_VALUES,
    ),
    ("ExpirationState", EXPIRATION_STATE_VALUES),
    ("ExpirationStatus", EXPIRATION_STATUS_VALUES),
    ("ExpressionType", EXPRESSION_TYPE_VALUES),
    ("FileHeaderInfo", FILE_HEADER_INFO_VALUES),
    ("FilterRuleName", FILTER_RULE_NAME_VALUES),
    (
        "IntelligentTieringAccessTier",
        INTELLIGENT_TIERING_ACCESS_TIER_VALUES,
    ),
    ("IntelligentTieringStatus", INTELLIGENT_TIERING_STATUS_VALUES),
    (
        "InventoryConfigurationState",
        INVENTORY_CONFIGURATION_STATE_VALUES,
    ),
    ("InventoryFormat", INVENTORY_FORMAT_VALUES),
    ("InventoryFrequency", INVENTORY_FREQUENCY_VALUES),
    (
        "InventoryIncludedObjectVersions",
        INVENTORY_INCLUDED_OBJECT_VERSIONS_VALUES,
    ),
    ("InventoryOptionalField", INVENTORY_OPTIONAL_FIELD_VALUES),
    ("JSONType", J_S_O_N_TYPE_VALUES),
    ("LocationType", LOCATION_TYPE_VALUES),
    ("MFADelete", M_F_A_DELETE_VALUES),
    ("MFADeleteStatus", M_F_A_DELETE_STATUS_VALUES),
    ("MetadataDirective", METADATA_DIRECTIVE_VALUES),
    ("MetricsStatus", METRICS_STATUS_VALUES),
    ("MultipartUploadStatus", MULTIPART_UPLOAD_STATUS_VALUES),
    ("ObjectAttributes", OBJECT_ATTRIBUTES_VALUES),
    ("ObjectCannedACL", OBJECT_CANNED_A_C_L_VALUES),
    ("ObjectLockEnabled", OBJECT_LOCK_ENABLED_VALUES),
    ("ObjectLockEventHold", OBJECT_LOCK_EVENT_HOLD_VALUES),
    (
        "ObjectLockLegalHoldStatus",
        OBJECT_LOCK_LEGAL_HOLD_STATUS_VALUES,
    ),
    ("ObjectLockMode", OBJECT_LOCK_MODE_VALUES),
    ("ObjectLockRetentionMode", OBJECT_LOCK_RETENTION_MODE_VALUES),
    ("ObjectOwnership", OBJECT_OWNERSHIP_VALUES),
    ("ObjectStorageClass", OBJECT_STORAGE_CLASS_VALUES),
    (
        "ObjectVersionStorageClass",
        OBJECT_VERSION_STORAGE_CLASS_VALUES,
    ),
    (
        "OptionalObjectAttributes",
        OPTIONAL_OBJECT_ATTRIBUTES_VALUES,
    ),
    ("OwnerOverride", OWNER_OVERRIDE_VALUES),
    ("PartitionDateSource", PARTITION_DATE_SOURCE_VALUES),
    ("Payer", PAYER_VALUES),
    ("Permission", PERMISSION_VALUES),
    ("Protocol", PROTOCOL_VALUES),
    ("QuoteFields", QUOTE_FIELDS_VALUES),
    (
        "ReplicaModificationsStatus",
        REPLICA_MODIFICATIONS_STATUS_VALUES,
    ),
    ("ReplicationRuleStatus", REPLICATION_RULE_STATUS_VALUES),
    ("ReplicationStatus", REPLICATION_STATUS_VALUES),
    ("ReplicationTimeStatus", REPLICATION_TIME_STATUS_VALUES),
    ("RequestCharged", REQUEST_CHARGED_VALUES),
    ("RequestPayer", REQUEST_PAYER_VALUES),
    ("RestoreRequestType", RESTORE_REQUEST_TYPE_VALUES),
    ("S3TablesBucketType", S3_TABLES_BUCKET_TYPE_VALUES),
    ("ServerSideEncryption", SERVER_SIDE_ENCRYPTION_VALUES),
    ("SessionMode", SESSION_MODE_VALUES),
    (
        "SseKmsEncryptedObjectsStatus",
        SSE_KMS_ENCRYPTED_OBJECTS_STATUS_VALUES,
    ),
    (
        "StorageClassAnalysisSchemaVersion",
        STORAGE_CLASS_ANALYSIS_SCHEMA_VERSION_VALUES,
    ),
    ("StorageClass", STORAGE_CLASS_VALUES),
    ("TableSseAlgorithm", TABLE_SSE_ALGORITHM_VALUES),
    ("TaggingDirective", TAGGING_DIRECTIVE_VALUES),
    ("Tier", TIER_VALUES),
    (
        "TransitionDefaultMinimumObjectSize",
        TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE_VALUES,
    ),
    ("TransitionStorageClass", TRANSITION_STORAGE_CLASS_VALUES),
    ("Type", TYPE_VALUES),
    (
        "UseSourceMultiRegionKeyStatus",
        USE_SOURCE_MULTI_REGION_KEY_STATUS_VALUES,
    ),
];

/// Every enum shape the snapshot declares, by its short name, with the values it declares —
/// each member's `@enumValue`, which is the member's own name where the trait is absent, as
/// the Smithy 2.0 enum form spells it.
fn declared_enums() -> BTreeMap<String, Vec<String>> {
    let model: serde_json::Value =
        serde_json::from_str(SNAPSHOT).expect("the service's Smithy model must parse as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model must carry a shapes object")
        .clone();
    let mut declared: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (shape_id, shape) in shapes {
        if shape["type"] != "enum" {
            continue;
        }
        let Some(name) = shape_id.strip_prefix(&format!("{NAMESPACE}#")) else {
            continue;
        };
        let mut values: Vec<String> = shape["members"]
            .as_object()
            .expect("an enum shape must carry members")
            .iter()
            .map(|(member, declaration)| {
                declaration["traits"]["smithy.api#enumValue"]
                    .as_str()
                    .unwrap_or(member.as_str())
                    .to_string()
            })
            .collect();
        values.sort_unstable();
        declared.insert(name.to_string(), values);
    }
    declared
}

/// One catalogue's values, sorted, so a catalogue is compared with the snapshot's declaration
/// as a SET: the order a catalogue is written in is not part of what it admits.
fn sorted(catalogue: &[&str]) -> Vec<String> {
    let mut values: Vec<String> = catalogue.iter().map(|value| (*value).to_string()).collect();
    values.sort_unstable();
    values
}

#[test]
fn every_catalogue_is_the_value_set_its_shape_declares() {
    let declared = declared_enums();
    for (shape, catalogue) in CATALOGUES {
        let case = shape;
        let modelled = declared.get(shape);
        assert!(
            modelled.is_some(),
            "case {case:?}: the snapshot must declare an enum shape of this name, it declares \
             {:?}",
            declared.keys().collect::<Vec<_>>()
        );
        let modelled = modelled.expect("the shape is declared");
        assert_eq!(
            &sorted(catalogue),
            modelled,
            "case {case:?}: the catalogue must name exactly the values the snapshot declares \
             {modelled:?}, got {:?}",
            sorted(catalogue)
        );
    }
}

#[test]
fn every_enum_the_snapshot_declares_has_a_catalogue() {
    // A refresh that ADDS an enum shape leaves the service with no catalogue to judge its
    // member against, which is the other half of the drift this suite is here to catch.
    let declared = declared_enums();
    let covered: Vec<&str> = CATALOGUES.iter().map(|(shape, _)| *shape).collect();
    let uncovered: Vec<&String> = declared
        .keys()
        .filter(|shape| !covered.contains(&shape.as_str()))
        .collect();
    assert!(
        uncovered.is_empty(),
        "case \"the snapshot's enums\": every enum the snapshot declares must have a \
         catalogue, {uncovered:?} have none"
    );
    assert_eq!(
        covered.len(),
        declared.len(),
        "case \"the table\": expected one row per enum the snapshot declares ({}), got {}",
        declared.len(),
        covered.len()
    );
}

#[test]
fn no_catalogue_is_empty_or_names_a_value_twice() {
    // An enum declares a non-empty set of DISTINCT values, so a catalogue that lost one to a
    // duplicate — which the set comparison above would not see on its own — is caught here.
    for (shape, catalogue) in CATALOGUES {
        let case = shape;
        assert!(
            !catalogue.is_empty(),
            "case {case:?}: an enum's catalogue must name at least one value"
        );
        let mut distinct = sorted(catalogue);
        let named = distinct.len();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            named,
            "case {case:?}: expected {named} distinct values, got {distinct:?}"
        );
    }
}
