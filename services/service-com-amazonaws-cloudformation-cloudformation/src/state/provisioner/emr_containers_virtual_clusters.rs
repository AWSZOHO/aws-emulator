// SPDX-License-Identifier: CC0-1.0

//! The Amazon EMR on EKS arm: the VIRTUAL CLUSTER an `AWS::EMRContainers::VirtualCluster`
//! declares. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! ## Why the resource is really created
//!
//! `CreateVirtualCluster` takes the name the virtual cluster is called by, the container
//! provider it registers a namespace of, the security configuration it runs under and its tags —
//! it takes no identifier at all, and answers the `id` that service MINTED (`ResourceIdString`,
//! `@pattern ^[0-9a-z]+$`) beside the `arn` it built around it. That id is what this type's `Ref`
//! and its `Id` attribute return and the handle `DescribeVirtualCluster`, `DeleteVirtualCluster`,
//! `StartJobRun`, `ListJobRuns` and `CreateManagedEndpoint` each address a virtual cluster by, so
//! it becomes the resource's physical id, replacing the stand-in the naming rules computed from
//! the declared name. A stack that reported the resource created while nothing created it would
//! hand a client an identifier EMR on EKS itself refuses — its `ResourceIdString` label admits no
//! hyphen and no upper case — and an account in which `ListVirtualClusters` reports no virtual
//! cluster at all.
//!
//! ## The properties
//!
//! Every property of the type IS a member of that create under the same name with a lower-cased
//! initial, nested members included ([`camel_cased`]): `Name` -> `name`,
//! `SecurityConfigurationId` -> `securityConfigurationId`, and the whole `ContainerProvider`
//! structure -> `containerProvider` (`Id` -> `id`, `Type` -> `type`,
//! `Info.EksInfo.Namespace` -> `info.eksInfo.namespace`). `Tags` is the usual `[{Key, Value}]`
//! list while that call takes a tag MAP, so the tags CloudFormation gives the resource travel
//! beside the declaration's own in that shape ([`tags_of`], [`tags_as_map`]) and the set is
//! reconciled afterwards through that service's own `TagResource`/`UntagResource`
//! ([`retag_emr_containers_virtual_cluster`]).
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): a virtual cluster reported created without the container
//! provider its declaration named is the shallow success this arm exists to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value. The container cluster a registration is made against
//! belongs to Amazon EKS, and whether that cluster exists is EMR on EKS' own question to resolve
//! — so a declaration naming a container cluster no Amazon EKS holds is ITS refusal, reported as
//! this resource's create failure and rolling the stack back, which is what a client calling that
//! service directly would see. The same goes for a namespace another live virtual cluster already
//! occupies and for a security configuration that service holds nothing under.

use super::*;

/// The resource type this file's arms provision. Its namespace segment is the one the published
/// CloudFormation resource reference spells the type with (`EMRContainers`), which is neither
/// that model's own `awsService.cloudFormationName` (`EMRcontainers`) nor its signing name
/// (`emr-containers`) nor its `sdkId` (`EMR containers`).
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER: &str =
    "AWS::EMRContainers::VirtualCluster";

/// Amazon EMR on EKS' signing name, from its model (`sigv4Name: emr-containers`, which is also
/// its `awsService.arnNamespace` and its `endpointPrefix`), and it speaks `restJson1` — so its
/// calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http` binding
/// declares, naming the operation so a refusal is reported the way that service's own SDK raises
/// it.
pub(in crate::state) const EMRCONTAINERS_SIGNING_NAME: &str = "emr-containers";

/// The collection `CreateVirtualCluster` is bound to (`POST /virtualclusters`). ONE virtual
/// cluster is addressed under it by the id that service minted
/// (`GET`/`DELETE /virtualclusters/{id}`), and the tag plane addresses one by its ARN under its
/// own collection (`/tags/{resourceArn}`).
const VIRTUAL_CLUSTERS_URI: &str = "/virtualclusters";
const TAGS_URI: &str = "/tags";

