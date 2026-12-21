// SPDX-License-Identifier: CC0-1.0

//! The other two REGISTRY-WIDE documents the private Amazon ECR registry of an account holds, as
//! the types a template declares them with: its resource-based POLICY
//! (`AWS::ECR::RegistryPolicy`) and its REPLICATION configuration
//! (`AWS::ECR::ReplicationConfiguration`).
//!
//! Both are in the position the two configurations beside them are in: a registry holds exactly
//! ONE of each, the call that writes one takes no identifier, and the calls that report one answer
//! the `registryId` it belongs to — so each resource's identity is that REGISTRY rather than a
//! name of its own, and the put that creates one is the call that applies a changed declaration to
//! it.
//!
//! ## Why each is really written
//!
//! Neither is a record about a registry. The registry policy is what decides whether a principal
//! of another account may pull from or replicate out of this registry at all, and the replication
//! configuration is what makes an image pushed here appear in the registries its rules name. A
//! stack that reported either resource created while nothing wrote the document leaves the
//! registry answering a read with no policy and no replication rule — so a client that deployed
//! the access its workloads depend on has none of it, and nothing it built on top of that
//! converges.

use super::*;

/// The one property an `AWS::ECR::RegistryPolicy` declares: the policy document the registry is
/// to carry, which is `PutRegistryPolicy`'s own `policyText` member
/// (`smithy_query(query="operation", operation="PutRegistryPolicy")` — `policyText`,
/// `@required`).
const REGISTRY_POLICY_TEXT_PROPERTY: &str = "PolicyText";
/// See [`REGISTRY_POLICY_TEXT_PROPERTY`].
const REGISTRY_POLICY_TEXT_MEMBER: &str = "policyText";

/// The three calls on that policy, as Amazon ECR's own model names them.
const PUT_REGISTRY_POLICY: &str = "PutRegistryPolicy";
const GET_REGISTRY_POLICY: &str = "GetRegistryPolicy";
const DELETE_REGISTRY_POLICY: &str = "DeleteRegistryPolicy";

/// The error code that registry answers for a registry carrying NO policy
/// (`RegistryPolicyNotFoundException`, the modelled refusal of both the read and the delete),
/// which is what says a removal has nothing left to take off and a read nothing to report.
const REGISTRY_POLICY_NOT_FOUND: &str = "RegistryPolicyNotFoundException";

/// The one property an `AWS::ECR::ReplicationConfiguration` declares: the configuration itself,
/// which is `PutReplicationConfiguration`'s own `replicationConfiguration` member
/// (`smithy_query(query="operation", operation="PutReplicationConfiguration")` —
/// `replicationConfiguration`, `@required`).
const REPLICATION_CONFIGURATION_PROPERTY: &str = "ReplicationConfiguration";
/// See [`REPLICATION_CONFIGURATION_PROPERTY`].
const REPLICATION_CONFIGURATION_MEMBER: &str = "replicationConfiguration";

/// The rules that configuration states, as the property against the member `ReplicationConfiguration`
/// spells it (`smithy_query(query="shape", shape="ReplicationConfiguration")` — `rules`,
/// `@required`, `@length(min: 0, max: 25)`).
const REPLICATION_RULES_PROPERTY: &str = "Rules";
/// See [`REPLICATION_RULES_PROPERTY`].
const REPLICATION_RULES_MEMBER: &str = "rules";

/// One replication RULE's scalar members, as the property each is declared under against the
/// member `ReplicationRule` spells it (`smithy_query(query="shape", shape="ReplicationRule")` —
/// `destinations` `@required`, `repositoryFilters`, `deleteReplication`).
///
/// The two LISTS inside it are tables of their own ([`REPLICATION_DESTINATION_MEMBERS`] and
/// [`REPLICATION_FILTER_MEMBERS`]) rather than values passed through.
const REPLICATION_RULE_MEMBERS: &[(&str, &str)] = &[("DeleteReplication", "deleteReplication")];

