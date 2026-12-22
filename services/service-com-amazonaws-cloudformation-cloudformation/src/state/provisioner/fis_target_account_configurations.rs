// SPDX-License-Identifier: CC0-1.0

//! The AWS Fault Injection Service TARGET ACCOUNT CONFIGURATION arms: the per-account
//! configuration an `AWS::FIS::TargetAccountConfiguration` declares on one experiment
//! template, created in the service that owns it so a client's own
//! `GetTargetAccountConfiguration` and `ListTargetAccountConfigurations` read back what the
//! stack deployed. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! A target account configuration is a resource OF an experiment template rather than a named
//! resource of its own: every operation about one is bound under the template's own URI with
//! the target account id as its last segment
//! (`POST|GET|PATCH|DELETE /experimentTemplates/{experimentTemplateId}/\
//! targetAccountConfigurations/{accountId}`, `smithy_query(query="operation",
//! operation="CreateTargetAccountConfiguration,GetTargetAccountConfiguration,\
//! UpdateTargetAccountConfiguration,DeleteTargetAccountConfiguration")` on that service's
//! model), and that service mints no identifier for one. So the PAIR of labels every one of
//! those operations takes is the resource's identity
//! ([`super::template::composite_identity_properties`]) and the physical id of one is them
//! joined, which is what the type's `Ref` returns.
//!
//! The two properties beyond that pair are the create's own members in lower camel case
//! ([`TARGET_ACCOUNT_CONFIGURATION_MEMBERS`]): the role FIS assumes in the target account,
//! and the configuration's description. `clientToken` is the create's `@idempotencyToken`:
//! the computed physical id, which is a function of the stack and the resource's logical id,
//! so the same declaration of the same stack asks for the same configuration rather than a
//! second one — exactly as the experiment template's own create uses it
//! ([`super::application_services::create_experiment_template`]).
//!
//! `UpdateTargetAccountConfiguration` takes those same two members and is this type's UPDATE,
//! so a changed role or description is applied to the configuration the stack already has;
//! neither label can change that way — each addresses the configuration rather than being a
//! value of it — so a declaration re-pointing either half asks for a different configuration
//! and the deployment replaces the resource, which is what a composite identity already makes
//! every part of ([`super::template::replacement_properties`]).
//!
//! The type publishes no `Tags` property and no `Fn::GetAtt` attribute: FIS holds tags on the
//! experiment template, not on one account's configuration of it, so nothing is propagated to
//! one and there is nothing to report beside the identity the declaration itself states.

use super::*;

/// `AWS::FIS::TargetAccountConfiguration`: one target account's configuration on one
/// experiment template, whose `Ref` returns the two labels FIS addresses one by, joined.
pub(in crate::state) const FIS_TARGET_ACCOUNT_CONFIGURATION: &str =
    "AWS::FIS::TargetAccountConfiguration";

/// The two properties that address ONE configuration, in the order the composite identity
/// joins them: the experiment template the configuration is on, then the target account it is
/// for. That is the order AWS publishes the type's primary identifier in, and the order the
/// URI of every operation about one binds them in.
pub(in crate::state) const TARGET_ACCOUNT_CONFIGURATION_IDENTITY: &[&str] =
    &["ExperimentTemplateId", "AccountId"];

/// The properties a declaration cannot leave out: the two that address the configuration, and
/// the role FIS assumes in that account — which `CreateTargetAccountConfiguration` declares
/// `required` and the type publishes "Required: Yes". `Description` is not one of them.
pub(in crate::state) const TARGET_ACCOUNT_CONFIGURATION_REQUIRED: &[&str] =
    &["ExperimentTemplateId", "AccountId", "RoleArn"];

/// The properties that are MEMBERS of the create and of the update rather than labels of
/// their URI, as `(property, member)` pairs: the FIS model spells both in lower camel case and
/// renames neither, so the only difference is the first character's case.
const TARGET_ACCOUNT_CONFIGURATION_MEMBERS: &[(&str, &str)] =
    &[("RoleArn", "roleArn"), ("Description", "description")];

/// The collection one experiment template's target account configurations live in, as the
/// `@http` uri of every one of those operations spells it.
const TARGET_ACCOUNT_CONFIGURATIONS_SEGMENT: &str = "targetAccountConfigurations";

/// The member every one of those operations answers the configuration itself in.
const REPORTED_TARGET_ACCOUNT_CONFIGURATION: &str = "targetAccountConfiguration";

/// The member of the create that carries its `@idempotencyToken`.
const TARGET_ACCOUNT_CONFIGURATION_CLIENT_TOKEN: &str = "clientToken";

