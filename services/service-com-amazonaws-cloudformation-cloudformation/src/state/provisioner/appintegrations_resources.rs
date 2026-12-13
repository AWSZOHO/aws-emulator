// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the two other Amazon AppIntegrations resources a stack
//! declares: the APPLICATION an `AWS::AppIntegrations::Application` declares and the EVENT
//! INTEGRATION an `AWS::AppIntegrations::EventIntegration` declares. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`, beside the data-integration arms of the
//! same owning service ([`super::appintegrations_data_integrations`]).
//!
//! An APPLICATION is the record that service's own `CreateApplication` makes out of the name,
//! the namespace and the source configuration the declaration states; `UpdateApplication`
//! re-configures one, `GetApplication` reads it back and `DeleteApplication` removes it. Its
//! identity is that SERVICE's rather than anything a naming rule could compute: the create takes
//! no identifier at all and answers the `Id` it minted (a `UUID`) with the `Arn` built around it —
//! `arn:aws:app-integrations:<region>:<account>:application/<id>`. That ARN is the type's primary
//! identifier and what its `Ref` returns, so it is the resource's physical id
//! ([`super::template::identity_is_service_assigned`] names the type), and the `Arn` every later
//! call on the application takes is that same ARN.
//!
//! An EVENT INTEGRATION is the record `CreateEventIntegration` makes out of the name, the
//! EventBridge bus and the event filter the declaration states; `UpdateEventIntegration`
//! re-describes one, `GetEventIntegration` reads it back and `DeleteEventIntegration` removes it.
//! It is NAMED: every one of those calls addresses one by its `Name`, so the type's `Ref` returns
//! the name the conventional `<last segment>Name` reading of [`super::template`]'s `physical_name`
//! already finds, and the integration is created in the owning service under exactly it. What the
//! type publishes beyond that name is the ARN that service minted, read off its own answer rather
//! than recomputed here.
//!
//! Either resource is finished when its create answers: that service records both synchronously
//! and reports no provisioning status for one, so neither needs a readiness wait.
//!
//! ## One set of arms, two types
//!
//! Both types are the SAME shape of resource in that service's own API — a collection the create
//! POSTs to, a `@httpLabel` identifier the read, the update and the delete hang beneath, a
//! `TagMap` on the create and the generic tagging calls beside it — so what differs between them
//! is DATA, stated once per type as a [`Contract`], and the arms below are one implementation
//! driven by it. That also keeps this owning service to ONE arm in each of [`super`]'s dispatch
//! matches, whose state machine every stack deployment is driven through.

use super::*;

/// The `AWS::<Namespace>::<Resource>` types of an Amazon AppIntegrations APPLICATION and EVENT
/// INTEGRATION, as the "AWS resource and property types reference" publishes them.
pub(crate) const APPINTEGRATIONS_APPLICATION: &str = "AWS::AppIntegrations::Application";
pub(crate) const APPINTEGRATIONS_EVENT_INTEGRATION: &str =
    "AWS::AppIntegrations::EventIntegration";

/// Which of the two resources a declaration is about, which travels with the `Provisioner`
/// variant so the one set of arms below serves both types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// The application an `AWS::AppIntegrations::Application` declares.
    Application,
    /// The event integration an `AWS::AppIntegrations::EventIntegration` declares.
    EventIntegration,
}

impl Resource {
    /// Which of the two `resource_type` is, or `None` for every other type.
    pub(crate) fn of(resource_type: &str) -> Option<Self> {
        match resource_type {
            APPINTEGRATIONS_APPLICATION => Some(Self::Application),
            APPINTEGRATIONS_EVENT_INTEGRATION => Some(Self::EventIntegration),
            _ => None,
        }
    }

    /// What this resource's own type states: the calls it is made and changed through, the
    /// properties they carry and the values the type publishes.
    const fn contract(self) -> &'static Contract {
        match self {
            Self::Application => &APPLICATION_CONTRACT,
            Self::EventIntegration => &EVENT_INTEGRATION_CONTRACT,
        }
    }
}

/// Where this resource's IDENTITY comes from — the one thing the two types differ in beyond
/// their data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Identity {
    /// The owning service MINTS it and the create answers it: the resource's physical id is what
    /// came back, and nothing here could have computed it.
    Minted,
    /// The resource is NAMED: the create is made under the name the stack holds for the resource,
    /// and that name is the physical id every later call takes.
    DeclaredName,
}

