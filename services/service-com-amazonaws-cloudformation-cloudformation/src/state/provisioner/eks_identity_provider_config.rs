// SPDX-License-Identifier: CC0-1.0

//! `AWS::EKS::IdentityProviderConfig`: the OpenID Connect identity provider a stack
//! associates with a cluster, associated in Amazon EKS itself.
//!
//! ## Why the association is really made
//!
//! The configuration is the resource every other call about the cluster's OIDC trust
//! resolves: `DescribeIdentityProviderConfig` and `ListIdentityProviderConfigs` report it,
//! `DisassociateIdentityProviderConfig` removes it, the tagging calls address the ARN
//! Amazon EKS minted for it, and the cluster's own Kubernetes API server accepts a token
//! of that issuer only because the association exists. So a stack that reported the
//! resource created while nothing associated anything publishes a configuration that
//! resolves to nothing: the read-back answers `ResourceNotFoundException`, and the cluster
//! trusts no identity provider at all. Associating it where it belongs is what makes each
//! of those answers the owning service's own.
//!
//! ## The properties
//!
//! The type publishes `ClusterName`, `Type`, `IdentityProviderConfigName`, `Oidc` and
//! `Tags`. The cluster is the `@httpLabel` of the associate, the name is the resource's
//! physical id (the `IdentityProviderConfigName` the declaration states, or the name
//! CloudFormation computed for it) and travels as `oidc.identityProviderConfigName`, the
//! `Oidc` members are `OidcIdentityProviderConfigRequest`'s own
//! ([`EKS_OIDC_MEMBERS`]), and the declared tags travel beside the ones CloudFormation
//! gives the resource as the tag MAP that call takes.
//!
//! `Type` names WHICH kind of provider is being associated, and the only one this API has
//! an operation for is `oidc`: "the type of the identity provider configuration. The only
//! type available is `oidc`" (`IdentityProviderConfig$type`), which is also the one member
//! `AssociateIdentityProviderConfig` takes. A declaration naming another type asks for an
//! association no call of that service makes, so it is refused rather than associated as an
//! OIDC provider it did not describe.
//!
//! The association is ASYNCHRONOUS: that call answers an `Update` and leaves the
//! configuration `CREATING`, in which the cluster does not trust the issuer yet, so the
//! resource's creation is held open until Amazon EKS reports it `ACTIVE` — and the
//! disassociation likewise leaves it `DELETING` until that service no longer holds it.

use super::*;

/// The resource type this module provisions.
pub(crate) const EKS_IDENTITY_PROVIDER_CONFIG: &str = "AWS::EKS::IdentityProviderConfig";

/// The URI prefix a cluster's identity provider configurations hang off. Each of the three
/// calls is a POST to an ACTION under it rather than a path addressing one configuration:
/// `…/associate`, `…/describe` and `…/disassociate`, each taking the `{type, name}` pair
/// that identifies a configuration in its BODY
/// (`smithy_query(query="operation",operation="AssociateIdentityProviderConfig,\
/// DescribeIdentityProviderConfig,DisassociateIdentityProviderConfig")` on that service's
/// model).
const EKS_IDENTITY_PROVIDER_CONFIGS_PATH: &str = "identity-provider-configs";

/// The one `IdentityProviderConfig$type` this API publishes an association for.
const EKS_OIDC_TYPE: &str = "oidc";

/// The MEMBER an OIDC provider's configuration travels in, on the associate's request and
/// on the describe's answer alike (`AssociateIdentityProviderConfigRequest$oidc`,
/// `IdentityProviderConfigResponse$oidc`). Spelled like the type token above because that
/// is what the model spells it; it is a different thing, so it is a constant of its own.
const EKS_OIDC_MEMBER: &str = "oidc";

/// The `configStatus` an associated configuration is in force in: the cluster's API server
/// accepts tokens of the issuer once Amazon EKS reports it `ACTIVE`.
const EKS_CONFIG_ACTIVE: &str = "ACTIVE";

/// The `configStatus` a configuration the associate answered starts in, while Amazon EKS
/// carries out the update that associates it. The other two that enum carries — the `ACTIVE`
/// above and the `DELETING` of one being disassociated — are the states no wait brings a
/// configuration being ASSOCIATED out of.
const EKS_CONFIG_CREATING: &str = "CREATING";

