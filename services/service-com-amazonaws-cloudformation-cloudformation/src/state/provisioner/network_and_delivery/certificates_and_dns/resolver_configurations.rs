// SPDX-License-Identifier: CC0-1.0

//! The provisioning arms of the Route 53 Resolver types that are CONFIGURATIONS rather than
//! endpoints, rules or firewall objects: the query-logging configuration and the association
//! that puts a VPC under one, the two per-VPC behaviour settings, and the Resolver that runs
//! on an Outpost.
//!
//! Each one's properties ARE its call's own members, spelled identically on both sides, so
//! every arm here carries the evaluated declaration through ([`resolver_request`]) exactly as
//! the endpoint, rule and firewall arms of [`super`] do, with the `CreatorRequestId` added
//! where the call models one. Each one's identity is Route 53 Resolver's OWN to mint — the
//! `Id` its answer carries — so what the stack reports for the resource is the id that
//! service answered with and the reads below resolve it there.
//!
//! Two of the five are not resources a create mints at all. A VPC has exactly ONE
//! autodefined-reverse setting and exactly one DNSSEC validation setting, which
//! `UpdateResolverConfig` and `UpdateResolverDnssecConfig` MOVE and `GetResolverConfig` and
//! `GetResolverDnssecConfig` report; so a declaration of one of those types is that move, and
//! taking the resource away puts the setting back where the service's own documentation says
//! it stands without one — autodefined reverse "is enabled by default"
//! (`UpdateResolverConfig$AutodefinedReverseFlag`), and DNSSEC validation is what the DNSSEC
//! resource turns on, so its removal disables it again.
//!
//! ## How each read reports a resource that is GONE
//!
//! One rule per call, taken from what that call ANSWERS. Four of the reads REFUSE an identifier
//! Route 53 Resolver holds nothing under (`ResourceNotFoundException`), so the refusal is what
//! says the resource is gone, and an answer that merely omits the output member is a resource
//! reported with no comparable property — the empty document, which is evidence of nothing
//! either way. `GetOutpostResolver` is the one that does NOT refuse: it SUCCEEDS carrying no
//! `OutpostResolver` member, the absence of the member being what reports the absence of the
//! Resolver, so that arm alone reads a missing member as the resource being gone
//! ([`describe_outpost_resolver`]). The two per-VPC settings report no absence at all — every
//! VPC of the account has a configuration — so their reads report the setting in force.

use super::*;

/// The `Fn::GetAtt` attributes `AWS::Route53Resolver::ResolverQueryLoggingConfig` publishes,
/// paired with the member of the reported `ResolverQueryLogConfig` each is read off: that
/// type's attributes are the reported configuration's own members, spelled identically.
///
/// Source: the type's "Return values" section of the AWS resource and property types
/// reference, read against `smithy_query(query="shape", shape="ResolverQueryLogConfig")`.
pub(crate) const QUERY_LOGGING_CONFIG_ATTRIBUTES: &[(&str, &str)] = &[
    ("Arn", "Arn"),
    ("AssociationCount", "AssociationCount"),
    ("CreationTime", "CreationTime"),
    ("CreatorRequestId", "CreatorRequestId"),
    ("Id", "Id"),
    ("OwnerId", "OwnerId"),
    ("ShareStatus", "ShareStatus"),
    ("Status", "Status"),
];

/// The attributes `AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation` publishes,
/// read off the reported `ResolverQueryLogConfigAssociation` the same way.
pub(crate) const QUERY_LOGGING_ASSOCIATION_ATTRIBUTES: &[(&str, &str)] = &[
    ("CreationTime", "CreationTime"),
    ("Error", "Error"),
    ("ErrorMessage", "ErrorMessage"),
    ("Id", "Id"),
    ("Status", "Status"),
];

/// The attributes `AWS::Route53Resolver::ResolverConfig` publishes, read off the reported
/// `ResolverConfig`.
pub(crate) const RESOLVER_CONFIG_ATTRIBUTES: &[(&str, &str)] = &[
    ("AutodefinedReverse", "AutodefinedReverse"),
    ("Id", "Id"),
    ("OwnerId", "OwnerId"),
];

