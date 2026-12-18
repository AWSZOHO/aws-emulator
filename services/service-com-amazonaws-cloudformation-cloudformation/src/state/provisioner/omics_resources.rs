// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS HealthOmics' STORAGE and WORKFLOW control planes: the
//! reference store, the sequence store, the run cache, the workflow and the workflow VERSION a
//! template declares. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`
//! through the [`Resource`] each value carries.
//!
//! Each of these resources is created by that service's own `Create…`, which takes NO identifier
//! for it at all and answers the one it minted: a store's `id` (`^[0-9]+$`), a run cache's and a
//! workflow's `id` beside the ARN built around it, and a version's ARN naming its workflow and
//! its own name. That answered identity is the type's primary identifier — what its `Ref`
//! returns — so it becomes the resource's physical id, and it is the label every later call of
//! that service on the resource takes.
//!
//! A type's properties ARE its create's own members once their initials are lower-cased:
//! `restJson1` carries a member under its own name unless the model renames it, and none of
//! these operations renames one. Two property shapes are not plain scalars — a store's
//! encryption settings and its S3 access configuration are STRUCTURES, whose members are
//! re-cased the same way ([`camel_cased`]), and a workflow's parameter template is a map keyed
//! by the PARAMETER names the author chose, so only each descriptor inside it is re-cased
//! ([`parameter_template`]).
//!
//! What each resource REPORTS is that service's — the id it minted, the ARN it built around it,
//! the instant it recorded the resource at, the status it brought it up in and, for a sequence
//! store, the S3 access point its objects are reached through — so every published value is read
//! off that service's own report of the resource rather than computed here.

use super::*;

/// The `AWS::<cloudFormationName>::<Resource>` type names of this family. The middle segment is
/// that model's own `awsService.sdkId` (`Omics`), as the resource-type namespace publishes it.
pub(in crate::state) const OMICS_REFERENCE_STORE: &str = "AWS::Omics::ReferenceStore";
pub(in crate::state) const OMICS_SEQUENCE_STORE: &str = "AWS::Omics::SequenceStore";
pub(in crate::state) const OMICS_RUN_CACHE: &str = "AWS::Omics::RunCache";
pub(in crate::state) const OMICS_WORKFLOW: &str = "AWS::Omics::Workflow";
pub(in crate::state) const OMICS_WORKFLOW_VERSION: &str = "AWS::Omics::WorkflowVersion";

/// Which resource of this family a declaration is.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue, the primary-identifier table and the provisioning arms cannot disagree about which
/// type is which resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Resource {
    /// `AWS::Omics::ReferenceStore`: `CreateReferenceStore` POST `/referencestore`.
    ReferenceStore,
    /// `AWS::Omics::SequenceStore`: `CreateSequenceStore` POST `/sequencestore`.
    SequenceStore,
    /// `AWS::Omics::RunCache`: `CreateRunCache` POST `/runCache`.
    RunCache,
    /// `AWS::Omics::Workflow`: `CreateWorkflow` POST `/workflow`.
    Workflow,
    /// `AWS::Omics::WorkflowVersion`: `CreateWorkflowVersion` POST
    /// `/workflow/{workflowId}/version`.
    WorkflowVersion,
}

/// Which resource of this family `resource_type` is, or `None` for a type that is not one of
/// them — which is what leaves every other type to the answer [`super::provisioner_for`] already
/// gave it. (`AWS::Omics::RunGroup` is not here: its arms are [`super::omics_run_groups`]'.)
pub(in crate::state) fn omics_resource_of(resource_type: &str) -> Option<Resource> {
    let resource = match resource_type {
        OMICS_REFERENCE_STORE => Resource::ReferenceStore,
        OMICS_SEQUENCE_STORE => Resource::SequenceStore,
        OMICS_RUN_CACHE => Resource::RunCache,
        OMICS_WORKFLOW => Resource::Workflow,
        OMICS_WORKFLOW_VERSION => Resource::WorkflowVersion,
        _ => return None,
    };
    Some(resource)
}

/// Every `Fn::GetAtt` attribute each type publishes, in the sorted order a resource's own
/// attribute map holds them in.
///
/// Source: each type's own "Return values" section, which publishes exactly the read-only
/// properties of its schema — the ARN and the instant that service recorded the resource at for
/// every one of them, the identifier it minted for the three whose `Ref` is not that identifier,
/// the status it brought the resource up in where the type reports one, the kind of workflow it
/// made, the uuid it stamped a version with, and the S3 access point a sequence store's objects
/// are reached through.
pub(in crate::state) const OMICS_REFERENCE_STORE_ATTRIBUTES: &[&str] =
    &["Arn", "CreationTime", "ReferenceStoreId"];
pub(in crate::state) const OMICS_SEQUENCE_STORE_ATTRIBUTES: &[&str] = &[
    "Arn",
    "CreationTime",
    "S3AccessPointArn",
    "S3Uri",
    "SequenceStoreId",
];
pub(in crate::state) const OMICS_RUN_CACHE_ATTRIBUTES: &[&str] =
    &["Arn", "CreationTime", "Id", "Status"];
pub(in crate::state) const OMICS_WORKFLOW_ATTRIBUTES: &[&str] =
    &["Arn", "CreationTime", "Id", "Status", "Type"];
pub(in crate::state) const OMICS_WORKFLOW_VERSION_ATTRIBUTES: &[&str] =
    &["Arn", "CreationTime", "Status", "Type", "Uuid"];

