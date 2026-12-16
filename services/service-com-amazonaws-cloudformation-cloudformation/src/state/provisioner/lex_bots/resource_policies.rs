// SPDX-License-Identifier: CC0-1.0

//! The resource-based POLICY an `AWS::Lex::ResourcePolicy` attaches to a bot or to an alias of
//! one, as the Amazon Lex V2 model-building plane's own policy calls. One concern of
//! [`super`]'s arms, reached through its `Kind::Policy`.
//!
//! A policy is no resource of that service's own: `CreateResourcePolicy` attaches one to the
//! `resourceArn` the declaration names, `DescribeResourcePolicy` reads it back,
//! `UpdateResourcePolicy` "replaces the existing resource policy … with a new one" and
//! `DeleteResourcePolicy` takes it away — each addressed by that ARN and nothing else. So the
//! identity the type publishes is built around the resource the document is ON rather than
//! minted: the type's primary identifier is its `Id`, which is the ARN of that resource
//! followed by [`RESOURCE_POLICY_IDENTITY_SUFFIX`], and that is what `Ref` returns.
//!
//! What that service DOES assign is the REVISION: every call on a policy answers a
//! `revisionId` (`^[0-9]+$`, at most five digits), which is the other value the type publishes
//! and the one a client holds to edit the document it just deployed. A created policy opens at
//! [`LEX_FIRST_POLICY_REVISION`] and each replacement of the document mints the next, so the
//! number this resource publishes is read off the call's own answer rather than counted here.
//!
//! The declaration states the document as the JSON object `Policy`, which the API takes as the
//! TEXT of one ([`document_text`]), and the resource it is on as `ResourceArn` — normally an
//! `Fn::GetAtt` of the bot the same template declares, so the ARN that reaches the call is the
//! one built around the `botId` Amazon Lex minted.

use super::*;

/// The resource type these arms serve, which the registry of recognised types, the
/// return-value catalogue and the primary-identifier table each key an entry by.
pub(in crate::state) const LEX_RESOURCE_POLICY: &str = "AWS::Lex::ResourcePolicy";

/// The values the type publishes, in the sorted order a resource's attribute map holds them
/// in: the policy's own identity and the revision that service holds the document at.
pub(in crate::state) const LEX_RESOURCE_POLICY_ATTRIBUTES: &[&str] =
    &[POLICY_ID_ATTRIBUTE, POLICY_REVISION_ID_ATTRIBUTE];

/// See [`LEX_RESOURCE_POLICY_ATTRIBUTES`]. `Id` is the type's primary identifier, so it is also
/// what `Ref` returns.
pub(in crate::state) const POLICY_ID_ATTRIBUTE: &str = "Id";
/// See [`LEX_RESOURCE_POLICY_ATTRIBUTES`].
pub(in crate::state) const POLICY_REVISION_ID_ATTRIBUTE: &str = "RevisionId";

/// The revision a created policy opens at, which that service's own store counts from. The
/// stand-in the naming rules publish for the type's revision attribute, re-pointed at the
/// number the call really answered.
pub(in crate::state) const LEX_FIRST_POLICY_REVISION: &str = "1";

/// What a policy's identity carries after the ARN of the resource the document is attached to.
pub(in crate::state) const RESOURCE_POLICY_IDENTITY_SUFFIX: &str = "/ResourcePolicy";

/// The property naming the resource the document is attached to, which is also the member
/// every call on the policy is addressed by.
pub(in crate::state) const RESOURCE_ARN_PROPERTY: &str = "ResourceArn";
/// The property carrying the document itself, and the member the calls take it as.
const POLICY_PROPERTY: &str = "Policy";
const POLICY_MEMBER: &str = "policy";

/// The member every one of these calls answers the revision in force in.
const REVISION_ID_MEMBER: &str = "revisionId";

/// The operations these arms call, as that service's own model names them.
const CREATE_RESOURCE_POLICY: &str = "CreateResourcePolicy";
const UPDATE_RESOURCE_POLICY: &str = "UpdateResourcePolicy";
const DELETE_RESOURCE_POLICY: &str = "DeleteResourcePolicy";
const DESCRIBE_RESOURCE_POLICY: &str = "DescribeResourcePolicy";

/// The member `DescribeResourcePolicy` reports the resource the document is on under, read
/// back as the property the type spells it with. The DOCUMENT itself takes no part in the
/// comparison: that service stores it canonicalised, so a declaration's own text would be
/// reported as a difference the deployment never made ([`super::super::drift`]).
const POLICY_REPORTED_MEMBERS: &[(&str, &str)] = &[(RESOURCE_ARN_PROPERTY, "resourceArn")];

/// The identity a policy on `resource_arn` is published under: the type's `Id`, which is what
/// `Ref` returns and what this resource's physical id is.
pub(in crate::state) fn resource_policy_identity(resource_arn: &str) -> String {
    format!("{resource_arn}{RESOURCE_POLICY_IDENTITY_SUFFIX}")
}

/// The ARN of the resource one published identity names a policy on, or `None` for a value
/// that is not such an identity — a record nothing was attached under.
fn policy_resource_arn(identity: &str) -> Option<&str> {
    let resource_arn = identity.strip_suffix(RESOURCE_POLICY_IDENTITY_SUFFIX)?;
    (!resource_arn.is_empty()).then_some(resource_arn)
}

