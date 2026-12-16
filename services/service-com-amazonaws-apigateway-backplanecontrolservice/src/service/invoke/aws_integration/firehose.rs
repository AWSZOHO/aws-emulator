// SPDX-License-Identifier: CC0-1.0

//! The `AWS` integration whose `uri` names AMAZON DATA FIREHOSE: the wire facts of that api,
//! which are the only thing placing a call against it needs.
//!
//! The stream-delivery api is a JSON-RPC one (`awsJson1_1`,
//! `smithy_query(query="service_info")`), so HOW a method request becomes one of its calls is
//! the rule [`super::json_rpc`] states for every such api — the `action` form of the `uri`
//! names the operation (`action/PutRecord`, `action/PutRecordBatch`), the rendered request
//! template IS that operation's input document, and the resource the call is authorized on is
//! the one that document names. This module states what this api publishes for that rule to
//! read, and nothing else: the two things those facts decide — the action a call of it is
//! authorized by and the resource it addresses — are asserted beside the rule itself, as rows
//! of [`super::json_rpc`]'s own tables, so this api's reading and every other api's are checked
//! against one statement of it.
//!
//! What the stream then does with an ingested record — buffering it and delivering the buffer
//! to the destination its configuration names — is that service's own business, exactly as it
//! is for a record put by any other producer: this plane makes the call and carries back the
//! answer that service gave.

use super::json_rpc::JsonRpcApi;

/// The subdomain field that names Amazon Data Firehose, from the form `Integration$uri`
/// documents, and the namespace its IAM actions are published under (`arnNamespace: firehose`,
/// `smithy_query(query="service_info")`, which is also this model's `sigv4Name` and its
/// `endpointPrefix`).
const FIREHOSE_SUBDOMAIN: &str = "firehose";

/// Amazon Data Firehose as an `AWS` integration addresses it.
///
/// * `target_prefix` is that model's service shape, which an `awsJson1_1` `X-Amz-Target` names
///   an operation under (`Firehose_20150804`, `smithy_query(query="service_info")`);
/// * `media_type` is the media type `awsJson1_1` carries;
/// * `resource_type` is the resource field of a STREAM ARN, whose published form this model
///   states as the `@pattern` of `DeliveryStreamARN`
///   (`^arn:.*:firehose:[a-zA-Z0-9\-]+:\d{12}:deliverystream/[a-zA-Z0-9._-]+$`,
///   `smithy_query(query="shape", shape="DeliveryStreamARN")`), and `resource_delimiter` the
///   `/` that same pattern separates the type from the name with;
/// * `arn_members` is EMPTY: no input of this api names the resource it addresses by ARN —
///   every operation it declares identifies its stream by name
///   (`smithy_query(query="digest")`), and the ARN-valued members its inputs do carry name a
///   resource the stream READS or WRITES (a source stream, a destination bucket, a role)
///   rather than the one the call addresses;
/// * `name_members` is the one member every operation of this api names its stream in:
///   `DeliveryStreamName`, "the name of the Firehose stream"
///   (`smithy_query(query="operation", operation="PutRecord")`), which becomes the
///   `deliverystream/{name}` resource field of an ARN in the call's own partition, Region and
///   account;
/// * `access_denied_type` is `None`: this api's frontend names an authorization refusal by the
///   bare error code, which is how the AWS-common `AccessDeniedException` it answers a refused
///   caller with is named on its wire.
pub(super) const API: JsonRpcApi = JsonRpcApi {
    subdomain: FIREHOSE_SUBDOMAIN,
    service_name: "Amazon Data Firehose",
    target_prefix: "Firehose_20150804",
    media_type: "application/x-amz-json-1.1",
    resource_type: "deliverystream",
    resource_delimiter: '/',
    arn_members: &[],
    name_members: &[("DeliveryStreamName", "deliverystream")],
    access_denied_type: None,
};