/// The attributes the type `resource_type` publishes, or the empty list for a type outside this
/// family.
pub(in crate::state) fn omics_attribute_names(resource_type: &str) -> &'static [&'static str] {
    match omics_resource_of(resource_type) {
        Some(Resource::ReferenceStore) => OMICS_REFERENCE_STORE_ATTRIBUTES,
        Some(Resource::SequenceStore) => OMICS_SEQUENCE_STORE_ATTRIBUTES,
        Some(Resource::RunCache) => OMICS_RUN_CACHE_ATTRIBUTES,
        Some(Resource::Workflow) => OMICS_WORKFLOW_ATTRIBUTES,
        Some(Resource::WorkflowVersion) => OMICS_WORKFLOW_VERSION_ATTRIBUTES,
        None => &[],
    }
}

/// The published return value a resource of each type is identified BY — the member a `Ref`
/// resolves to and the handle every later call of that service on the resource takes: the store
/// id for the two stores, the `Id` for a workflow and the ARN that service built for a run cache
/// and for a workflow version.
pub(in crate::state) fn omics_identifying_attribute(resource: Resource) -> &'static str {
    match resource {
        Resource::ReferenceStore => "ReferenceStoreId",
        Resource::SequenceStore => "SequenceStoreId",
        Resource::RunCache | Resource::WorkflowVersion => ARN_ATTRIBUTE,
        Resource::Workflow => ID_ATTRIBUTE,
    }
}

/// The two attributes several of these types publish under one name, spelled once.
const ARN_ATTRIBUTE: &str = "Arn";
const ID_ATTRIBUTE: &str = "Id";

/// The collections each resource is addressed under, as that service's own `@http` bindings
/// bind them.
const REFERENCE_STORE_URI: &str = "/referencestore";
const SEQUENCE_STORE_URI: &str = "/sequencestore";
const RUN_CACHE_URI: &str = "/runCache";
const WORKFLOW_URI: &str = "/workflow";

/// The segment a workflow VERSION is addressed under inside its workflow
/// (`/workflow/{workflowId}/version/{versionName}`), and the resource paths an ARN of this family
/// carries before the identifier that service minted.
const VERSION_SEGMENT: &str = "/version/";
const WORKFLOW_ARN_PATH: &str = "workflow/";
const RUN_CACHE_ARN_PATH: &str = "runCache/";

/// The collection a resource's TAGS are addressed under, by the resource's own ARN
/// (`/tags/{resourceArn}`).
const TAGS_URI: &str = "/tags";

