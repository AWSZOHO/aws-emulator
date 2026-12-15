// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS Resilience Hub's own next-generation control plane:
//! the five `AWS::ResilienceHubV2::*` resources a template declares. One file of [`super`]'s
//! per-type arms and of its catalogue, dispatched to by its `Provisioner::ResilienceHubV2`
//! variant, which carries which of the five the declaration is ([`Resource`]).
//!
//! Every one of them is created by that service's own `Create…` call and removed by its own
//! `Delete…`, over the in-process transport a `restJson1` service is reached on
//! ([`call_rest_json_named`], each on the URI that operation's own `@http` binding declares,
//! signed for that model's `sigv4Name` `resiliencehub`) — so a resource a stack creates is the
//! same resource a client's own call would have created and that service's own `Get…`/`List…`
//! reports it.
//!
//! Two kinds of identity live here, and neither is a name CloudFormation decides:
//!
//! * a POLICY, a SERVICE and a SYSTEM are each identified by the ARN that control plane MINTED
//!   for it — the one handle every later call on the resource takes — which is why
//!   [`super::super::template::identity_is_service_assigned`] names all three: the ARN this
//!   emulator's naming rules computed for one is only a stand-in until the create has answered;
//! * a SERVICE FUNCTION and a USER JOURNEY carry no ARN at all. Each is addressed by the
//!   PARENT the call binds beside it and the identifier that service minted
//!   (`serviceFunctionId` under a `serviceArn`, `userJourneyId` under a `systemArn`), so the
//!   resource's physical id is the two joined ([`template::composite_identity_pair`]) and the type's
//!   `Ref` returns that pair.
//!
//! A property of one of these types is the member of the same name with its initial
//! lower-cased, at every level of the document: `restJson1` carries a member under its own
//! name unless the model renames it, and none of these operations renames one, so a structured
//! property travels as itself re-cased ([`camel_cased`]). The one property spelled unlike its
//! member is a user journey's `SystemIdentifier`, which is the `systemArn` that call binds the
//! journey's system by.
//!
//! What a resource REPORTS is that service's — the ARN or id it minted and the instants it
//! recorded — so each published value is read off its own answer rather than computed here.

use super::*;

/// Which of the five AWS Resilience Hub V2 resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the five share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::ResilienceHubV2::Policy`.
    Policy,
    /// `AWS::ResilienceHubV2::Service`.
    Service,
    /// `AWS::ResilienceHubV2::ServiceFunction`.
    ServiceFunction,
    /// `AWS::ResilienceHubV2::System`.
    System,
    /// `AWS::ResilienceHubV2::UserJourney`.
    UserJourney,
}

/// The resource-type names of the five, which the registry of recognised types, the
/// return-value catalogue and the primary-identifier table each key an entry by.
///
/// The namespace segment is that control plane's own CloudFormation namespace for its V2
/// surface, which is the one a template declares these resources under.
pub const RESILIENCEHUBV2_POLICY: &str = "AWS::ResilienceHubV2::Policy";
pub const RESILIENCEHUBV2_SERVICE: &str = "AWS::ResilienceHubV2::Service";
pub const RESILIENCEHUBV2_SERVICE_FUNCTION: &str = "AWS::ResilienceHubV2::ServiceFunction";
pub const RESILIENCEHUBV2_SYSTEM: &str = "AWS::ResilienceHubV2::System";
pub const RESILIENCEHUBV2_USER_JOURNEY: &str = "AWS::ResilienceHubV2::UserJourney";

/// That service's signing name and ARN namespace, from its model (`sigv4Name: resiliencehub`,
/// `awsService.arnNamespace: resiliencehub`).
pub const RESILIENCEHUBV2_SIGNING_NAME: &str = "resiliencehub";
pub const RESILIENCEHUBV2_ARN_NAMESPACE: &str = "resiliencehub";

/// The resource path each of those ARNs carries before the minted identifier, as that
/// service's own minting builds it (`policy/<uuid>`, `service/<name>:<id>`, `system/<id>`).
pub const RESILIENCEHUBV2_POLICY_PATH: &str = "policy";
pub const RESILIENCEHUBV2_SERVICE_PATH: &str = "service";
pub const RESILIENCEHUBV2_SYSTEM_PATH: &str = "system";