/// The destinations of such a rule, as the property against that shape's own member, and the
/// members of one destination (`smithy_query(query="shape", shape="ReplicationDestination")` —
/// `region` and `registryId`, both `@required`).
const REPLICATION_DESTINATIONS_PROPERTY: &str = "Destinations";
/// See [`REPLICATION_DESTINATIONS_PROPERTY`].
const REPLICATION_DESTINATIONS_MEMBER: &str = "destinations";
/// See [`REPLICATION_DESTINATIONS_PROPERTY`].
const REPLICATION_DESTINATION_MEMBERS: &[(&str, &str)] =
    &[("Region", "region"), ("RegistryId", "registryId")];

/// The repository filters of such a rule, read the same way
/// (`smithy_query(query="shape", shape="RepositoryFilter")` — `filter` and `filterType`, both
/// `@required`).
const REPLICATION_FILTERS_PROPERTY: &str = "RepositoryFilters";
/// See [`REPLICATION_FILTERS_PROPERTY`].
const REPLICATION_FILTERS_MEMBER: &str = "repositoryFilters";
/// See [`REPLICATION_FILTERS_PROPERTY`].
const REPLICATION_FILTER_MEMBERS: &[(&str, &str)] =
    &[("Filter", "filter"), ("FilterType", "filterType")];

/// The two calls on that configuration, as Amazon ECR's own model names them.
const PUT_REPLICATION_CONFIGURATION: &str = "PutReplicationConfiguration";
const DESCRIBE_REGISTRY: &str = "DescribeRegistry";

/// Write the policy an `AWS::ECR::RegistryPolicy` declares onto the registry, which is both this
/// type's create and its UPDATE: `PutRegistryPolicy` is the one call that writes a registry's
/// policy and a registry holds exactly one, so a stack that re-states the document replaces the
/// one in force rather than making a second policy.
pub(crate) async fn put_registry_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        &[REGISTRY_POLICY_TEXT_PROPERTY],
    )?;
    let policy = declared
        .get(REGISTRY_POLICY_TEXT_PROPERTY)
        .and_then(document_text)
        .ok_or_else(|| Refusal {
            code: INVALID_PROPERTY_CODE.to_string(),
            message: format!(
                "the {REGISTRY_POLICY_TEXT_PROPERTY} of {} declares no policy document",
                resource.resource_type
            ),
        })?;
    let request = serde_json::json!({ REGISTRY_POLICY_TEXT_MEMBER: policy });
    call_ecr(ctx, region, PUT_REGISTRY_POLICY, &request).await?;
    // The policy belongs to the registry the naming rules already computed for this resource, so
    // there is nothing of the answer to adopt.
    Ok(Created::default())
}

/// Take the registry's policy away, which is what the removal of this resource is: the call
/// carries no identifier, because the policy it removes is the one the registry holds. A registry
/// carrying none is already in the state the removal asks for; judged on the CODE and never on a
/// message.
pub(crate) async fn delete_registry_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<(), Refusal> {
    match call_ecr(
        ctx,
        region,
        DELETE_REGISTRY_POLICY,
        &Value::Object(Map::new()),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == REGISTRY_POLICY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The policy as Amazon ECR reports it, for drift detection: the document its own read answers for
/// this registry, under the property that declared it — so the two documents a drift detection
/// compares are in one spelling.
///
/// A registry that carries none reports nothing here, which is the state its removal leaves.
pub(crate) async fn describe_registry_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = match call_ecr(ctx, region, GET_REGISTRY_POLICY, &Value::Object(Map::new())).await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == REGISTRY_POLICY_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(policy) = answered
        .get(REGISTRY_POLICY_TEXT_MEMBER)
        .filter(|value| !value.is_null())
    else {
        return Ok(None);
    };
    let mut properties = Map::new();
    properties.insert(REGISTRY_POLICY_TEXT_PROPERTY.to_string(), policy.clone());
    Ok(Some(Value::Object(properties)))
}

/// Write the replication configuration an `AWS::ECR::ReplicationConfiguration` declares onto the
/// registry, which is both this type's create and its UPDATE for the same reason the policy's put
/// is: that one call writes a registry's configuration and a registry holds exactly one.
pub(crate) async fn put_replication_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        &[REPLICATION_CONFIGURATION_PROPERTY],
    )?;
    let configuration = declared
        .get(REPLICATION_CONFIGURATION_PROPERTY)
        .filter(|value| !value.is_null())
        .ok_or_else(|| Refusal {
            code: INVALID_PROPERTY_CODE.to_string(),
            message: format!(
                "the {REPLICATION_CONFIGURATION_PROPERTY} of {} declares no configuration",
                resource.resource_type
            ),
        })?;
    let request = serde_json::json!({
        REPLICATION_CONFIGURATION_MEMBER: declared_replication(configuration),
    });
    call_ecr(ctx, region, PUT_REPLICATION_CONFIGURATION, &request).await?;
    Ok(Created::default())
}