/// The URI that addresses ONE target account configuration: the experiment template it is on
/// and the account it is for, the two `@httpLabel`s every operation about one binds.
///
/// Both are read off the DECLARATION, which states each as a property of its own — the
/// experiment template as the id FIS minted for it, which a declaration carries as a reference
/// to the template resource. A declaration missing either names no configuration at all, so
/// the call is refused before it is made rather than sent on a URI that addresses the
/// collection or another service's resource.
fn target_account_configuration_uri(
    resource: &StoredResource,
    declared: &Value,
) -> Result<String, Refusal> {
    let mut labels = Vec::with_capacity(TARGET_ACCOUNT_CONFIGURATION_IDENTITY.len());
    for property in TARGET_ACCOUNT_CONFIGURATION_IDENTITY {
        let Some(text) = declared_text(declared, property) else {
            return Err(Refusal {
                code: MISSING_PROPERTY_CODE.to_string(),
                message: format!("{} declares no {property}", resource.resource_type),
            });
        };
        labels.push(text);
    }
    let [experiment_template_id, account_id] = labels.as_slice() else {
        return Err(Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "{} declares no target account configuration",
                resource.resource_type
            ),
        });
    };
    Ok(format!(
        "{FIS_EXPERIMENT_TEMPLATES_URI}/{}/{TARGET_ACCOUNT_CONFIGURATIONS_SEGMENT}/{}",
        percent_encoded(experiment_template_id),
        percent_encoded(account_id),
    ))
}

/// The members a create or an update carries beside its labels, read off `declared`: the role
/// and the description, each sent only where the declaration states it — an omission being
/// FIS's own validation of the member rather than something decided here.
fn target_account_configuration_members(declared: &Value) -> Map<String, Value> {
    let mut request = Map::new();
    if let Some(properties) = declared.as_object() {
        copy_members(properties, TARGET_ACCOUNT_CONFIGURATION_MEMBERS, &mut request);
    }
    request
}

/// Create the target account configuration an `AWS::FIS::TargetAccountConfiguration`
/// declares, so a client that deployed a multi-account experiment reads the configuration back
/// through `fis GetTargetAccountConfiguration` and `ListTargetAccountConfigurations` on the
/// template it was declared for — and `StartExperiment` really has a role to assume in that
/// account — rather than a template configured for no account at all.
///
/// The configuration is created in the service that OWNS it, so everything the declaration
/// states is resolved by FIS exactly as it is for a client's own call: an experiment template
/// that service does not hold is its own `ResourceNotFoundException`, an account it already
/// carries a configuration for its `ConflictException`, and a role or an account id outside
/// that model's own constraints its `ValidationException` — each failing the resource and
/// rolling the stack back rather than publishing a configuration nothing holds.
///
/// The identity is the one the declaration itself states, so nothing here replaces it: the
/// create answers the configuration FIS stored rather than an identifier of its own.
pub(super) async fn create_fis_target_account_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let uri = target_account_configuration_uri(resource, &resource.properties)?;
    let mut request = target_account_configuration_members(&resource.properties);
    request.insert(
        TARGET_ACCOUNT_CONFIGURATION_CLIENT_TOKEN.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    call_rest_json(
        ctx,
        FIS_SIGNING_NAME,
        region,
        "POST",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::default())
}

/// Apply a changed declaration to the configuration the stack created, through the one call
/// that changes one that exists (`UpdateTargetAccountConfiguration`), which takes exactly the
/// two members the create does.
///
/// The URI is built from the NEW declaration's labels, which a deployment that changed either
/// of them never reaches: a changed label replaces the resource instead
/// ([`super::template::replacement_properties`]).
pub(super) async fn update_fis_target_account_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let uri = target_account_configuration_uri(resource, declared)?;
    let request = target_account_configuration_members(declared);
    call_rest_json(
        ctx,
        FIS_SIGNING_NAME,
        region,
        "PATCH",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::default())
}