/// The operations this module calls, as AWS HealthOmics' own model names them.
const CREATE_REFERENCE_STORE: &str = "CreateReferenceStore";
const GET_REFERENCE_STORE: &str = "GetReferenceStore";
const DELETE_REFERENCE_STORE: &str = "DeleteReferenceStore";
const CREATE_SEQUENCE_STORE: &str = "CreateSequenceStore";
const GET_SEQUENCE_STORE: &str = "GetSequenceStore";
const UPDATE_SEQUENCE_STORE: &str = "UpdateSequenceStore";
const DELETE_SEQUENCE_STORE: &str = "DeleteSequenceStore";
const CREATE_RUN_CACHE: &str = "CreateRunCache";
const GET_RUN_CACHE: &str = "GetRunCache";
const UPDATE_RUN_CACHE: &str = "UpdateRunCache";
const DELETE_RUN_CACHE: &str = "DeleteRunCache";
const CREATE_WORKFLOW: &str = "CreateWorkflow";
const GET_WORKFLOW: &str = "GetWorkflow";
const UPDATE_WORKFLOW: &str = "UpdateWorkflow";
const DELETE_WORKFLOW: &str = "DeleteWorkflow";
const CREATE_WORKFLOW_VERSION: &str = "CreateWorkflowVersion";
const GET_WORKFLOW_VERSION: &str = "GetWorkflowVersion";
const UPDATE_WORKFLOW_VERSION: &str = "UpdateWorkflowVersion";
const DELETE_WORKFLOW_VERSION: &str = "DeleteWorkflowVersion";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read and delete here).
const OMICS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code that service refuses a create it will not make with (`ValidationException`,
/// the modelled 400 of every create here) — read by
/// [`super::Provisioner::handler_error_class`] for the one type whose provider maps it onto
/// another `HandlerErrorCode` class.
pub(in crate::state) const OMICS_VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member the tag set travels as on every create here and on `TagResource` alike: the
/// `TagMap` of tag key to value, which is also the member a tag read answers it under.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` each create takes, under the name its own model gives it, and how
/// many characters the token this provisioner sends carries.
///
/// It is derived from the resource's own computed physical id, so a create retried for the same
/// declaration of the same stack asks for the same resource rather than a second one. DERIVED
/// rather than sent as that id: each member's own `@pattern` admits these characters and its
/// `@length` is at least 1..127, which the derivation is inside.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const REQUEST_ID_MEMBER: &str = "requestId";
const IDEMPOTENCY_TOKEN_CHARS: usize = 32;

/// The members AWS HealthOmics reports a resource's identity, its clock and its progress in.
const ID_MEMBER: &str = "id";
const ARN_MEMBER: &str = "arn";
const STATUS_MEMBER: &str = "status";
const CREATION_TIME_MEMBER: &str = "creationTime";
const TYPE_MEMBER: &str = "type";
const UUID_MEMBER: &str = "uuid";
const WORKFLOW_ID_MEMBER: &str = "workflowId";
const VERSION_NAME_MEMBER: &str = "versionName";
const S3_ACCESS_MEMBER: &str = "s3Access";
const S3_URI_MEMBER: &str = "s3Uri";
const S3_ACCESS_POINT_ARN_MEMBER: &str = "s3AccessPointArn";

/// The statuses a workflow and a workflow version pass through: `ACTIVE` is the one either
/// serves a run in, `CREATING` and `UPDATING` are the ones that service is still working in, and
/// every other value it reports is one the resource cannot be run from.
const WORKFLOW_STATUS_ACTIVE: &str = "ACTIVE";
const WORKFLOW_STATUS_CREATING: &str = "CREATING";
const WORKFLOW_STATUS_UPDATING: &str = "UPDATING";

/// The properties of each type that are members of its create's request body, each under the
/// member of the same name with its initial lower-cased.
///
/// The tag set is not among them: it is merged with the tags CloudFormation propagates and
/// carried as the `TagMap` each create takes ([`tags_of`]). Neither are the two STRUCTURES and
/// the parameter MAP, whose own members are re-cased rather than copied
/// ([`carried_structures`]).
const REFERENCE_STORE_MEMBERS: &[(&str, &str)] = &[("Description", "description"), ("Name", "name")];
const SEQUENCE_STORE_MEMBERS: &[(&str, &str)] = &[
    ("Description", "description"),
    ("ETagAlgorithmFamily", "eTagAlgorithmFamily"),
    ("FallbackLocation", "fallbackLocation"),
    ("Name", "name"),
    ("PropagatedSetLevelTags", "propagatedSetLevelTags"),
];
const RUN_CACHE_MEMBERS: &[(&str, &str)] = &[
    ("CacheBehavior", "cacheBehavior"),
    ("CacheBucketOwnerId", "cacheBucketOwnerId"),
    ("CacheS3Location", "cacheS3Location"),
    ("Description", "description"),
    ("Name", "name"),
];
const WORKFLOW_MEMBERS: &[(&str, &str)] = &[
    ("Accelerators", "accelerators"),
    ("DefinitionUri", "definitionUri"),
    ("Description", "description"),
    ("Engine", "engine"),
    ("Main", "main"),
    ("Name", "name"),
    ("StorageCapacity", "storageCapacity"),
    ("StorageType", "storageType"),
];
const WORKFLOW_VERSION_MEMBERS: &[(&str, &str)] = &[
    ("Accelerators", "accelerators"),
    ("DefinitionUri", "definitionUri"),
    ("Description", "description"),
    ("Engine", "engine"),
    ("Main", "main"),
    ("StorageCapacity", "storageCapacity"),
    ("StorageType", "storageType"),
    ("VersionName", "versionName"),
];

/// Every property of each type an arm here carries onto the owning API, so a declaration stating
/// one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]): each create's own members above, the structures beside
/// them, the tag set, and — for a workflow VERSION — the workflow the version belongs to, which
/// its create binds as a URI label rather than as a body member.
const REFERENCE_STORE_MAPPED: &[&str] = &["Description", "Name", "SseConfig", "Tags"];
const SEQUENCE_STORE_MAPPED: &[&str] = &[
    "Description",
    "ETagAlgorithmFamily",
    "FallbackLocation",
    "Name",
    "PropagatedSetLevelTags",
    "S3AccessConfig",
    "SseConfig",
    "Tags",
];
const RUN_CACHE_MAPPED: &[&str] = &[
    "CacheBehavior",
    "CacheBucketOwnerId",
    "CacheS3Location",
    "Description",
    "Name",
    "Tags",
];
const WORKFLOW_MAPPED: &[&str] = &[
    "Accelerators",
    "DefinitionUri",
    "Description",
    "Engine",
    "Main",
    "Name",
    "ParameterTemplate",
    "StorageCapacity",
    "StorageType",
    "Tags",
];
const WORKFLOW_VERSION_MAPPED: &[&str] = &[
    "Accelerators",
    "DefinitionUri",
    "Description",
    "Engine",
    "Main",
    "ParameterTemplate",
    "StorageCapacity",
    "StorageType",
    "Tags",
    "VersionName",
    "WorkflowId",
];

/// The members of a request that are NUMBERS on the wire: a workflow's and a version's
/// `storageCapacity`, an `Integer` with `@range(min: 0, max: 100000)` in that service's own
/// model.
///
/// A template states a value either in JSON's own spelling or as the TEXT a parameter reference
/// resolves to — `Ref` on a parameter answers that parameter's value, which a stack operation
/// carries as a string whatever the parameter's declared type — so it is read in the one
/// spelling the member takes ([`declared_number`]) before the request is sent. A value already
/// in that spelling is left exactly as it came, and so is one that is neither spelling of a
/// number: the owning operation's own validation is what refuses a value that is no number at
/// all, rather than this dropping it.
const STORAGE_CAPACITY_MEMBER: &str = "storageCapacity";

/// The property a workflow version names its workflow by, which that create binds as the
/// `workflowId` `@httpLabel` rather than as a body member. A declaration states it as a `Ref` to
/// the workflow, so what reaches that service is the id it minted for the workflow.
const WORKFLOW_ID_PROPERTY: &str = "WorkflowId";

/// The two STRUCTURE properties a store declares, and the parameter MAP a workflow and a version
/// declare, under the members those creates take them as.
const SSE_CONFIG_PROPERTY: &str = "SseConfig";
const SSE_CONFIG_MEMBER: &str = "sseConfig";
const S3_ACCESS_CONFIG_PROPERTY: &str = "S3AccessConfig";
const S3_ACCESS_CONFIG_MEMBER: &str = "s3AccessConfig";
const PARAMETER_TEMPLATE_PROPERTY: &str = "ParameterTemplate";
const PARAMETER_TEMPLATE_MEMBER: &str = "parameterTemplate";

/// Create the resource a declaration of this family asks for, in AWS HealthOmics — so a client
/// that deployed the stack reads it back through that service's own `Get…` and `List…` for the
/// identity the stack published.
///
/// The declaration IS the request (the per-type member tables above), with the declared tags
/// beside the ones CloudFormation gives the resource ([`tags_of`]) as the `TagMap` each create
/// takes, and the idempotency token each one requires derived from the resource's own computed
/// physical id.
///
/// The identity is that service's: the identifier it answered becomes this resource's physical
/// id — the type's primary identifier, which its `Ref` returns — and every attribute the type
/// publishes is read off that service's own report of the created resource rather than computed
/// here.
pub(in crate::state) async fn create_omics_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, mapped_properties(resource_kind))?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, create_members(resource_kind), &mut request);
    carried_structures(&properties, resource_kind, &mut request)?;
    carried_as_numbers(&mut request);
    request.insert(
        idempotency_member(resource_kind).to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &resource.physical_resource_id,
            IDEMPOTENCY_TOKEN_CHARS,
        )),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
    }
    let (operation, uri) = match resource_kind {
        Resource::ReferenceStore => (CREATE_REFERENCE_STORE, REFERENCE_STORE_URI.to_string()),
        Resource::SequenceStore => (CREATE_SEQUENCE_STORE, SEQUENCE_STORE_URI.to_string()),
        Resource::RunCache => (CREATE_RUN_CACHE, RUN_CACHE_URI.to_string()),
        Resource::Workflow => (CREATE_WORKFLOW, WORKFLOW_URI.to_string()),
        // The version's create binds the workflow as a URI label, so the declaration's own
        // `WorkflowId` — already resolved to the id that service minted for the workflow — is
        // what addresses the collection the version is made in.
        Resource::WorkflowVersion => {
            let workflow_id = properties
                .get(WORKFLOW_ID_PROPERTY)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if workflow_id.is_empty() {
                return Err(Refusal {
                    code: OMICS_VALIDATION_EXCEPTION.to_string(),
                    message: format!(
                        "{WORKFLOW_ID_PROPERTY} is required for {OMICS_WORKFLOW_VERSION}"
                    ),
                });
            }
            (
                CREATE_WORKFLOW_VERSION,
                format!(
                    "{WORKFLOW_URI}/{}/version",
                    percent_encoded(&workflow_id)
                ),
            )
        }
    };
    let answered = call_rest_json_named(
        ctx,
        OMICS_SIGNING_NAME,
        region,
        operation,
        "POST",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    let identity = reported_text(&answered, identity_member(resource_kind)).unwrap_or_default();
    if identity.is_empty() {
        // There would be no handle a client could call AWS HealthOmics with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: format!(
                "the AWS HealthOmics control plane answered a created {} without an identifier",
                resource.resource_type
            ),
        });
    }
    // The instant and the status the resource carries are that service's, and some creates
    // answer neither, so every attribute the type publishes is read off its own report of the
    // resource it just made.
    let reported = read_omics_resource(ctx, region, resource_kind, &identity).await?;
    let attributes = reported
        .as_ref()
        .map(|detail| omics_attributes(resource_kind, detail))
        .unwrap_or_default();
    Ok(Created {
        physical_resource_id: Some(identity),
        attributes,
    })
}