/// The attributes `AWS::Route53Resolver::ResolverDNSSECConfig` publishes, read off the
/// reported `ResolverDNSSECConfig`.
pub(crate) const DNSSEC_CONFIG_ATTRIBUTES: &[(&str, &str)] = &[
    ("Id", "Id"),
    ("OwnerId", "OwnerId"),
    ("ValidationStatus", "ValidationStatus"),
];

/// The attributes `AWS::Route53Resolver::OutpostResolver` publishes, read off the reported
/// `OutpostResolver`.
pub(crate) const OUTPOST_RESOLVER_ATTRIBUTES: &[(&str, &str)] = &[
    ("Arn", "Arn"),
    ("CreationTime", "CreationTime"),
    ("CreatorRequestId", "CreatorRequestId"),
    ("Id", "Id"),
    ("ModificationTime", "ModificationTime"),
    ("Status", "Status"),
    ("StatusMessage", "StatusMessage"),
];

/// The `Validation` an `AWS::Route53Resolver::ResolverDNSSECConfig` asks for, and the one its
/// removal asks for: that type exists to turn DNSSEC validation ON for the VPC it names — it
/// declares no setting of its own — so creating it enables validation and deleting it
/// disables it again, which are two of the three values `Validation` admits
/// (`smithy_query(operation="UpdateResolverDnssecConfig")`).
const DNSSEC_VALIDATION_ENABLE: &str = "ENABLE";
const DNSSEC_VALIDATION_DISABLE: &str = "DISABLE";

/// What a VPC's autodefined-reverse setting goes back to when the resource that moved it is
/// removed: "this is enabled by default"
/// (`UpdateResolverConfig$AutodefinedReverseFlag`), so the stack's own deletion puts the
/// setting back to the default rather than leaving the VPC where the declaration moved it.
const AUTODEFINED_REVERSE_DEFAULT: &str = "ENABLE";

/// The member of `UpdateResolverConfig` and `UpdateResolverDnssecConfig` that names the VPC
/// whose setting is being moved, which is also the one property either type declares for it.
const CONFIGURED_RESOURCE_ID: &str = "ResourceId";

/// The `AWS::Route53Resolver::OutpostResolver` property that is an INTEGER member of
/// `CreateOutpostResolver`: a template may write a number as a quoted scalar
/// (`InstanceCount: "4"`), which the evaluated declaration carries through as text, so it is
/// read as the whole number it is — the same transformation the endpoint and firewall arms of
/// [`super`] make for a port and a priority.
const OUTPOST_RESOLVER_NUMBERS: &[&str] = &["InstanceCount"];

/// Create the query-logging configuration an `AWS::Route53Resolver::ResolverQueryLoggingConfig`
/// declares.
///
/// `Ref` on this resource returns the configuration's ID — the value
/// `CreateResolverQueryLogConfig` MINTS, which is what `GetResolverQueryLogConfig` takes and
/// what an association's `ResolverQueryLogConfigId` names — so the create's own answer
/// replaces the computed physical id, as it does for every `AWS::Route53Resolver::*` type.
///
/// The type publishes no `Tags` property, so no tags are propagated to one and the request
/// carries none.
pub(crate) async fn create_resolver_query_logging_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = resolver_request(resource, None);
    request.insert(
        "CreatorRequestId".to_string(),
        Value::String(resolver_creator_request_id(resource)),
    );
    // Required by the type and by the create alike, so a declaration missing either is
    // refused here rather than with a request the owning service would have to reject.
    required_property(resource, "Name")?;
    required_property(resource, "DestinationArn")?;
    let reported = call_route53resolver(
        ctx,
        region,
        "CreateResolverQueryLogConfig",
        &Value::Object(request),
    )
    .await?;
    resolver_created(
        &reported,
        "CreateResolverQueryLogConfig",
        "ResolverQueryLogConfig",
        QUERY_LOGGING_CONFIG_ATTRIBUTES,
    )
}