/// The resource path a virtual cluster's ARN carries before the identifier that service minted,
/// read off the modelled `VirtualClusterArn` pattern
/// (`^arn:(aws[a-zA-Z0-9-]*):emr-containers:.+:(\d{12}):\/virtualclusters\/[0-9a-zA-Z]+$`) — so
/// the STAND-IN the naming rules compute before the create is of that same form. The leading
/// `/` is the pattern's own: this service's ARNs carry their resource path under one.
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_ARN_PATH: &str = "/virtualclusters";

/// How many characters the identifier that service mints for a virtual cluster holds, and the
/// salt that keeps the stand-in apart from every other identifier derived for one resource
/// (`derived_digits`).
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_ID_CHARACTERS: usize = 25;
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_ID_SALT: &str =
    "emr-containers/virtualcluster";

/// The two attributes the type publishes, in the sorted order a resource's own attribute map
/// holds them in: the ARN EMR on EKS built, and the id it minted — which is also what `Ref`
/// returns.
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_ATTRIBUTES: &[&str] = &[
    EMRCONTAINERS_VIRTUAL_CLUSTER_ARN_ATTRIBUTE,
    EMRCONTAINERS_VIRTUAL_CLUSTER_ID_ATTRIBUTE,
];
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_ARN_ATTRIBUTE: &str = "Arn";
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_ID_ATTRIBUTE: &str = "Id";

/// Every property of the type: all four are fixed when the virtual cluster is created, since
/// `UpdateVirtualCluster` takes none of them, so a declaration restating one asks for a DIFFERENT
/// virtual cluster. `Tags` is not among them — a resource's tag set is changed in place through
/// that service's own tagging calls ([`retag_emr_containers_virtual_cluster`]).
pub(in crate::state) const EMRCONTAINERS_VIRTUAL_CLUSTER_REPLACEMENT_PROPERTIES: &[&str] =
    &["ContainerProvider", "Name", "SecurityConfigurationId"];

/// The operations this module calls, as that service's own model names them.
const CREATE_VIRTUAL_CLUSTER: &str = "CreateVirtualCluster";
const DESCRIBE_VIRTUAL_CLUSTER: &str = "DescribeVirtualCluster";
const DELETE_VIRTUAL_CLUSTER: &str = "DeleteVirtualCluster";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a virtual cluster it does not hold
/// (`ResourceNotFoundException`, the modelled 400 of its read and its tag plane) — judged on the
/// CODE and never on a message that carries the request's own values.
const EMRCONTAINERS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members an answer carries a virtual cluster's identity and record in.
const VIRTUAL_CLUSTER_MEMBER: &str = "virtualCluster";
const ID_MEMBER: &str = "id";
const ARN_MEMBER: &str = "arn";
const NAME_MEMBER: &str = "name";
const STATE_MEMBER: &str = "state";
const SECURITY_CONFIGURATION_ID_MEMBER: &str = "securityConfigurationId";
const CONTAINER_PROVIDER_MEMBER: &str = "containerProvider";
const TAGS_MEMBER: &str = "tags";

/// The SCALAR properties of the type and the member each is carried as.
const SCALAR_MEMBERS: &[(&str, &str)] = &[
    ("Name", NAME_MEMBER),
    ("SecurityConfigurationId", SECURITY_CONFIGURATION_ID_MEMBER),
];

/// The STRUCTURED property whose every member — nested members included — is the API's own member
/// with a lower-cased initial, so [`camel_cased`] alone carries it.
const CONTAINER_PROVIDER_PROPERTY: &str = "ContainerProvider";

/// Every property of `AWS::EMRContainers::VirtualCluster` this arm carries onto the owning API,
/// so a declaration stating one outside the set is REFUSED rather than reported as created
/// without it ([`refuse_unmapped_properties`]).
const MAPPED_PROPERTIES: &[&str] = &[
    CONTAINER_PROVIDER_PROPERTY,
    "Name",
    "SecurityConfigurationId",
    "Tags",
];