/// Apply a changed declaration to the resource the stack created, through the `Update…` that
/// service publishes for it — the one call that reconfigures one that exists.
///
/// A REFERENCE STORE has no arm: that service publishes no call that changes one, so a changed
/// declaration replaces it. The other four take the members their own updates carry, addressed
/// by the identity the stack published; their tags travel separately ([`retag_omics_resource`]).
pub(in crate::state) async fn update_omics_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let Some(members) = update_members(resource_kind) else {
        return Ok(None);
    };
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, members, &mut request);
    carried_as_numbers(&mut request);
    let (operation, method) = match resource_kind {
        Resource::SequenceStore => (UPDATE_SEQUENCE_STORE, "PATCH"),
        Resource::RunCache => (UPDATE_RUN_CACHE, "POST"),
        Resource::Workflow => (UPDATE_WORKFLOW, "POST"),
        Resource::WorkflowVersion => (UPDATE_WORKFLOW_VERSION, "POST"),
        Resource::ReferenceStore => return Ok(None),
    };
    let uri = resource_uri(resource_kind, &resource.physical_resource_id)
        .ok_or_else(|| unreadable_identity(resource_kind))?;
    call_rest_json_named(
        ctx,
        OMICS_SIGNING_NAME,
        region,
        operation,
        method,
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    // The resource keeps the identity that service minted, so the attributes the type publishes
    // are re-read from that service rather than assumed unchanged.
    let reported =
        read_omics_resource(ctx, region, resource_kind, &resource.physical_resource_id).await?;
    Ok(Some(Created::attributes(
        reported
            .as_ref()
            .map(|detail| omics_attributes(resource_kind, detail))
            .unwrap_or_default(),
    )))
}

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment; a resource that service no longer holds has no tags to reconcile.
///
/// Those calls address a resource by its ARN, which for three of these types is not the identity
/// the stack published, so the ARN is read off that service's own report of the resource.
pub(in crate::state) async fn retag_omics_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(detail) =
        read_omics_resource(ctx, region, resource_kind, &resource.physical_resource_id).await?
    else {
        return Ok(());
    };
    let Some(arn) = reported_text(&detail, ARN_MEMBER) else {
        return Ok(());
    };
    let uri = format!("{TAGS_URI}/{}", percent_encoded(&arn));
    let answered = match call_rest_json_named(
        ctx,
        OMICS_SIGNING_NAME,
        region,
        LIST_TAGS_FOR_RESOURCE,
        "GET",
        &uri,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == OMICS_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That service answers a resource's tags as the `TagMap` of key to value its own creates
    // take them as, under the same member name.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        call_rest_json_named(
            ctx,
            OMICS_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(
                    TAGS_MEMBER.to_string(),
                    Value::Object(tags_as_map(&added)),
                )]
                .into_iter()
                .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per
        // key rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json_named(
            ctx,
            OMICS_SIGNING_NAME,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &format!("{uri}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Delete the resource a stack created, addressed by the identity AWS HealthOmics minted for it
/// — this resource's physical id. A resource it no longer holds
/// (`ResourceNotFoundException`, judged on the CODE and never on a message, which carries the
/// request's own id) is already in the state the delete asks for.
///
/// A workflow VERSION is deleted on its own: `DeleteWorkflowVersion` takes the workflow and the
/// version name its ARN names and removes THAT version, leaving the workflow — which is what an
/// update that drops only the version from the template asks for.
pub(in crate::state) async fn delete_omics_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let operation = match resource_kind {
        Resource::ReferenceStore => DELETE_REFERENCE_STORE,
        Resource::SequenceStore => DELETE_SEQUENCE_STORE,
        Resource::RunCache => DELETE_RUN_CACHE,
        Resource::Workflow => DELETE_WORKFLOW,
        Resource::WorkflowVersion => DELETE_WORKFLOW_VERSION,
    };
    let uri = resource_uri(resource_kind, physical_resource_id)
        .ok_or_else(|| unreadable_identity(resource_kind))?;
    match call_rest_json_named(
        ctx,
        OMICS_SIGNING_NAME,
        region,
        operation,
        "DELETE",
        &uri,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == OMICS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as AWS HealthOmics reports it, for drift detection: its own
/// `Get…` record, read by the identity the stack published. One that service no longer holds was
/// deleted.
pub(in crate::state) async fn describe_omics_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_omics_resource(ctx, region, resource_kind, physical_resource_id)
            .await?
            .map(|detail| reported_as_properties(&detail, reported_properties(resource_kind))),
    )
}