/// The property naming the kind of provider the declaration associates.
const EKS_IDENTITY_PROVIDER_TYPE_PROPERTY: &str = "Type";

/// The property carrying the OIDC provider's own configuration, which is the member
/// `AssociateIdentityProviderConfig` takes.
const EKS_OIDC_PROPERTY: &str = "Oidc";

/// The property naming the configuration, which is also the resource's physical id.
const EKS_IDENTITY_PROVIDER_CONFIG_NAME_PROPERTY: &str = "IdentityProviderConfigName";

/// The `Oidc` members `OidcIdentityProviderConfigRequest` takes under its own member name,
/// as (property, member) pairs.
///
/// Source: AWS's CloudFormation resource reference for the type against that request shape
/// (`smithy_query(query="shape",shape="OidcIdentityProviderConfigRequest")`). The Amazon
/// EKS model spells its members in lower camel case and renames none of these, so the only
/// difference is the first character's case. `IdentityProviderConfigName` is not here
/// because the configuration's name is the resource's physical id, which the associate
/// below sends; `RequiredClaims` is not because the type publishes it as a LIST of
/// key-value entries while the call takes a MAP ([`required_claims_map`]).
const EKS_OIDC_MEMBERS: &[(&str, &str)] = &[
    ("ClientId", "clientId"),
    ("GroupsClaim", "groupsClaim"),
    ("GroupsPrefix", "groupsPrefix"),
    ("IssuerUrl", "issuerUrl"),
    ("UsernameClaim", "usernameClaim"),
    ("UsernamePrefix", "usernamePrefix"),
];

/// The `Oidc` property that carries the claims a token must present, and the members each
/// of its entries states them in.
const EKS_REQUIRED_CLAIMS_PROPERTY: &str = "RequiredClaims";
const EKS_REQUIRED_CLAIM_KEY_PROPERTY: &str = "Key";
const EKS_REQUIRED_CLAIM_VALUE_PROPERTY: &str = "Value";

/// The property carrying the tag list CloudFormation gives the configuration, which the
/// associate takes as the tag MAP that call models and which is the one property of this
/// type a change to reaches the configuration that exists.
const EKS_IDENTITY_PROVIDER_CONFIG_TAGS_PROPERTY: &str = "Tags";

/// Every property of the type this arm applies, on the terms
/// [`super::network_and_delivery::EKS_CLUSTER_MAPPED_PROPERTIES`] records: a declared
/// property this list does not carry is REFUSED rather than dropped, because a
/// configuration associated with less than its declaration asked for is not the
/// configuration the template declared.
const EKS_IDENTITY_PROVIDER_CONFIG_MAPPED_PROPERTIES: &[&str] = &[
    "ClusterName",
    EKS_IDENTITY_PROVIDER_CONFIG_NAME_PROPERTY,
    EKS_OIDC_PROPERTY,
    EKS_IDENTITY_PROVIDER_CONFIG_TAGS_PROPERTY,
    EKS_IDENTITY_PROVIDER_TYPE_PROPERTY,
];

/// The `Fn::GetAtt` attribute the type publishes: the ARN Amazon EKS minted for the
/// configuration, which only that service can produce
/// (`OidcIdentityProviderConfig$identityProviderConfigArn`).
const EKS_IDENTITY_PROVIDER_CONFIG_ARN_ATTRIBUTE: &str = "IdentityProviderConfigArn";
/// The member a described configuration reports that ARN under.
const EKS_IDENTITY_PROVIDER_CONFIG_ARN_MEMBER: &str = "identityProviderConfigArn";

/// The members a described configuration reports under this type's own property names, as
/// `(property, member)` pairs, for drift detection.
///
/// Only the scalars that ARE a property of the declaration: the cluster the configuration is
/// on and its own name. The provider's settings come back as that service's own
/// `OidcIdentityProviderConfig` rather than as the request shape a declaration states, so
/// they are not evidence of a declared value ([`super::drift`]), and `Tags` is left out for
/// the same reason as everywhere else here.
const EKS_IDENTITY_PROVIDER_CONFIG_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("ClusterName", "clusterName"),
    (
        EKS_IDENTITY_PROVIDER_CONFIG_NAME_PROPERTY,
        "identityProviderConfigName",
    ),
];

