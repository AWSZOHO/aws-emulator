// SPDX-License-Identifier: CC0-1.0

//! The `AWS` integration whose `uri` names AWS KEY MANAGEMENT SERVICE: the wire facts of that
//! api, which are the only thing placing a call against it needs.
//!
//! The key api is a JSON-RPC one (`awsJson1_1`, `smithy_query(query="service_info")`), so HOW a
//! method request becomes one of its calls is the rule [`super::json_rpc`] states for every such
//! api — the `action` form of the `uri` names the operation (`action/Decrypt`,
//! `action/Encrypt`), the rendered request template IS that operation's input document, and the
//! resource the call is authorized on is the one that document names. This module states what
//! this api publishes for that rule to read.

use super::json_rpc::JsonRpcApi;

/// The subdomain field that names AWS Key Management Service, from the form `Integration$uri`
/// documents, and the namespace its IAM actions are published under (`arnNamespace: kms`,
/// `smithy_query(query="service_info")`).
const KMS_SUBDOMAIN: &str = "kms";

/// AWS Key Management Service as an `AWS` integration addresses it.
///
/// * `target_prefix` is that model's service shape, which an `awsJson1_1` `X-Amz-Target` names
///   an operation under (`TrentService`, `smithy_query(query="service_info")`);
/// * `media_type` is the media type `awsJson1_1` carries;
/// * `resource_type` is the resource field of a KMS key ARN, whose published form this model
///   writes out as `arn:aws:kms:us-east-2:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab`
///   (`smithy_query(query="doc",shape="DecryptRequest",member="KeyId")`), and
///   `resource_delimiter` the `/` that same form separates the type from the name with;
/// * `arn_members` is EMPTY: no input member of this api carries an ARN and nothing else. The
///   member that names a key takes every spelling of a key's identifier — "to specify a KMS
///   key, use its key ID, key ARN, alias name, or alias ARN" (the same documentation) — so it
///   is a NAME member, and its other spellings are read by the rule [`super::json_rpc`] states
///   for a name that is already an ARN, or that names another resource type of the api;
/// * `name_members` is the member an input names its key in: `KeyId`. `AliasName` is not among
///   them: its value is always an alias — "when using an alias name, prefix it with `alias/`"
///   (the same documentation) — and WHICH key an alias stands for is this service's own record
///   rather than a fact this plane holds, so a call naming one addresses a resource this plane
///   does not state;
/// * `access_denied_type` is `None`: this api's frontend names an authorization refusal by the
///   bare error code, which is how the AWS-common `AccessDeniedException` this service refuses a
///   caller with is named on its wire — its own model publishes no shape for one
///   (`smithy_query(query="service_info")` gives `KMSInternalException` as the only error
///   common to every operation).
pub(super) const API: JsonRpcApi = JsonRpcApi {
    subdomain: KMS_SUBDOMAIN,
    service_name: "AWS KMS",
    target_prefix: "TrentService",
    media_type: "application/x-amz-json-1.1",
    resource_type: "key",
    resource_delimiter: '/',
    arn_members: &[],
    name_members: &[("KeyId", "key")],
    access_denied_type: None,
};