/// Every `Fn::GetAtt` attribute each of those types publishes, in the sorted order a
/// resource's own attribute map holds them in.
///
/// A policy, a service and a system each publish the ARN that service minted — which is also
/// what the type's `Ref` returns — and a system publishes the `systemId` it reports beside it
/// ("System ID for cross-account use without exposing account structure"). The two children
/// publish the identifier that service minted for them, the other half of their `Ref` being
/// the parent their declaration states.
pub const RESILIENCEHUBV2_POLICY_ATTRIBUTES: &[&str] = &[RESILIENCEHUBV2_POLICY_ARN_ATTRIBUTE];
pub const RESILIENCEHUBV2_SERVICE_ATTRIBUTES: &[&str] = &[RESILIENCEHUBV2_SERVICE_ARN_ATTRIBUTE];
pub const RESILIENCEHUBV2_SERVICE_FUNCTION_ATTRIBUTES: &[&str] =
    &[RESILIENCEHUBV2_SERVICE_FUNCTION_ID_ATTRIBUTE];
pub const RESILIENCEHUBV2_SYSTEM_ATTRIBUTES: &[&str] = &[
    RESILIENCEHUBV2_SYSTEM_ARN_ATTRIBUTE,
    RESILIENCEHUBV2_SYSTEM_ID_ATTRIBUTE,
];
pub const RESILIENCEHUBV2_USER_JOURNEY_ATTRIBUTES: &[&str] =
    &[RESILIENCEHUBV2_USER_JOURNEY_ID_ATTRIBUTE];

/// Those attributes by name, so the arms that compute a stand-in and the arms that re-point
/// them at what the create really answered cannot spell them differently.
pub const RESILIENCEHUBV2_POLICY_ARN_ATTRIBUTE: &str = "PolicyArn";
pub const RESILIENCEHUBV2_SERVICE_ARN_ATTRIBUTE: &str = "ServiceArn";
pub const RESILIENCEHUBV2_SERVICE_FUNCTION_ID_ATTRIBUTE: &str = "ServiceFunctionId";
pub const RESILIENCEHUBV2_SYSTEM_ARN_ATTRIBUTE: &str = "SystemArn";
pub const RESILIENCEHUBV2_SYSTEM_ID_ATTRIBUTE: &str = "SystemId";
pub const RESILIENCEHUBV2_USER_JOURNEY_ID_ATTRIBUTE: &str = "UserJourneyId";

/// The parts of the COMPOSITE primary identifier each CHILD type carries, in the order its
/// `Ref` joins them: the parent the owning call binds beside the child, then the identifier
/// that service minted for the child itself.
///
/// The minted half is no property of any declaration, so
/// [`super::super::template::composite_identity`] answers `None` for one and the identity is
/// built from what the create answered instead.
pub const RESILIENCEHUBV2_SERVICE_FUNCTION_IDENTITY: &[&str] = &[
    RESILIENCEHUBV2_SERVICE_ARN_PROPERTY,
    RESILIENCEHUBV2_SERVICE_FUNCTION_ID_ATTRIBUTE,
];
pub const RESILIENCEHUBV2_USER_JOURNEY_IDENTITY: &[&str] = &[
    RESILIENCEHUBV2_SYSTEM_IDENTIFIER_PROPERTY,
    RESILIENCEHUBV2_USER_JOURNEY_ID_ATTRIBUTE,
];

/// The property each child states its PARENT in: a service function names the service by its
/// ARN, a user journey names the system by the identifier that call binds it by.
pub const RESILIENCEHUBV2_SERVICE_ARN_PROPERTY: &str = "ServiceArn";
pub const RESILIENCEHUBV2_SYSTEM_IDENTIFIER_PROPERTY: &str = "SystemIdentifier";

