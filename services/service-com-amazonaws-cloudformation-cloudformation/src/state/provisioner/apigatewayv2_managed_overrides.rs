// SPDX-License-Identifier: CC0-1.0

//! The Amazon API Gateway v2 MANAGED-OVERRIDE arms: the overrides an
//! `AWS::ApiGatewayV2::ApiGatewayManagedOverrides` declares, applied in that service to the
//! resources API Gateway itself manages for an api. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! ## What the resource IS
//!
//! Quick create makes an api together with the three resources that serve it — "if you
//! created an API using quick create, the resulting integration/route/stage is managed by
//! API Gateway" (`Integration$ApiGatewayManaged`, `Route$ApiGatewayManaged`,
//! `Stage$ApiGatewayManaged`) — and none of them is declared by a template, so a client has
//! no `AWS::ApiGatewayV2::Stage` or `::Route` of their own to configure them through. This
//! type is how a template reaches them: its `Stage`, `Route` and `Integration` properties
//! carry the members of each one's own PATCH, applied to whichever resource of that kind the
//! api reports as API Gateway-managed.
//!
//! So the resource owns no resource of its own. It is a set of values written ONTO resources
//! API Gateway made, and that is what each arm here does:
//!
//! * CREATE applies every override the declaration states, through that resource's own
//!   `UpdateStage` / `UpdateRoute` / `UpdateIntegration`;
//! * UPDATE applies the CHANGED declaration the same way, so an edited override reaches the
//!   managed resource rather than being dropped — and a member the revision no longer states is
//!   given back the value it would have had with no override at all ([`restored_overrides`]),
//!   because the resource is brought to the declaration it is HANDED;
//! * DELETE applies nothing. The values live on resources this resource never created and
//!   that outlive it — API Gateway publishes no call that restores a managed resource's
//!   default — so removing the override resource leaves the api serving exactly what the
//!   override put there, which is the contract a client that removes one gets.
//!
//! An api that reports NO managed resource of the kind an override names is refused rather
//! than reported configured: there is nothing the override could have been applied to, and a
//! client reading the stack as complete would find the api serving its own defaults. What the
//! provider reports there is that it could not FIND what the declaration addressed
//! ([`not_found_message`]).

use super::*;

/// The resource type these arms serve.
///
/// Visible to the rest of this service's state because the catalogue of declarable types,
/// the naming rules and the return-value catalogue each key their entry for it by this name.
pub(in crate::state) const APIGATEWAYV2_MANAGED_OVERRIDES: &str =
    "AWS::ApiGatewayV2::ApiGatewayManagedOverrides";

/// The property naming the api whose managed resources the overrides are written onto, which
/// is what every call this module makes is bound under.
pub(in crate::state) const MANAGED_OVERRIDES_API_ID: &str = "ApiId";

/// The one value this type publishes: the resource's own id, which no service assigns — the
/// overrides are not a resource of API Gateway v2 — so it is the identifier the naming rules
/// computed, exactly as the singleton settings of the REST control plane publish theirs.
///
/// Visible to the rest of this service's state because the return-value catalogue names the
/// attribute it computes that identifier for by it.
pub(in crate::state) const MANAGED_OVERRIDES_ID_ATTRIBUTE: &str = "Id";

/// ONE kind of API Gateway-managed resource an override can be written onto.
struct ManagedResource {
    /// The property of the type that carries that resource's overrides.
    property: &'static str,
    /// The last segment of the collection it lives in under the api, as the `@http` uri of
    /// every operation on one spells it.
    collection: &'static str,
    /// The member a read of that collection reports the resource's own identifier in, which
    /// is the `@httpLabel` its PATCH takes beside the api.
    identified_by: &'static str,
    /// The members of that PATCH whose value is a MAP of the caller's own keys, which keep
    /// them ([`lower_camel_members_except_data_keys`]), named as the model spells them.
    data_keys: &'static [&'static str],
}