/// Whether the resource that service was asked to create has come up yet.
///
/// A store and a run cache are usable as soon as their creates answer — a store takes an upload
/// and a cache is reported `ACTIVE` straight away — so each is ready when it was made. A
/// WORKFLOW and a workflow VERSION are not: `CreateWorkflow` and `CreateWorkflowVersion` answer
/// the resource `CREATING`, in which no run can be started from it, so the resource's creation
/// is held open until that service reports it `ACTIVE`.
pub(in crate::state) async fn omics_resource_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    if !matches!(resource_kind, Resource::Workflow | Resource::WorkflowVersion) {
        return Ok(Readiness::Ready);
    }
    let Some(detail) =
        read_omics_resource(ctx, region, resource_kind, physical_resource_id).await?
    else {
        return Ok(Readiness::Failed(format!(
            "the AWS HealthOmics control plane no longer holds {physical_resource_id}"
        )));
    };
    let status = reported_text(&detail, STATUS_MEMBER).unwrap_or_default();
    if status == WORKFLOW_STATUS_ACTIVE {
        return Ok(Readiness::Ready);
    }
    if status == WORKFLOW_STATUS_CREATING || status == WORKFLOW_STATUS_UPDATING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "the AWS HealthOmics control plane reports {physical_resource_id} {status}"
    )))
}

/// The attributes the type publishes now that that service reports the resource UP: a workflow's
/// and a version's `Status` is not the one its create answered once it is running, and the
/// instant beside it is that service's own, so both are read off the resource again.
pub(in crate::state) async fn omics_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    if !matches!(resource_kind, Resource::Workflow | Resource::WorkflowVersion) {
        return Ok(BTreeMap::new());
    }
    Ok(
        read_omics_resource(ctx, region, resource_kind, physical_resource_id)
            .await?
            .map(|detail| omics_attributes(resource_kind, &detail))
            .unwrap_or_default(),
    )
}

