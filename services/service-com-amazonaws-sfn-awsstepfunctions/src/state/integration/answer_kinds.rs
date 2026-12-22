// SPDX-License-Identifier: CC0-1.0

//! The members of each integration's ANSWER that are not the text their wire form carried,
//! each with the kind the invoked model gives them — one concern, read once where an
//! answer is turned into a `Task` state's result ([`member_kinds::in_kinds`]).

use super::*;

/// The members of one integration's ANSWER whose kind is not the text its wire form
/// carried, each with the kind the invoked model gives it ([`member_kinds::Kinds`]).
///
/// Keyed by the service's ARN namespace and the OPERATION the `Resource`'s action named,
/// because what a member of an answer holds is the invoked OPERATION's own fact however
/// the `Resource` spelled the action that named it. An integration with no entry carries
/// no such member: an AWS JSON answer gives every member its own type, and the REST
/// answers bound here that carry text alone are text throughout.
///
/// Amazon S3's are read from its own model
/// (`smithy_query(query="operation",operation="ListObjectsV2,HeadObject,GetObject,
/// DeleteObject,HeadBucket",model_path="services/service-com-amazonaws-s3-amazons3/
/// smithy-model/com-amazonaws-s3-amazons3.json")`): the listing's `Contents` and
/// `CommonPrefixes` are `xmlFlattened` lists and its `KeyCount` and `MaxKeys` are
/// integers beside the `IsTruncated` boolean, each entry of `Contents` carries the
/// object's `Size` (a long, `smithy_query(query="shape",shape="Object")`), `HeadObject`
/// and `GetObject` bind `ContentLength` (a long) and `LastModified` (an instant, in the
/// `http-date` form a header carries) with the `DeleteMarker` and `BucketKeyEnabled`
/// booleans and the `MissingMeta`, `PartsCount` and `TagCount` integers, `DeleteObject`
/// binds the same `DeleteMarker`, and `HeadBucket` binds the `AccessPointAlias` boolean.
///
/// The INSTANTS of those answers are read the same way
/// (`smithy_query(query="shape",shape="CopyObjectResult,Object,Bucket,HeadObjectOutput")`):
/// `CopyObjectResult$LastModified`, each `Contents` entry's `Object$LastModified` and each
/// `Buckets` entry's `Bucket$CreationDate` are timestamps this protocol carries as the
/// `date-time` text of an element, and `HeadObjectOutput$ObjectLockRetainUntilDate` is one
/// its own `timestampFormat` carries as `date-time` in a header.
pub(super) const ANSWER_KINDS: &[(&str, member_kinds::Kinds)] = &[
    (
        S3_LIST_OBJECTS_INTEGRATION,
        &[
            ("Contents", member_kinds::Kind::Flattened),
            ("CommonPrefixes", member_kinds::Kind::Flattened),
            ("KeyCount", member_kinds::Kind::Number),
            ("MaxKeys", member_kinds::Kind::Number),
            ("Size", member_kinds::Kind::Number),
            ("IsTruncated", member_kinds::Kind::Flag),
            ("LastModified", member_kinds::Kind::DateTime),
        ],
    ),
    (
        S3_COPY_OBJECT_INTEGRATION,
        &[("LastModified", member_kinds::Kind::DateTime)],
    ),
    (
        S3_LIST_BUCKETS_INTEGRATION,
        &[("CreationDate", member_kinds::Kind::DateTime)],
    ),
    (S3_HEAD_OBJECT_INTEGRATION, S3_OBJECT_METADATA_KINDS),
    (S3_GET_OBJECT_INTEGRATION, S3_OBJECT_METADATA_KINDS),
    (
        S3_DELETE_OBJECT_INTEGRATION,
        &[("DeleteMarker", member_kinds::Kind::Flag)],
    ),
    (
        S3_HEAD_BUCKET_INTEGRATION,
        &[("AccessPointAlias", member_kinds::Kind::Flag)],
    ),
];

/// The kinds the two reads of one object's metadata share: `HeadObject`'s output is
/// `GetObject`'s "except that there is no response body", so the members their answers
/// carry are the same members of the same kinds.
pub(super) const S3_OBJECT_METADATA_KINDS: member_kinds::Kinds = &[
    ("ContentLength", member_kinds::Kind::Number),
    ("MissingMeta", member_kinds::Kind::Number),
    ("PartsCount", member_kinds::Kind::Number),
    ("TagCount", member_kinds::Kind::Number),
    ("DeleteMarker", member_kinds::Kind::Flag),
    ("BucketKeyEnabled", member_kinds::Kind::Flag),
    ("LastModified", member_kinds::Kind::HttpDate),
    (
        "ObjectLockRetainUntilDate",
        member_kinds::Kind::DateTime,
    ),
];

/// The integrations [`ANSWER_KINDS`] states those kinds for, as that table is keyed:
/// S3's own namespace and the operation named.
pub(super) const S3_LIST_OBJECTS_INTEGRATION: &str = "s3:ListObjectsV2";
/// See [`S3_LIST_OBJECTS_INTEGRATION`].
pub(super) const S3_HEAD_OBJECT_INTEGRATION: &str = "s3:HeadObject";
/// See [`S3_LIST_OBJECTS_INTEGRATION`].
pub(super) const S3_GET_OBJECT_INTEGRATION: &str = "s3:GetObject";
/// See [`S3_LIST_OBJECTS_INTEGRATION`].
pub(super) const S3_DELETE_OBJECT_INTEGRATION: &str = "s3:DeleteObject";
/// See [`S3_LIST_OBJECTS_INTEGRATION`].
pub(super) const S3_HEAD_BUCKET_INTEGRATION: &str = "s3:HeadBucket";
/// See [`S3_LIST_OBJECTS_INTEGRATION`].
pub(super) const S3_COPY_OBJECT_INTEGRATION: &str = "s3:CopyObject";
/// See [`S3_LIST_OBJECTS_INTEGRATION`].
pub(super) const S3_LIST_BUCKETS_INTEGRATION: &str = "s3:ListBuckets";