/// The operations these arms call, as that service's own model names them.
const CREATE_POLICY: &str = "CreatePolicy";
const GET_POLICY: &str = "GetPolicy";
const UPDATE_POLICY: &str = "UpdatePolicy";
const DELETE_POLICY: &str = "DeletePolicy";
const CREATE_SERVICE: &str = "CreateService";
const GET_SERVICE: &str = "GetService";
const UPDATE_SERVICE: &str = "UpdateService";
const DELETE_SERVICE: &str = "DeleteService";
const CREATE_SERVICE_FUNCTION: &str = "CreateServiceFunction";
const LIST_SERVICE_FUNCTIONS: &str = "ListServiceFunctions";
const UPDATE_SERVICE_FUNCTION: &str = "UpdateServiceFunction";
const DELETE_SERVICE_FUNCTION: &str = "DeleteServiceFunction";
const CREATE_SYSTEM: &str = "CreateSystem";
const GET_SYSTEM: &str = "GetSystem";
const UPDATE_SYSTEM: &str = "UpdateSystem";
const DELETE_SYSTEM: &str = "DeleteSystem";
const CREATE_USER_JOURNEY: &str = "CreateUserJourney";
const GET_USER_JOURNEY: &str = "GetUserJourney";
const UPDATE_USER_JOURNEY: &str = "UpdateUserJourney";
const DELETE_USER_JOURNEY: &str = "DeleteUserJourney";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The URIs each of those operations is bound to, as its own `@http` binding declares them.
const CREATE_POLICY_URI: &str = "/v2/create-policy";
const GET_POLICY_URI: &str = "/v2/get-policy";
const UPDATE_POLICY_URI: &str = "/v2/update-policy";
const DELETE_POLICY_URI: &str = "/v2/delete-policy";
const CREATE_SERVICE_URI: &str = "/v2/create-service";
const GET_SERVICE_URI: &str = "/v2/get-service";
const UPDATE_SERVICE_URI: &str = "/v2/update-service";
const DELETE_SERVICE_URI: &str = "/v2/delete-service";
const CREATE_SERVICE_FUNCTION_URI: &str = "/v2/create-service-function";
const LIST_SERVICE_FUNCTIONS_URI: &str = "/v2/list-functions";
const UPDATE_SERVICE_FUNCTION_URI: &str = "/v2/update-function";
const DELETE_SERVICE_FUNCTION_URI: &str = "/v2/delete-function";
const CREATE_SYSTEM_URI: &str = "/v2/create-system";
const GET_SYSTEM_URI: &str = "/v2/get-system";
const UPDATE_SYSTEM_URI: &str = "/v2/update-system";
const DELETE_SYSTEM_URI: &str = "/v2/delete-system";
const CREATE_USER_JOURNEY_URI: &str = "/v2/create-user-journey";
const GET_USER_JOURNEY_URI: &str = "/v2/get-user-journey";
const UPDATE_USER_JOURNEY_URI: &str = "/v2/update-user-journey";
const DELETE_USER_JOURNEY_URI: &str = "/v2/delete-user-journey";
const TAGS_URI: &str = "/v2/tags";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every one of its reads, updates and
/// deletes).
const RESILIENCEHUBV2_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members each answer nests the created or read record under, and the members that record
/// reports the identity in.
const POLICY_MEMBER: &str = "policy";
const SERVICE_MEMBER: &str = "service";
const SERVICE_FUNCTION_MEMBER: &str = "serviceFunction";
const SERVICE_FUNCTIONS_MEMBER: &str = "serviceFunctions";
const SYSTEM_MEMBER: &str = "system";
const USER_JOURNEY_MEMBER: &str = "userJourney";
const POLICY_ARN_MEMBER: &str = "policyArn";
const SERVICE_ARN_MEMBER: &str = "serviceArn";
const SERVICE_FUNCTION_ID_MEMBER: &str = "serviceFunctionId";
const SYSTEM_ARN_MEMBER: &str = "systemArn";
const SYSTEM_ID_MEMBER: &str = "systemId";
const USER_JOURNEY_ID_MEMBER: &str = "userJourneyId";

/// The `TagMap` every create of that service takes its tags as, which is also the member a tag
/// read answers them under and the member `TagResource` writes them with.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` each create of this family declares, and how many characters the
/// token these arms send carries.
///
/// It is derived from the resource's own computed physical id, so a create retried for the
/// same declaration of the same stack asks for the same resource rather than a second one.
/// `ClientToken` is `@length 1..64` over `^[A-Za-z0-9_.-]{1,64}$`, which the hexadecimal
/// derivation is inside.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// Every property of each type these arms carry onto the owning API, so a declaration stating
/// one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::Policy => &[
            "AvailabilitySlo",
            "DataRecovery",
            "Description",
            "KmsKeyId",
            "MultiAz",
            "MultiRegion",
            "Name",
            "SharingEnabled",
            "Tags",
        ],
        Resource::Service => &[
            "AssociatedSystems",
            "Description",
            "DependencyDiscovery",
            "DevOpsAgentConfiguration",
            "KmsKeyId",
            "Name",
            "PermissionModel",
            "PolicyArn",
            "Regions",
            "ReportConfiguration",
            "Tags",
        ],
        Resource::ServiceFunction => &[
            "Criticality",
            "Description",
            "Name",
            RESILIENCEHUBV2_SERVICE_ARN_PROPERTY,
        ],
        Resource::System => &[
            "Description",
            "KmsKeyId",
            "Name",
            "SharingEnabled",
            "Tags",
        ],
        Resource::UserJourney => &[
            "Description",
            "Name",
            "PolicyArn",
            RESILIENCEHUBV2_SYSTEM_IDENTIFIER_PROPERTY,
        ],
    }
}