/// The `@idempotencyToken` the create REQUIRES (`clientToken`, `@length(1..64)` over `\S`), and
/// how many characters the one this provisioner sends holds.
///
/// DERIVED from the resource's own computed physical id — itself a function of the stack and the
/// resource's logical id — so a create repeated for one declaration (a rollback that is resumed)
/// asks for the SAME virtual cluster rather than a second one, which is exactly what that
/// member's own ledger is for.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The `VirtualClusterState` a deleted virtual cluster reaches: "the virtual cluster is deleted.
/// This is a terminal state" (`VirtualClusterState$TERMINATED`). EMR on EKS keeps answering for
/// the id while it tears one down, so this is the state its removal is finished in.
const VIRTUAL_CLUSTER_TERMINATED: &str = "TERMINATED";

/// The members a read of a virtual cluster reports under the properties the type declares them
/// as, for drift detection.
///
/// `Tags` is left out for the reason it is everywhere else here — the tags a resource carries
/// change independently of its declaration ([`retag_emr_containers_virtual_cluster`]).
const REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("Name", NAME_MEMBER),
    ("SecurityConfigurationId", SECURITY_CONFIGURATION_ID_MEMBER),
];

/// Create the virtual cluster an `AWS::EMRContainers::VirtualCluster` declares, in Amazon EMR on
/// EKS itself — so a client that deployed the stack reads it back through that service's own
/// `DescribeVirtualCluster`, finds it in `ListVirtualClusters` under the id the stack published,
/// and can submit job runs to it.
///
/// The declaration IS the request, with the container provider re-cased onto the members that
/// call takes and the declared tags beside the ones CloudFormation gives the resource as the tag
/// MAP it takes.
///
/// The identity is that service's: the `id` it minted becomes this resource's physical id — the
/// type's primary identifier, which its `Ref` returns — and the `arn` it built around that id is
/// the other attribute the type publishes, read off the create's own answer rather than computed
/// here.
pub(super) async fn create_emr_containers_virtual_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, MAPPED_PROPERTIES)?;
    let mut request = carried_members(&resource.properties)?;
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &resource.physical_resource_id,
            CLIENT_TOKEN_CHARS,
        )),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        EMRCONTAINERS_SIGNING_NAME,
        region,
        CREATE_VIRTUAL_CLUSTER,
        "POST",
        VIRTUAL_CLUSTERS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let id = reported_text(&answered, ID_MEMBER).unwrap_or_default();
    let arn = reported_text(&answered, ARN_MEMBER).unwrap_or_default();
    if id.is_empty() || arn.is_empty() {
        // There would be no handle a client could call that service with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "the Amazon EMR on EKS control plane answered {CREATE_VIRTUAL_CLUSTER} without \
                 an {ID_MEMBER} and an {ARN_MEMBER}"
            ),
        });
    }
    let attributes = BTreeMap::from([
        (
            EMRCONTAINERS_VIRTUAL_CLUSTER_ARN_ATTRIBUTE.to_string(),
            arn,
        ),
        (
            EMRCONTAINERS_VIRTUAL_CLUSTER_ID_ATTRIBUTE.to_string(),
            id.clone(),
        ),
    ]);
    Ok(Created {
        physical_resource_id: Some(id),
        attributes,
    })
}

/// Delete the virtual cluster a stack created, by the id EMR on EKS minted for it — this
/// resource's physical id. One that service no longer holds, or one whose teardown already
/// started, is already in the state the delete asks for: that operation models no not-found error
/// at all, refusing both as an invalid request, so a delete it refuses is reported and the
/// removal walk below is what decides when the teardown is over.
pub(super) async fn delete_emr_containers_virtual_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    // A virtual cluster this service no longer answers for, or one already being torn down, is
    // nothing left to delete — asked BEFORE the delete, because `DeleteVirtualCluster` refuses
    // both as invalid requests rather than reporting the resource missing.
    match read_virtual_cluster(ctx, region, physical_resource_id).await? {
        None => return Ok(()),
        Some(reported) if reported_state(&reported) == VIRTUAL_CLUSTER_TERMINATED => {
            return Ok(())
        }
        Some(_) => {}
    }
    match call_rest_json_named(
        ctx,
        EMRCONTAINERS_SIGNING_NAME,
        region,
        DELETE_VIRTUAL_CLUSTER,
        "DELETE",
        &virtual_cluster_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == EMRCONTAINERS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether that service has finished removing the virtual cluster a stack deleted.
///
/// `DeleteVirtualCluster` does not take the registration away while the caller waits: it leaves
/// the virtual cluster `TERMINATING` — the state in which "the virtual cluster is being deleted"
/// — and that service goes on answering for the id until it reports it
/// [`VIRTUAL_CLUSTER_TERMINATED`], which is the terminal state of a deleted one. So the deletion
/// is finished once that service reports it there, or stops answering for the id at all, and
/// every other state it still reports is one to wait out.
pub(super) async fn emr_containers_virtual_cluster_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    match read_virtual_cluster(ctx, region, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(reported) => {
            let state = reported_state(&reported);
            if state == VIRTUAL_CLUSTER_TERMINATED {
                Ok(Removal::Gone)
            } else {
                Ok(Removal::Pending(state))
            }
        }
    }
}