/// The record that service holds for one resource of this family, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message).
async fn read_omics_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    identity: &str,
) -> Result<Option<Value>, Refusal> {
    let operation = match resource_kind {
        Resource::ReferenceStore => GET_REFERENCE_STORE,
        Resource::SequenceStore => GET_SEQUENCE_STORE,
        Resource::RunCache => GET_RUN_CACHE,
        Resource::Workflow => GET_WORKFLOW,
        Resource::WorkflowVersion => GET_WORKFLOW_VERSION,
    };
    let uri = resource_uri(resource_kind, identity).ok_or_else(|| unreadable_identity(resource_kind))?;
    match call_rest_json_named(ctx, OMICS_SIGNING_NAME, region, operation, "GET", &uri, None).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == OMICS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The attributes the type publishes, read off `detail` — that service's own report of the
/// resource.
///
/// A sequence store's two S3 attributes are the only ones that are not top-level members of that
/// report: `s3Access.s3Uri` and `s3Access.s3AccessPointArn` are the address its objects are
/// reached at, so they are read out of that structure.
fn omics_attributes(resource_kind: Resource, detail: &Value) -> BTreeMap<String, String> {
    let mut attributes = reported_attributes(detail, attribute_members(resource_kind));
    if resource_kind == Resource::SequenceStore {
        if let Some(access) = detail.get(S3_ACCESS_MEMBER) {
            attributes.extend(reported_attributes(
                access,
                &[
                    ("S3AccessPointArn", S3_ACCESS_POINT_ARN_MEMBER),
                    ("S3Uri", S3_URI_MEMBER),
                ],
            ));
        }
    }
    attributes
}

/// The `(attribute, member)` pairs each type's published return values are read under.
fn attribute_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::ReferenceStore => &[
            (ARN_ATTRIBUTE, ARN_MEMBER),
            ("CreationTime", CREATION_TIME_MEMBER),
            ("ReferenceStoreId", ID_MEMBER),
        ],
        Resource::SequenceStore => &[
            (ARN_ATTRIBUTE, ARN_MEMBER),
            ("CreationTime", CREATION_TIME_MEMBER),
            ("SequenceStoreId", ID_MEMBER),
        ],
        Resource::RunCache => &[
            (ARN_ATTRIBUTE, ARN_MEMBER),
            ("CreationTime", CREATION_TIME_MEMBER),
            (ID_ATTRIBUTE, ID_MEMBER),
            ("Status", STATUS_MEMBER),
        ],
        Resource::Workflow => &[
            (ARN_ATTRIBUTE, ARN_MEMBER),
            ("CreationTime", CREATION_TIME_MEMBER),
            (ID_ATTRIBUTE, ID_MEMBER),
            ("Status", STATUS_MEMBER),
            ("Type", TYPE_MEMBER),
        ],
        Resource::WorkflowVersion => &[
            (ARN_ATTRIBUTE, ARN_MEMBER),
            ("CreationTime", CREATION_TIME_MEMBER),
            ("Status", STATUS_MEMBER),
            ("Type", TYPE_MEMBER),
            ("Uuid", UUID_MEMBER),
        ],
    }
}

/// The scalar properties each type's own read reports back under the names the type declares,
/// for drift detection.
fn reported_properties(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::ReferenceStore => REFERENCE_STORE_MEMBERS,
        Resource::SequenceStore => SEQUENCE_STORE_MEMBERS,
        Resource::RunCache => &[
            ("CacheBehavior", "cacheBehavior"),
            ("CacheBucketOwnerId", "cacheBucketOwnerId"),
            ("Description", "description"),
            ("Name", "name"),
        ],
        Resource::Workflow => &[
            ("Accelerators", "accelerators"),
            ("Description", "description"),
            ("Engine", "engine"),
            ("Main", "main"),
            ("Name", "name"),
            ("StorageCapacity", STORAGE_CAPACITY_MEMBER),
            ("StorageType", "storageType"),
        ],
        Resource::WorkflowVersion => &[
            ("Accelerators", "accelerators"),
            ("Description", "description"),
            ("Engine", "engine"),
            ("Main", "main"),
            ("StorageCapacity", STORAGE_CAPACITY_MEMBER),
            ("StorageType", "storageType"),
            ("VersionName", VERSION_NAME_MEMBER),
            ("WorkflowId", WORKFLOW_ID_MEMBER),
        ],
    }
}

/// The members each create copies out of the declaration.
fn create_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::ReferenceStore => REFERENCE_STORE_MEMBERS,
        Resource::SequenceStore => SEQUENCE_STORE_MEMBERS,
        Resource::RunCache => RUN_CACHE_MEMBERS,
        Resource::Workflow => WORKFLOW_MEMBERS,
        Resource::WorkflowVersion => WORKFLOW_VERSION_MEMBERS,
    }
}

/// The members each `Update…` takes of those, or `None` for a type that service publishes no
/// update of at all — a REFERENCE STORE, whose changed declaration therefore replaces it.
///
/// Each update takes a subset of its create's members: a store's name and description, a cache's
/// name, description and behaviour, a workflow's name, description and storage, and a version's
/// description and storage. A property outside the subset is create-only, so a declaration
/// restating it replaces the resource ([`crate::state::template::replacement_properties`]).
fn update_members(resource_kind: Resource) -> Option<&'static [(&'static str, &'static str)]> {
    let members: &'static [(&'static str, &'static str)] = match resource_kind {
        Resource::ReferenceStore => return None,
        Resource::SequenceStore => &[
            ("Description", "description"),
            ("FallbackLocation", "fallbackLocation"),
            ("Name", "name"),
            ("PropagatedSetLevelTags", "propagatedSetLevelTags"),
        ],
        Resource::RunCache => &[
            ("CacheBehavior", "cacheBehavior"),
            ("Description", "description"),
            ("Name", "name"),
        ],
        Resource::Workflow => &[
            ("Description", "description"),
            ("Name", "name"),
            ("StorageCapacity", STORAGE_CAPACITY_MEMBER),
            ("StorageType", "storageType"),
        ],
        Resource::WorkflowVersion => &[
            ("Description", "description"),
            ("StorageCapacity", STORAGE_CAPACITY_MEMBER),
            ("StorageType", "storageType"),
        ],
    };
    Some(members)
}