/// The `{type, name}` pair the describe and the disassociate identify one configuration by,
/// as the body those calls take it in.
fn identity_provider_config_reference(name: &str) -> Value {
    serde_json::json!({
        "identityProviderConfig": { "type": EKS_OIDC_TYPE, "name": name },
    })
}

/// The URI of one of the three actions on a cluster's identity provider configurations.
fn identity_provider_config_uri(cluster_name: &str, action: &str) -> String {
    format!(
        "{EKS_CLUSTERS_URI}/{}/{EKS_IDENTITY_PROVIDER_CONFIGS_PATH}/{action}",
        percent_encoded(cluster_name)
    )
}

/// The claims a token must present, as the `requiredClaims` MAP that call takes them.
///
/// The type publishes them as a list of entries, each naming a claim and the value it must
/// have ("`RequiredClaims`: the key-value pairs that describe required claims in the
/// identity token"), while `OidcIdentityProviderConfigRequest$requiredClaims` is a map — so
/// the entries are turned into that map's own entries here. A declaration that states the
/// property as a map already travels through as written.
fn required_claims_map(declared: &Value) -> Option<Value> {
    let stated = declared.get(EKS_REQUIRED_CLAIMS_PROPERTY)?;
    if stated.is_object() {
        return Some(stated.clone());
    }
    let entries = stated.as_array()?;
    let mut claims = Map::new();
    for entry in entries {
        let Some(key) = entry
            .get(EKS_REQUIRED_CLAIM_KEY_PROPERTY)
            .and_then(scalar_text)
        else {
            continue;
        };
        let value = entry
            .get(EKS_REQUIRED_CLAIM_VALUE_PROPERTY)
            .cloned()
            .unwrap_or(Value::Null);
        claims.insert(key, value);
    }
    Some(Value::Object(claims))
}

/// The `oidc` member the associate takes, built from the declaration: the configuration's
/// own name, the members of the declared `Oidc` as that request shape spells them, and the
/// required claims as its map.
fn oidc_request(properties: &Map<String, Value>, name: &str) -> Value {
    let declared = properties.get(EKS_OIDC_PROPERTY).cloned().unwrap_or(Value::Null);
    let mut oidc = match mapped_members(&declared, EKS_OIDC_MEMBERS) {
        Value::Object(members) => members,
        _ => Map::new(),
    };
    oidc.insert(
        "identityProviderConfigName".to_string(),
        Value::String(name.to_string()),
    );
    if let Some(claims) = required_claims_map(&declared) {
        oidc.insert("requiredClaims".to_string(), claims);
    }
    Value::Object(oidc)
}

/// Associate the identity provider an `AWS::EKS::IdentityProviderConfig` declares, in Amazon
/// EKS — so a client that deployed the stack and then calls
/// `eks describe-identity-provider-config` for the declared `{type, name}` reads the
/// configuration back `ACTIVE`, rather than a `ResourceNotFoundException` for an association
/// nothing made.
///
/// The ARN Amazon EKS minted is the attribute the type publishes, and that call answers an
/// `Update` rather than the configuration, so the ARN is read off the configuration that
/// service now holds.
pub(crate) async fn create_eks_identity_provider_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, EKS_IDENTITY_PROVIDER_CONFIG_MAPPED_PROPERTIES)?;
    // The cluster the configuration is associated with and the name it is held under: the
    // same pair every child of a cluster is addressed by ([`EksChildIdentity`]), the cluster
    // from the declaration and the name from the physical id the resource carries.
    let identity = eks_child_identity_of(resource)?;
    let (cluster_name, name) = (identity.cluster_name.clone(), identity.name.clone());
    let declared_type = required_property(resource, EKS_IDENTITY_PROVIDER_TYPE_PROPERTY)?;
    if !declared_type.eq_ignore_ascii_case(EKS_OIDC_TYPE) {
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "Amazon EKS associates no identity provider of type {declared_type} with a \
                 cluster"
            ),
        });
    }
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    request.insert(
        EKS_OIDC_MEMBER.to_string(),
        oidc_request(&properties, &name),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert("tags".to_string(), Value::Object(tags));
    }
    call_rest_json(
        ctx,
        EKS_SIGNING_NAME,
        region,
        "POST",
        &identity_provider_config_uri(&cluster_name, "associate"),
        Some(&Value::Object(request)),
    )
    .await?;
    let mut attributes = BTreeMap::new();
    if let Some(arn) = read_identity_provider_config(ctx, region, &cluster_name, &name)
        .await?
        .as_ref()
        .and_then(|config| config.get(EKS_IDENTITY_PROVIDER_CONFIG_ARN_MEMBER))
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
    {
        attributes.insert(
            EKS_IDENTITY_PROVIDER_CONFIG_ARN_ATTRIBUTE.to_string(),
            arn.to_string(),
        );
    }
    Ok(Created::attributes(attributes))
}

