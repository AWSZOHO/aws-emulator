// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon Inspector's own control plane: the finding FILTER
//! an `AWS::InspectorV2::Filter` declares and the code-security SCAN CONFIGURATION an
//! `AWS::InspectorV2::CodeSecurityScanConfiguration` declares, each created in Amazon Inspector
//! itself, read back through that service's own reads and removed by its own delete.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`, because both
//! identities are AMAZON INSPECTOR's rather than anything a naming rule could compute: neither
//! create takes an identifier at all — a declaration states the filter's name, criteria and
//! action, or the configuration's name, level and settings — and each answers the ARN that
//! service minted, whose last segment is an identifier of its own (`FilterArn`'s
//! `owner/<owner>/filter/<id>`, and `ScanConfigurationArn`'s
//! `^arn:(aws[a-zA-Z-]*)?:inspector2:…:owner/(\d{12}|o-[a-z0-9]{10,32})/codesecurity-configuration/[a-f0-9-]{36}$`).
//! That ARN is what each type's `Ref` returns, what its one read-only property carries and the
//! handle every later Amazon Inspector call on the resource takes, so it is read off the
//! create's own answer and becomes the resource's physical id
//! ([`super::template::identity_is_service_assigned`] names both types).
//!
//! The namespace segment of both type names is `InspectorV2`, as the "AWS resource and property
//! types reference" publishes them — not the `Inspector2` of that model's own
//! `awsService.cloudFormationName` — because the type is what a TEMPLATE spells, which is the
//! same reading [`super::super::resource_types`] records for every other entry of its
//! catalogue.
//!
//! There is no UPDATE arm for either type yet, so a changed declaration is reported as NOT
//! APPLIED ([`super::in_place_changes::Provisioner::update`]'s `Ok(None)`) rather than as a
//! change nothing made: Amazon Inspector's own `UpdateFilter` and
//! `UpdateCodeSecurityScanConfiguration` each take only part of what their type declares (the
//! second takes the `configuration` alone), so applying one arm's worth of a changed
//! declaration would report the rest of it as applied too.

use super::*;

/// The `AWS::<Namespace>::<Resource>` type of an AMAZON INSPECTOR FINDING FILTER: the filter
/// that service's own `CreateFilter` records, which "when the filter action is set to SUPPRESS
/// … creates a suppression rule". "Ref returns the ARN of the filter", which is also the one
/// read-only value the type publishes and the `arn` every later call on a filter takes.
pub(in crate::state) const INSPECTORV2_FILTER: &str = "AWS::InspectorV2::Filter";

/// The `AWS::<Namespace>::<Resource>` type of an AMAZON INSPECTOR CODE SECURITY SCAN
/// CONFIGURATION: the configuration that service's own `CreateCodeSecurityScanConfiguration`
/// records, which says at which level, with which rule-set categories and on which schedule
/// code security scans run. Its `Ref` returns the `scanConfigurationArn` that create answers,
/// which is also the one read-only value the type publishes and the handle
/// `GetCodeSecurityScanConfiguration`, `UpdateCodeSecurityScanConfiguration` and
/// `DeleteCodeSecurityScanConfiguration` each address one by.
pub(in crate::state) const INSPECTORV2_CODE_SECURITY_SCAN_CONFIGURATION: &str =
    "AWS::InspectorV2::CodeSecurityScanConfiguration";

/// Amazon Inspector's signing name, from its own model (`sigv4Name: inspector2`, which is also
/// its `awsService.arnNamespace`). It speaks `restJson1`, so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
pub(super) const INSPECTOR2_SIGNING_NAME: &str = "inspector2";

/// The URI bindings of the Amazon Inspector calls these arms make
/// (`smithy_query(operation="CreateFilter,DeleteFilter,ListFilters,\
/// CreateCodeSecurityScanConfiguration,GetCodeSecurityScanConfiguration,\
/// DeleteCodeSecurityScanConfiguration")` on that service's model): every one of them is a
/// `POST` on the collection's own action path.
const CREATE_FILTER_URI: &str = "/filters/create";
const DELETE_FILTER_URI: &str = "/filters/delete";
const LIST_FILTERS_URI: &str = "/filters/list";
const CREATE_SCAN_CONFIGURATION_URI: &str = "/codesecurity/scan-configuration/create";
const GET_SCAN_CONFIGURATION_URI: &str = "/codesecurity/scan-configuration/get";
const DELETE_SCAN_CONFIGURATION_URI: &str = "/codesecurity/scan-configuration/delete";