/// Bring the tags of the virtual cluster a resource record names to the ones this deployment
/// gives it, through that service's own `TagResource` and `UntagResource`.
///
/// `CreateVirtualCluster`'s `tags` map applies to the virtual cluster that call creates and to
/// none that already exists, and `UpdateVirtualCluster` carries no tag member at all — so this is
/// the one place the set a virtual cluster is to end up carrying, the stack's own tags included,
/// is reconciled. The set is the declaration's own `Tags` beside the ones CloudFormation
/// propagates ([`tags_of`]), the same set the create applied, so a key outside it is one this
/// deployment no longer gives the resource and is removed, and one in it with another value is
/// re-valued. Where the two already agree nothing is called at all, which is what makes this safe
/// to ask on every deployment.
///
/// Those calls address a virtual cluster by its ARN, which is the handle EMR on EKS built rather
/// than one rebuilt here, so it is read back off the virtual cluster itself. One that service no
/// longer holds has no tags to reconcile.
pub(super) async fn retag_emr_containers_virtual_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(arn) = read_virtual_cluster(ctx, region, &resource.physical_resource_id)
        .await?
        .as_ref()
        .and_then(|reported| reported_text(reported, ARN_MEMBER))
    else {
        return Ok(());
    };
    let uri = tags_uri(&arn);
    let held = reported_tag_map(
        &call_rest_json_named(
            ctx,
            EMRCONTAINERS_SIGNING_NAME,
            region,
            LIST_TAGS_FOR_RESOURCE,
            "GET",
            &uri,
            None,
        )
        .await?,
        TAGS_MEMBER,
    );
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_rest_json_named(
            ctx,
            EMRCONTAINERS_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                    .into_iter()
                    .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per key
        // rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json_named(
            ctx,
            EMRCONTAINERS_SIGNING_NAME,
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

/// The virtual cluster's configuration as that service reports it, for drift detection:
/// `DescribeVirtualCluster`'s own record, read by the id the stack published, projected onto the
/// property names the type declares those members as ([`REPORTED_PROPERTIES`]), with the
/// container provider carried as the structure the declaration states it as
/// ([`reported_container_provider`]). One it no longer holds, or one it reports TERMINATED, was
/// deleted — which is what `None` reports.
pub(super) async fn describe_emr_containers_virtual_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(reported) = read_virtual_cluster(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    if reported_state(&reported) == VIRTUAL_CLUSTER_TERMINATED {
        return Ok(None);
    }
    let mut properties = reported_as_properties(&reported, REPORTED_PROPERTIES);
    if let (Some(object), Some(provider)) = (
        properties.as_object_mut(),
        reported_container_provider(&reported),
    ) {
        object.insert(CONTAINER_PROVIDER_PROPERTY.to_string(), provider);
    }
    Ok(Some(properties))
}

/// The virtual cluster record that service holds under `id`, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message).
async fn read_virtual_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        EMRCONTAINERS_SIGNING_NAME,
        region,
        DESCRIBE_VIRTUAL_CLUSTER,
        "GET",
        &virtual_cluster_uri(id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(answered.get(VIRTUAL_CLUSTER_MEMBER).cloned()),
        Err(refusal) if refusal.code == EMRCONTAINERS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `VirtualClusterState` one reported virtual cluster carries, or the empty string for a
/// record reporting none.
fn reported_state(reported: &Value) -> String {
    reported_text(reported, STATE_MEMBER).unwrap_or_default()
}

/// The container provider one reported virtual cluster carries, spelled as the `ContainerProvider`
/// structure a declaration states — every member's initial upper-cased again — so a declared
/// provider is compared against the provider of the same shape that service answers with.
///
/// `None` for a record reporting no provider at all, which is no evidence of anything
/// ([`super::drift`]).
fn reported_container_provider(reported: &Value) -> Option<Value> {
    reported
        .get(CONTAINER_PROVIDER_MEMBER)
        .map(upper_cased_members)
}

/// One reported document with every member name's initial upper-cased, recursively: the inverse of
/// [`camel_cased`] for the one structure both sides shape alike.
fn upper_cased_members(value: &Value) -> Value {
    match value {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(member, nested)| {
                    let mut characters = member.chars();
                    let property = match characters.next() {
                        Some(initial) => {
                            initial.to_ascii_uppercase().to_string() + characters.as_str()
                        }
                        None => String::new(),
                    };
                    (property, upper_cased_members(nested))
                })
                .collect(),
        ),
        Value::Array(entries) => Value::Array(entries.iter().map(upper_cased_members).collect()),
        other => other.clone(),
    }
}