/// Put the registry back into the state it is in while NO replication is configured for it, which
/// is what the removal of this resource does: that registry publishes no call that takes a
/// replication configuration off it — `DescribeRegistry` always reports one — and the state a
/// registry with none configured is in is the configuration holding no rule
/// (`rules` is `@length(min: 0, max: 25)`).
pub(crate) async fn reset_replication_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        REPLICATION_CONFIGURATION_MEMBER: {REPLICATION_RULES_MEMBER: []},
    });
    call_ecr(ctx, region, PUT_REPLICATION_CONFIGURATION, &request).await?;
    Ok(())
}

/// The replication configuration as Amazon ECR reports it, for drift detection:
/// `DescribeRegistry`'s own account of this registry, with each member read back under the
/// property that declared it.
pub(crate) async fn describe_replication_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = call_ecr(ctx, region, DESCRIBE_REGISTRY, &Value::Object(Map::new())).await?;
    let Some(configuration) = answered
        .get(REPLICATION_CONFIGURATION_MEMBER)
        .filter(|value| !value.is_null())
    else {
        return Ok(None);
    };
    let mut properties = Map::new();
    properties.insert(
        REPLICATION_CONFIGURATION_PROPERTY.to_string(),
        reported_replication(configuration),
    );
    Ok(Some(Value::Object(properties)))
}