/// Delete the configuration a stack created, addressed by the pair FIS keys one by — which its
/// declaration carries and which are this resource's physical id.
///
/// One that service no longer holds (`ResourceNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own values) is already in the state the delete asks
/// for — as is one whose experiment template is already gone, which answers the same code.
pub(super) async fn delete_fis_target_account_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = target_account_configuration_uri(resource, &resource.properties)?;
    match call_rest_json(ctx, FIS_SIGNING_NAME, region, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == FIS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The configuration as FIS reports it, for drift detection: `GetTargetAccountConfiguration`'s
/// own record, read by the same pair the delete addresses it by. One that service no longer
/// holds (`ResourceNotFoundException`) was deleted.
///
/// The three members that record reports are the account it is for, the role and the
/// description, each under the property the type declares it as. The experiment template takes
/// no part in the comparison: the `TargetAccountConfiguration` shape carries no member for it —
/// it is the collection the record lives in — so there is nothing FIS said about it to compare
/// against, and a property the actual document does not carry is not evidence of anything
/// ([`super::drift`]).
pub(super) async fn describe_fis_target_account_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let uri = target_account_configuration_uri(resource, &resource.properties)?;
    let answer = match call_rest_json(ctx, FIS_SIGNING_NAME, region, "GET", &uri, None).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == FIS_RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(reported) = answer.get(REPORTED_TARGET_ACCOUNT_CONFIGURATION) else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        reported,
        &[
            ("AccountId", "accountId"),
            ("RoleArn", "roleArn"),
            ("Description", "description"),
        ],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A declaration of this type: the two labels and the role, as a template states them.
    fn declared(account_id: &str, experiment_template_id: &str) -> Value {
        ::serde_json::json!({
            "AccountId": account_id,
            "ExperimentTemplateId": experiment_template_id,
            "RoleArn": "arn:aws:iam::000000000000:role/fis-target",
            "Description": "a target account",
        })
    }

    /// A stored resource of this type carrying `properties`, as a deployment hands it to the
    /// arms above.
    fn stored(properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Subject".to_string(),
            resource_type: FIS_TARGET_ACCOUNT_CONFIGURATION.to_string(),
            physical_resource_id: "EXT123abc|000000000000".to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The URI every operation about one configuration is bound to is the TEMPLATE's
    /// collection with the account as its last segment, whatever the two values are — and each
    /// is written as ONE segment, so a value carrying URI structure addresses no other
    /// resource.
    #[test]
    fn the_uri_binds_the_template_and_then_the_account() {
        let cases: &[(&str, &str, &str)] = &[
            (
                "000000000000",
                "EXT123abc",
                "/experimentTemplates/EXT123abc/targetAccountConfigurations/000000000000",
            ),
            (
                "123456789012",
                "EXTzzz999",
                "/experimentTemplates/EXTzzz999/targetAccountConfigurations/123456789012",
            ),
            (
                "o-1234567890123456789012345678901234567890",
                "EXT/../other",
                "/experimentTemplates/EXT%2F..%2Fother/targetAccountConfigurations/\
                 o-1234567890123456789012345678901234567890",
            ),
        ];
        for (account_id, experiment_template_id, expected) in cases {
            let resource = stored(declared(account_id, experiment_template_id));
            let uri = target_account_configuration_uri(&resource, &resource.properties)
                .expect("a uri");
            assert_eq!(
                uri, *expected,
                "case {account_id:?}/{experiment_template_id:?}: expected {expected:?}, got \
                 {uri:?}"
            );
        }
    }

    /// A declaration missing either label names no configuration, so no call is made: the
    /// refusal names the property the declaration left out.
    #[test]
    fn a_declaration_missing_a_label_is_refused_before_any_call() {
        let cases: &[(&str, Value)] = &[
            (
                "AccountId",
                ::serde_json::json!({ "ExperimentTemplateId": "EXT123abc" }),
            ),
            (
                "ExperimentTemplateId",
                ::serde_json::json!({ "AccountId": "000000000000" }),
            ),
            ("ExperimentTemplateId", ::serde_json::json!({})),
        ];
        for (missing, properties) in cases {
            let resource = stored(properties.clone());
            let refusal = target_account_configuration_uri(&resource, &resource.properties)
                .expect_err("a refusal");
            assert_eq!(
                refusal.message,
                format!("{FIS_TARGET_ACCOUNT_CONFIGURATION} declares no {missing}"),
                "case {properties}: expected the refusal to name {missing:?}, got {:?}",
                refusal.message
            );
        }
    }

    /// The members that travel in the BODY are the role and the description alone: the two
    /// labels address the configuration rather than being values of it.
    #[test]
    fn only_the_role_and_the_description_travel_in_the_body() {
        let request =
            target_account_configuration_members(&declared("000000000000", "EXT123abc"));
        assert_eq!(
            Value::Object(request.clone()),
            ::serde_json::json!({
                "roleArn": "arn:aws:iam::000000000000:role/fis-target",
                "description": "a target account",
            }),
            "case \"a full declaration\": expected the re-cased members of the create, got \
             {request:?}"
        );
        let without_description = target_account_configuration_members(&::serde_json::json!({
            "AccountId": "000000000000",
            "ExperimentTemplateId": "EXT123abc",
            "RoleArn": "arn:aws:iam::000000000000:role/fis-target",
        }));
        assert_eq!(
            Value::Object(without_description.clone()),
            ::serde_json::json!({ "roleArn": "arn:aws:iam::000000000000:role/fis-target" }),
            "case \"no description\": expected the member to be left out, got \
             {without_description:?}"
        );
    }
}