/// Whether Amazon EKS has finished associating the identity provider a stack declared.
///
/// The association is asynchronous: the configuration is reported [`EKS_CONFIG_CREATING`]
/// while that service carries the update out and [`EKS_CONFIG_ACTIVE`] once the cluster
/// trusts the issuer, which is the state the resource's creation is finished in. Every other
/// status is one no wait will bring it out of — one being disassociated out of this stack's
/// reach — so the resource fails with the state that service reports rather than completing
/// as a trust the cluster does not have. A configuration that service no longer holds is in
/// the same position, nothing being left to associate it.
pub(crate) async fn eks_identity_provider_config_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Readiness, Refusal> {
    let (cluster_name, name) = (&identity.cluster_name, &identity.name);
    let Some(config) = read_identity_provider_config(ctx, region, cluster_name, name).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon EKS holds no identity provider configuration {name} on cluster \
             {cluster_name}"
        )));
    };
    match config
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        EKS_CONFIG_ACTIVE => Ok(Readiness::Ready),
        EKS_CONFIG_CREATING => Ok(Readiness::Pending(EKS_CONFIG_CREATING.to_string())),
        other => Ok(Readiness::Failed(format!(
            "Amazon EKS reports identity provider configuration {name} on cluster \
             {cluster_name} as {other}"
        ))),
    }
}

/// The configuration Amazon EKS holds for `{oidc, name}` on `cluster_name`, or `None` when
/// it holds none (`ResourceNotFoundException`, judged on the CODE and never on a message) —
/// which a cluster that service no longer holds answers too.
async fn read_identity_provider_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    cluster_name: &str,
    name: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json(
        ctx,
        EKS_SIGNING_NAME,
        region,
        "POST",
        &identity_provider_config_uri(cluster_name, "describe"),
        Some(&identity_provider_config_reference(name)),
    )
    .await
    {
        Ok(answered) => Ok(answered
            .get("identityProviderConfig")
            .and_then(|config| config.get(EKS_OIDC_MEMBER))
            .cloned()),
        Err(refusal) if refusal.code == EKS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The configuration as Amazon EKS reports it, for drift detection:
/// `DescribeIdentityProviderConfig`'s own record, read by the same pair the delete uses. One
/// that service no longer holds was disassociated.
pub(crate) async fn describe_eks_identity_provider_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let identity = eks_child_identity_of(resource)?;
    Ok(
        read_identity_provider_config(ctx, region, &identity.cluster_name, &identity.name)
            .await?
            .map(|config| {
                reported_as_properties(&config, EKS_IDENTITY_PROVIDER_CONFIG_REPORTED_PROPERTIES)
            }),
    )
}