/// The URI one call on the policy of `resource_arn` is addressed on: that ARN as the one
/// `@httpLabel` each of these operations binds (`/policy/{resourceArn}`).
fn policy_uri(resource_arn: &str) -> String {
    format!("/policy/{}", percent_encoded(resource_arn))
}

/// Attach the document an `AWS::Lex::ResourcePolicy` declares to the resource its `ResourceArn`
/// names, through that service's own `CreateResourcePolicy` — so a principal the policy allows
/// really reaches the bot or the alias, and `DescribeResourcePolicy` answers the document the
/// template declared.
pub(super) async fn create_lex_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let properties = object_properties(resource);
    let resource_arn = required_text(&properties, RESOURCE_ARN_PROPERTY)?;
    let answered = call_rest_json_named(
        ctx,
        LEX_SIGNING_NAME,
        region,
        CREATE_RESOURCE_POLICY,
        "POST",
        &policy_uri(&resource_arn),
        Some(&Value::Object(policy_request(&properties))),
    )
    .await?;
    attached_policy(&resource_arn, &answered)
}

/// Apply a CHANGED document to the policy the stack attached, through that service's own
/// `UpdateResourcePolicy` — the call documented to replace "the existing resource policy for a
/// bot or bot alias … with a new one", which is what a changed `Policy` asks for. The resource
/// the policy is ON is create-only ([`crate::state::template::replacement_properties`]), so the
/// ARN addressed here is the one the policy was attached under.
pub(super) async fn update_lex_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let Some(resource_arn) = policy_resource_arn(&resource.physical_resource_id) else {
        // No ARN to address a policy by: nothing was attached under this record, so there is
        // nothing a changed declaration could be applied to.
        return Ok(None);
    };
    let properties = declared
        .as_object()
        .cloned()
        .unwrap_or_else(serde_json::Map::new);
    let answered = call_rest_json_named(
        ctx,
        LEX_SIGNING_NAME,
        region,
        UPDATE_RESOURCE_POLICY,
        "PUT",
        &policy_uri(resource_arn),
        Some(&Value::Object(policy_request(&properties))),
    )
    .await?;
    attached_policy(resource_arn, &answered).map(Some)
}

/// Take the policy a stack attached away again, through that service's own
/// `DeleteResourcePolicy`, by the ARN it was attached under.
///
/// A policy that service no longer holds is already in the state the delete asks for, which is
/// judged on the answer's own CODE and never on a message that carries the request's own
/// values: the resource it was on may have been deleted with the rest of the stack's estate,
/// which takes the document with it.
pub(super) async fn delete_lex_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Some(resource_arn) = policy_resource_arn(&resource.physical_resource_id) else {
        return Ok(());
    };
    match call_rest_json_named(
        ctx,
        LEX_SIGNING_NAME,
        region,
        DELETE_RESOURCE_POLICY,
        "DELETE",
        &policy_uri(resource_arn),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal)
            if refusal.code == LEX_NOT_FOUND || refusal.code == LEX_PRECONDITION_FAILED =>
        {
            Ok(())
        }
        Err(refusal) => Err(refusal),
    }
}

/// What that service reports the attached policy to be now, for drift detection: its own
/// `DescribeResourcePolicy`, by the ARN the policy was attached under. One it no longer holds
/// was deleted, which is what `None` reports.
pub(super) async fn describe_lex_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some(resource_arn) = policy_resource_arn(&resource.physical_resource_id) else {
        return Ok(None);
    };
    match call_rest_json_named(
        ctx,
        LEX_SIGNING_NAME,
        region,
        DESCRIBE_RESOURCE_POLICY,
        "GET",
        &policy_uri(resource_arn),
        None,
    )
    .await
    {
        Ok(answer) => Ok(Some(reported_as_properties(&answer, POLICY_REPORTED_MEMBERS))),
        Err(refusal) if refusal.code == LEX_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The body a create or an update of the policy carries: the declared document as the TEXT its
/// `policy` member takes. A declaration stating none carries none, which that operation's own
/// validation is what judges.
fn policy_request(properties: &Map<String, Value>) -> Map<String, Value> {
    let mut request = Map::new();
    if let Some(document) = properties.get(POLICY_PROPERTY).and_then(document_text) {
        request.insert(POLICY_MEMBER.to_string(), Value::String(document));
    }
    request
}

/// The resource one answered policy call leaves: the identity built around the resource the
/// document is on, and the revision that service answered for it.
///
/// A call that answered NO revision leaves nothing the type could publish for its
/// `RevisionId` — the value a client edits the document with — so that is a failed resource
/// rather than a created one.
fn attached_policy(resource_arn: &str, answered: &Value) -> Result<Created, Refusal> {
    let Some(revision_id) = reported_text(answered, REVISION_ID_MEMBER) else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the Amazon Lex V2 model-building plane answered an attached resource \
                      policy without a revision"
                .to_string(),
        });
    };
    let identity = resource_policy_identity(resource_arn);
    let mut attributes = BTreeMap::new();
    attributes.insert(POLICY_ID_ATTRIBUTE.to_string(), identity.clone());
    attributes.insert(POLICY_REVISION_ID_ATTRIBUTE.to_string(), revision_id);
    Ok(Created {
        physical_resource_id: Some(identity),
        attributes,
    })
}