/// The properties that are members of the type's CREATE request, each under the member of the
/// same name with its initial lower-cased — the one property spelled unlike its member being a
/// user journey's `SystemIdentifier`, which is the `systemArn` that call binds.
///
/// The tag set is not among them: it is merged with the tags CloudFormation propagates and
/// carried as the `TagMap` each create takes ([`tags_of`]).
fn create_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Policy => &[
            ("AvailabilitySlo", "availabilitySlo"),
            ("DataRecovery", "dataRecovery"),
            ("Description", "description"),
            ("KmsKeyId", "kmsKeyId"),
            ("MultiAz", "multiAz"),
            ("MultiRegion", "multiRegion"),
            ("Name", "name"),
            ("SharingEnabled", "sharingEnabled"),
        ],
        Resource::Service => &[
            ("AssociatedSystems", "associatedSystems"),
            ("DependencyDiscovery", "dependencyDiscovery"),
            ("Description", "description"),
            ("DevOpsAgentConfiguration", "devOpsAgentConfiguration"),
            ("KmsKeyId", "kmsKeyId"),
            ("Name", "name"),
            ("PermissionModel", "permissionModel"),
            ("PolicyArn", "policyArn"),
            ("Regions", "regions"),
            ("ReportConfiguration", "reportConfiguration"),
        ],
        Resource::ServiceFunction => &[
            ("Criticality", "criticality"),
            ("Description", "description"),
            ("Name", "name"),
            (RESILIENCEHUBV2_SERVICE_ARN_PROPERTY, SERVICE_ARN_MEMBER),
        ],
        Resource::System => &[
            ("Description", "description"),
            ("KmsKeyId", "kmsKeyId"),
            ("Name", "name"),
            ("SharingEnabled", "sharingEnabled"),
        ],
        Resource::UserJourney => &[
            ("Description", "description"),
            ("Name", "name"),
            ("PolicyArn", "policyArn"),
            (
                RESILIENCEHUBV2_SYSTEM_IDENTIFIER_PROPERTY,
                SYSTEM_ARN_MEMBER,
            ),
        ],
    }
}

/// The members of those each type's UPDATE takes, which is what a changed declaration is
/// applied in place through.
///
/// Neither `UpdatePolicy`, `UpdateService` nor `UpdateSystem` takes a `name` at all — each
/// resource is identified by the ARN that service minted rather than by what it is called — so
/// a changed `Name` on one of those three asks for a different resource and replaces it
/// ([`super::super::template::name_is_create_only`]). The two children's updates DO take a new
/// `name`, so renaming one of them is a modification of it.
fn update_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Policy => &[
            ("AvailabilitySlo", "availabilitySlo"),
            ("DataRecovery", "dataRecovery"),
            ("Description", "description"),
            ("MultiAz", "multiAz"),
            ("MultiRegion", "multiRegion"),
            ("SharingEnabled", "sharingEnabled"),
        ],
        Resource::Service => &[
            ("AssociatedSystems", "associatedSystems"),
            ("DependencyDiscovery", "dependencyDiscovery"),
            ("Description", "description"),
            ("DevOpsAgentConfiguration", "devOpsAgentConfiguration"),
            ("PermissionModel", "permissionModel"),
            ("PolicyArn", "policyArn"),
            ("Regions", "regions"),
            ("ReportConfiguration", "reportConfiguration"),
        ],
        Resource::ServiceFunction => &[
            ("Criticality", "criticality"),
            ("Description", "description"),
            ("Name", "name"),
        ],
        Resource::System => &[("Description", "description"), ("SharingEnabled", "sharingEnabled")],
        Resource::UserJourney => &[
            ("Description", "description"),
            ("Name", "name"),
            ("PolicyArn", "policyArn"),
        ],
    }
}

/// The scalar properties the owning service's own read reports back under the names the type
/// declares, for drift detection: the ones whose value the record carries as the declaration
/// states it.
fn reported_properties(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Policy => &[("Description", "description"), ("Name", "name")],
        Resource::Service => &[("Description", "description"), ("Name", "name")],
        Resource::ServiceFunction => &[
            ("Criticality", "criticality"),
            ("Description", "description"),
            ("Name", "name"),
        ],
        Resource::System => &[("Description", "description"), ("Name", "name")],
        Resource::UserJourney => &[("Description", "description"), ("Name", "name")],
    }
}

/// The members INSIDE a request whose values are NUMBERS on the wire, as a chain of members
/// from the request document down to the judged value.
///
/// A template states a value either in JSON's own spelling or as the TEXT a parameter reference
/// resolves to — `Ref` on a parameter answers that parameter's value, which a stack operation
/// carries as a string whatever the parameter's declared type — so each is read in the one
/// spelling the member takes ([`declared_number`]) before the request is sent. A value already
/// in that spelling is left exactly as it came, and so is one that is no number at all: the
/// owning operation's own validation is what refuses that, rather than this dropping it.
///
/// Source: the member's own target in that service's model — `AvailabilitySlo$target` is a
/// `Double` with `@range(min: 0, max: 100)`, and each recovery target an `Integer` with
/// `@range(min: 0)`.
const NUMERIC_MEMBER_PATHS: &[&[&str]] = &[
    &["availabilitySlo", "target"],
    &["dataRecovery", "timeBetweenBackupsInMinutes"],
    &["multiAz", "rpoInMinutes"],
    &["multiAz", "rtoInMinutes"],
    &["multiRegion", "rpoInMinutes"],
    &["multiRegion", "rtoInMinutes"],
];