/// Everything one of the two types states about itself: the operations of the owning service it
/// is made and changed through, the collection they address, the properties they carry, the
/// values the type publishes and where its identity comes from.
///
/// Source for each row: the type's own "Properties" and "Return values" sections, read against
/// that service's own model (`smithy_query(query="operation",
/// operation="CreateApplication,UpdateApplication,CreateEventIntegration,UpdateEventIntegration")`).
struct Contract {
    /// The `AWS::<Namespace>::<Resource>` type this contract is of.
    resource_type: &'static str,
    /// The operations this contract's calls name, as that service's own model names them.
    create: &'static str,
    update: &'static str,
    read: &'static str,
    delete: &'static str,
    /// The collection the create POSTs to, which the identifier of every later call hangs
    /// beneath.
    collection: &'static str,
    /// The TEXT and DOCUMENT properties the create carries, each with the member it travels as:
    /// `restJson1` carries a member under its own name unless the model renames it, and neither
    /// create renames one.
    members: &'static [(&'static str, &'static str)],
    /// The members the UPDATE takes of those — the properties a changed declaration reaches the
    /// resource through rather than replacing it over.
    updatable: &'static [(&'static str, &'static str)],
    /// The properties the owning API takes as a NUMBER, which a template may spell as the text a
    /// JSON template writes a number as ([`declared_number`] reads either).
    numbers: &'static [&'static str],
    /// The properties it takes as a BOOLEAN, read in either spelling a template gives one
    /// ([`declared_flag`]).
    flags: &'static [&'static str],
    /// Every property of the type these arms carry onto the owning API, so a declaration stating
    /// one outside the set is REFUSED rather than reported as created without it
    /// ([`refuse_unmapped_properties`]).
    mapped: &'static [&'static str],
    /// Every `Fn::GetAtt` attribute the type publishes, with the member of that service's own
    /// answer each is read off.
    attributes: &'static [(&'static str, &'static str)],
    /// The member every answer of that service carries this resource's ARN in, which is what the
    /// uniform ARN spellings are re-pointed at and what the tagging calls address.
    arn_member: &'static str,
    /// Where the resource's identity comes from ([`Identity`]).
    identity: Identity,
    /// The scalar properties the READ reports back under the names the type declares, for drift
    /// detection. A property that is a STRUCTURE or a LIST on the wire is left out, which is the
    /// position every arm whose property is not a scalar is in and what [`drift`] documents.
    reported: &'static [(&'static str, &'static str)],
}

/// The APPLICATION's contract. `CreateApplication` takes no identifier and answers the `Arn` it
/// minted with the `Id` inside it, so the identity is that service's; `UpdateApplication` carries
/// everything about an application but its `Namespace`, which is why a declaration restating that
/// replaces the resource ([`super::template::replacement_properties`]).
const APPLICATION_CONTRACT: Contract = Contract {
    resource_type: APPINTEGRATIONS_APPLICATION,
    create: "CreateApplication",
    update: "UpdateApplication",
    read: "GetApplication",
    delete: "DeleteApplication",
    collection: "/applications",
    members: &[
        ("ApplicationSourceConfig", "ApplicationSourceConfig"),
        ("Description", "Description"),
        ("IframeConfig", "IframeConfig"),
        ("Name", "Name"),
        ("Namespace", "Namespace"),
        ("Permissions", "Permissions"),
    ],
    updatable: &[
        ("ApplicationSourceConfig", "ApplicationSourceConfig"),
        ("Description", "Description"),
        ("IframeConfig", "IframeConfig"),
        ("Name", "Name"),
        ("Permissions", "Permissions"),
    ],
    numbers: &["InitializationTimeout"],
    flags: &["IsService"],
    mapped: &[
        "ApplicationSourceConfig",
        "Description",
        "IframeConfig",
        "InitializationTimeout",
        "IsService",
        "Name",
        "Namespace",
        "Permissions",
        "Tags",
    ],
    attributes: &[
        (APPLICATION_ARN_ATTRIBUTE, "Arn"),
        (APPLICATION_ID_ATTRIBUTE, "Id"),
    ],
    arn_member: "Arn",
    identity: Identity::Minted,
    reported: &[
        ("Description", "Description"),
        ("Name", "Name"),
        ("Namespace", "Namespace"),
    ],
};

