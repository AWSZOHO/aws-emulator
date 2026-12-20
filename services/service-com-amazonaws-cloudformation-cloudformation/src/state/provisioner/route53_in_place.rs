// SPDX-License-Identifier: CC0-1.0

//! Applying a CHANGED declaration to an Amazon Route 53 resource the stack ALREADY has, and
//! bringing the tags of one back into step — the in-place half of the hosted-zone, record-set
//! and health-check arms in [`super::platform_services`].
//!
//! The rule every arm here follows: a changed declaration reaches Route 53 as the call that
//! service publishes for changing that setting on a resource which already exists, so the
//! resource keeps the identity every reference to it resolves to.
//!
//! * A hosted zone's comment is `UpdateHostedZoneComment`, and the Amazon VPCs a private zone
//!   answers for are `AssociateVPCWithHostedZone` and `DisassociateVPCFromHostedZone`.
//! * A record set, and every record set a group holds, is a `ChangeResourceRecordSets` batch:
//!   `UPSERT` writes the values the declaration now states over the record set of that name
//!   ("if a resource set exists, Route 53 updates it with the values in the request"), and a
//!   record set the declaration no longer states is `DELETE`d with the values it was deployed
//!   with ("if the current value does not match the actual value, an error is returned").
//! * A health check's own configuration is `UpdateHealthCheck`
//!   ([`super::platform_services::update_health_check`]).
//!
//! The TAGS of a zone and of a health check travel separately, because neither create takes
//! any: both are `ChangeTagsForResource`, whose `AddTags` writes the ones the resource does not
//! carry with the declared value and whose `RemoveTagKeys` drops the ones this deployment no
//! longer gives it.

use super::*;

/// The zone a record set is in and the values Route 53 identifies it by there, with the
/// `ResourceRecordSet` element one change of the batch carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DeclaredRecordSet {
    /// The hosted zone the record set belongs to, as Route 53 addresses it.
    zone: String,
    /// What Route 53 keys a record set by INSIDE a zone: its name, its type, and the
    /// `SetIdentifier` that "differentiates among multiple resource record sets that have the
    /// same combination of name and type". The name is compared fully qualified, since
    /// "Route 53 treats `www.example.com` and `www.example.com.` as identical".
    identity: (String, String, String),
    /// The element the change itself carries.
    element: String,
}

/// The record set one declared property document states, in `zone`.
///
/// `resource_type` is the type the refusal names, which is the type that DECLARED the document
/// — a record set of its own or one entry of a group's `RecordSets`, the same document in both
/// places ([`record_set_element_of`]).
fn declared_record_set(
    resource_type: &str,
    zone: &str,
    declared: &Value,
) -> Result<DeclaredRecordSet, Refusal> {
    // Rendered FIRST: a declaration with no `Name` or no `Type` describes no record set at
    // all, and that is the refusal this reports rather than an identity of empty strings.
    let element = record_set_element_of(resource_type, declared)?;
    let text = |member: &str| {
        declared
            .get(member)
            .and_then(scalar_text)
            .unwrap_or_default()
    };
    Ok(DeclaredRecordSet {
        zone: zone.to_string(),
        identity: (
            fully_qualified(&text("Name")),
            text("Type"),
            text("SetIdentifier"),
        ),
        element,
    })
}

/// The ONE record set an `AWS::Route53::RecordSet` property document states, in the zone that
/// document names, or nothing at all where Route 53 no longer holds that zone — a zone that is
/// gone holds no record set to take away.
async fn record_set_of(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_type: &str,
    declared: &Value,
) -> Result<Vec<DeclaredRecordSet>, Refusal> {
    let zone = match record_set_zone_id_of(ctx, region, resource_type, declared).await {
        Ok(zone) => zone,
        Err(refusal) if refusal.code == NO_SUCH_HOSTED_ZONE => return Ok(Vec::new()),
        Err(refusal) => return Err(refusal),
    };
    Ok(vec![declared_record_set(resource_type, &zone, declared)?])
}