/// The members of a request that are BOOLEANS on the wire, read the same way for the same
/// reason: `sharingEnabled` is a `Boolean` on every create and update that takes it.
const BOOLEAN_MEMBER_PATHS: &[&[&str]] = &[&["sharingEnabled"]];

/// Create the AWS Resilience Hub resource a declaration of one of the five types asks for, so
/// a client that deployed the stack reads it back through that service's own reads.
///
/// The declaration IS the request ([`create_members`]), re-cased member by member at every
/// level, with the declared tags beside the ones CloudFormation gives the resource
/// ([`tags_of`]) as the `TagMap` each create of a taggable resource takes.
///
/// The identity is that service's: the ARN or the identifier it answered becomes this
/// resource's physical id — joined with the parent its declaration states, for the two children
/// every call on which binds that parent — and the values the type publishes are read off that
/// same answer rather than computed here.
pub(super) async fn create_resiliencehubv2_resource(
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
    copy_structured(&properties, create_members(resource_kind), &mut request)?;
    carried_as(&mut request);
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &resource.physical_resource_id,
            CLIENT_TOKEN_CHARS,
        )),
    );
    if takes_tags(resource_kind) {
        let tags = tags_of(&resource.properties, propagated);
        if !tags.is_empty() {
            request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
        }
    }
    let answered = call_resiliencehubv2(
        ctx,
        region,
        create_operation(resource_kind),
        "POST",
        create_uri(resource_kind),
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(record) = answered.get(record_member(resource_kind)).cloned() else {
        return Err(answered_without(
            resource_kind,
            record_member(resource_kind),
        ));
    };
    let Some(identity) = reported_text(&record, identity_member(resource_kind)) else {
        // There would be no handle a client could call that service with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        return Err(answered_without(
            resource_kind,
            identity_member(resource_kind),
        ));
    };
    let physical_resource_id = match parent_property(resource_kind) {
        // A child is addressed by the parent its declaration states BESIDE the identifier that
        // service minted, so the identity the stack publishes is the pair.
        Some(property) => template::composite_identity_pair(
            &properties
                .get(property)
                .and_then(scalar_text)
                .unwrap_or_default(),
            &identity,
        ),
        None => identity,
    };
    Ok(Created {
        physical_resource_id: Some(physical_resource_id),
        attributes: reported_attributes(&record, attribute_members(resource_kind)),
    })
}