/// The members of one declared property document that reach the create, under the names that call
/// takes them as.
fn carried_members(declared: &Value) -> Result<Map<String, Value>, Refusal> {
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, SCALAR_MEMBERS, &mut request);
    if let Some(value) = properties.get(CONTAINER_PROVIDER_PROPERTY) {
        request.insert(
            CONTAINER_PROVIDER_MEMBER.to_string(),
            camel_cased(value, 0)?,
        );
    }
    Ok(request)
}

/// The URI ONE virtual cluster is addressed at: the collection, then the `id` `@httpLabel`
/// escaped as a single path segment ([`percent_encoded`]), so an id outside that member's own
/// pattern is refused by that operation's validation instead of addressing another path.
fn virtual_cluster_uri(id: &str) -> String {
    format!("{VIRTUAL_CLUSTERS_URI}/{}", percent_encoded(id))
}

/// The URI the tags of ONE resource of that service are addressed at: its own collection and the
/// `resourceArn` label escaped the same way, so the ARN's own `:` and `/` address one virtual
/// cluster rather than another path.
fn tags_uri(resource_arn: &str) -> String {
    format!("{TAGS_URI}/{}", percent_encoded(resource_arn))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The type this file registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it —
    /// and it is a type something PROVISIONS, since a recognised type with no provisioner would
    /// deploy as declared-only.
    #[test]
    fn the_registered_type_is_recognized_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(EMRCONTAINERS_VIRTUAL_CLUSTER),
            "case {EMRCONTAINERS_VIRTUAL_CLUSTER:?}: expected the catalogue of recognised types \
             to carry it, it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(EMRCONTAINERS_VIRTUAL_CLUSTER).is_some(),
            "case {EMRCONTAINERS_VIRTUAL_CLUSTER:?}: expected a provisioner, got none"
        );
    }

    /// A reported container provider is read back under the property names a declaration states
    /// it with, nested members included — which is what lets drift compare the two documents.
    #[test]
    fn a_reported_container_provider_is_read_as_the_declared_structure() {
        let reported = serde_json::json!({
            "id": "a-cluster",
            "containerProvider": {
                "id": "a-cluster",
                "type": "EKS",
                "info": { "eksInfo": { "namespace": "emr-jobs" } }
            }
        });
        assert_eq!(
            reported_container_provider(&reported),
            Some(serde_json::json!({
                "Id": "a-cluster",
                "Type": "EKS",
                "Info": { "EksInfo": { "Namespace": "emr-jobs" } }
            })),
            "case \"a reported provider with a nested namespace\": expected the declared \
             spelling, got {reported}"
        );
        assert_eq!(
            reported_container_provider(&serde_json::json!({ "id": "a-cluster" })),
            None,
            "case \"a record reporting no provider\": expected no provider at all"
        );
    }
}