/// Disassociate the identity provider a stack associated, addressed by the cluster that
/// holds the configuration and the `{type, name}` pair that identifies it.
///
/// A configuration Amazon EKS no longer holds — and a cluster it no longer holds, which took
/// the configuration with it — is already in the state the delete asks for, judged on the
/// CODE and never on a message.
pub(crate) async fn delete_eks_identity_provider_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let identity = eks_child_identity_of(resource)?;
    match call_rest_json(
        ctx,
        EKS_SIGNING_NAME,
        region,
        "POST",
        &identity_provider_config_uri(&identity.cluster_name, "disassociate"),
        Some(&identity_provider_config_reference(&identity.name)),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == EKS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether Amazon EKS has finished disassociating the identity provider a stack deleted.
///
/// The disassociation is asynchronous, exactly as the association is: the call answers with
/// the `Update` that tracks it and `DescribeIdentityProviderConfig` goes on reporting the
/// configuration — in the status that service is taking it off the cluster in — until the
/// update completes, so the configuration is still there when the delete answers and the
/// deletion is finished once that service no longer holds it. Which is what keeps a teardown
/// from deleting the CLUSTER the configuration is still associated with while that is going
/// on. Judged by the ONE reading every child of a cluster is judged by
/// ([`eks_child_removal_of`]); only the read that answers for it is this type's own.
pub(crate) async fn eks_identity_provider_config_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &EksChildIdentity,
) -> Result<Removal, Refusal> {
    Ok(eks_child_removal_of(
        read_identity_provider_config(ctx, region, &identity.cluster_name, &identity.name).await?,
    ))
}

/// Apply a CHANGED `AWS::EKS::IdentityProviderConfig` declaration to the configuration the
/// stack already has.
///
/// Amazon EKS publishes no call that rewrites an association that exists — the cluster, the
/// type, the name and the provider's own settings are `AssociateIdentityProviderConfig`'s to
/// set — so a declaration restating one of those asks for a DIFFERENT association, which the
/// deployment replaces rather than reaching here
/// ([`crate::state::template::replacement_properties`] reads the type's create-only
/// properties). A changed `Tags` list is the one change that is applied in place, through
/// that service's own tagging calls over the ARN it minted
/// ([`retag_eks_identity_provider_config`]), so the configuration keeps its ARN and the
/// trust it was associated with.
///
/// `Ok(None)` is a change no call of that service makes to the configuration that exists,
/// which the deployment then reports as NOT APPLIED rather than as a success that dropped
/// the caller's change.
pub(crate) fn update_eks_identity_provider_config(
    resource: &StoredResource,
    declared: &Value,
) -> Option<Created> {
    changed_properties(&resource.properties, declared)
        .iter()
        .all(|property| property == EKS_IDENTITY_PROVIDER_CONFIG_TAGS_PROPERTY)
        .then(Created::default)
}