/// Every record set an `AWS::Route53::RecordSetGroup` property document states, in the zone the
/// GROUP names, or nothing at all where Route 53 no longer holds that zone.
async fn record_set_group_of(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_type: &str,
    declared: &Value,
) -> Result<Vec<DeclaredRecordSet>, Refusal> {
    let zone = match record_set_zone_id_of(ctx, region, resource_type, declared).await {
        Ok(zone) => zone,
        Err(refusal) if refusal.code == NO_SUCH_HOSTED_ZONE => return Ok(Vec::new()),
        Err(refusal) => return Err(refusal),
    };
    declared_group_record_sets(resource_type, declared)?
        .iter()
        .map(|entry| declared_record_set(resource_type, &zone, entry))
        .collect()
}

/// The `ChangeBatch$Comment` a declaration states: "optional: any comments you want to include
/// about a change batch request", which is the type's own `Comment` property.
fn change_batch_comment(declared: &Value) -> String {
    declared
        .get("Comment")
        .and_then(scalar_text)
        .filter(|comment| !comment.is_empty())
        .map(|comment| xml_leaf("Comment", &comment))
        .unwrap_or_default()
}

/// Bring the record sets one declaration owns to what it now states.
///
/// `wanted` is what the NEW declaration states and `held` what the deployed one did. Every
/// wanted record set is `UPSERT`ed, which is the action that leaves the zone holding exactly
/// the values the declaration states however often it is applied; a held one the declaration no
/// longer states — a group that dropped an entry, a record set whose type or whose zone moved —
/// is `DELETE`d with the values it was deployed with, so no record the stack created is left
/// behind in the zone.
///
/// One batch per ZONE, which is the one call `ChangeResourceRecordSets` is ("if you want to
/// create or update multiple record sets, you can specify them in a single
/// `ChangeResourceRecordSets` request"), so either every change a zone takes is applied or none
/// is.
async fn apply_record_set_changes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    wanted: &[DeclaredRecordSet],
    held: &[DeclaredRecordSet],
    comment: &str,
) -> Result<(), Refusal> {
    let mut batches: BTreeMap<String, String> = BTreeMap::new();
    for record in wanted {
        batches
            .entry(record.zone.clone())
            .or_default()
            .push_str(&change_element(RECORD_SET_UPSERT, &record.element));
    }
    for record in held {
        let still_declared = wanted
            .iter()
            .any(|declared| declared.zone == record.zone && declared.identity == record.identity);
        if still_declared {
            continue;
        }
        batches
            .entry(record.zone.clone())
            .or_default()
            .push_str(&change_element(RECORD_SET_DELETE, &record.element));
    }
    for (zone, changes) in batches {
        let batch = format!("<ChangeBatch>{comment}<Changes>{changes}</Changes></ChangeBatch>");
        call_route53(
            ctx,
            region,
            "POST",
            &format!("/hostedzone/{}/rrset", percent_encoded(&zone)),
            Some(&route53_request("ChangeResourceRecordSetsRequest", &batch)),
        )
        .await?;
    }
    Ok(())
}

/// One `Change` of a batch: the action and the record set it acts on.
fn change_element(action: &str, record: &str) -> String {
    format!(
        "<Change>{}{record}</Change>",
        xml_leaf("Action", action)
    )
}