/// The EVENT INTEGRATION's contract. Every call of that service on one takes the integration's
/// own `Name`, so the identity is the name the stack holds for the resource;
/// `UpdateEventIntegration` carries a new `Description` and nothing else, the bus and the filter
/// being members of the create alone.
const EVENT_INTEGRATION_CONTRACT: Contract = Contract {
    resource_type: APPINTEGRATIONS_EVENT_INTEGRATION,
    create: "CreateEventIntegration",
    update: "UpdateEventIntegration",
    read: "GetEventIntegration",
    delete: "DeleteEventIntegration",
    collection: "/eventIntegrations",
    members: &[
        ("Description", "Description"),
        ("EventBridgeBus", "EventBridgeBus"),
        ("EventFilter", "EventFilter"),
        ("Name", "Name"),
    ],
    updatable: &[("Description", "Description")],
    numbers: &[],
    flags: &[],
    mapped: &[
        "Description",
        "EventBridgeBus",
        "EventFilter",
        "Name",
        "Tags",
    ],
    attributes: &[(EVENT_INTEGRATION_ARN_ATTRIBUTE, "EventIntegrationArn")],
    arn_member: "EventIntegrationArn",
    identity: Identity::DeclaredName,
    reported: &[
        ("Description", "Description"),
        ("EventBridgeBus", "EventBridgeBus"),
        ("Name", "Name"),
    ],
};

/// The attribute carrying the ARN that service minted for the application, which is this
/// resource's physical id and the `Arn` every later call on it takes, and the one carrying the
/// `Id` inside that ARN.
pub(crate) const APPLICATION_ARN_ATTRIBUTE: &str = "ApplicationArn";
pub(crate) const APPLICATION_ID_ATTRIBUTE: &str = "Id";

/// The attribute an event integration publishes the ARN that service minted under, which is the
/// one value of its "Return values" section this emulator computes: the integration's
/// `Associations` are the EventIntegrationAssociations another service makes when it starts using
/// the integration, and a stack-created one has none.
pub(crate) const EVENT_INTEGRATION_ARN_ATTRIBUTE: &str = "EventIntegrationArn";

/// The attribute NAMES each type publishes — the other half of the catalogue each contract
/// holds, which is what the stand-in table reads
/// ([`super::template::published_attribute_names`]).
///
/// Stated in the SORTED order a resource's own attribute map holds them in, because that is the
/// order the stand-in table computes them in.
pub(crate) const APPLICATION_ATTRIBUTE_NAMES: &[&str] =
    &[APPLICATION_ARN_ATTRIBUTE, APPLICATION_ID_ATTRIBUTE];
pub(crate) const EVENT_INTEGRATION_ATTRIBUTE_NAMES: &[&str] = &[EVENT_INTEGRATION_ARN_ATTRIBUTE];

/// The member `CreateApplication` and `CreateEventIntegration` take the tag set as (a `TagMap`,
/// so the set travels as the MAP of key to value that member takes rather than as a list of
/// pairs) is the data integration's own ([`CREATE_TAGS_MEMBER`]), as are the three tagging calls
/// and the error code that service answers for a resource it does not hold.
///
/// Create the resource `kind` declares, in Amazon AppIntegrations itself — so a client that
/// deployed the stack reads it back through that service's own read and listing for the identity
/// the stack published, rather than getting a `ResourceNotFoundException` for a resource nothing
/// created.
///
/// The declaration IS the request ([`Contract::members`], with the converted scalars beside
/// them), with the declared tags beside the ones CloudFormation gives the resource ([`tags_of`])
/// as the `TagMap` the create's own `Tags` member takes.
///
/// Everything about the resource is the owning service's to decide: the namespace and name pair
/// it already holds an application under, the source configuration it accepts, and the event
/// source and bus it admits are all its own refusals, which fail the resource and roll the stack
/// back rather than publishing an identity for a resource nothing holds.
///
/// What identifies the resource afterwards is its own type's ([`Identity`]): the ARN the create
/// answered, which no naming rule could compute, or the name the integration was created under.
pub(super) async fn create_appintegrations_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let contract = kind.contract();
    refuse_unmapped_properties(resource, contract.mapped)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, contract.members, &mut request);
    copy_scalars(contract, &properties, &mut request);
    // A NAMED resource is created under the name the stack holds for it, which is the name its
    // declaration states; the type whose identity that service mints carries the name the
    // declaration states as any other member.
    if contract.identity == Identity::DeclaredName {
        request.insert(
            NAME_MEMBER.to_string(),
            Value::String(resource.physical_resource_id.clone()),
        );
    }
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(CREATE_TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        APPINTEGRATIONS_SIGNING_NAME,
        region,
        contract.create,
        "POST",
        contract.collection,
        Some(&Value::Object(request)),
    )
    .await?;
    // The ARN that service minted, which nothing here could invent. A 2xx answer missing it is
    // reported as a FAILURE rather than recorded as a resource addressed by an identity nothing
    // minted, or left publishing the stand-in the naming rules computed.
    let Some(arn) = reported_text(&answered, contract.arn_member) else {
        return Err(answered_no_identity(contract.create, contract.arn_member));
    };
    let attributes = reported_attributes(contract, &answered, &arn);
    Ok(Created {
        physical_resource_id: match contract.identity {
            Identity::Minted => Some(arn),
            Identity::DeclaredName => None,
        },
        attributes,
    })
}