/// The three kinds, in the order the type publishes their properties.
///
/// Source: the type's own property set — `Integration`, `Route` and `Stage`, each an
/// overrides structure whose members are the ones that resource's own patch takes
/// (`UpdateIntegration`, `UpdateRoute`, `UpdateStage`) — beside the `ApiId` that addresses
/// them.
const MANAGED_RESOURCES: &[ManagedResource] = &[
    ManagedResource {
        property: "Integration",
        collection: "integrations",
        identified_by: "integrationId",
        data_keys: &[],
    },
    ManagedResource {
        property: "Route",
        collection: "routes",
        identified_by: "routeId",
        data_keys: &[],
    },
    ManagedResource {
        property: "Stage",
        collection: "stages",
        // `UpdateStage` takes the route settings keyed by route key and the stage variables
        // keyed by variable name: both are maps of the caller's own keys, so the keys travel
        // as the declaration spells them.
        identified_by: "stageName",
        data_keys: &["routeSettings", "stageVariables"],
    },
];

/// The member every read of one of those collections reports the API Gateway-managed flag in.
const API_GATEWAY_MANAGED_MEMBER: &str = "apiGatewayManaged";

/// The member a collection read answers its records under.
const ITEMS_MEMBER: &str = "items";

/// Write the overrides an `AWS::ApiGatewayV2::ApiGatewayManagedOverrides` declares onto the
/// api's API Gateway-managed resources, so a client that deployed the stack reads them back
/// through that service's own `GetStage`, `GetRoute` and `GetIntegration` — and the api
/// really serves what the template configured — rather than a stack reporting a resource
/// that changed nothing.
pub(in crate::state) async fn create_apigatewayv2_managed_overrides(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    apply_apigatewayv2_managed_overrides(ctx, region, resource, &resource.properties).await?;
    managed_overrides_created(resource)
}

/// Apply a CHANGED declaration, through the same patches the create makes: the override a
/// client edited reaches the managed resource it was declared for, under the same api.
pub(in crate::state) async fn update_apigatewayv2_managed_overrides(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    apply_apigatewayv2_managed_overrides(ctx, region, resource, declared).await?;
    managed_overrides_created(resource)
}

/// The identity this resource carries: the api whose managed resources the overrides are
/// written onto, which is what its `Ref` resolves to and the one identifier every patch it
/// makes takes. The overrides are no resource of API Gateway v2, so there is no id that
/// service could have minted for them.
fn managed_overrides_created(resource: &StoredResource) -> Result<Created, Refusal> {
    let api_id = required_property(resource, MANAGED_OVERRIDES_API_ID)?;
    let mut attributes = BTreeMap::new();
    attributes.insert(MANAGED_OVERRIDES_ID_ATTRIBUTE.to_string(), api_id.clone());
    Ok(Created {
        physical_resource_id: Some(api_id),
        attributes,
    })
}

/// Removing the overrides asks nothing of API Gateway v2.
///
/// What this resource ever was is values written onto a stage, a route and an integration
/// that service manages for the api and that this resource did not create: they are still
/// the api's own configuration once the override resource is gone, and that service publishes
/// no call that puts a managed resource back to the default it had before. So the effect
/// PERSISTS, which is what a client who removes the resource from a template is left with.
pub(in crate::state) fn delete_apigatewayv2_managed_overrides() -> Result<(), Refusal> {
    Ok(())
}

