// SPDX-License-Identifier: CC0-1.0

//! The `AWS::ECR::RegistryScanningConfiguration` provider: the SCANNING CONFIGURATION the
//! private Amazon ECR registry of an account holds, written through that registry's own API.
//!
//! The declaration states the configuration `PutRegistryScanningConfiguration` takes —
//! documented "Creates or updates the scanning configuration for your private registry" — so
//! that one call is this type's create and its update alike. Neither it nor the read beside it
//! carries an identifier: a registry holds ONE scanning configuration, and the read answers the
//! `registryId` it belongs to, so the resource's identity is that REGISTRY rather than a name of
//! its own.
//!
//! ## Why the configuration is really written
//!
//! A scanning configuration is not a record about a registry: it is what decides whether an
//! image pushed into a repository of that registry is scanned at all, and by what. "When a
//! registry scanning configuration is not defined, by default the BASIC scan type is used"
//! (`PutRegistryScanningConfigurationRequest$scanType`), so a stack that reported this resource
//! created while nothing wrote the configuration leaves the registry scanning on the default and
//! every later read of it — `GetRegistryScanningConfiguration`, and the per-repository
//! configuration that registry derives from it — answering a configuration the template did not
//! ask for. So the deployment makes the call, and the stack fails the resource when that
//! registry refuses it (a scan frequency the declared scan type does not support, a repository
//! filter outside the spelling it admits).
//!
//! ## What its REMOVAL does
//!
//! Amazon ECR publishes no call that takes a scanning configuration off a registry: a registry
//! always reports one. What a removal therefore puts the registry back into is the state a
//! registry with no configuration defined is in — the documented default, the `BASIC` scan type
//! with no scanning rules ([`DEFAULT_SCAN_TYPE`]) — which is written through the same put
//! ([`reset_registry_scanning_configuration`]).

use super::*;

/// The scan type the declaration states, as `PutRegistryScanningConfiguration`'s own member:
/// the property name against the member it is sent under (`smithy_query(query="operation",
/// operation="PutRegistryScanningConfiguration")` — `scanType`, `rules`).
const SCAN_TYPE_PROPERTY: &str = "ScanType";
/// See [`SCAN_TYPE_PROPERTY`].
const SCAN_TYPE_MEMBER: &str = "scanType";

/// The scanning rules the declaration states, read the same way.
const SCANNING_RULES_PROPERTY: &str = "Rules";
/// See [`SCANNING_RULES_PROPERTY`].
const SCANNING_RULES_MEMBER: &str = "rules";

/// One scanning RULE's scalar members, as the property each is declared under against the member
/// `RegistryScanningRule` spells it: the frequency scans run at
/// (`smithy_query(query="shape", shape="RegistryScanningRule")` — `scanFrequency` and
/// `repositoryFilters`, both `@required`).
///
/// `RepositoryFilters` is a LIST of structures of its own, so the members inside it are a table
/// of their own ([`SCANNING_FILTER_MEMBERS`]) rather than a value passed through.
///
/// ONE table for both directions: the request a declaration is sent as
/// ([`declared_scanning_rule`]) and the configuration a drift read reports
/// ([`reported_scanning_rule`]) are the same pairs read each way, so the two cannot come to spell
/// the same member differently.
const SCANNING_RULE_MEMBERS: &[(&str, &str)] = &[("ScanFrequency", "scanFrequency")];

/// The repository filters of such a rule, as the property against that shape's own member.
const SCANNING_RULE_FILTERS_PROPERTY: &str = "RepositoryFilters";
/// See [`SCANNING_RULE_FILTERS_PROPERTY`].
const SCANNING_RULE_FILTERS_MEMBER: &str = "repositoryFilters";

/// One repository FILTER's members, read the same way as the rule's above
/// (`smithy_query(query="shape", shape="ScanningRepositoryFilter")` — `filter` and `filterType`,
/// both `@required`).
const SCANNING_FILTER_MEMBERS: &[(&str, &str)] =
    &[("Filter", "filter"), ("FilterType", "filterType")];

/// The two calls on that configuration, as Amazon ECR's own model names them.
const PUT_REGISTRY_SCANNING_CONFIGURATION: &str = "PutRegistryScanningConfiguration";
const GET_REGISTRY_SCANNING_CONFIGURATION: &str = "GetRegistryScanningConfiguration";

/// The member every answer of that read carries the stored configuration in
/// (`GetRegistryScanningConfigurationResponse$scanningConfiguration`).
const SCANNING_CONFIGURATION_MEMBER: &str = "scanningConfiguration";