/// Every property of the type an arm here carries onto the owning API.
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::ReferenceStore => REFERENCE_STORE_MAPPED,
        Resource::SequenceStore => SEQUENCE_STORE_MAPPED,
        Resource::RunCache => RUN_CACHE_MAPPED,
        Resource::Workflow => WORKFLOW_MAPPED,
        Resource::WorkflowVersion => WORKFLOW_VERSION_MAPPED,
    }
}

/// The member the identity that service minted is answered under: the `id` for the two stores
/// and the workflow, whose `Ref` is that id, and the `arn` for the run cache and the version,
/// whose `Ref` is the ARN it built.
fn identity_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::ReferenceStore | Resource::SequenceStore | Resource::Workflow => ID_MEMBER,
        Resource::RunCache | Resource::WorkflowVersion => ARN_MEMBER,
    }
}

/// The member each create takes its idempotency token under: `clientToken` for the two stores,
/// `requestId` for the run cache, the workflow and the version.
fn idempotency_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::ReferenceStore | Resource::SequenceStore => CLIENT_TOKEN_MEMBER,
        Resource::RunCache | Resource::Workflow | Resource::WorkflowVersion => REQUEST_ID_MEMBER,
    }
}

/// Carry the STRUCTURE and MAP properties of a declaration onto the members its create takes
/// them as.
///
/// A store's `SseConfig` and `S3AccessConfig` are modelled structures, so their members are the
/// API's own under the same names with lower-cased initials ([`camel_cased`]). A workflow's and a
/// version's `ParameterTemplate` is a MAP keyed by the parameter names the author chose, so only
/// the descriptor under each key is re-cased and the keys are carried through exactly as
/// written.
fn carried_structures(
    properties: &Map<String, Value>,
    resource_kind: Resource,
    request: &mut Map<String, Value>,
) -> Result<(), Refusal> {
    if matches!(
        resource_kind,
        Resource::ReferenceStore | Resource::SequenceStore
    ) {
        if let Some(declared) = properties.get(SSE_CONFIG_PROPERTY) {
            request.insert(SSE_CONFIG_MEMBER.to_string(), camel_cased(declared, 0)?);
        }
    }
    if resource_kind == Resource::SequenceStore {
        if let Some(declared) = properties.get(S3_ACCESS_CONFIG_PROPERTY) {
            request.insert(
                S3_ACCESS_CONFIG_MEMBER.to_string(),
                camel_cased(declared, 0)?,
            );
        }
    }
    if matches!(
        resource_kind,
        Resource::Workflow | Resource::WorkflowVersion
    ) {
        if let Some(declared) = properties.get(PARAMETER_TEMPLATE_PROPERTY) {
            request.insert(
                PARAMETER_TEMPLATE_MEMBER.to_string(),
                parameter_template(declared)?,
            );
        }
    }
    Ok(())
}

/// A declared `ParameterTemplate` as the member that create takes: the author's own parameter
/// NAMES as keys, each carrying the descriptor's members under the names the API spells them
/// with.
fn parameter_template(declared: &Value) -> Result<Value, Refusal> {
    let Value::Object(parameters) = declared else {
        return Ok(declared.clone());
    };
    let mut carried = Map::new();
    for (parameter, descriptor) in parameters {
        carried.insert(parameter.clone(), camel_cased(descriptor, 0)?);
    }
    Ok(Value::Object(carried))
}

/// Put the numeric members of a request into the spelling they are carried in.
fn carried_as_numbers(request: &mut Map<String, Value>) {
    let Some(converted) = request.get(STORAGE_CAPACITY_MEMBER).and_then(declared_number) else {
        return;
    };
    request.insert(STORAGE_CAPACITY_MEMBER.to_string(), converted);
}

/// The URI the resource the stack published `identity` for is addressed at.
///
/// For three of these types that identity IS the identifier every call takes. For the other two
/// it is the ARN that service built — the type's primary identifier, and so the resource's
/// physical id — while the calls take the labels inside it: a run cache's `id`, and a version's
/// workflow id and version name. `None` for an identity that carries no such labels.
fn resource_uri(resource_kind: Resource, identity: &str) -> Option<String> {
    let uri = match resource_kind {
        Resource::ReferenceStore => one_uri(REFERENCE_STORE_URI, identity),
        Resource::SequenceStore => one_uri(SEQUENCE_STORE_URI, identity),
        Resource::RunCache => one_uri(RUN_CACHE_URI, &arn_label(identity, RUN_CACHE_ARN_PATH)?),
        Resource::Workflow => one_uri(WORKFLOW_URI, identity),
        Resource::WorkflowVersion => version_uri(identity)?,
    };
    Some(uri)
}

/// The identifier an ARN of this family carries after `path` in its resource field, or `None`
/// when the value is no such ARN.
fn arn_label(arn: &str, path: &str) -> Option<String> {
    let (_, resource) = arn.rsplit_once(':')?;
    let label = resource.strip_prefix(path)?;
    (!label.is_empty()).then(|| label.to_string())
}

