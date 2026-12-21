// SPDX-License-Identifier: CC0-1.0

//! WHAT an instance ASSOCIATION's handle looks like, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: the id an instance-association call hands back for the association it made —
//! the `AssociationId` of `AssociateInstanceStorageConfig` — is minted in Amazon Connect's
//! association-token family: a 64-character lowercase hexadecimal token, a different id family
//! from the `8-4-4-4-12` UUIDs this service's RESOURCES (instances, queues, flows, contacts)
//! carry, so a client can tell an association's handle from a resource id by its shape. The model
//! constrains only the length (`AssociationId`, 1..100), which that form sits inside. Every call
//! mints a different one, and it is the handle the reads and the disassociation beside it address
//! the association by.
//!
//! The rows span the resource types an association may be made for and the storage types that
//! store them, because the token family is a property of the ASSOCIATION rather than of what it
//! stores.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::ASSOCIATION_ID_HEX_DIGITS;

use super::harness::{
    connect_managed, looks_like_a_uuid, looks_like_an_association_token, Answer, Connect,
};

/// One row: the resource type whose storage is associated, and the storage type that stores it.
/// The names come from `com.amazonaws.connect#InstanceStorageResourceType` and
/// `com.amazonaws.connect#StorageType`; the rows cover all four storage types, and no resource
/// type twice, so the whole table associates onto one instance.
const ROWS: &[(&str, &str)] = &[
    ("ATTACHMENTS", "S3"),
    ("CHAT_TRANSCRIPTS", "S3"),
    ("MEDIA_STREAMS", "KINESIS_VIDEO_STREAM"),
    ("AGENT_EVENTS", "KINESIS_STREAM"),
    ("CONTACT_TRACE_RECORDS", "KINESIS_FIREHOSE"),
];

/// The `InstanceStorageConfig` one row sends: its `StorageType` and the one member that storage
/// type names.
fn storage_config(resource_type: &str, storage_type: &str) -> Value {
    let slug = resource_type.to_lowercase().replace('_', "-");
    match storage_type {
        "S3" => json!({
            "StorageType": "S3",
            "S3Config": {
                "BucketName": format!("connect-{slug}"),
                "BucketPrefix": slug,
            },
        }),
        "KINESIS_VIDEO_STREAM" => json!({
            "StorageType": "KINESIS_VIDEO_STREAM",
            "KinesisVideoStreamConfig": {
                "Prefix": slug,
                "RetentionPeriodHours": 24,
                "EncryptionConfig": {
                    "EncryptionType": "KMS",
                    "KeyId": format!("arn:aws:kms:us-east-1:000000000000:key/{slug}"),
                },
            },
        }),
        "KINESIS_STREAM" => json!({
            "StorageType": "KINESIS_STREAM",
            "KinesisStreamConfig": {
                "StreamArn": format!("arn:aws:kinesis:us-east-1:000000000000:stream/{slug}"),
            },
        }),
        other => json!({
            "StorageType": other,
            "KinesisFirehoseConfig": {
                "FirehoseArn": format!(
                    "arn:aws:firehose:us-east-1:000000000000:deliverystream/{slug}"
                ),
            },
        }),
    }
}

impl Connect {
    /// `AssociateInstanceStorageConfig`: `PUT /instance/{InstanceId}/storage-config`.
    async fn associate_storage_config(
        &self,
        instance_id: &str,
        resource_type: &str,
        storage_type: &str,
    ) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/instance/{instance_id}/storage-config"),
            Some(json!({
                "ResourceType": resource_type,
                "StorageConfig": storage_config(resource_type, storage_type),
            })),
        )
        .await
    }

    /// `DescribeInstanceStorageConfig`:
    /// `GET /instance/{InstanceId}/storage-config/{AssociationId}?resourceType=…`.
    async fn describe_storage_config(
        &self,
        instance_id: &str,
        association_id: &str,
        resource_type: &str,
    ) -> Answer {
        self.send_answer(
            "GET",
            &format!(
                "/instance/{instance_id}/storage-config/{association_id}\
                 ?resourceType={resource_type}"
            ),
            None,
        )
        .await
    }

    /// `DisassociateInstanceStorageConfig`:
    /// `DELETE /instance/{InstanceId}/storage-config/{AssociationId}?resourceType=…`.
    async fn disassociate_storage_config(
        &self,
        instance_id: &str,
        association_id: &str,
        resource_type: &str,
    ) -> Answer {
        self.send_answer(
            "DELETE",
            &format!(
                "/instance/{instance_id}/storage-config/{association_id}\
                 ?resourceType={resource_type}"
            ),
            None,
        )
        .await
    }
}

/// RULE: every association mints its handle in the association-token family — 64 lowercase hex
/// digits, never the resource-UUID family — and that handle is what the association is addressed
/// by afterwards.
#[tokio::test]
async fn an_association_mints_its_handle_in_the_association_token_family() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("association-tokens"))
        .await;

    let mut minted: Vec<String> = Vec::new();
    for (resource_type, storage_type) in ROWS {
        let case = format!("{resource_type} in {storage_type}");
        let answer = connect
            .associate_storage_config(&instance_id, resource_type, storage_type)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status, answer.body
        );
        let association_id = answer.body["AssociationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected an AssociationId, got {}",
                    answer.body
                )
            })
            .to_string();

        assert_eq!(
            association_id.chars().count(),
            ASSOCIATION_ID_HEX_DIGITS,
            "case {case:?}: expected {ASSOCIATION_ID_HEX_DIGITS} characters, got \
             {association_id:?}"
        );
        assert!(
            association_id
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f')),
            "case {case:?}: expected lowercase hexadecimal only, got {association_id:?}"
        );
        assert!(
            looks_like_an_association_token(&association_id),
            "case {case:?}: expected the association-token family, got {association_id:?}"
        );
        assert!(
            !looks_like_a_uuid(&association_id),
            "case {case:?}: expected an id outside the resource-UUID family, got \
             {association_id:?}"
        );
        assert!(
            !minted.contains(&association_id),
            "case {case:?}: expected a freshly minted handle, got the already-minted \
             {association_id:?}"
        );
        // The handle the answer reported is the one the stored configuration carries, and the
        // one the association is addressed by afterwards.
        let read = connect
            .describe_storage_config(&instance_id, &association_id, resource_type)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the handle to address the association, got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["StorageConfig"]["AssociationId"],
            json!(association_id),
            "case {case:?}: expected the stored configuration to carry its handle, got {}",
            read.body["StorageConfig"]
        );
        minted.push(association_id);
    }

    // And the same handle is what removes the association again.
    for ((resource_type, _), association_id) in ROWS.iter().zip(&minted) {
        let case = format!("disassociating {resource_type}");
        let removed = connect
            .disassociate_storage_config(&instance_id, association_id, resource_type)
            .await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            removed.status, removed.body
        );
        let gone = connect
            .describe_storage_config(&instance_id, association_id, resource_type)
            .await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: expected the removed association to name nothing, got {} {}",
            gone.status, gone.body
        );
    }
}