/// Bring the tags of the configuration a resource record names to the ones this deployment
/// gives it, through Amazon EKS's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the associate sent, whose `tags` map applies to the
/// configuration that call associates and to no configuration that already exists, no other
/// call of that service about one carrying a tag at all. So a key outside it is one this
/// deployment no longer gives the configuration and is removed, one in it with another value
/// is re-valued, and where the two sets agree nothing is called at all.
///
/// Those two calls address the configuration by the ARN Amazon EKS minted for it, which is
/// what the describe reports; a configuration that service no longer holds has no tags to
/// reconcile.
pub(crate) async fn retag_eks_identity_provider_config(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let identity = eks_child_identity_of(resource)?;
    let Some(config) =
        read_identity_provider_config(ctx, region, &identity.cluster_name, &identity.name).await?
    else {
        return Ok(());
    };
    let Some(arn) = config
        .get(EKS_IDENTITY_PROVIDER_CONFIG_ARN_MEMBER)
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .map(percent_encoded)
    else {
        return Ok(());
    };
    // `OidcIdentityProviderConfig$tags` is "metadata that assists with categorization and
    // organization", a MAP of tag key to value, which is the shape the shared reading of a
    // reported tag map takes.
    let held = reported_tag_map(&config, "tags");
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_rest_json(
            ctx,
            EKS_SIGNING_NAME,
            region,
            "POST",
            &format!("{EKS_TAGS_URI}/{arn}"),
            Some(&serde_json::json!({ "tags": tags_as_map(&added) })),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `UntagResource$tagKeys` is an `@httpQuery` list, so the keys travel in the query
        // string one parameter each, percent-encoded as every value this module writes into
        // a URI is.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json(
            ctx,
            EKS_SIGNING_NAME,
            region,
            "DELETE",
            &format!("{EKS_TAGS_URI}/{arn}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the `oidc` member the associate is sent carries the configuration's own name
    /// and every member of the declared `Oidc`, under the names that request shape spells
    /// them with — and the required claims as the MAP it takes, whichever of the two forms
    /// the declaration states them in.
    ///
    /// Source for the member names: `OidcIdentityProviderConfigRequest`
    /// (`smithy_query(query="shape",shape="OidcIdentityProviderConfigRequest")`), read
    /// through [`EKS_OIDC_MEMBERS`].
    #[test]
    fn the_declared_oidc_configuration_reaches_the_associate_as_its_own_members() {
        // (case, declared `Oidc`, the claims the request must carry)
        let rows: [(&str, Value, Value); 4] = [
            (
                "no claims at all",
                serde_json::json!({
                    "ClientId": "kubernetes",
                    "IssuerUrl": "https://oidc.example.com",
                }),
                Value::Null,
            ),
            (
                "one claim as the type's key-value list",
                serde_json::json!({
                    "ClientId": "kubernetes",
                    "IssuerUrl": "https://oidc.example.com",
                    "RequiredClaims": [{ "Key": "aud", "Value": "kubernetes" }],
                }),
                serde_json::json!({ "aud": "kubernetes" }),
            ),
            (
                "several claims as that list",
                serde_json::json!({
                    "ClientId": "kubernetes",
                    "IssuerUrl": "https://oidc.example.com",
                    "RequiredClaims": [
                        { "Key": "aud", "Value": "kubernetes" },
                        { "Key": "tenant", "Value": "platform" },
                    ],
                }),
                serde_json::json!({ "aud": "kubernetes", "tenant": "platform" }),
            ),
            (
                "claims stated as a map",
                serde_json::json!({
                    "ClientId": "kubernetes",
                    "IssuerUrl": "https://oidc.example.com",
                    "RequiredClaims": { "aud": "kubernetes" },
                }),
                serde_json::json!({ "aud": "kubernetes" }),
            ),
        ];

        for (case, declared, claims) in rows {
            let properties = serde_json::json!({ EKS_OIDC_PROPERTY: declared.clone() });
            let request = oidc_request(
                properties.as_object().expect("an object"),
                "platform-oidc",
            );
            assert_eq!(
                request.get("identityProviderConfigName"),
                Some(&Value::String("platform-oidc".to_string())),
                "case {case:?}: the configuration's own name must travel on the associate, \
                 got {request:?}"
            );
            for (property, member) in EKS_OIDC_MEMBERS {
                assert_eq!(
                    request.get(*member),
                    declared.get(*property),
                    "case {case:?}: member {member} must carry the declared {property}, got \
                     {request:?}"
                );
            }
            match claims {
                Value::Null => assert!(
                    request.get("requiredClaims").is_none(),
                    "case {case:?}: a declaration stating no claims sends none, got {request:?}"
                ),
                expected => assert_eq!(
                    request.get("requiredClaims"),
                    Some(&expected),
                    "case {case:?}: expected the claims as a map, got {request:?}"
                ),
            }
        }
    }

    /// RULE: each of the three calls addresses the cluster as ONE path segment under the
    /// collection that service binds, with the action it is, and identifies the
    /// configuration by the `{type, name}` pair in the body.
    #[test]
    fn each_action_is_addressed_under_the_cluster_it_is_about() {
        for (case, cluster, action, expected) in [
            (
                "a plain cluster name",
                "platform",
                "associate",
                "/clusters/platform/identity-provider-configs/associate",
            ),
            (
                "the describe action",
                "platform",
                "describe",
                "/clusters/platform/identity-provider-configs/describe",
            ),
            (
                "a cluster name carrying characters a path segment escapes",
                "team/platform cluster",
                "disassociate",
                "/clusters/team%2Fplatform%20cluster/identity-provider-configs/disassociate",
            ),
        ] {
            let uri = identity_provider_config_uri(cluster, action);
            assert_eq!(uri, expected, "case {case:?}: the URI is {uri:?}");
        }

        let reference = identity_provider_config_reference("platform-oidc");
        assert_eq!(
            reference,
            serde_json::json!({
                "identityProviderConfig": { "type": "oidc", "name": "platform-oidc" },
            }),
            "the body identifies the configuration by its type and name, got {reference:?}"
        );
    }
}