/// Apply a changed declaration to the resource the stack created, through that type's own
/// `Update…` — the one call of that service that reconfigures a resource that exists.
///
/// The members each update takes are [`update_members`]'s, addressed by the identity the stack
/// published. A taggable resource's tags travel separately
/// ([`retag_resiliencehubv2_resource`]), each update of this family carrying none.
pub(super) async fn update_resiliencehubv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_structured(&properties, update_members(resource_kind), &mut request)?;
    carried_as(&mut request);
    address(resource_kind, &resource.physical_resource_id, &mut request);
    let answered = call_resiliencehubv2(
        ctx,
        region,
        update_operation(resource_kind),
        "POST",
        update_uri(resource_kind),
        Some(&Value::Object(request)),
    )
    .await?;
    // The resource keeps the identity that service minted, so the attributes the type
    // publishes are taken from what that service reports rather than assumed unchanged.
    Ok(Created::attributes(
        answered
            .get(record_member(resource_kind))
            .map(|record| reported_attributes(record, attribute_members(resource_kind)))
            .unwrap_or_default(),
    ))
}

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all. A resource that takes no tags
/// (a service function, a user journey) has none to reconcile, and neither has one that
/// service no longer holds.
pub(super) async fn retag_resiliencehubv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if !takes_tags(resource_kind) {
        return Ok(());
    }
    let uri = format!(
        "{TAGS_URI}/{}",
        percent_encoded(&resource.physical_resource_id)
    );
    let answered = match call_resiliencehubv2(
        ctx,
        region,
        LIST_TAGS_FOR_RESOURCE,
        "GET",
        &uri,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == RESILIENCEHUBV2_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        call_resiliencehubv2(
            ctx,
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
        call_resiliencehubv2(
            ctx,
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

/// Delete the resource a stack created, addressed by the identity the stack published — the
/// ARN that service minted, or the parent and the minted identifier a child's pair carries.
///
/// One that service no longer holds (`ResourceNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own identifier) is already in the state the delete
/// asks for.
pub(super) async fn delete_resiliencehubv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    address(resource_kind, physical_resource_id, &mut request);
    match call_resiliencehubv2(
        ctx,
        region,
        delete_operation(resource_kind),
        "POST",
        delete_uri(resource_kind),
        Some(&Value::Object(request)),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESILIENCEHUBV2_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as that service reports it, for drift detection: its own read
/// of the resource this physical id names. One it no longer holds
/// (`ResourceNotFoundException`, judged on the CODE) was deleted, which is what `None` reports.
pub(super) async fn describe_resiliencehubv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_resiliencehubv2_resource(ctx, region, resource_kind, physical_resource_id)
            .await?
            .map(|record| {
                reported_as_properties(&record, reported_properties(resource_kind))
            }),
    )
}

/// Which of the five a resource type is, or `None` for a type that is none of them — which is
/// what leaves every other type to the answer [`super::provisioner_for`] already gave it.
pub(super) fn resiliencehubv2_provisioner_for(resource_type: &str) -> Option<Resource> {
    match resource_type {
        RESILIENCEHUBV2_POLICY => Some(Resource::Policy),
        RESILIENCEHUBV2_SERVICE => Some(Resource::Service),
        RESILIENCEHUBV2_SERVICE_FUNCTION => Some(Resource::ServiceFunction),
        RESILIENCEHUBV2_SYSTEM => Some(Resource::System),
        RESILIENCEHUBV2_USER_JOURNEY => Some(Resource::UserJourney),
        _ => None,
    }
}

/// The record that service holds under this physical id, or `None` when it holds none.
///
/// A policy, a service and a system each have a read of their own, addressed by the ARN in the
/// `@httpQuery` member that read declares. A SERVICE FUNCTION has no read of its own at all —
/// that service publishes `ListServiceFunctions` over a service — so the one the pair names is
/// picked out of that listing; a USER JOURNEY is read by the pair its own `GetUserJourney`
/// takes.
async fn read_resiliencehubv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (operation, uri) = match resource_kind {
        Resource::Policy => (
            GET_POLICY,
            format!(
                "{GET_POLICY_URI}?{POLICY_ARN_MEMBER}={}",
                percent_encoded(physical_resource_id)
            ),
        ),
        Resource::Service => (
            GET_SERVICE,
            format!(
                "{GET_SERVICE_URI}?{SERVICE_ARN_MEMBER}={}",
                percent_encoded(physical_resource_id)
            ),
        ),
        Resource::System => (
            GET_SYSTEM,
            format!(
                "{GET_SYSTEM_URI}?{SYSTEM_ARN_MEMBER}={}",
                percent_encoded(physical_resource_id)
            ),
        ),
        Resource::ServiceFunction => {
            let Some((service_arn, function_id)) =
                template::composite_identity_pair_parts(physical_resource_id)
            else {
                return Ok(None);
            };
            let answered = match call_resiliencehubv2(
                ctx,
                region,
                LIST_SERVICE_FUNCTIONS,
                "GET",
                &format!(
                    "{LIST_SERVICE_FUNCTIONS_URI}?{SERVICE_ARN_MEMBER}={}",
                    percent_encoded(service_arn)
                ),
                None,
            )
            .await
            {
                Ok(answered) => answered,
                Err(refusal) if refusal.code == RESILIENCEHUBV2_RESOURCE_NOT_FOUND => {
                    return Ok(None)
                }
                Err(refusal) => return Err(refusal),
            };
            return Ok(answered
                .get(SERVICE_FUNCTIONS_MEMBER)
                .and_then(Value::as_array)
                .and_then(|functions| {
                    functions
                        .iter()
                        .find(|function| {
                            reported_text(function, SERVICE_FUNCTION_ID_MEMBER).as_deref()
                                == Some(function_id)
                        })
                        .cloned()
                }));
        }
        Resource::UserJourney => {
            let Some((system_arn, journey_id)) =
                template::composite_identity_pair_parts(physical_resource_id)
            else {
                return Ok(None);
            };
            (
                GET_USER_JOURNEY,
                format!(
                    "{GET_USER_JOURNEY_URI}?{SYSTEM_ARN_MEMBER}={}&{USER_JOURNEY_ID_MEMBER}={}",
                    percent_encoded(system_arn),
                    percent_encoded(journey_id)
                ),
            )
        }
    };
    match call_resiliencehubv2(ctx, region, operation, "GET", &uri, None).await {
        Ok(answered) => Ok(answered.get(record_member(resource_kind)).cloned()),
        Err(refusal) if refusal.code == RESILIENCEHUBV2_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Put the members the request ADDRESSES the resource by into it: the ARN that service minted,
/// or — for a child, whose every call binds the parent beside the child's own identifier — the
/// two halves of the pair the stack published.
fn address(resource_kind: Resource, physical_resource_id: &str, request: &mut Map<String, Value>) {
    match resource_kind {
        Resource::Policy => {
            request.insert(
                POLICY_ARN_MEMBER.to_string(),
                Value::String(physical_resource_id.to_string()),
            );
        }
        Resource::Service => {
            request.insert(
                SERVICE_ARN_MEMBER.to_string(),
                Value::String(physical_resource_id.to_string()),
            );
        }
        Resource::System => {
            request.insert(
                SYSTEM_ARN_MEMBER.to_string(),
                Value::String(physical_resource_id.to_string()),
            );
        }
        Resource::ServiceFunction | Resource::UserJourney => {
            let (parent, child) = template::composite_identity_pair_parts(physical_resource_id)
                .unwrap_or((physical_resource_id, ""));
            let (parent_member, child_member) = if resource_kind == Resource::ServiceFunction {
                (SERVICE_ARN_MEMBER, SERVICE_FUNCTION_ID_MEMBER)
            } else {
                (SYSTEM_ARN_MEMBER, USER_JOURNEY_ID_MEMBER)
            };
            request.insert(
                parent_member.to_string(),
                Value::String(parent.to_string()),
            );
            request.insert(child_member.to_string(), Value::String(child.to_string()));
        }
    }
}

/// Copy the members `pairs` names out of `properties` into `request`, each under the member
/// name the pair gives and with every member name INSIDE the value re-cased the same way
/// ([`camel_cased`]).
///
/// A structured property of one of these types is the modelled structure of the same name with
/// each member's initial lower-cased, at every level, so one walk serves them all; a scalar
/// property is carried exactly as it came.
fn copy_structured(
    properties: &Map<String, Value>,
    pairs: &[(&str, &str)],
    request: &mut Map<String, Value>,
) -> Result<(), Refusal> {
    for (property, member) in pairs {
        let Some(value) = properties.get(*property) else {
            continue;
        };
        request.insert((*member).to_string(), camel_cased(value, 0)?);
    }
    Ok(())
}

/// Put the numeric and boolean members of the request into the spelling the wire takes them in
/// ([`NUMERIC_MEMBER_PATHS`], [`BOOLEAN_MEMBER_PATHS`]).
fn carried_as(request: &mut Map<String, Value>) {
    for path in NUMERIC_MEMBER_PATHS {
        convert_at(request, path, declared_number);
    }
    for path in BOOLEAN_MEMBER_PATHS {
        convert_at(request, path, declared_boolean);
    }
}

/// Replace the value at `path` inside `request` with what `converted` makes of it, where that
/// chain of members leads to a value at all and the conversion answers one.
fn convert_at(
    request: &mut Map<String, Value>,
    path: &[&str],
    converted: fn(&Value) -> Option<Value>,
) {
    let Some((last, leading)) = path.split_last() else {
        return;
    };
    let mut members = request;
    for step in leading {
        members = match members.get_mut(*step).and_then(Value::as_object_mut) {
            Some(nested) => nested,
            None => return,
        };
    }
    let Some(value) = members.get(*last).and_then(converted) else {
        return;
    };
    members.insert((*last).to_string(), value);
}

/// A declared boolean in either spelling a template gives one: JSON's own, or the text a
/// template resolves a parameter reference to ("true"/"false", case-insensitively, which is
/// how CloudFormation spells a `Boolean` parameter's value). A value that is neither is left
/// to the owning operation's own validation.
fn declared_boolean(value: &Value) -> Option<Value> {
    match value {
        Value::Bool(_) => Some(value.clone()),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        },
        _ => None,
    }
}

/// Call one operation of that service on the `restJson1` wire its model declares, naming the
/// operation so a refusal is reported the way that service's own SDK raises it.
async fn call_resiliencehubv2(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        RESILIENCEHUBV2_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

/// Whether a resource of this type carries TAGS: a policy, a service and a system each take a
/// `TagMap` on their create and are reachable through that service's tagging surface by the
/// ARN they publish; the two children carry no tags at all.
fn takes_tags(resource_kind: Resource) -> bool {
    matches!(
        resource_kind,
        Resource::Policy | Resource::Service | Resource::System
    )
}

/// The property a CHILD of this family states its parent in, or `None` for the three resources
/// whose identity is an ARN of their own.
fn parent_property(resource_kind: Resource) -> Option<&'static str> {
    match resource_kind {
        Resource::ServiceFunction => Some(RESILIENCEHUBV2_SERVICE_ARN_PROPERTY),
        Resource::UserJourney => Some(RESILIENCEHUBV2_SYSTEM_IDENTIFIER_PROPERTY),
        _ => None,
    }
}

/// The member an answer of this family nests the record under.
fn record_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => POLICY_MEMBER,
        Resource::Service => SERVICE_MEMBER,
        Resource::ServiceFunction => SERVICE_FUNCTION_MEMBER,
        Resource::System => SYSTEM_MEMBER,
        Resource::UserJourney => USER_JOURNEY_MEMBER,
    }
}