/// The URI one resource is addressed at: its collection and the identifier `@httpLabel` escaped
/// as a single path segment ([`percent_encoded`]), so a value outside that member's own pattern
/// is refused by that service's own validation rather than addressing another path.
fn one_uri(collection: &str, identity: &str) -> String {
    format!("{collection}/{}", percent_encoded(identity))
}

/// The URI one workflow VERSION is addressed at, taken out of the ARN that service minted for it
/// (`…:workflow/<workflowId>/version/<versionName>`): the two `@httpLabel`s every call on a
/// version takes are the workflow's id and the version's own name, and the ARN is the one place
/// a resource record holds both. `None` for an identity that is no such ARN.
fn version_uri(arn: &str) -> Option<String> {
    let (workflow_id, version_name) = version_labels(arn)?;
    Some(format!(
        "{WORKFLOW_URI}/{}{VERSION_SEGMENT}{}",
        percent_encoded(&workflow_id),
        percent_encoded(&version_name),
    ))
}

/// The workflow id and the version name a version ARN names.
fn version_labels(arn: &str) -> Option<(String, String)> {
    let named = arn_label(arn, WORKFLOW_ARN_PATH)?;
    let (workflow_id, version_name) = named.split_once(VERSION_SEGMENT)?;
    if workflow_id.is_empty() || version_name.is_empty() {
        return None;
    }
    Some((workflow_id.to_string(), version_name.to_string()))
}

/// The refusal for a resource whose recorded identity carries none of the labels the calls on it
/// take: there is nothing to address it by, so the call cannot be made at all rather than being
/// made against some other path.
fn unreadable_identity(resource_kind: Resource) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the recorded identity of this {} names no resource of AWS HealthOmics",
            match resource_kind {
                Resource::ReferenceStore => OMICS_REFERENCE_STORE,
                Resource::SequenceStore => OMICS_SEQUENCE_STORE,
                Resource::RunCache => OMICS_RUN_CACHE,
                Resource::Workflow => OMICS_WORKFLOW,
                Resource::WorkflowVersion => OMICS_WORKFLOW_VERSION,
            }
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it —
    /// and it is a type something PROVISIONS, since a recognised type with no provisioner would
    /// deploy as declared-only.
    #[test]
    fn every_registered_type_is_recognized_and_provisioned() {
        for resource_type in [
            OMICS_REFERENCE_STORE,
            OMICS_SEQUENCE_STORE,
            OMICS_RUN_CACHE,
            OMICS_WORKFLOW,
            OMICS_WORKFLOW_VERSION,
        ] {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// A version ARN names the workflow and the version every call on it takes, whatever the
    /// Region, the account and the names inside it; an identity that is no such ARN names
    /// neither.
    #[test]
    fn a_version_arn_names_its_workflow_and_version() {
        let rows: &[(&str, Option<(&str, &str)>)] = &[
            (
                "arn:aws:omics:us-east-1:000000000000:workflow/1234567/version/v1",
                Some(("1234567", "v1")),
            ),
            (
                "arn:aws:omics:eu-west-2:123456789012:workflow/9/version/release.2_0-rc1",
                Some(("9", "release.2_0-rc1")),
            ),
            // A workflow's own ARN names no version.
            ("arn:aws:omics:us-east-1:000000000000:workflow/1234567", None),
            // A bare id is not an ARN at all.
            ("1234567", None),
            // Neither half may be empty: there would be no label to address.
            (
                "arn:aws:omics:us-east-1:000000000000:workflow//version/v1",
                None,
            ),
        ];
        for (arn, expected) in rows {
            let actual = version_labels(arn);
            let expected = expected.map(|(id, name)| (id.to_string(), name.to_string()));
            assert_eq!(
                actual, expected,
                "case {arn:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The URI a resource is addressed at is built from the labels its own calls take: the
    /// identity itself where it IS that label, and the labels inside the ARN where the type's
    /// `Ref` is the ARN that service built. An identity carrying no such label addresses nothing.
    #[test]
    fn a_resource_is_addressed_by_the_labels_its_own_calls_take() {
        let rows: &[(&str, Resource, &str, Option<&str>)] = &[
            (
                "a reference store, addressed by the id its Ref returns",
                Resource::ReferenceStore,
                "1234567890",
                Some("/referencestore/1234567890"),
            ),
            (
                "a sequence store, addressed by the id its Ref returns",
                Resource::SequenceStore,
                "9876543210",
                Some("/sequencestore/9876543210"),
            ),
            (
                "a workflow, addressed by the id its Ref returns",
                Resource::Workflow,
                "1234567",
                Some("/workflow/1234567"),
            ),
            (
                "a run cache, addressed by the id inside the ARN its Ref returns",
                Resource::RunCache,
                "arn:aws:omics:us-east-1:000000000000:runCache/1750000",
                Some("/runCache/1750000"),
            ),
            (
                "a run cache whose identity is no such ARN",
                Resource::RunCache,
                "arn:aws:omics:us-east-1:000000000000:workflow/1750000",
                None,
            ),
            (
                "a version, addressed by the pair inside the ARN its Ref returns",
                Resource::WorkflowVersion,
                "arn:aws:omics:us-east-1:000000000000:workflow/1234567/version/v1",
                Some("/workflow/1234567/version/v1"),
            ),
            (
                "a version whose identity names no version",
                Resource::WorkflowVersion,
                "1234567",
                None,
            ),
        ];
        for (case, resource_kind, identity, expected) in rows {
            let actual = resource_uri(*resource_kind, identity);
            let expected = expected.map(ToString::to_string);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