/// What API Gateway v2 reports about this resource, for drift detection: whether the api
/// whose managed resources carry the overrides is still there.
///
/// The overrides are no resource of that service, so there is no record of them to read and
/// nothing of the declaration to compare — the type's three properties are each a STRUCTURE,
/// which takes no part in the comparison anyway, the position every arm whose property is not
/// a scalar is in (see `super::drift`). An api that service no longer holds carries no managed
/// resource either, so the overrides are gone with it.
pub(in crate::state) async fn describe_apigatewayv2_managed_overrides(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let api_id = required_property(resource, MANAGED_OVERRIDES_API_ID)?;
    let uri = format!(
        "{APIGATEWAYV2_URI_PREFIX}/apis/{}",
        percent_encoded(&api_id)
    );
    match call_rest_json(ctx, API_GATEWAY_SIGNING_NAME, region, "GET", &uri, None).await {
        Ok(_) => Ok(Some(Value::Object(Map::new()))),
        Err(refusal) if refusal.code == API_GATEWAY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The ONE write this module makes, shared by the create and the update so neither can apply
/// an override the other would not: every kind the declaration states overrides for, patched
/// onto the resource of that kind the api reports as API Gateway-managed.
///
/// A member an EARLIER revision overrode and this declaration no longer states is part of that
/// one write: the resource is brought to the declaration it is HANDED, so such a member is given
/// back the value it would have had with no override at all ([`dropped_properties`] and
/// [`restored_overrides`]) rather than left at what an earlier revision put there. That is the
/// same reading every other property of this emulator's API Gateway v2 declarations takes of a
/// DROPPED value ([`super::apigatewayv2_clear_dropped_properties`]).
async fn apply_apigatewayv2_managed_overrides(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<(), Refusal> {
    let api_id = required_property(resource, MANAGED_OVERRIDES_API_ID)?;
    for managed in MANAGED_RESOURCES {
        let stated = stated_overrides(declared, managed);
        let dropped = dropped_properties(&resource.properties, declared, managed);
        if stated.is_none() && !restores_anything(&dropped, managed) {
            continue;
        }
        // The api's own `ProtocolType`, read off the owning service for the dropped members whose
        // default is the PROTOCOL's ([`restored_from_the_apis_protocol`]) and for no other
        // revision, so a declaration that dropped none of them asks nothing extra of it.
        let protocol_type = match dropped
            .keys()
            .any(|property| restored_from_the_apis_protocol(property, managed))
        {
            true => Some(apigatewayv2_api_protocol_type(ctx, region, &api_id).await?),
            false => ::std::option::Option::None,
        };
        let dropped = restored_overrides(&dropped, managed, protocol_type.as_deref());
        let collection = managed_collection_uri(&api_id, managed);
        let identifier = managed_identifier(
            ctx,
            region,
            &collection,
            managed,
            &resource.resource_type,
            &api_id,
        )
        .await?;
        let mut request = match stated {
            Some(overrides) => {
                lower_camel_members_except_data_keys(&overrides, 0, managed.data_keys)?
            }
            None => Value::Object(Map::new()),
        };
        // The members this revision no longer states, carried in the SAME patch as the ones it
        // does: one call brings the managed resource to the declaration it was handed.
        if let (Some(dropped), Some(members)) = (dropped, request.as_object_mut()) {
            let cleared = lower_camel_members_except_data_keys(&dropped, 0, managed.data_keys)?;
            for (member, value) in cleared.as_object().into_iter().flatten() {
                members.entry(member.clone()).or_insert(value.clone());
            }
        }
        call_rest_json(
            ctx,
            API_GATEWAY_SIGNING_NAME,
            region,
            "PATCH",
            &format!("{collection}/{}", percent_encoded(&identifier)),
            Some(&request),
        )
        .await?;
    }
    Ok(())
}

/// The override members `stored` states for one kind of managed resource that `declared` no
/// longer states, each with the value the earlier revision overrode it WITH.
///
/// A declaration is the whole of what the resource asks for, so a member it stops stating is one
/// the managed resource must stop carrying: a client that removes an override and reads the
/// resource back finds the value API Gateway itself gave it, not the one an earlier revision
/// wrote. WHICH value puts each of them back is [`restored_overrides`]'s.
fn dropped_properties(
    stored: &Value,
    declared: &Value,
    managed: &ManagedResource,
) -> Map<String, Value> {
    let Some(previous) = stated_overrides(stored, managed) else {
        return Map::new();
    };
    let Some(previous) = previous.as_object() else {
        return Map::new();
    };
    let stated = stated_overrides(declared, managed);
    previous
        .iter()
        .filter(|(property, _value)| {
            stated
                .as_ref()
                .and_then(|stated| stated.get(*property))
                .is_none_or(Value::is_null)
        })
        .map(|(property, value)| (property.clone(), value.clone()))
        .collect()
}

/// The members `dropped` holds, each carried as the value that puts the managed resource back to
/// what it reports with NO override of that member at all — or `None` where none of them can be
/// put back.
///
/// `protocol_type` is the api's own `ProtocolType`, needed only for the members whose restored
/// value is the protocol's own default ([`restored_from_the_apis_protocol`]).
fn restored_overrides(
    dropped: &Map<String, Value>,
    managed: &ManagedResource,
    protocol_type: Option<&str>,
) -> Option<Value> {
    let restored: Map<String, Value> = dropped
        .iter()
        .filter_map(|(property, value)| {
            restoring_value(property, value, managed, protocol_type)
                .map(|restored| (property.clone(), restored))
        })
        .collect();
    (!restored.is_empty()).then(|| Value::Object(restored))
}

/// Whether ANY member of `dropped` has a value that puts the managed resource back, which is what
/// decides whether a revision that states no override of this kind asks for a patch at all.
///
/// The members whose restored value is the api's protocol default always do
/// ([`restored_from_the_apis_protocol`]), and the others are judged without one, since no value
/// [`restoring_value`] answers for them depends on the protocol.
fn restores_anything(dropped: &Map<String, Value>, managed: &ManagedResource) -> bool {
    dropped.iter().any(|(property, value)| {
        restored_from_the_apis_protocol(property, managed)
            || restoring_value(property, value, managed, ::std::option::Option::None).is_some()
    })
}

/// Whether the value that restores the override `property` is the api's own PROTOCOL default —
/// the one member of these overrides whose default the model states per protocol.
///
/// `Integration$TimeoutInMillis` is "Custom timeout between 50 and 29,000 milliseconds for
/// WebSocket APIs and between 50 and 30,000 milliseconds for HTTP APIs. The default timeout is 29
/// seconds for WebSocket APIs and 30 seconds for HTTP APIs"
/// (`smithy_query(query="doc",shape="UpdateIntegrationRequest",member="TimeoutInMillis")`), so
/// the value the managed integration carries with no override of it is that protocol's default
/// ([`default_integration_timeout_millis`]) rather than the absence of a value.
///
/// No other member of these three override sets is restored from a documented default: the model
/// documents one for `UpdateStage$AutoDeploy` ("The default value is false") but the stage API
/// Gateway manages for a quick-created api is "configured to automatically deploy changes"
/// (`Stage$ApiGatewayManaged`), so that default is not the value THAT resource carries with no
/// override, and the rest state no default at all.
fn restored_from_the_apis_protocol(property: &str, managed: &ManagedResource) -> bool {
    managed.property == INTEGRATION_OVERRIDES
        && property.eq_ignore_ascii_case(INTEGRATION_TIMEOUT_IN_MILLIS)
}

/// The property that carries the managed INTEGRATION's overrides, and the member of it whose
/// restored value the api's protocol decides.
const INTEGRATION_OVERRIDES: &str = "Integration";
const INTEGRATION_TIMEOUT_IN_MILLIS: &str = "TimeoutInMillis";

/// The timeout an integration of an api of `protocol_type` carries when nothing overrode it: "The
/// default timeout is 29 seconds for WebSocket APIs and 30 seconds for HTTP APIs"
/// (`Integration$TimeoutInMillis`), in the milliseconds the member is stated in.
///
/// `ProtocolType` is an enum of exactly `HTTP | WEBSOCKET`, so the HTTP arm covers every other
/// value a later model could carry — the protocol quick create makes a managed integration for.
fn default_integration_timeout_millis(protocol_type: &str) -> u64 {
    match protocol_type.eq_ignore_ascii_case(WEBSOCKET_PROTOCOL_TYPE) {
        true => DEFAULT_WEBSOCKET_TIMEOUT_MILLIS,
        false => DEFAULT_HTTP_TIMEOUT_MILLIS,
    }
}

/// The two defaults above, and the `ProtocolType` value that tells them apart.
const DEFAULT_HTTP_TIMEOUT_MILLIS: u64 = 30_000;
const DEFAULT_WEBSOCKET_TIMEOUT_MILLIS: u64 = 29_000;
const WEBSOCKET_PROTOCOL_TYPE: &str = "WEBSOCKET";

/// The `ProtocolType` of the api whose managed resources these overrides are written onto, read
/// off that service's own `GetApi` — the one record that says which protocol's defaults the api's
/// managed resources carry. An api reporting none is read as the protocol quick create makes a
/// managed integration for ([`default_integration_timeout_millis`]).
async fn apigatewayv2_api_protocol_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    api_id: &str,
) -> Result<String, Refusal> {
    let answered = call_rest_json(
        ctx,
        API_GATEWAY_SIGNING_NAME,
        region,
        "GET",
        &apigatewayv2_api_uri(api_id),
        None,
    )
    .await?;
    Ok(answered
        .get("protocolType")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string())
}

/// The value that puts the override `property` back to what the managed resource reports with no
/// override of it, given the value an earlier revision overrode it with — or `None` for a member
/// that resource's patch publishes no such value for.
///
/// `UpdateIntegration`, `UpdateRoute` and `UpdateStage` are PATCHes, so a member they omit leaves
/// the stored value alone and a restore has to be stated as a value:
///
/// * a member whose DEFAULT the model states per protocol is put back to that default
///   ([`restored_from_the_apis_protocol`]) — the value the managed resource carries when nothing
///   overrode it is a value, not the absence of one, so clearing it would leave the resource
///   diverging from the declaration that no longer configures it;
/// * a FREE-TEXT member (a description, an operation name, a method, a payload format version) is
///   cleared by the empty value, which is what those operations read as "no value" — the api then
///   reports the member as the resource carried it before any override;
/// * a MAP of the caller's own keys (the stage variables and route settings this type's `Stage`
///   property carries, [`ManagedResource::data_keys`]) is cleared by the empty map, since a map a
///   patch carries replaces the stored one wholesale;
/// * a member whose value is one of a NAMED SET or one the owning operation REQUIRES
///   ([`OVERRIDES_WITHOUT_A_CLEARING_FORM`]), a boolean, a structure, or a number the model states
///   no default for has no such form — the empty value is no member of the set, no number, and no
///   value at all for a member that must carry one — so it keeps what the override put there,
///   exactly as a property no clearing call exists for does
///   ([`super::apigatewayv2_clear_dropped_properties`]).
fn restoring_value(
    property: &str,
    value: &Value,
    managed: &ManagedResource,
    protocol_type: Option<&str>,
) -> Option<Value> {
    if restored_from_the_apis_protocol(property, managed) {
        return protocol_type
            .map(|protocol_type| Value::from(default_integration_timeout_millis(protocol_type)));
    }
    match value {
        Value::String(_) if !OVERRIDES_WITHOUT_A_CLEARING_FORM.contains(&property) => {
            Some(Value::String(String::new()))
        }
        Value::Object(_)
            if managed
                .data_keys
                .iter()
                .any(|key| key.eq_ignore_ascii_case(property)) =>
        {
            Some(Value::Object(Map::new()))
        }
        _ => None,
    }
}

/// The override members the empty value CLEARS NOTHING for, so that a revision dropping one
/// leaves the managed resource carrying what the override put there.
///
/// Two kinds, both read off the model
/// (`smithy_query(query="operation",operation="UpdateIntegration,UpdateRoute,UpdateStage")`):
///
/// * a member whose value is one of a NAMED SET — `UpdateIntegration$IntegrationType`,
///   `$ConnectionType`, `$ContentHandlingStrategy`, `$PassthroughBehavior` and
///   `UpdateRoute$AuthorizationType` are enums, and the empty value is no value of theirs;
/// * a member the integration itself must CARRY — `PayloadFormatVersion` is "required for HTTP
///   APIs" (`CreateIntegration$PayloadFormatVersion`) and `IntegrationMethod` is what an
///   integration that CALLS an HTTP endpoint reaches it by, so an integration cleared of either
///   is not an integration that service would have accepted at all.
///
/// Spelled as this type's properties spell them.
const OVERRIDES_WITHOUT_A_CLEARING_FORM: &[&str] = &[
    "IntegrationType",
    "ConnectionType",
    "ContentHandlingStrategy",
    "PassthroughBehavior",
    "AuthorizationType",
    "PayloadFormatVersion",
    "IntegrationMethod",
];

/// The overrides one declaration states for one kind of managed resource, or `None` where it
/// states none — a property declared `null`, and one stating an EMPTY set of overrides, each
/// ask for nothing to be written.
fn stated_overrides(declared: &Value, managed: &ManagedResource) -> Option<Value> {
    declared
        .get(managed.property)
        .filter(|value| value.as_object().is_some_and(|stated| !stated.is_empty()))
        .cloned()
}

/// The URI of the collection one kind of managed resource lives in under its api.
fn managed_collection_uri(api_id: &str, managed: &ManagedResource) -> String {
    format!(
        "{APIGATEWAYV2_URI_PREFIX}/apis/{}/{}",
        percent_encoded(api_id),
        managed.collection
    )
}

/// The identifier of the resource of one kind that API Gateway MANAGES for the api, read off
/// that service's own report of the collection: a managed resource is the one it reports
/// `apiGatewayManaged` for, which is what distinguishes the stage, route and integration
/// quick create made from ones a client declared beside them.
///
/// An api reporting none is a REFUSAL, and it is the `NotFound` one
/// ([`not_found_message`]): there is nothing of the api the declared override could be written
/// onto, so the resource fails rather than being reported configured while the api serves its
/// own defaults.
async fn managed_identifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    collection: &str,
    managed: &ManagedResource,
    resource_type: &str,
    api_id: &str,
) -> Result<String, Refusal> {
    let answered =
        call_rest_json(ctx, API_GATEWAY_SIGNING_NAME, region, "GET", collection, None).await?;
    answered
        .get(ITEMS_MEMBER)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|item| {
            item.get(API_GATEWAY_MANAGED_MEMBER)
                .and_then(Value::as_bool)
                .unwrap_or_default()
        })
        .and_then(|item| item.get(managed.identified_by))
        .and_then(Value::as_str)
        .filter(|identifier| !identifier.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| Refusal {
            code: API_GATEWAY_NOT_FOUND.to_string(),
            message: not_found_message(resource_type, api_id),
        })
}