/// Delete the query-logging configuration a stack created, by the id its create minted. One
/// Route 53 Resolver no longer holds (`ResourceNotFoundException`) is already in the state the
/// delete asks for.
pub(crate) async fn delete_resolver_query_logging_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ "ResolverQueryLogConfigId": physical_resource_id });
    match call_route53resolver(ctx, region, "DeleteResolverQueryLogConfig", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The configuration as Route 53 Resolver reports it, for drift detection. An id it no longer
/// holds one for (`ResourceNotFoundException`) was deleted.
///
/// Only the two members the type declares properties for are compared: a property the actual
/// document does not carry is not evidence of anything ([`crate::state::drift::differs`]).
pub(crate) async fn describe_resolver_query_logging_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ "ResolverQueryLogConfigId": physical_resource_id });
    let reported =
        match call_route53resolver(ctx, region, "GetResolverQueryLogConfig", &request).await {
            Ok(reported) => reported,
            Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
    let Some(config) = reported.get("ResolverQueryLogConfig") else {
        return Ok(Some(Value::Object(Map::new())));
    };
    Ok(Some(reported_as_properties(
        config,
        &[("Name", "Name"), ("DestinationArn", "DestinationArn")],
    )))
}

/// Put the VPC an `AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation` names under
/// the configuration it names.
///
/// `Ref` on this resource returns the association's ID — the value
/// `AssociateResolverQueryLogConfig` MINTS, which is what
/// `GetResolverQueryLogConfigAssociation` takes — so that answer replaces the computed
/// physical id. The type publishes no `Tags` property and the call takes none.
pub(crate) async fn associate_resolver_query_logging_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = resolver_request(resource, None);
    required_property(resource, "ResolverQueryLogConfigId")?;
    required_property(resource, CONFIGURED_RESOURCE_ID)?;
    let reported = call_route53resolver(
        ctx,
        region,
        "AssociateResolverQueryLogConfig",
        &Value::Object(request),
    )
    .await?;
    resolver_created(
        &reported,
        "AssociateResolverQueryLogConfig",
        "ResolverQueryLogConfigAssociation",
        QUERY_LOGGING_ASSOCIATION_ATTRIBUTES,
    )
}

/// Remove the association a stack created.
///
/// `DisassociateResolverQueryLogConfig` addresses an association by the PAIR it was made from
/// rather than by its own id, so this takes the resource's record: the configuration id and the
/// VPC id its declaration carries — the configuration id being the one Route 53 Resolver
/// minted, since that is what the declaration's reference to the configuration resolved to. A
/// pair that service holds no association for is already in the state the delete asks for.
pub(crate) async fn disassociate_resolver_query_logging_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        "ResolverQueryLogConfigId": required_property(resource, "ResolverQueryLogConfigId")?,
        "ResourceId": required_property(resource, CONFIGURED_RESOURCE_ID)?,
    });
    match call_route53resolver(ctx, region, "DisassociateResolverQueryLogConfig", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The association as Route 53 Resolver reports it, for drift detection. An id it no longer
/// holds one for (`ResourceNotFoundException`) was deleted.
pub(crate) async fn describe_resolver_query_logging_config_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request =
        serde_json::json!({ "ResolverQueryLogConfigAssociationId": physical_resource_id });
    let reported = match call_route53resolver(
        ctx,
        region,
        "GetResolverQueryLogConfigAssociation",
        &request,
    )
    .await
    {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(association) = reported.get("ResolverQueryLogConfigAssociation") else {
        return Ok(Some(Value::Object(Map::new())));
    };
    Ok(Some(reported_as_properties(
        association,
        &[
            ("ResolverQueryLogConfigId", "ResolverQueryLogConfigId"),
            ("ResourceId", "ResourceId"),
        ],
    )))
}

/// Apply the autodefined-reverse setting an `AWS::Route53Resolver::ResolverConfig` declares to
/// the VPC it names.
///
/// The configuration is a per-VPC singleton rather than a resource a create mints, so the
/// declaration IS one `UpdateResolverConfig`: its two properties are that call's own members,
/// spelled identically. `Ref` returns the configuration's `Id`, which only Route 53 Resolver
/// knows, so the answer's id replaces the computed physical id as it does for every type here.
pub(crate) async fn put_resolver_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = resolver_request(resource, None);
    required_property(resource, CONFIGURED_RESOURCE_ID)?;
    required_property(resource, "AutodefinedReverseFlag")?;
    let reported =
        call_route53resolver(ctx, region, "UpdateResolverConfig", &Value::Object(request)).await?;
    resolver_created(
        &reported,
        "UpdateResolverConfig",
        "ResolverConfig",
        RESOLVER_CONFIG_ATTRIBUTES,
    )
}