/// Apply a changed declaration to the resource the stack created, through that service's own
/// update — the one call that changes a resource of this type that exists.
///
/// The update takes the members its own type states ([`Contract::updatable`]), addressed by the
/// identifier the resource is known by — this resource's physical id. Every other property is
/// fixed when the resource is made, so a declaration restating one replaces the resource before
/// this arm is reached ([`super::template::replacement_properties`]).
///
/// The tag set is NOT among them: it is reconciled through that service's own tagging calls
/// ([`retag_appintegrations_resource`]), exactly as every other type whose tags change
/// independently of its declaration does it.
///
/// What the resource reports is read off that service's own answer for the resource, so the
/// published identity cannot differ by which call last looked at it.
pub(super) async fn update_appintegrations_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let contract = kind.contract();
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, contract.updatable, &mut request);
    copy_scalars(contract, &properties, &mut request);
    call_rest_json_named(
        ctx,
        APPINTEGRATIONS_SIGNING_NAME,
        region,
        contract.update,
        "PATCH",
        &resource_uri(contract, &resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    let reported = read_appintegrations_resource(ctx, region, contract, &resource.physical_resource_id).await?;
    let attributes = match reported
        .as_ref()
        .and_then(|reported| reported_text(reported, contract.arn_member))
    {
        Some(arn) => reported_attributes(contract, reported.as_ref().unwrap_or(&Value::Null), &arn),
        None => BTreeMap::new(),
    };
    Ok(Created::attributes(attributes))
}

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource` and `UntagResource`
/// ([`reconcile_appintegrations_tags`] states the rule every arm of this owning service shares).
///
/// Those calls address the resource by its ARN, which is not every type's physical id, so the ARN
/// is read back off the resource itself rather than rebuilt here. A resource that service no
/// longer holds has no tags to reconcile.
pub(super) async fn retag_appintegrations_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let contract = kind.contract();
    let reported =
        read_appintegrations_resource(ctx, region, contract, &resource.physical_resource_id)
            .await?;
    let Some(arn) = reported
        .as_ref()
        .and_then(|reported| reported_text(reported, contract.arn_member))
    else {
        return Ok(());
    };
    reconcile_appintegrations_tags(ctx, region, &arn, declared, propagated).await
}

/// Delete the resource a stack created, addressed by the identifier it was created under — this
/// resource's physical id. One that service no longer holds (its modelled 404) is already in the
/// state the delete asks for.
pub(super) async fn delete_appintegrations_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let contract = kind.contract();
    match call_rest_json_named(
        ctx,
        APPINTEGRATIONS_SIGNING_NAME,
        region,
        contract.delete,
        "DELETE",
        &resource_uri(contract, physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == APPINTEGRATIONS_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Amazon AppIntegrations reports it, for drift detection: that
/// service's own read, by the identity the stack published. One it no longer holds was deleted.
pub(super) async fn describe_appintegrations_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let contract = kind.contract();
    Ok(
        read_appintegrations_resource(ctx, region, contract, physical_resource_id)
            .await?
            .map(|reported| reported_as_properties(&reported, contract.reported)),
    )
}

/// Bring the tags of the resource `arn` names to the ones this deployment gives it, through
/// Amazon AppIntegrations' own `TagResource` and `UntagResource`.
///
/// The ONE rule every tag-reconciling arm of this owning service follows, so none of them can
/// reconcile a set differently: each create's `Tags` map applies to the resource that call creates
/// and to no resource that already exists, and no update of that service carries tags at all, so
/// this is where the set a resource is to end up carrying is reconciled. A key outside it is one
/// this deployment no longer gives the resource and is removed, and one in it with another value
/// is re-valued; where the two already agree nothing is called, which is what makes this safe to
/// ask on every deployment. A resource that service no longer holds has no tags to reconcile.
pub(super) async fn reconcile_appintegrations_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let answered = match call_rest_json_named(
        ctx,
        APPINTEGRATIONS_SIGNING_NAME,
        region,
        LIST_TAGS_FOR_RESOURCE,
        "GET",
        &appintegrations_tags_uri(arn),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == APPINTEGRATIONS_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That service answers a resource's tags as the MAP its own `TagMap` is, which is one of the
    // two spellings a declaration's `Tags` property is written in, so one reader serves both
    // sides.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let request = Value::Object(
            [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                .into_iter()
                .collect(),
        );
        call_rest_json_named(
            ctx,
            APPINTEGRATIONS_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &appintegrations_tags_uri(arn),
            Some(&request),
        )
        .await?;
    }
    if !removed.is_empty() {
        call_rest_json_named(
            ctx,
            APPINTEGRATIONS_SIGNING_NAME,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &appintegrations_untag_uri(arn, &removed),
            None,
        )
        .await?;
    }
    Ok(())
}

/// The member a NAMED resource of this service is created under, which is also the member either
/// create carries the declared name as.
const NAME_MEMBER: &str = "Name";

/// The resource that service holds under `identifier`, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message, which carries the
/// request's own identifier).
async fn read_appintegrations_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    contract: &'static Contract,
    identifier: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        APPINTEGRATIONS_SIGNING_NAME,
        region,
        contract.read,
        "GET",
        &resource_uri(contract, identifier),
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == APPINTEGRATIONS_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// What a resource reports after a call of that service answered: the ARN it carries under every
/// spelling the uniform convention answers a resource's ARN under
/// ([`template::arn_attributes`]) beside the attributes the type itself publishes, so none of
/// them is left holding the stand-in the naming rules computed.
fn reported_attributes(
    contract: &'static Contract,
    answered: &Value,
    arn: &str,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.extend(template::arn_attributes(contract.resource_type, arn));
    for (attribute, member) in contract.attributes {
        if let Some(value) = reported_text(answered, member) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// The declared NUMBERS and FLAGS of this type, as the members the owning API takes them as: a
/// template may spell either as the text a JSON template writes one as, so each is converted
/// rather than passed through as it stands.
fn copy_scalars(
    contract: &'static Contract,
    properties: &Map<String, Value>,
    request: &mut Map<String, Value>,
) {
    for property in contract.numbers {
        if let Some(number) = properties.get(*property).and_then(declared_number) {
            request.insert((*property).to_string(), number);
        }
    }
    for property in contract.flags {
        if let Some(flag) = declared_flag(properties, property) {
            request.insert((*property).to_string(), Value::Bool(flag));
        }
    }
}

/// The URI one resource of this type is addressed at: the collection and the `@httpLabel`
/// identifier escaped as a single path segment ([`percent_encoded`]), so an ARN's own `:` and `/`
/// address one resource rather than another path.
fn resource_uri(contract: &'static Contract, identifier: &str) -> String {
    format!("{}/{}", contract.collection, percent_encoded(identifier))
}

/// The failure a create that answered 2xx WITHOUT the member it models the identity in is
/// reported as: the identity a later call addresses the resource by is not this module's to
/// invent, so the resource fails rather than being recorded with a value nothing minted.
fn answered_no_identity(operation: &str, member: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!("{operation} answered no {member}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both types, so every rule below is asserted of each.
    const CONTRACTS: &[&Contract] = &[&APPLICATION_CONTRACT, &EVENT_INTEGRATION_CONTRACT];

    /// Each contract is the one its own type names, and every type is reachable from the name a
    /// template declares it under.
    #[test]
    fn every_type_resolves_to_its_own_contract() {
        for (resource_type, kind) in [
            (APPINTEGRATIONS_APPLICATION, Resource::Application),
            (APPINTEGRATIONS_EVENT_INTEGRATION, Resource::EventIntegration),
        ] {
            assert_eq!(
                Resource::of(resource_type),
                Some(kind),
                "case {resource_type:?}: expected the type to resolve to its own resource"
            );
            assert_eq!(
                kind.contract().resource_type,
                resource_type,
                "case {resource_type:?}: expected the contract of its own type, got {:?}",
                kind.contract().resource_type
            );
        }
        assert_eq!(
            Resource::of(APPINTEGRATIONS_DATA_INTEGRATION),
            None,
            "case {APPINTEGRATIONS_DATA_INTEGRATION:?}: expected the sibling type of the same \
             service to resolve to neither of these two"
        );
    }

    /// The two halves of each type's attribute catalogue cannot drift apart: the names the
    /// stand-in table reads are exactly the attributes a call reports off that service's answer,
    /// and the ARN member is one of them.
    #[test]
    fn the_published_names_are_the_catalogued_attributes() {
        for (names, contract) in [
            (APPLICATION_ATTRIBUTE_NAMES, &APPLICATION_CONTRACT),
            (
                EVENT_INTEGRATION_ATTRIBUTE_NAMES,
                &EVENT_INTEGRATION_CONTRACT,
            ),
        ] {
            let catalogued = contract
                .attributes
                .iter()
                .map(|(attribute, _)| *attribute)
                .collect::<Vec<_>>();
            assert_eq!(
                catalogued,
                names.to_vec(),
                "case {:?}: expected the published names to be the catalogued attributes, got \
                 {catalogued:?}",
                contract.resource_type
            );
            assert!(
                contract
                    .attributes
                    .iter()
                    .any(|(_, member)| *member == contract.arn_member),
                "case {:?}: expected the ARN member among the attributes the type publishes, got \
                 {catalogued:?}",
                contract.resource_type
            );
        }
    }

    /// Every member either call carries, and every property either read reports, is a property
    /// the type publishes — so no arm sends a member for a property a declaration cannot state.
    #[test]
    fn every_carried_member_is_a_mapped_property() {
        for contract in CONTRACTS {
            for (property, _) in contract
                .members
                .iter()
                .chain(contract.updatable)
                .chain(contract.reported)
            {
                assert!(
                    contract.mapped.contains(property),
                    "case {property:?} of {:?}: expected a property the type carries, which are \
                     {:?}",
                    contract.resource_type,
                    contract.mapped
                );
            }
            for property in contract.numbers.iter().chain(contract.flags) {
                assert!(
                    contract.mapped.contains(property),
                    "case {property:?} of {:?}: expected a property the type carries, which are \
                     {:?}",
                    contract.resource_type,
                    contract.mapped
                );
            }
        }
    }

    /// A declared number reaches the owning service as the NUMBER its member is, whichever
    /// spelling the template wrote it in, and a flag as the boolean its member is — and a type
    /// whose contract states neither carries none.
    #[test]
    fn a_declared_number_and_flag_travel_as_the_members_they_are() {
        for (case, declared, expected) in [
            (
                "the number and boolean a JSON template writes",
                serde_json::json!({"InitializationTimeout": 30000, "IsService": true}),
                serde_json::json!({"InitializationTimeout": 30000, "IsService": true}),
            ),
            (
                "the text a template writes a number and a flag as",
                serde_json::json!({"InitializationTimeout": "30000", "IsService": "false"}),
                serde_json::json!({"InitializationTimeout": 30000, "IsService": false}),
            ),
            (
                "neither scalar stated at all",
                serde_json::json!({}),
                serde_json::json!({}),
            ),
        ] {
            let properties = match declared {
                Value::Object(properties) => properties,
                other => panic!("case {case:?}: expected an object, got {other}"),
            };
            let mut request = Map::new();
            copy_scalars(&APPLICATION_CONTRACT, &properties, &mut request);
            assert_eq!(
                Value::Object(request.clone()),
                expected,
                "case {case:?}: expected the scalars to travel as {expected}, got {request:?}"
            );
            // The event integration's contract states no scalar of either kind, so the same
            // declaration carries nothing onto its create.
            let mut none = Map::new();
            copy_scalars(&EVENT_INTEGRATION_CONTRACT, &properties, &mut none);
            assert!(
                none.is_empty(),
                "case {case:?}: expected a type stating no scalar to carry none, got {none:?}"
            );
        }
    }
}