/// How this type's provider words a refusal for an api that holds nothing the declared
/// overrides could be written onto: the fixed sentence `Could not find <type> in with id:`
/// followed by the api the declaration named.
///
/// The provider is looking for the resources API Gateway MANAGES for that api, so what it
/// reports is that it could not FIND what the declaration addressed — the `NotFound` class of
/// refusal ([`API_GATEWAY_NOT_FOUND`], whose code puts the failure there), never a fault in the
/// request. The only variable part is the api id, which comes from the declaration's own
/// [`MANAGED_OVERRIDES_API_ID`]; everything else is the sentence this provider words.
fn not_found_message(resource_type: &str, api_id: &str) -> String {
    format!("Could not find {resource_type} in with id: {api_id}")
}

#[cfg(test)]
mod tests {
    //! The pure half of this module: which URI a kind of managed resource is addressed at,
    //! and which declarations ask for a write at all. What the stack really writes, and what
    //! the owning service then answers for the managed stage and route, is pinned over both
    //! services in `core/router/tests/all/cloudformation_apigatewayv2_managed_overrides.rs`.

    use super::*;

    /// RULE: an api that holds no API Gateway-managed resource of the kind the declaration
    /// overrides is refused as one the provider could not FIND: the fixed sentence with the
    /// resource type the declaration is of and the api id the declaration named, under the
    /// error code whose class is `NotFound`.
    #[test]
    fn an_api_with_nothing_to_override_is_refused_as_not_found() {
        // The rows differ along what the sentence interpolates: the api the declaration
        // named, in the two forms an api id takes, and the type the declaration is of.
        let rows: &[(&str, &str, &str)] = &[
            (
                APIGATEWAYV2_MANAGED_OVERRIDES,
                "e77k44w5b0",
                "Could not find AWS::ApiGatewayV2::ApiGatewayManagedOverrides in with id: \
                 e77k44w5b0",
            ),
            (
                APIGATEWAYV2_MANAGED_OVERRIDES,
                "abcdefghij0123456",
                "Could not find AWS::ApiGatewayV2::ApiGatewayManagedOverrides in with id: \
                 abcdefghij0123456",
            ),
        ];
        for (resource_type, api_id, expected) in rows {
            let message = not_found_message(resource_type, api_id);
            assert_eq!(
                &message, expected,
                "case {api_id:?}: expected {expected:?}, got {message:?}"
            );
        }
        // And the code that refusal carries is the one whose `HandlerErrorCode` class is
        // `NotFound`, so a client branching on the class tells a missing api from a bad
        // request.
        let class = crate::state::provisioning::handler_error_code(API_GATEWAY_NOT_FOUND);
        assert_eq!(
            class, "NotFound",
            "case {API_GATEWAY_NOT_FOUND:?}: expected the NotFound class, got {class:?}"
        );
    }