/// Put the VPC's autodefined-reverse setting back to the default when the resource that moved
/// it is removed ([`AUTODEFINED_REVERSE_DEFAULT`]).
///
/// The VPC keeps its configuration either way — that service holds one per VPC, and nothing
/// deletes it — so what the stack's deletion undoes is the MOVE this resource made. A VPC the
/// account no longer holds (`ResourceNotFoundException`) has no setting left to put back.
pub(crate) async fn revert_resolver_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        "ResourceId": required_property(resource, CONFIGURED_RESOURCE_ID)?,
        "AutodefinedReverseFlag": AUTODEFINED_REVERSE_DEFAULT,
    });
    match call_route53resolver(ctx, region, "UpdateResolverConfig", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The VPC's Resolver configuration as that service reports it, for drift detection: the read
/// is addressed by the VPC the declaration names, which is the one property the type carries,
/// so it takes the resource's own record rather than its physical id.
pub(crate) async fn describe_resolver_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        "ResourceId": required_property(resource, CONFIGURED_RESOURCE_ID)?,
    });
    let reported = match call_route53resolver(ctx, region, "GetResolverConfig", &request).await {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(config) = reported.get("ResolverConfig") else {
        return Ok(Some(Value::Object(Map::new())));
    };
    Ok(Some(reported_as_properties(
        config,
        &[(CONFIGURED_RESOURCE_ID, "ResourceId")],
    )))
}

/// Turn DNSSEC validation on for the VPC an `AWS::Route53Resolver::ResolverDNSSECConfig`
/// names.
///
/// The type declares the VPC and nothing else, so what it asks for is the `ENABLE` of
/// `UpdateResolverDnssecConfig$Validation` ([`DNSSEC_VALIDATION_ENABLE`]); the `Id` that
/// service holds the VPC's configuration under is what `Ref` returns, so the answer's id
/// replaces the computed physical id.
pub(crate) async fn put_resolver_dnssec_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = serde_json::json!({
        "ResourceId": required_property(resource, CONFIGURED_RESOURCE_ID)?,
        "Validation": DNSSEC_VALIDATION_ENABLE,
    });
    let reported =
        call_route53resolver(ctx, region, "UpdateResolverDnssecConfig", &request).await?;
    resolver_created(
        &reported,
        "UpdateResolverDnssecConfig",
        "ResolverDNSSECConfig",
        DNSSEC_CONFIG_ATTRIBUTES,
    )
}

/// Turn DNSSEC validation off again when the resource that turned it on is removed
/// ([`DNSSEC_VALIDATION_DISABLE`]).
pub(crate) async fn revert_resolver_dnssec_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        "ResourceId": required_property(resource, CONFIGURED_RESOURCE_ID)?,
        "Validation": DNSSEC_VALIDATION_DISABLE,
    });
    match call_route53resolver(ctx, region, "UpdateResolverDnssecConfig", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The VPC's DNSSEC configuration as that service reports it, for drift detection; addressed
/// by the VPC the declaration names, as [`describe_resolver_config`] is.
pub(crate) async fn describe_resolver_dnssec_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        "ResourceId": required_property(resource, CONFIGURED_RESOURCE_ID)?,
    });
    let reported = match call_route53resolver(ctx, region, "GetResolverDnssecConfig", &request).await
    {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(config) = reported.get("ResolverDNSSECConfig") else {
        return Ok(Some(Value::Object(Map::new())));
    };
    Ok(Some(reported_as_properties(
        config,
        &[(CONFIGURED_RESOURCE_ID, "ResourceId")],
    )))
}

