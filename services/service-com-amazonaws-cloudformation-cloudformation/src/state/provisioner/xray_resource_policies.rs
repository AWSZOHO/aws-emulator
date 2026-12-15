// SPDX-License-Identifier: CC0-1.0

//! The AWS X-Ray RESOURCE POLICY a stack declares: `AWS::XRay::ResourcePolicy`, stored in
//! X-Ray itself through that service's own `PutResourcePolicy`, read back through
//! `ListResourcePolicies` and removed by `DeleteResourcePolicy`. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! ## What the type is
//!
//! A resource policy "grants one or more Amazon Web Services services and accounts
//! permissions to access X-Ray"
//! (`smithy_query(operation="PutResourcePolicy,DeleteResourcePolicy,ListResourcePolicies",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/\
//! com-amazonaws-xray-awsxray.json")`), and it is addressed by its NAME alone: each of the
//! three calls takes the `PolicyName` and that service mints no identifier of its own for
//! one. So the name the declaration states is this resource's identity — what its `Ref`
//! returns and what the naming rules already computed as its physical id — and every call
//! here addresses the policy by it rather than by anything read off an answer.
//!
//! A declaration restating the DOCUMENT reaches the policy the stack already stored
//! ([`update_xray_resource_policy`]), because `PutResourcePolicy` is documented "the resource
//! policy is created if it does not exist, or updated with an incremented revision id"; a
//! declaration restating the NAME asks for a different policy and replaces the resource
//! ([`super::template::name_is_create_only`]).
//!
//! Nothing here judges a declared value: the document the template states is the caller's
//! grant language, and X-Ray's own validation is what accepts or refuses it — a document
//! that is no policy at all, one past that service's published size and a name already
//! holding a different revision are each that service's refusal, which fails the RESOURCE
//! and rolls the stack back rather than publishing a policy nothing holds.

use super::*;

/// The URI bindings of the three X-Ray calls a resource-policy deployment makes —
/// `POST /PutResourcePolicy`, `POST /DeleteResourcePolicy` and `POST /ListResourcePolicies`.
const XRAY_PUT_RESOURCE_POLICY_URI: &str = "/PutResourcePolicy";
const XRAY_DELETE_RESOURCE_POLICY_URI: &str = "/DeleteResourcePolicy";
const XRAY_LIST_RESOURCE_POLICIES_URI: &str = "/ListResourcePolicies";

/// The operations this module calls, as X-Ray's own model names them.
///
/// Named rather than only bound, because the diagnostic this provider's SDK appends to a
/// refused call is keyed by the operation that was called
/// ([`super::provisioning::sdk_diagnostics`]): this type's provider words a shape of its own,
/// where the group's provider of the same service words another.
const XRAY_PUT_RESOURCE_POLICY: &str = "PutResourcePolicy";
const XRAY_DELETE_RESOURCE_POLICY: &str = "DeleteResourcePolicy";
const XRAY_LIST_RESOURCE_POLICIES: &str = "ListResourcePolicies";

/// The member that NAMES a policy: "the name of the resource policy. Must be unique within a
/// specific Amazon Web Services account" (`PutResourcePolicyRequest$PolicyName`), which is
/// also the property the type declares it under.
const XRAY_POLICY_NAME: &str = "PolicyName";

/// The member carrying the document itself: "the resource policy document, which can be up to
/// 5kb in size" (`PutResourcePolicyRequest$PolicyDocument`) — a member modelled a STRING that
/// a template may spell as the document or as the text of one, so it is rendered with the one
/// JSON-to-text rule this catalogue has ([`document_text`]).
const XRAY_POLICY_DOCUMENT: &str = "PolicyDocument";

/// The member that waives the lockout safety check
/// (`PutResourcePolicyRequest$BypassPolicyLockoutCheck`), which the type publishes under the
/// same name and which is sent only where the declaration states it.
const XRAY_BYPASS_POLICY_LOCKOUT_CHECK: &str = "BypassPolicyLockoutCheck";

/// The member a `ListResourcePolicies` answer carries the account's policies in.
const XRAY_RESOURCE_POLICIES_MEMBER: &str = "ResourcePolicies";

/// Every property the type publishes, which is what a declaration may state: a property no
/// arm here maps onto `PutResourcePolicy`'s request is refused rather than dropped silently.
pub(in crate::state) const XRAY_RESOURCE_POLICY_PROPERTIES: &[&str] = &[
    XRAY_BYPASS_POLICY_LOCKOUT_CHECK,
    XRAY_POLICY_DOCUMENT,
    XRAY_POLICY_NAME,
];

/// Store the policy an `AWS::XRay::ResourcePolicy` declares, so a client that deployed the
/// stack and then calls `xray list-resource-policies` reads the grant back — and so the
/// account the document names can really send trace data in.
///
/// The policy is stored under the name CloudFormation decided for the resource (the declared
/// `PolicyName`, or the `<stack>-<logical id>-<unique id>` name it generated), which is this
/// resource's physical id, with the document exactly as the declaration resolved it. That
/// call answers the policy it stored — its revision and the instant it was written, neither of
/// which this type publishes — so the stack keeps the identity it already computed.
pub(super) async fn create_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, XRAY_RESOURCE_POLICY_PROPERTIES)?;
    put_xray_resource_policy(
        ctx,
        region,
        &resource.physical_resource_id,
        &resource.properties,
    )
    .await?;
    Ok(Created::default())
}