/// Apply a CHANGED `AWS::Route53::RecordSet` declaration to the record set the stack already
/// has, through the `UPSERT` Route 53 publishes for exactly that.
///
/// `Ref` on this resource returns the record's name, which is the identity the stack already
/// records, so the change reports no attribute of its own.
pub(super) async fn update_record_set(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let wanted = record_set_of(ctx, region, &resource.resource_type, declared).await?;
    let held = record_set_of(ctx, region, &resource.resource_type, &resource.properties).await?;
    apply_record_set_changes(
        ctx,
        region,
        &wanted,
        &held,
        &change_batch_comment(declared),
    )
    .await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Apply a CHANGED `AWS::Route53::RecordSetGroup` declaration to the record sets the stack
/// already created, through one batch over the group's zone: the entries it still states are
/// `UPSERT`ed and the ones it has dropped are `DELETE`d.
///
/// The group is not a resource of Route 53's at all, so that service holds no identity for it
/// and the change reports none.
pub(super) async fn update_record_set_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let wanted = record_set_group_of(ctx, region, &resource.resource_type, declared).await?;
    let held =
        record_set_group_of(ctx, region, &resource.resource_type, &resource.properties).await?;
    apply_record_set_changes(
        ctx,
        region,
        &wanted,
        &held,
        &change_batch_comment(declared),
    )
    .await?;
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Apply a CHANGED `AWS::Route53::HostedZone` declaration to the zone the stack already has.
///
/// `UpdateHostedZoneComment` carries the comment the type's `HostedZoneConfig` states, and the
/// VPCs a private zone answers for are reconciled through the pair of calls Route 53 publishes
/// for them — so the zone keeps the id its `Ref` resolves to and the name servers it was
/// delegated. The zone's `Name` is no member of any of those calls, which is why a declaration
/// renaming it asks for a different zone and CloudFormation replaces the resource; its
/// `HostedZoneTags` travel separately ([`retag_hosted_zone`]).
///
/// `Ok(None)` is a change none of those calls can make: taking the LAST VPC off a private zone,
/// which "you can't disassociate" — the zone would have to be created again as a public one.
pub(super) async fn update_hosted_zone(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unmapped_properties_of(&resource.resource_type, declared, HOSTED_ZONE_PROPERTIES)?;
    let id = resource.physical_resource_id.clone();
    let held = hosted_zone_vpcs_of(&resource.properties)?;
    let wanted = hosted_zone_vpcs_of(declared)?;
    if !held.is_empty() && wanted.is_empty() {
        return Ok(None);
    }
    let comment = declared
        .get("HostedZoneConfig")
        .and_then(|config| config.get("Comment"))
        .and_then(scalar_text)
        .unwrap_or_default();
    let deployed_comment = resource
        .properties
        .get("HostedZoneConfig")
        .and_then(|config| config.get("Comment"))
        .and_then(scalar_text)
        .unwrap_or_default();
    if comment != deployed_comment {
        call_route53(
            ctx,
            region,
            "POST",
            &format!("/hostedzone/{}", percent_encoded(&id)),
            Some(&route53_request(
                "UpdateHostedZoneCommentRequest",
                &xml_leaf("Comment", &comment),
            )),
        )
        .await?;
    }
    for vpc in wanted.iter().filter(|vpc| !held.contains(vpc)) {
        call_route53(
            ctx,
            region,
            "POST",
            &format!("/hostedzone/{}/associatevpc", percent_encoded(&id)),
            Some(&route53_request("AssociateVPCWithHostedZoneRequest", vpc)),
        )
        .await?;
    }
    for vpc in held.iter().filter(|vpc| !wanted.contains(vpc)) {
        call_route53(
            ctx,
            region,
            "POST",
            &format!("/hostedzone/{}/disassociatevpc", percent_encoded(&id)),
            Some(&route53_request(
                "DisassociateVPCFromHostedZoneRequest",
                vpc,
            )),
        )
        .await?;
    }
    // The zone's `NameServers` are its delegation set's, which this change does not move, so
    // the values the stack already publishes for it stand.
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Bring the tags of the hosted zone a resource record names to the set this deployment gives
/// it ([`reconcile_route53_tags`]): its declared `HostedZoneTags` plus the ones CloudFormation
/// propagates to the resources it manages.
pub(super) async fn retag_hosted_zone(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    reconcile_route53_tags(
        ctx,
        region,
        HOSTED_ZONE_TAG_RESOURCE_TYPE,
        &resource.physical_resource_id,
        &route53_tags(declared, "HostedZoneTags", propagated),
    )
    .await
}

/// Bring the tags of the health check a resource record names to the set this deployment gives
/// it: its declared `HealthCheckTags` plus the propagated ones.
pub(super) async fn retag_health_check(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    reconcile_route53_tags(
        ctx,
        region,
        HEALTH_CHECK_TAG_RESOURCE_TYPE,
        &resource.physical_resource_id,
        &route53_tags(declared, "HealthCheckTags", propagated),
    )
    .await
}

/// Bring the tags of ONE Route 53 resource — the `resource_type` that `id` names — to
/// `desired`, through that service's own `ChangeTagsForResource`.
///
/// Route 53 tags a hosted zone and a health check through one call, which both ADDS and REMOVES
/// ("`AddTags` — a complex type that contains a list of the tags that you want to add … or edit
/// `Value` for", "`RemoveTagKeys` — a complex type that contains a list of the tags that you
/// want to delete"), so the reconciliation is written once here and each type's arm supplies
/// the set. A key outside `desired` is one this deployment no longer gives the resource and is
/// removed; a key in it with another value is re-valued. Where the two sets already agree
/// nothing is called at all, which is what makes this safe to ask on every deployment. A
/// resource Route 53 no longer holds has no tags to reconcile.
pub(super) async fn reconcile_route53_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_type: &str,
    id: &str,
    desired: &[(String, String)],
) -> Result<(), Refusal> {
    if id.is_empty() {
        return Ok(());
    }
    let uri = format!(
        "/tags/{}/{}",
        percent_encoded(resource_type),
        percent_encoded(id)
    );
    let answered = match call_route53(ctx, region, "GET", &uri, None).await {
        Ok(answered) => answered,
        Err(refusal)
            if refusal.code == NO_SUCH_HOSTED_ZONE || refusal.code == NO_SUCH_HEALTH_CHECK =>
        {
            return Ok(())
        }
        Err(refusal) => return Err(refusal),
    };
    let held: Vec<(String, String)> = xml_entry_structures(&answered, "Tags", "Tag")
        .into_iter()
        .filter_map(|tag| {
            let key = tag.get("Key").and_then(Value::as_str)?.to_string();
            let value = tag
                .get("Value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            Some((key, value))
        })
        .collect();
    let (added, removed) = tag_delta(&held, desired);
    if added.is_empty() && removed.is_empty() {
        return Ok(());
    }
    // Both halves travel in one call, in the batches that call's own bounds take: `AddTags`
    // and `RemoveTagKeys` are each `@length(min: 1, max: 10)`, so a larger set is applied in
    // that many calls.
    let add_batches: Vec<&[(String, String)]> = added.chunks(MAX_TAGS_PER_TAG_CHANGE).collect();
    let remove_batches: Vec<&[String]> = removed.chunks(MAX_TAGS_PER_TAG_CHANGE).collect();
    for batch in 0..add_batches.len().max(remove_batches.len()) {
        let mut members = String::new();
        if let Some(chunk) = add_batches.get(batch) {
            let mut tags = String::new();
            for (key, value) in *chunk {
                tags.push_str(&format!(
                    "<Tag>{}{}</Tag>",
                    xml_leaf("Key", key),
                    xml_leaf("Value", value)
                ));
            }
            members.push_str(&format!("<AddTags>{tags}</AddTags>"));
        }
        if let Some(chunk) = remove_batches.get(batch) {
            let mut keys = String::new();
            for key in *chunk {
                keys.push_str(&xml_leaf("Key", key));
            }
            members.push_str(&format!("<RemoveTagKeys>{keys}</RemoveTagKeys>"));
        }
        call_route53(
            ctx,
            region,
            "POST",
            &uri,
            Some(&route53_request("ChangeTagsForResourceRequest", &members)),
        )
        .await?;
    }
    Ok(())
}