/// The operations these arms call, as Amazon Inspector's own model names them.
const CREATE_FILTER: &str = "CreateFilter";
const DELETE_FILTER: &str = "DeleteFilter";
const LIST_FILTERS: &str = "ListFilters";
const CREATE_SCAN_CONFIGURATION: &str = "CreateCodeSecurityScanConfiguration";
const GET_SCAN_CONFIGURATION: &str = "GetCodeSecurityScanConfiguration";
const DELETE_SCAN_CONFIGURATION: &str = "DeleteCodeSecurityScanConfiguration";

/// The error code Amazon Inspector answers for a resource it does not hold — the modelled 404
/// of its reads and deletes — judged on the CODE and never on a message carrying the request's
/// own values.
const INSPECTOR2_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member both creates take their tag map as (`TagMap`), and the member a filter's create
/// answers the ARN it drew in (`CreateFilterResponse$arn`, which is also
/// `DeleteFilterRequest$arn` and the member every listed `Filter` carries its own ARN in).
const TAGS_MEMBER: &str = "tags";
const FILTER_ARN_MEMBER: &str = "arn";

/// The member the scan configuration's create answers the ARN it minted in, which is also the
/// one member its get and its delete take (`scanConfigurationArn`).
const SCAN_CONFIGURATION_ARN_MEMBER: &str = "scanConfigurationArn";

/// The member `ListFilters` narrows on the filters asked about by (`arns`), and the member it
/// answers the matching filters in (`filters`).
const FILTER_ARNS_MEMBER: &str = "arns";
const FILTERS_MEMBER: &str = "filters";

/// The one read-only value `AWS::InspectorV2::Filter` publishes — the ARN Amazon Inspector drew
/// for the filter — under the name the type publishes it as.
const FILTER_ARN_ATTRIBUTE: &str = "Arn";

/// The one read-only value `AWS::InspectorV2::CodeSecurityScanConfiguration` publishes, under
/// the name the type publishes it as: the `ScanConfigurationArn` that service minted, which is
/// also the type's primary identifier.
const SCAN_CONFIGURATION_ARN_ATTRIBUTE: &str = "ScanConfigurationArn";

/// The declared properties of `AWS::InspectorV2::Filter` these arms apply, each as the member
/// `CreateFilter` takes it: the filter's `Name`, its `Description`, the `FilterCriteria` it
/// matches findings by and the `FilterAction` it applies to them.
///
/// `Tags` is applied too, as the tag map that create takes, and is named here so a declaration
/// carrying it is not refused as unmapped. A property outside this set is refused
/// ([`refuse_unmapped_properties`]) rather than reported as applied by nothing.
const FILTER_PROPERTIES: &[&str] = &[
    "Description",
    "FilterAction",
    "FilterCriteria",
    "Name",
    "Tags",
];

/// The scalar properties of that type and the members they travel as: every one of them is the
/// property with its initial letter lower-cased, but for the ACTION, which the API carries as
/// its own `action` member ("Defines the action that is to be applied to the findings that
/// match the filter") while the type publishes it as `FilterAction`.
const FILTER_SCALAR_MEMBERS: &[(&str, &str)] = &[
    ("Description", "description"),
    ("FilterAction", "action"),
    ("Name", "name"),
];

/// The property carrying the criteria a filter matches findings by, and the member
/// `CreateFilter` takes it as.
const FILTER_CRITERIA_PROPERTY: &str = "FilterCriteria";
const FILTER_CRITERIA_MEMBER: &str = "filterCriteria";

/// The declared properties of `AWS::InspectorV2::CodeSecurityScanConfiguration` these arms
/// apply, each as the member `CreateCodeSecurityScanConfiguration` takes it: the
/// configuration's `Name`, the `Level` it applies at, the `Configuration` of the scans
/// themselves and the `ScopeSettings` that decide which repositories are in scope — plus the
/// `Tags`, applied as that create's own tag map.
const SCAN_CONFIGURATION_PROPERTIES: &[&str] = &[
    "Configuration",
    "Level",
    "Name",
    "ScopeSettings",
    "Tags",
];

/// The scalar properties of that type and the members they travel as, each the property with
/// its initial letter lower-cased.
const SCAN_CONFIGURATION_SCALAR_MEMBERS: &[(&str, &str)] = &[("Level", "level"), ("Name", "name")];

/// The two STRUCTURED properties of that type and the members they travel as, each the property
/// with its initial letter lower-cased.
const SCAN_CONFIGURATION_STRUCTURES: &[(&str, &str)] = &[
    ("Configuration", "configuration"),
    ("ScopeSettings", "scopeSettings"),
];