/// Create the Resolver on an Outpost an `AWS::Route53Resolver::OutpostResolver` declares.
///
/// Its properties are `CreateOutpostResolver`'s own members, spelled identically, with the
/// `CreatorRequestId` that call requires and the type publishes no property for; `Ref` returns
/// the `Id` that service minted, so the create's answer replaces the computed physical id.
pub(crate) async fn create_outpost_resolver(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = resolver_request(resource, Some(tags_of(&resource.properties, propagated)));
    request.insert(
        "CreatorRequestId".to_string(),
        Value::String(resolver_creator_request_id(resource)),
    );
    for member in OUTPOST_RESOLVER_NUMBERS {
        if let Some(number) = whole_number(request.get(*member)) {
            request.insert((*member).to_string(), Value::from(number));
        }
    }
    required_property(resource, "Name")?;
    required_property(resource, "PreferredInstanceType")?;
    required_property(resource, "OutpostArn")?;
    let reported = call_route53resolver(
        ctx,
        region,
        "CreateOutpostResolver",
        &Value::Object(request),
    )
    .await?;
    resolver_created(
        &reported,
        "CreateOutpostResolver",
        "OutpostResolver",
        OUTPOST_RESOLVER_ATTRIBUTES,
    )
}

/// Delete the Outpost Resolver a stack created, by the id its create minted.
pub(crate) async fn delete_outpost_resolver(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ "Id": physical_resource_id });
    match call_route53resolver(ctx, region, "DeleteOutpostResolver", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The Outpost Resolver as that service reports it, for drift detection. An id it no longer
/// holds one for was deleted: that service reports the absence by ANSWERING with no
/// `OutpostResolver` member rather than with a refusal — "the absence of the member is what
/// reports the absence of the Resolver" — so an answer carrying none is read as the resource
/// being gone, and not as a resource reported with no configuration at all.
pub(crate) async fn describe_outpost_resolver(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ "Id": physical_resource_id });
    let reported = match call_route53resolver(ctx, region, "GetOutpostResolver", &request).await {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(outpost_resolver) = reported.get("OutpostResolver") else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        outpost_resolver,
        &[
            ("Name", "Name"),
            ("InstanceCount", "InstanceCount"),
            ("PreferredInstanceType", "PreferredInstanceType"),
            ("OutpostArn", "OutpostArn"),
        ],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The attribute catalogues above are what a stack reports for one of these resources, so
    /// each pair reads a member of the answer under the attribute the type publishes. Every
    /// row here is taken from the type's own "Return values" section; what is checked is that
    /// no catalogue is empty and no attribute is listed twice, which would make one of the two
    /// readings unreachable.
    #[test]
    fn every_attribute_catalogue_names_each_attribute_once() {
        let catalogues: &[(&str, &[(&str, &str)])] = &[
            ("the query logging configuration", QUERY_LOGGING_CONFIG_ATTRIBUTES),
            ("its association", QUERY_LOGGING_ASSOCIATION_ATTRIBUTES),
            ("the autodefined-reverse configuration", RESOLVER_CONFIG_ATTRIBUTES),
            ("the DNSSEC configuration", DNSSEC_CONFIG_ATTRIBUTES),
            ("the Outpost Resolver", OUTPOST_RESOLVER_ATTRIBUTES),
        ];
        for (case, catalogue) in catalogues {
            assert!(
                !catalogue.is_empty(),
                "case {case:?}: expected the type's published attributes, got none"
            );
            let mut named: Vec<&str> = catalogue.iter().map(|(attribute, _)| *attribute).collect();
            named.sort_unstable();
            let count = named.len();
            named.dedup();
            assert_eq!(
                named.len(),
                count,
                "case {case:?}: expected each attribute once, got {catalogue:?}"
            );
        }
    }
}