/// The scan type a registry reports while no scanning configuration is defined for it: "When a
/// registry scanning configuration is not defined, by default the BASIC scan type is used"
/// (`smithy_query(query="doc", shape="PutRegistryScanningConfigurationRequest",
/// member="scanType")`) — the state a removal of this resource puts the registry back into.
const DEFAULT_SCAN_TYPE: &str = "BASIC";

/// Write the scanning configuration an `AWS::ECR::RegistryScanningConfiguration` declares, so an
/// image pushed into a repository the declared rules cover is really scanned the way the template
/// asked for and that registry's own `GetRegistryScanningConfiguration` answers it.
///
/// The put is documented to create OR update the configuration and a registry holds exactly one,
/// so this is also what applies a CHANGED declaration
/// ([`put_registry_scanning_configuration`]): the configuration in force is replaced rather than
/// doubled.
pub(crate) async fn put_registry_scanning_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        &[SCAN_TYPE_PROPERTY, SCANNING_RULES_PROPERTY],
    )?;
    let request = declared_configuration(declared);
    call_ecr(ctx, region, PUT_REGISTRY_SCANNING_CONFIGURATION, &request).await?;
    // The configuration belongs to the registry the naming rules already computed for this
    // resource, and the put's answer carries no value of its own to adopt.
    Ok(Created::default())
}

/// Put the registry back into the state it is in while NO scanning configuration is defined for
/// it, which is what the removal of this resource does: that registry publishes no call that
/// takes a configuration off it, and the state a caller reads for one that has none is the
/// documented default ([`DEFAULT_SCAN_TYPE`] with no rules).
pub(crate) async fn reset_registry_scanning_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        SCAN_TYPE_MEMBER: DEFAULT_SCAN_TYPE,
        SCANNING_RULES_MEMBER: Value::Array(Vec::new()),
    });
    call_ecr(ctx, region, PUT_REGISTRY_SCANNING_CONFIGURATION, &request).await?;
    Ok(())
}

/// The scanning configuration as Amazon ECR reports it, for drift detection: the scan type and
/// the rules its own read answers for this registry, each under the property that declared it —
/// so the two documents a drift detection compares are in one spelling and a configuration in
/// step with its template is never reported as modified.
pub(crate) async fn describe_registry_scanning_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = call_ecr(
        ctx,
        region,
        GET_REGISTRY_SCANNING_CONFIGURATION,
        &Value::Object(Map::new()),
    )
    .await?;
    let Some(configuration) = answered.get(SCANNING_CONFIGURATION_MEMBER) else {
        return Ok(None);
    };
    let mut properties = Map::new();
    if let Some(scan_type) = configuration
        .get(SCAN_TYPE_MEMBER)
        .filter(|value| !value.is_null())
    {
        properties.insert(SCAN_TYPE_PROPERTY.to_string(), scan_type.clone());
    }
    let reported_rules = configuration
        .get(SCANNING_RULES_MEMBER)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    properties.insert(
        SCANNING_RULES_PROPERTY.to_string(),
        Value::Array(reported_rules.iter().map(reported_scanning_rule).collect()),
    );
    Ok(Some(Value::Object(properties)))
}