/// Apply a CHANGED declaration to the policy the stack already stored, through the same
/// `PutResourcePolicy` the create made: that call stores a new revision of the policy of that
/// name, so it is the call that changes the document and the lockout waiver a stored policy
/// can take anew.
///
/// The NAME is not among them — a declaration stating another name asks for a different
/// policy, which replaces the resource — so the put is addressed by the name the policy was
/// stored under, which is this resource's physical id.
pub(super) async fn update_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    put_xray_resource_policy(ctx, region, &resource.physical_resource_id, declared).await?;
    Ok(Created::default())
}

/// Delete the policy a stack stored, addressed by the name it was stored under.
///
/// A policy X-Ray no longer holds is already in the state the delete asks for. That service
/// answers every client rejection of this call under ONE class, so the code alone does not say
/// WHICH rejection it was: a refusal is confirmed by reading the policy back
/// ([`held_xray_resource_policy`]), exactly as [`super::xray_groups::delete_xray_group`]
/// confirms one, and only a policy that read no longer holds is treated as already deleted.
pub(super) async fn delete_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ XRAY_POLICY_NAME: physical_resource_id });
    let refusal = match call_xray_resource_policy(
        ctx,
        region,
        XRAY_DELETE_RESOURCE_POLICY,
        XRAY_DELETE_RESOURCE_POLICY_URI,
        &request,
    )
    .await
    {
        Ok(_) => return Ok(()),
        Err(refusal) => refusal,
    };
    if refusal.code != XRAY_INVALID_REQUEST {
        return Err(refusal);
    }
    match held_xray_resource_policy(ctx, region, physical_resource_id).await? {
        // The policy is still there, so the delete really was refused.
        Some(_) => Err(refusal),
        None => Ok(()),
    }
}

/// The policy's configuration as X-Ray reports it, for drift detection, under the property
/// names the type declares — so a declared member is compared against the member of the same
/// name that service answers.
///
/// A policy that read no longer holds was deleted, which for a READ is what
/// [`Provisioner::actual_configuration`] reports as `DELETED`.
///
/// `BypassPolicyLockoutCheck` is not reported: it is a flag about the WRITE rather than a
/// property of the stored policy, and that service carries none on a policy it reports — a
/// property the actual document does not carry is not evidence of anything ([`super::drift`]).
pub(super) async fn describe_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(policy) = held_xray_resource_policy(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        &policy,
        &[
            (XRAY_POLICY_NAME, XRAY_POLICY_NAME),
            (XRAY_POLICY_DOCUMENT, XRAY_POLICY_DOCUMENT),
        ],
    )))
}

/// The policy `policy_name` names, as X-Ray reports it, or `None` for a policy that service
/// does not hold.
///
/// That service publishes no read of ONE policy, so the policy is read out of the account's own
/// listing by the name it is stored under — the position an Amazon Inspector filter is in
/// ([`super::inspectorv2_resources`]).
pub(super) async fn held_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    policy_name: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = call_xray_resource_policy(
        ctx,
        region,
        XRAY_LIST_RESOURCE_POLICIES,
        XRAY_LIST_RESOURCE_POLICIES_URI,
        &serde_json::json!({}),
    )
    .await?;
    Ok(answered
        .get(XRAY_RESOURCE_POLICIES_MEMBER)
        .and_then(Value::as_array)
        .and_then(|policies| {
            policies
                .iter()
                .find(|held| reported_text(held, XRAY_POLICY_NAME).as_deref() == Some(policy_name))
        })
        .cloned())
}

/// The one call both the create and the update make: the declared document stored under
/// `policy_name`.
///
/// The document is sent only where the declaration states it, so a declaration that states
/// none reaches `PutResourcePolicy` without the member it requires and is refused by that
/// operation's own validation — never by a value invented here. The lockout waiver travels the
/// same way: a declaration that states none leaves that member to the default the model
/// declares for it, and one that states it is read in either spelling a template gives a
/// boolean ([`declared_flag`]).
async fn put_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    policy_name: &str,
    declared: &Value,
) -> Result<Value, Refusal> {
    let mut request = Map::new();
    request.insert(
        XRAY_POLICY_NAME.to_string(),
        Value::String(policy_name.to_string()),
    );
    if let Some(document) = declared.get(XRAY_POLICY_DOCUMENT).and_then(document_text) {
        request.insert(XRAY_POLICY_DOCUMENT.to_string(), Value::String(document));
    }
    if let Some(bypass) = declared
        .as_object()
        .and_then(|properties| declared_flag(properties, XRAY_BYPASS_POLICY_LOCKOUT_CHECK))
    {
        request.insert(
            XRAY_BYPASS_POLICY_LOCKOUT_CHECK.to_string(),
            Value::Bool(bypass),
        );
    }
    call_xray_resource_policy(
        ctx,
        region,
        XRAY_PUT_RESOURCE_POLICY,
        XRAY_PUT_RESOURCE_POLICY_URI,
        &Value::Object(request),
    )
    .await
}

/// Call one resource-policy operation of AWS X-Ray on the `restJson1` wire its model declares:
/// a POST to the operation's own URI, carrying the request document and NAMING the operation —
/// which is what says which provider of that service made the call, and so which diagnostic its
/// SDK appends to a refusal of it.
async fn call_xray_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        XRAY_SIGNING_NAME,
        region,
        operation,
        "POST",
        uri,
        Some(request),
    )
    .await
}