/// The member of that record carrying the identity every later call on the resource takes.
fn identity_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => POLICY_ARN_MEMBER,
        Resource::Service => SERVICE_ARN_MEMBER,
        Resource::ServiceFunction => SERVICE_FUNCTION_ID_MEMBER,
        Resource::System => SYSTEM_ARN_MEMBER,
        Resource::UserJourney => USER_JOURNEY_ID_MEMBER,
    }
}

/// The attributes the type publishes, each read off that service's own record of the resource.
fn attribute_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Policy => &[(RESILIENCEHUBV2_POLICY_ARN_ATTRIBUTE, POLICY_ARN_MEMBER)],
        Resource::Service => &[(RESILIENCEHUBV2_SERVICE_ARN_ATTRIBUTE, SERVICE_ARN_MEMBER)],
        Resource::ServiceFunction => &[(
            RESILIENCEHUBV2_SERVICE_FUNCTION_ID_ATTRIBUTE,
            SERVICE_FUNCTION_ID_MEMBER,
        )],
        Resource::System => &[
            (RESILIENCEHUBV2_SYSTEM_ARN_ATTRIBUTE, SYSTEM_ARN_MEMBER),
            (RESILIENCEHUBV2_SYSTEM_ID_ATTRIBUTE, SYSTEM_ID_MEMBER),
        ],
        Resource::UserJourney => &[(
            RESILIENCEHUBV2_USER_JOURNEY_ID_ATTRIBUTE,
            USER_JOURNEY_ID_MEMBER,
        )],
    }
}