    /// RULE: each kind of managed resource is addressed in its own collection under the api
    /// the declaration names, percent-encoded as a path segment.
    #[test]
    fn each_kind_is_addressed_in_its_collection_under_the_api() {
        let rows: &[(&str, &str, &str)] = &[
            ("Integration", "a1b2c3", "/v2/apis/a1b2c3/integrations"),
            ("Route", "a1b2c3", "/v2/apis/a1b2c3/routes"),
            ("Stage", "a1b2c3", "/v2/apis/a1b2c3/stages"),
            ("Stage", "a/b", "/v2/apis/a%2Fb/stages"),
        ];
        for (property, api_id, expected) in rows {
            let managed = MANAGED_RESOURCES
                .iter()
                .find(|managed| managed.property == *property)
                .expect("the type publishes this property");
            let uri = managed_collection_uri(api_id, managed);
            assert_eq!(
                &uri, expected,
                "case {property:?} of {api_id:?}: expected the uri {expected:?}, got {uri:?}"
            );
        }
    }

    /// RULE: a member an earlier revision overrode and this declaration no longer states is
    /// carried in the patch as the value that puts the managed resource back to what it reports
    /// with no override of that member — the api protocol's own default where the model states
    /// one, the empty value for a free-text member and the empty map for a map of the caller's
    /// own keys; a member the patch publishes no such value for keeps what the override put
    /// there.
    ///
    /// One ROW of that table: the case, the kind of managed resource the revision edits, the
    /// api's `ProtocolType`, the properties the stack last deployed, the ones the revision
    /// declares, and the patch the drop is expected to be carried as (`Value::Null` for a
    /// revision that asks for none).
    type DroppedRow<'a> = (
        &'a str,
        &'a ManagedResource,
        Option<&'a str>,
        Value,
        Value,
        Value,
    );

    /// RULE: see [`DroppedRow`].
    #[test]
    fn a_dropped_override_is_carried_as_the_value_that_restores_it() {
        let integration = MANAGED_RESOURCES
            .iter()
            .find(|managed| managed.property == "Integration")
            .expect("the type publishes an Integration property");
        let stage = MANAGED_RESOURCES
            .iter()
            .find(|managed| managed.property == "Stage")
            .expect("the type publishes a Stage property");
        // The rows differ along what the reading generalises over: WHICH kind of managed
        // resource the revision edits, the KIND of value dropped (free text, a map of the
        // caller's own keys, the number whose default the model states, a boolean, a value of a
        // named set), the api's PROTOCOL, which decides that default, whether the whole property
        // or one member of it was dropped, and a revision that dropped nothing.
        let rows: &[DroppedRow<'_>] = &[
            (
                "the whole Integration override of an HTTP api dropped",
                integration,
                Some("HTTP"),
                ::serde_json::json!({
                    "Integration": { "Description": "set", "TimeoutInMillis": 20000 }
                }),
                ::serde_json::json!({}),
                ::serde_json::json!({ "Description": "", "TimeoutInMillis": 30000 }),
            ),
            (
                "the whole Integration override of a WEBSOCKET api dropped",
                integration,
                Some("WEBSOCKET"),
                ::serde_json::json!({
                    "Integration": { "Description": "set", "TimeoutInMillis": 9000 }
                }),
                ::serde_json::json!({}),
                ::serde_json::json!({ "Description": "", "TimeoutInMillis": 29000 }),
            ),
            (
                "the timeout alone dropped, with the description still declared",
                integration,
                Some("HTTP"),
                ::serde_json::json!({
                    "Integration": { "Description": "set", "TimeoutInMillis": 12000 }
                }),
                ::serde_json::json!({ "Integration": { "Description": "set" } }),
                ::serde_json::json!({ "TimeoutInMillis": 30000 }),
            ),
            (
                "an api whose protocol a later model could carry",
                integration,
                Some("GRPC"),
                ::serde_json::json!({ "Integration": { "TimeoutInMillis": 12000 } }),
                ::serde_json::json!({}),
                ::serde_json::json!({ "TimeoutInMillis": 30000 }),
            ),
            (
                "one free-text member of the Integration override dropped",
                integration,
                Some("HTTP"),
                ::serde_json::json!({
                    "Integration": { "Description": "set", "IntegrationMethod": "POST" }
                }),
                ::serde_json::json!({ "Integration": { "IntegrationMethod": "POST" } }),
                ::serde_json::json!({ "Description": "" }),
            ),
            (
                "a member the revision states again",
                integration,
                Some("HTTP"),
                ::serde_json::json!({ "Integration": { "Description": "set" } }),
                ::serde_json::json!({ "Integration": { "Description": "other" } }),
                Value::Null,
            ),
            (
                "a value of a named set, which the empty value is no member of",
                integration,
                Some("HTTP"),
                ::serde_json::json!({ "Integration": { "PassthroughBehavior": "WHEN_NO_MATCH" } }),
                ::serde_json::json!({}),
                Value::Null,
            ),
            (
                "a member the integration itself must carry",
                integration,
                Some("HTTP"),
                ::serde_json::json!({ "Integration": { "PayloadFormatVersion": "1.0" } }),
                ::serde_json::json!({}),
                Value::Null,
            ),
            (
                "the maps and the flags of a Stage override dropped",
                stage,
                Some("HTTP"),
                ::serde_json::json!({
                    "Stage": {
                        "Description": "set",
                        "AutoDeploy": true,
                        "StageVariables": { "Backend": "primary" },
                        "DefaultRouteSettings": { "ThrottlingBurstLimit": 11 }
                    }
                }),
                ::serde_json::json!({}),
                ::serde_json::json!({ "Description": "", "StageVariables": {} }),
            ),
            (
                "a declaration that dropped nothing",
                stage,
                Some("HTTP"),
                ::serde_json::json!({}),
                ::serde_json::json!({ "Stage": { "Description": "set" } }),
                Value::Null,
            ),
        ];
        for (case, managed, protocol_type, stored, declared, expected) in rows {
            let dropped = dropped_properties(stored, declared, managed);
            let restored = restored_overrides(&dropped, managed, *protocol_type);
            let expected = (!expected.is_null()).then(|| expected.clone());
            assert_eq!(
                restored, expected,
                "case {case:?}: expected {expected:?}, got {restored:?}"
            );
            // And a revision that restores something is one that asks for the patch at all,
            // whether or not the api's protocol has been read yet.
            assert_eq!(
                restores_anything(&dropped, managed),
                expected.is_some(),
                "case {case:?}: expected a patch={:?}, got {dropped:?}",
                expected.is_some()
            );
        }
    }

    /// RULE: a declaration asks for a write only where it states overrides — a property it
    /// does not state, states `null` or states empty asks for nothing.
    #[test]
    fn only_a_stated_override_asks_for_a_write() {
        let stage = MANAGED_RESOURCES
            .iter()
            .find(|managed| managed.property == "Stage")
            .expect("the type publishes a Stage property");
        let rows: &[(&str, Value, bool)] = &[
            (
                "a stated override",
                ::serde_json::json!({ "Stage": { "Description": "set" } }),
                true,
            ),
            ("no property at all", ::serde_json::json!({}), false),
            (
                "a property declared null",
                ::serde_json::json!({ "Stage": Value::Null }),
                false,
            ),
            (
                "an empty override set",
                ::serde_json::json!({ "Stage": {} }),
                false,
            ),
            (
                "another kind's override",
                ::serde_json::json!({ "Route": { "OperationName": "op" } }),
                false,
            ),
        ];
        for (case, declared, writes) in rows {
            let stated = stated_overrides(declared, stage);
            assert_eq!(
                stated.is_some(),
                *writes,
                "case {case:?}: expected a write={writes:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the overrides reach the managed resource's own patch as its members — the
    /// property with its initial letter lower-cased all the way down, with the maps whose
    /// keys are the caller's own keeping them.
    #[test]
    fn the_overrides_are_the_members_of_the_managed_resources_patch() {
        let stage = MANAGED_RESOURCES
            .iter()
            .find(|managed| managed.property == "Stage")
            .expect("the type publishes a Stage property");
        let declared = ::serde_json::json!({
            "Stage": {
                "Description": "the managed stage",
                "AutoDeploy": true,
                "DefaultRouteSettings": { "ThrottlingBurstLimit": 10 },
                "RouteSettings": { "GET /items": { "ThrottlingRateLimit": 2.5 } },
                "StageVariables": { "Name": "value" }
            }
        });
        let overrides = stated_overrides(&declared, stage).expect("a stated override");
        let request = lower_camel_members_except_data_keys(&overrides, 0, stage.data_keys)
            .expect("a request");
        assert_eq!(
            request,
            ::serde_json::json!({
                "description": "the managed stage",
                "autoDeploy": true,
                "defaultRouteSettings": { "throttlingBurstLimit": 10 },
                "routeSettings": { "GET /items": { "throttlingRateLimit": 2.5 } },
                "stageVariables": { "Name": "value" }
            }),
            "case \"a declared stage override\": expected the members UpdateStage takes, got \
             {request}"
        );
    }
}