/// Create the finding filter an `AWS::InspectorV2::Filter` declares, so a client that deployed
/// the stack finds the filter in Amazon Inspector's own `ListFilters` — and can call
/// `UpdateFilter`, `DeleteFilter` or `ListTagsForResource` with the ARN the stack published —
/// rather than reading nothing back for it.
///
/// The filter is recorded in the service that OWNS it, so everything about it is that service's
/// to decide: a name or a description outside its modelled bounds, a criteria document it will
/// not take and the filter quota of the account are all its refusals, which fail the resource
/// and roll the stack back rather than publishing an ARN for a filter nothing holds.
///
/// The declared properties ARE the create's members once their initials are lower-cased
/// ([`FILTER_SCALAR_MEMBERS`] names the one exception), and the criteria document is the same
/// re-casing applied through the structure ([`lower_camel_members`]): the type publishes each
/// member of `FilterCriteria` and of the filters inside it as the API's own member with an
/// upper-cased initial, so `{Title: [{Comparison, Value}]}` is `{title: [{comparison, value}]}`.
pub(super) async fn create_inspectorv2_filter(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, FILTER_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, FILTER_SCALAR_MEMBERS, &mut request);
    if let Some(criteria) = properties.get(FILTER_CRITERIA_PROPERTY) {
        request.insert(
            FILTER_CRITERIA_MEMBER.to_string(),
            lower_camel_members(criteria, 0)?,
        );
    }
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        INSPECTOR2_SIGNING_NAME,
        region,
        CREATE_FILTER,
        "POST",
        CREATE_FILTER_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let arn = answered_arn(&answered, FILTER_ARN_MEMBER, CREATE_FILTER)?;
    let mut attributes = BTreeMap::new();
    attributes.insert(FILTER_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Create the code security scan configuration an
/// `AWS::InspectorV2::CodeSecurityScanConfiguration` declares, so a client that deployed the
/// stack reads it back through Amazon Inspector's own `GetCodeSecurityScanConfiguration` and
/// `ListCodeSecurityScanConfigurations` by the ARN the stack published.
///
/// Both structured properties travel as the members of the same name with their initials
/// lower-cased, their own members re-cased the same way through the structure
/// ([`lower_camel_members`]) — and a configuration that switches no scan mode on at all is that
/// service's own refusal, which fails the resource rather than recording a configuration
/// nothing would ever scan under.
pub(super) async fn create_inspectorv2_scan_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, SCAN_CONFIGURATION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, SCAN_CONFIGURATION_SCALAR_MEMBERS, &mut request);
    for (property, member) in SCAN_CONFIGURATION_STRUCTURES {
        if let Some(declared) = properties.get(*property) {
            request.insert((*member).to_string(), lower_camel_members(declared, 0)?);
        }
    }
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        INSPECTOR2_SIGNING_NAME,
        region,
        CREATE_SCAN_CONFIGURATION,
        "POST",
        CREATE_SCAN_CONFIGURATION_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let arn = answered_arn(
        &answered,
        SCAN_CONFIGURATION_ARN_MEMBER,
        CREATE_SCAN_CONFIGURATION,
    )?;
    let mut attributes = BTreeMap::new();
    attributes.insert(SCAN_CONFIGURATION_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Delete the filter a stack created, by the ARN it was created under — this resource's
/// physical id.
///
/// `DeleteFilter`'s whole postcondition is that no filter is stored under that ARN, so a filter
/// Amazon Inspector no longer holds is already in the state the delete asks for; its modelled
/// 404 is read the same way, on the CODE alone.
pub(super) async fn delete_inspectorv2_filter(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    removed(
        call_rest_json_named(
            ctx,
            INSPECTOR2_SIGNING_NAME,
            region,
            DELETE_FILTER,
            "POST",
            DELETE_FILTER_URI,
            Some(&addressed_by(FILTER_ARN_MEMBER, physical_resource_id)),
        )
        .await,
    )
}

/// Delete the scan configuration a stack created, by the ARN it was created under — this
/// resource's physical id. One Amazon Inspector no longer holds (its modelled 404) is already
/// in the state the delete asks for.
pub(super) async fn delete_inspectorv2_scan_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    removed(
        call_rest_json_named(
            ctx,
            INSPECTOR2_SIGNING_NAME,
            region,
            DELETE_SCAN_CONFIGURATION,
            "POST",
            DELETE_SCAN_CONFIGURATION_URI,
            Some(&addressed_by(
                SCAN_CONFIGURATION_ARN_MEMBER,
                physical_resource_id,
            )),
        )
        .await,
    )
}