/// The operation and the URI each of the three lifecycle calls of a type is bound to.
fn create_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => CREATE_POLICY,
        Resource::Service => CREATE_SERVICE,
        Resource::ServiceFunction => CREATE_SERVICE_FUNCTION,
        Resource::System => CREATE_SYSTEM,
        Resource::UserJourney => CREATE_USER_JOURNEY,
    }
}

fn create_uri(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => CREATE_POLICY_URI,
        Resource::Service => CREATE_SERVICE_URI,
        Resource::ServiceFunction => CREATE_SERVICE_FUNCTION_URI,
        Resource::System => CREATE_SYSTEM_URI,
        Resource::UserJourney => CREATE_USER_JOURNEY_URI,
    }
}

fn update_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => UPDATE_POLICY,
        Resource::Service => UPDATE_SERVICE,
        Resource::ServiceFunction => UPDATE_SERVICE_FUNCTION,
        Resource::System => UPDATE_SYSTEM,
        Resource::UserJourney => UPDATE_USER_JOURNEY,
    }
}

fn update_uri(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => UPDATE_POLICY_URI,
        Resource::Service => UPDATE_SERVICE_URI,
        Resource::ServiceFunction => UPDATE_SERVICE_FUNCTION_URI,
        Resource::System => UPDATE_SYSTEM_URI,
        Resource::UserJourney => UPDATE_USER_JOURNEY_URI,
    }
}

fn delete_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => DELETE_POLICY,
        Resource::Service => DELETE_SERVICE,
        Resource::ServiceFunction => DELETE_SERVICE_FUNCTION,
        Resource::System => DELETE_SYSTEM,
        Resource::UserJourney => DELETE_USER_JOURNEY,
    }
}

fn delete_uri(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Policy => DELETE_POLICY_URI,
        Resource::Service => DELETE_SERVICE_URI,
        Resource::ServiceFunction => DELETE_SERVICE_FUNCTION_URI,
        Resource::System => DELETE_SYSTEM_URI,
        Resource::UserJourney => DELETE_USER_JOURNEY_URI,
    }
}

/// The failure for a create that answered without the member the stack has to publish: there
/// would be no handle a client could call that service with, so the resource FAILED rather
/// than having been created.
fn answered_without(resource_kind: Resource, member: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the AWS Resilience Hub control plane answered a created {} without a {member}",
            record_member(resource_kind)
        ),
    }
}