/// The configuration the declaration states, as the `replicationConfiguration` the put takes: its
/// rules, each mapped member by member onto the ones `ReplicationRule` spells, with the two lists
/// inside a rule mapped the same way.
fn declared_replication(declared: &Value) -> Value {
    let rules = declared
        .get(REPLICATION_RULES_PROPERTY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut configuration = Map::new();
    configuration.insert(
        REPLICATION_RULES_MEMBER.to_string(),
        Value::Array(rules.iter().map(declared_replication_rule).collect()),
    );
    Value::Object(configuration)
}

/// One declared replication rule as the `ReplicationRule` the put takes.
fn declared_replication_rule(rule: &Value) -> Value {
    let mut mapped = mapped_members(rule, REPLICATION_RULE_MEMBERS);
    let Some(members) = mapped.as_object_mut() else {
        return mapped;
    };
    for (property, member, pairs) in [
        (
            REPLICATION_DESTINATIONS_PROPERTY,
            REPLICATION_DESTINATIONS_MEMBER,
            REPLICATION_DESTINATION_MEMBERS,
        ),
        (
            REPLICATION_FILTERS_PROPERTY,
            REPLICATION_FILTERS_MEMBER,
            REPLICATION_FILTER_MEMBERS,
        ),
    ] {
        let Some(declared) = rule.get(property).and_then(Value::as_array) else {
            continue;
        };
        members.insert(
            member.to_string(),
            Value::Array(
                declared
                    .iter()
                    .map(|element| mapped_members(element, pairs))
                    .collect(),
            ),
        );
    }
    mapped
}

/// The REPORTED configuration under the property names the type declares it with — the inverse of
/// [`declared_replication`], over the same tables.
fn reported_replication(configuration: &Value) -> Value {
    let rules = configuration
        .get(REPLICATION_RULES_MEMBER)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut reported = Map::new();
    reported.insert(
        REPLICATION_RULES_PROPERTY.to_string(),
        Value::Array(rules.iter().map(reported_replication_rule).collect()),
    );
    Value::Object(reported)
}

/// One REPORTED replication rule under those property names.
fn reported_replication_rule(rule: &Value) -> Value {
    let mut reported = reported_as_properties(rule, REPLICATION_RULE_MEMBERS);
    let Some(properties) = reported.as_object_mut() else {
        return reported;
    };
    for (property, member, pairs) in [
        (
            REPLICATION_DESTINATIONS_PROPERTY,
            REPLICATION_DESTINATIONS_MEMBER,
            REPLICATION_DESTINATION_MEMBERS,
        ),
        (
            REPLICATION_FILTERS_PROPERTY,
            REPLICATION_FILTERS_MEMBER,
            REPLICATION_FILTER_MEMBERS,
        ),
    ] {
        let Some(held) = rule.get(member).and_then(Value::as_array) else {
            continue;
        };
        properties.insert(
            property.to_string(),
            Value::Array(
                held.iter()
                    .map(|element| reported_as_properties(element, pairs))
                    .collect(),
            ),
        );
    }
    reported
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every property a replication configuration publishes reaches
    /// `PutReplicationConfiguration` under that call's own member name, nested destinations and
    /// filters included, and the put always carries the whole configuration.
    ///
    /// The rows differ along what the rule generalises over: how many rules the declaration states
    /// (none, one, two), whether a rule carries repository filters at all, and how many
    /// destinations one rule replicates to.
    #[test]
    fn the_declared_replication_is_carried_under_the_api_member_names() {
        // (case, the declared configuration, the configuration the put must carry)
        let rows: &[(&str, Value, Value)] = &[
            (
                "a configuration holding no rule",
                serde_json::json!({"Rules": []}),
                serde_json::json!({"rules": []}),
            ),
            (
                "one rule to one destination, unfiltered",
                serde_json::json!({"Rules": [{
                    "Destinations": [{"Region": "us-west-2", "RegistryId": "000000000000"}],
                }]}),
                serde_json::json!({"rules": [{
                    "destinations": [{"region": "us-west-2", "registryId": "000000000000"}],
                }]}),
            ),
            (
                "two rules, the first filtered and replicating to two destinations",
                serde_json::json!({"Rules": [
                    {
                        "Destinations": [
                            {"Region": "us-west-2", "RegistryId": "000000000000"},
                            {"Region": "eu-west-1", "RegistryId": "000000000000"},
                        ],
                        "RepositoryFilters": [
                            {"Filter": "prod", "FilterType": "PREFIX_MATCH"},
                        ],
                    },
                    {
                        "Destinations": [{"Region": "ap-south-1", "RegistryId": "000000000000"}],
                    },
                ]}),
                serde_json::json!({"rules": [
                    {
                        "destinations": [
                            {"region": "us-west-2", "registryId": "000000000000"},
                            {"region": "eu-west-1", "registryId": "000000000000"},
                        ],
                        "repositoryFilters": [
                            {"filter": "prod", "filterType": "PREFIX_MATCH"},
                        ],
                    },
                    {
                        "destinations": [{"region": "ap-south-1", "registryId": "000000000000"}],
                    },
                ]}),
            ),
        ];
        for (case, declared, expected) in rows {
            let built = declared_replication(declared);
            assert_eq!(
                &built, expected,
                "case {case:?}: expected the put to carry {expected}, got {built}"
            );
        }
    }

    /// RULE: what that registry reports is read back under the property each member was declared
    /// under, so the document a drift detection compares is in the template's own spelling.
    #[test]
    fn the_reported_replication_is_read_back_under_the_declared_property_names() {
        let reported = serde_json::json!({"rules": [{
            "destinations": [{"region": "us-west-2", "registryId": "000000000000"}],
            "repositoryFilters": [{"filter": "prod", "filterType": "PREFIX_MATCH"}],
        }]});
        let expected = serde_json::json!({"Rules": [{
            "Destinations": [{"Region": "us-west-2", "RegistryId": "000000000000"}],
            "RepositoryFilters": [{"Filter": "prod", "FilterType": "PREFIX_MATCH"}],
        }]});
        let read = reported_replication(&reported);
        assert_eq!(
            read, expected,
            "expected the reported configuration as {expected}, got {read}"
        );
    }
}