/// The configuration the declaration states, as the request the put takes: the scan type under
/// the member it travels as, and each rule mapped member by member onto the ones
/// `RegistryScanningRule` spells.
///
/// A declaration stating no rules is sent with none: `rules` is `@length(min: 0, max: 2)`, so a
/// configuration holding no rule is one that registry takes, and the put REPLACES the
/// configuration — what it carries is the whole of it.
fn declared_configuration(declared: &Value) -> Value {
    let mut request = Map::new();
    if let Some(scan_type) = declared
        .get(SCAN_TYPE_PROPERTY)
        .filter(|value| !value.is_null())
    {
        request.insert(SCAN_TYPE_MEMBER.to_string(), scan_type.clone());
    }
    let declared_rules = declared
        .get(SCANNING_RULES_PROPERTY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    request.insert(
        SCANNING_RULES_MEMBER.to_string(),
        Value::Array(declared_rules.iter().map(declared_scanning_rule).collect()),
    );
    Value::Object(request)
}

/// One declared scanning rule as the `RegistryScanningRule` the put takes: its scalar members
/// under the names that shape spells ([`SCANNING_RULE_MEMBERS`]), and its repository filters each
/// mapped the same way.
fn declared_scanning_rule(rule: &Value) -> Value {
    let mut mapped = mapped_members(rule, SCANNING_RULE_MEMBERS);
    if let Some(members) = mapped.as_object_mut() {
        let filters = rule
            .get(SCANNING_RULE_FILTERS_PROPERTY)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        members.insert(
            SCANNING_RULE_FILTERS_MEMBER.to_string(),
            Value::Array(
                filters
                    .iter()
                    .map(|filter| mapped_members(filter, SCANNING_FILTER_MEMBERS))
                    .collect(),
            ),
        );
    }
    mapped
}

/// One REPORTED scanning rule under the property names the type declares it with — the inverse of
/// [`declared_scanning_rule`], over the same tables.
fn reported_scanning_rule(rule: &Value) -> Value {
    let mut reported = reported_as_properties(rule, SCANNING_RULE_MEMBERS);
    if let (Some(Value::Array(filters)), Some(properties)) = (
        rule.get(SCANNING_RULE_FILTERS_MEMBER),
        reported.as_object_mut(),
    ) {
        properties.insert(
            SCANNING_RULE_FILTERS_PROPERTY.to_string(),
            Value::Array(
                filters
                    .iter()
                    .map(|filter| reported_as_properties(filter, SCANNING_FILTER_MEMBERS))
                    .collect(),
            ),
        );
    }
    reported
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every property the type publishes reaches `PutRegistryScanningConfiguration` under
    /// that call's own member name, nested rules and filters included, and the put always
    /// carries the whole configuration.
    ///
    /// The rows differ along what the rule generalises over: how many rules the declaration
    /// states (none, one, the two the call admits), how many filters a rule carries, and whether
    /// the declaration states the scan type at all.
    #[test]
    fn the_declared_configuration_is_carried_under_the_api_member_names() {
        // (case, the declared properties, the request the put must carry)
        let rows: &[(&str, Value, Value)] = &[
            (
                "a scan type with no rules at all",
                serde_json::json!({"ScanType": "BASIC"}),
                serde_json::json!({"scanType": "BASIC", "rules": []}),
            ),
            (
                "one rule over one filter",
                serde_json::json!({
                    "ScanType": "ENHANCED",
                    "Rules": [{
                        "ScanFrequency": "CONTINUOUS_SCAN",
                        "RepositoryFilters": [{"Filter": "*", "FilterType": "WILDCARD"}],
                    }],
                }),
                serde_json::json!({
                    "scanType": "ENHANCED",
                    "rules": [{
                        "scanFrequency": "CONTINUOUS_SCAN",
                        "repositoryFilters": [{"filter": "*", "filterType": "WILDCARD"}],
                    }],
                }),
            ),
            (
                "the two rules the call admits, the second over two filters",
                serde_json::json!({
                    "ScanType": "ENHANCED",
                    "Rules": [
                        {
                            "ScanFrequency": "SCAN_ON_PUSH",
                            "RepositoryFilters": [{"Filter": "prod", "FilterType": "WILDCARD"}],
                        },
                        {
                            "ScanFrequency": "CONTINUOUS_SCAN",
                            "RepositoryFilters": [
                                {"Filter": "team/*", "FilterType": "WILDCARD"},
                                {"Filter": "base", "FilterType": "WILDCARD"},
                            ],
                        },
                    ],
                }),
                serde_json::json!({
                    "scanType": "ENHANCED",
                    "rules": [
                        {
                            "scanFrequency": "SCAN_ON_PUSH",
                            "repositoryFilters": [{"filter": "prod", "filterType": "WILDCARD"}],
                        },
                        {
                            "scanFrequency": "CONTINUOUS_SCAN",
                            "repositoryFilters": [
                                {"filter": "team/*", "filterType": "WILDCARD"},
                                {"filter": "base", "filterType": "WILDCARD"},
                            ],
                        },
                    ],
                }),
            ),
            (
                "a rule stated without the scan type the registry defaults",
                serde_json::json!({
                    "Rules": [{"ScanFrequency": "MANUAL", "RepositoryFilters": []}],
                }),
                serde_json::json!({
                    "rules": [{"scanFrequency": "MANUAL", "repositoryFilters": []}],
                }),
            ),
        ];
        for (case, properties, expected) in rows {
            let built = declared_configuration(properties);
            assert_eq!(
                &built, expected,
                "case {case:?}: expected the put to carry {expected}, got {built}"
            );
        }
    }

    /// RULE: what that registry reports is read back under the property each member was declared
    /// under, so the document a drift detection compares is in the template's own spelling.
    #[test]
    fn the_reported_rules_are_read_back_under_the_declared_property_names() {
        let reported = serde_json::json!({
            "scanFrequency": "CONTINUOUS_SCAN",
            "repositoryFilters": [{"filter": "team/*", "filterType": "WILDCARD"}],
        });
        let expected = serde_json::json!({
            "ScanFrequency": "CONTINUOUS_SCAN",
            "RepositoryFilters": [{"Filter": "team/*", "FilterType": "WILDCARD"}],
        });
        let read = reported_scanning_rule(&reported);
        assert_eq!(
            read, expected,
            "expected the reported rule as {expected}, got {read}"
        );
    }
}