/// The filter's configuration as Amazon Inspector reports it, for drift detection.
///
/// That service publishes no read of ONE filter: `ListFilters` is the operation that reports
/// one, narrowed here to the single ARN that is this resource's physical id — the `arns` member
/// that operation takes — so exactly the filter asked about is read rather than a page of the
/// account's. A filter it reports nothing for was deleted, which for a READ is what
/// [`Provisioner::actual_configuration`] reports as `DELETED`.
///
/// What is reported is the SCALAR configuration the filter carries under the names this type
/// declares; the criteria document is a structure, which is the position every arm whose
/// property is not a scalar is in ([`super::drift`]), and the `Tags` are read through that
/// service's own tag read rather than compared against a set this one cannot see.
pub(super) async fn describe_inspectorv2_filter(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        FILTER_ARNS_MEMBER.to_string(),
        Value::Array(vec![Value::String(physical_resource_id.to_string())]),
    );
    let answered = call_rest_json_named(
        ctx,
        INSPECTOR2_SIGNING_NAME,
        region,
        LIST_FILTERS,
        "POST",
        LIST_FILTERS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(reported) = answered
        .get(FILTERS_MEMBER)
        .and_then(Value::as_array)
        .and_then(|filters| {
            filters.iter().find(|filter| {
                reported_text(filter, FILTER_ARN_MEMBER).as_deref() == Some(physical_resource_id)
            })
        })
    else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        reported,
        &[
            ("Name", "name"),
            ("Description", "description"),
            ("FilterAction", "action"),
        ],
    )))
}

/// The scan configuration as Amazon Inspector reports it, for drift detection: that service's
/// own `GetCodeSecurityScanConfiguration` by the ARN that is this resource's physical id. A
/// configuration it no longer holds answers its modelled 404, which is the `DELETED` drift
/// status.
///
/// The members reported under the names this type declares are the configuration's name and the
/// level it applies at; its `Configuration` and `ScopeSettings` are structures and its `Tags` a
/// map, which is the position every arm whose property is not a scalar is in.
pub(super) async fn describe_inspectorv2_scan_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        INSPECTOR2_SIGNING_NAME,
        region,
        GET_SCAN_CONFIGURATION,
        "POST",
        GET_SCAN_CONFIGURATION_URI,
        Some(&addressed_by(
            SCAN_CONFIGURATION_ARN_MEMBER,
            physical_resource_id,
        )),
    )
    .await
    {
        Ok(answered) => Ok(Some(reported_as_properties(
            &answered,
            &[("Name", "name"), ("Level", "level")],
        ))),
        Err(refusal) if refusal.code == INSPECTOR2_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The declared property document of one resource as a map, or an empty one for a declaration
/// that states no properties at all.
fn declared_properties(resource: &StoredResource) -> Map<String, Value> {
    resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new)
}

/// Add the tags this resource carries to `request` as the `TagMap` both creates take, where it
/// carries any at all: that member's own map is empty for a resource with no tags, and a member
/// carrying an empty map says nothing the absent member does not.
fn insert_tags(
    request: &mut Map<String, Value>,
    resource: &StoredResource,
    propagated: &[(String, String)],
) {
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
}

/// The request a call on ONE Amazon Inspector resource is addressed by: the member that call
/// takes the resource's ARN as, carrying the ARN that service minted.
fn addressed_by(member: &str, arn: &str) -> Value {
    let mut request = Map::new();
    request.insert(member.to_string(), Value::String(arn.to_string()));
    Value::Object(request)
}

/// The ARN a create answered, or a failure for an answer that carried none.
///
/// A create that answered 2xx without the ARN its output models leaves nothing addressing the
/// resource and nothing for the stack to publish, so it is reported as a FAILED create rather
/// than recorded as a resource with a physical id this module invented.
fn answered_arn(answered: &Value, member: &str, operation: &str) -> Result<String, Refusal> {
    match reported_text(answered, member) {
        Some(arn) if !arn.is_empty() => Ok(arn),
        _ => Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{operation} answered no {member}"),
        }),
    }
}

/// What a delete reports: its own success, or the success a resource the owning service no
/// longer holds already is ([`INSPECTOR2_RESOURCE_NOT_FOUND`], judged on the CODE alone).
fn removed(answered: Result<Value, Refusal>) -> Result<(), Refusal> {
    match answered {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == INSPECTOR2_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}
