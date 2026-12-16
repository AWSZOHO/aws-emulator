// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Clean Rooms resources a COLLABORATION is populated
//! with: the configured table an `AWS::CleanRooms::ConfiguredTable` declares, the association
//! an `AWS::CleanRooms::ConfiguredTableAssociation` makes of one inside a membership, the
//! analysis template an `AWS::CleanRooms::AnalysisTemplate` declares for a membership and the
//! privacy budget template an `AWS::CleanRooms::PrivacyBudgetTemplate` declares for one. One
//! file of [`super`]'s per-type arms, dispatched to by its `Provisioner`, beside the
//! collaboration and membership arms the four hang off ([`super::cleanrooms_estate`]).
//!
//! The four are one ESTATE: a configured table is an account-level resource, an association
//! makes it queryable inside one membership, and the two templates belong to a membership —
//! which is why they share a file, as that estate's own types do.
//!
//! ## What each declaration is
//!
//! Every property of each type IS its create's own member once each initial is lower-cased
//! ([`camel_cased`], which walks the nested property types the same way: a table reference's
//! `Glue.DatabaseName` is `glue.databaseName`, an analysis source's `Text` is `text`, an
//! analysis parameter's `DefaultValue` is `defaultValue`). Four things do not travel that way:
//!
//! * `Tags`, which each type publishes as the usual `[{Key, Value}]` list while each create
//!   takes a tag MAP ([`insert_tags`]);
//! * `MembershipIdentifier`, which is an `@httpLabel` on three of the creates, so it addresses
//!   the collection the resource is created in rather than travelling in the body;
//! * a privacy budget template's `Parameters`, which the type publishes FLAT (the epsilon and
//!   the noise per query) while the create takes a union keyed by the budget type
//!   ([`privacy_budget_parameters`]);
//! * the inline ANALYSIS RULE lists, which are no members of either create at all: each rule is
//!   a call of its own on the created resource ([`reconcile_analysis_rules`]).
//!
//! The members those services model as NUMBERS are read as numbers before the request is sent
//! ([`cleanrooms_modelled`]), a template's scalar being text wherever its author quoted it.
//!
//! ## The identity of each is its owning service's
//!
//! Clean Rooms mints the `id` of all four — no create takes one — and that uuid is what every
//! call on the resource is addressed by. A configured table is addressed by that id alone, so
//! it is this resource's physical id; the other three are sub-resources of ONE membership, and
//! every call on one binds the membership beside the resource's own id, so each type's primary
//! identifier is that PAIR and this resource's physical id is the two joined
//! ([`membership_scoped_identity`]) — the position an `AWS::Bedrock::DataSource` is in
//! ([`super::bedrock_data_sources`]).
//!
//! The values beside each identity are that service's too and are read off its own answer
//! rather than computed here: a template's collaboration is the one Clean Rooms resolved from
//! the membership, never a value this module builds.

use super::*;

/// The `AWS::<Namespace>::<Resource>` type of a CONFIGURED TABLE: "a table that has been
/// configured for use in a collaboration", which Clean Rooms' own `CreateConfiguredTable`
/// makes, `UpdateConfiguredTable` changes and `DeleteConfiguredTable` removes. The middle
/// segment is that model's own `awsService.sdkId` (`CleanRooms`), the same segment an
/// `AWS::CleanRooms::Collaboration` carries.
///
/// "Ref returns the ConfiguredTableIdentifier" — the uuid Clean Rooms minted, which is the
/// `configuredTableIdentifier` every call on a configured table takes — and `Fn::GetAtt` reads
/// [`CONFIGURED_TABLE_ATTRIBUTES`].
pub const CLEANROOMS_CONFIGURED_TABLE: &str = "AWS::CleanRooms::ConfiguredTable";

/// The `AWS::<Namespace>::<Resource>` type of a CONFIGURED TABLE ASSOCIATION: the link that
/// makes such a table queryable inside one membership, which
/// `CreateConfiguredTableAssociation` makes, `UpdateConfiguredTableAssociation` changes and
/// `DeleteConfiguredTableAssociation` removes.
///
/// `Ref` returns the PAIR the type's primary identifier is — the association's own uuid and the
/// membership it was made under — and `Fn::GetAtt` reads
/// [`CONFIGURED_TABLE_ASSOCIATION_ATTRIBUTES`].
pub const CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION: &str =
    "AWS::CleanRooms::ConfiguredTableAssociation";

/// The `AWS::<Namespace>::<Resource>` type of an ANALYSIS TEMPLATE: the parameterized analysis
/// a member publishes to its collaboration, which `CreateAnalysisTemplate` makes,
/// `UpdateAnalysisTemplate` changes and `DeleteAnalysisTemplate` removes.
///
/// `Ref` returns the PAIR the type's primary identifier is, and `Fn::GetAtt` reads
/// [`ANALYSIS_TEMPLATE_ATTRIBUTES`].
pub const CLEANROOMS_ANALYSIS_TEMPLATE: &str = "AWS::CleanRooms::AnalysisTemplate";

/// The `AWS::<Namespace>::<Resource>` type of a PRIVACY BUDGET TEMPLATE: "an object that
/// defines the privacy budget template" of one membership, which `CreatePrivacyBudgetTemplate`
/// makes, `UpdatePrivacyBudgetTemplate` changes and `DeletePrivacyBudgetTemplate` removes.
///
/// `Ref` returns the PAIR the type's primary identifier is, and `Fn::GetAtt` reads
/// [`PRIVACY_BUDGET_TEMPLATE_ATTRIBUTES`].
pub const CLEANROOMS_PRIVACY_BUDGET_TEMPLATE: &str = "AWS::CleanRooms::PrivacyBudgetTemplate";

/// The attribute each type publishes the resource's own uuid as — the one Clean Rooms minted,
/// which is also the first part of the identity the three membership-scoped types publish.
pub const CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE: &str = "ConfiguredTableIdentifier";
/// See [`CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE`].
pub const CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE: &str =
    "ConfiguredTableAssociationIdentifier";
/// See [`CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE`].
pub const ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE: &str = "AnalysisTemplateIdentifier";
/// See [`CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE`].
pub const PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE: &str = "PrivacyBudgetTemplateIdentifier";

/// The attribute the two MEMBERSHIP-OWNED templates publish the ARN of the membership they
/// belong to as — the `membershipArn` Clean Rooms reports on either record. (A configured table
/// association publishes none: its own type carries no such return value.)
pub const MEMBERSHIP_ARN_ATTRIBUTE: &str = "MembershipArn";

/// The `Fn::GetAtt` values a [`CLEANROOMS_CONFIGURED_TABLE`] publishes: the ARN Clean Rooms
/// built around the uuid it minted, and that uuid itself — which is also what the type's `Ref`
/// returns.
pub const CONFIGURED_TABLE_ATTRIBUTES: &[&str] = &[
    cleanrooms_estate::ARN_ATTRIBUTE,
    CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE,
];

/// The `Fn::GetAtt` values a [`CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION`] publishes: the ARN
/// Clean Rooms built around the uuid it minted and the membership it was made under, and that
/// uuid itself.
pub const CONFIGURED_TABLE_ASSOCIATION_ATTRIBUTES: &[&str] = &[
    cleanrooms_estate::ARN_ATTRIBUTE,
    CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
];

/// The `Fn::GetAtt` values a [`CLEANROOMS_ANALYSIS_TEMPLATE`] publishes: the ARN Clean Rooms
/// built around the uuid it minted, that uuid itself, the membership the template belongs to,
/// and the collaboration that service resolved from that membership — as its ARN and as its own
/// uuid.
pub const ANALYSIS_TEMPLATE_ATTRIBUTES: &[&str] = &[
    ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE,
    cleanrooms_estate::ARN_ATTRIBUTE,
    cleanrooms_estate::COLLABORATION_ARN_ATTRIBUTE,
    cleanrooms_estate::COLLABORATION_IDENTIFIER_ATTRIBUTE,
    MEMBERSHIP_ARN_ATTRIBUTE,
];

/// The `Fn::GetAtt` values a [`CLEANROOMS_PRIVACY_BUDGET_TEMPLATE`] publishes: the same five,
/// the collaboration being the one that service resolved from the membership.
pub const PRIVACY_BUDGET_TEMPLATE_ATTRIBUTES: &[&str] = &[
    cleanrooms_estate::ARN_ATTRIBUTE,
    cleanrooms_estate::COLLABORATION_ARN_ATTRIBUTE,
    cleanrooms_estate::COLLABORATION_IDENTIFIER_ATTRIBUTE,
    MEMBERSHIP_ARN_ATTRIBUTE,
    PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE,
];

/// The resource paths each of these ARNs carries, from the forms Clean Rooms really renders one
/// in (`ConfiguredTableArn`: `^arn:aws:[\w]+:…:configuredtable/[\d\w-]+$`;
/// `AnalysisTemplateArn`: `…:membership/[\d\w-]+/analysistemplate/[\d\w-]+$`;
/// `PrivacyBudgetTemplateArn`: `…:privacybudgettemplate/[\d\w-]+$`). An ASSOCIATION's is the
/// analysis template's layout — `membership/<uuid>/configuredtableassociation/<uuid>` — which the
/// model spells out on the very same resource under another member
/// (`ListPrivacyBudgets$accessBudgetResourceArn`'s `AccessBudgetResourceArn`:
/// `^arn:aws:[\w]+:…:membership/[\d\w-]+/(configuredtableassociation|intermediatetable)/[\d\w-]+$`),
/// while the shorter `ConfiguredTableAssociationArn` pattern does not describe the ARN that
/// service hands out.
pub const CONFIGURED_TABLE_PATH: &str = "configuredtable";
/// See [`CONFIGURED_TABLE_PATH`].
pub const CONFIGURED_TABLE_ASSOCIATION_PATH: &str = "configuredtableassociation";
/// See [`CONFIGURED_TABLE_PATH`].
pub const PRIVACY_BUDGET_TEMPLATE_PATH: &str = "privacybudgettemplate";
/// See [`CONFIGURED_TABLE_PATH`].
pub const ANALYSIS_TEMPLATE_PATH: &str = "analysistemplate";

/// The collections the four creates are bound to: the account-level configured tables, and the
/// three that hang off ONE membership
/// (`POST /memberships/{membershipIdentifier}/configuredTableAssociations`, and the same under
/// `/analysistemplates` and `/privacybudgettemplates`, exactly as each operation's own `@http`
/// binding spells it — the two template collections in lower case without a separator).
const CONFIGURED_TABLES_URI: &str = "/configuredTables";
const CONFIGURED_TABLE_ASSOCIATIONS_SEGMENT: &str = "configuredTableAssociations";
const ANALYSIS_TEMPLATES_SEGMENT: &str = "analysistemplates";
const PRIVACY_BUDGET_TEMPLATES_SEGMENT: &str = "privacybudgettemplates";

/// The path segment an analysis rule of a configured table or of an association lives under
/// (`…/analysisRule`, with the rule's TYPE as the one segment past it on the update and the
/// delete).
const ANALYSIS_RULE_SEGMENT: &str = "analysisRule";

/// The operations this module calls, as Clean Rooms' own model names them.
const CREATE_CONFIGURED_TABLE: &str = "CreateConfiguredTable";
const GET_CONFIGURED_TABLE: &str = "GetConfiguredTable";
const UPDATE_CONFIGURED_TABLE: &str = "UpdateConfiguredTable";
const DELETE_CONFIGURED_TABLE: &str = "DeleteConfiguredTable";
const CREATE_ASSOCIATION: &str = "CreateConfiguredTableAssociation";
const GET_ASSOCIATION: &str = "GetConfiguredTableAssociation";
const UPDATE_ASSOCIATION: &str = "UpdateConfiguredTableAssociation";
const DELETE_ASSOCIATION: &str = "DeleteConfiguredTableAssociation";
const CREATE_ANALYSIS_TEMPLATE: &str = "CreateAnalysisTemplate";
const GET_ANALYSIS_TEMPLATE: &str = "GetAnalysisTemplate";
const UPDATE_ANALYSIS_TEMPLATE: &str = "UpdateAnalysisTemplate";
const DELETE_ANALYSIS_TEMPLATE: &str = "DeleteAnalysisTemplate";
const CREATE_PRIVACY_BUDGET_TEMPLATE: &str = "CreatePrivacyBudgetTemplate";
const GET_PRIVACY_BUDGET_TEMPLATE: &str = "GetPrivacyBudgetTemplate";
const UPDATE_PRIVACY_BUDGET_TEMPLATE: &str = "UpdatePrivacyBudgetTemplate";
const DELETE_PRIVACY_BUDGET_TEMPLATE: &str = "DeletePrivacyBudgetTemplate";
const CREATE_ANALYSIS_RULE: &str = "CreateConfiguredTableAnalysisRule";
const UPDATE_ANALYSIS_RULE: &str = "UpdateConfiguredTableAnalysisRule";
const DELETE_ANALYSIS_RULE: &str = "DeleteConfiguredTableAnalysisRule";
const CREATE_ASSOCIATION_ANALYSIS_RULE: &str = "CreateConfiguredTableAssociationAnalysisRule";
const UPDATE_ASSOCIATION_ANALYSIS_RULE: &str = "UpdateConfiguredTableAssociationAnalysisRule";
const DELETE_ASSOCIATION_ANALYSIS_RULE: &str = "DeleteConfiguredTableAssociationAnalysisRule";

/// The member each create and read answers the record in.
const CONFIGURED_TABLE_MEMBER: &str = "configuredTable";
const ASSOCIATION_MEMBER: &str = "configuredTableAssociation";
const ANALYSIS_TEMPLATE_MEMBER: &str = "analysisTemplate";
const PRIVACY_BUDGET_TEMPLATE_MEMBER: &str = "privacyBudgetTemplate";

/// The members of one of those records this module reads: the uuid that service minted, the ARN
/// it built around it, and the collaboration it resolved from the membership.
const ID_MEMBER: &str = "id";
const ARN_MEMBER: &str = "arn";
const COLLABORATION_ID_MEMBER: &str = "collaborationId";
const COLLABORATION_ARN_MEMBER: &str = "collaborationArn";
const MEMBERSHIP_ARN_MEMBER: &str = "membershipArn";

/// The member each create takes the tag MAP as.
const TAGS_MEMBER: &str = "tags";

/// The property every one of these types states the membership it belongs to in, which is the
/// `@httpLabel` the three membership-scoped creates are addressed under.
pub const MEMBERSHIP_IDENTIFIER_PROPERTY: &str = "MembershipIdentifier";

/// The properties `CreateConfiguredTable` takes as the member of the same name with a
/// lower-cased initial, which is every property of the type but its `Tags` and its inline
/// `AnalysisRules`. Read off that operation's own input shape
/// (`smithy_query(query="operation",operation="CreateConfiguredTable")`).
const CONFIGURED_TABLE_PROPERTIES: &[&str] = &[
    "AllowedColumns",
    "AnalysisMethod",
    "Description",
    "Name",
    "SelectedAnalysisMethods",
    "TableReference",
];

/// The properties `UpdateConfiguredTable` takes, read off its own input shape: every property
/// of the create but for the table's identity, which the URI carries.
const CONFIGURED_TABLE_UPDATE_PROPERTIES: &[&str] = CONFIGURED_TABLE_PROPERTIES;

/// The properties `CreateConfiguredTableAssociation` takes in its BODY, read off its own input
/// shape. Its `MembershipIdentifier` is not among them: that member is an `@httpLabel`, so it
/// addresses the collection the association is created in.
const ASSOCIATION_PROPERTIES: &[&str] = &[
    "ConfiguredTableIdentifier",
    "Description",
    "Name",
    "RoleArn",
];

/// The properties `UpdateConfiguredTableAssociation` takes, read off its own input shape: the
/// description and the role, the association's alias and the table it points at being fixed
/// when it is created.
const ASSOCIATION_UPDATE_PROPERTIES: &[&str] = &["Description", "RoleArn"];

/// The properties `CreateAnalysisTemplate` takes in its BODY, read off its own input shape.
const ANALYSIS_TEMPLATE_PROPERTIES: &[&str] = &[
    "AnalysisParameters",
    "Description",
    "Format",
    "Name",
    "Source",
];

/// The one property `UpdateAnalysisTemplate` takes, read off its own input shape: a published
/// analysis is fixed, and its description is the only thing that call changes.
const ANALYSIS_TEMPLATE_UPDATE_PROPERTIES: &[&str] = &["Description"];

/// The properties `CreatePrivacyBudgetTemplate` takes in its BODY, read off its own input
/// shape. Its `Parameters` is not among them: the type publishes the budget's parameters FLAT
/// while the create takes the union member the budget TYPE names
/// ([`privacy_budget_parameters`]).
const PRIVACY_BUDGET_TEMPLATE_PROPERTIES: &[&str] = &["AutoRefresh", "PrivacyBudgetType"];

/// The property a privacy budget template states its budget's parameters in, and the property
/// naming which budget those parameters configure.
const PARAMETERS_PROPERTY: &str = "Parameters";
const PRIVACY_BUDGET_TYPE_PROPERTY: &str = "PrivacyBudgetType";

/// The member `CreatePrivacyBudgetTemplate` and `UpdatePrivacyBudgetTemplate` take the budget
/// parameters union in, and the budget TYPE that names which of its members carries them.
const PARAMETERS_MEMBER: &str = "parameters";
const PRIVACY_BUDGET_TYPE_MEMBER: &str = "privacyBudgetType";

/// The union member each `PrivacyBudgetType` names, as
/// `PrivacyBudgetTemplateParametersInput`'s own members spell them
/// (`smithy_query(query="shape",shape="PrivacyBudgetTemplateParametersInput")` publishes
/// `differentialPrivacy` and `accessBudget`, against the `PrivacyBudgetType` values
/// `DIFFERENTIAL_PRIVACY` and `ACCESS_BUDGET`).
const PRIVACY_BUDGET_PARAMETER_MEMBERS: &[(&str, &str)] = &[
    ("DIFFERENTIAL_PRIVACY", "differentialPrivacy"),
    ("ACCESS_BUDGET", "accessBudget"),
];

/// The properties a configured table and an association declare their inline ANALYSIS RULES in,
/// and the two members of one such rule.
const CONFIGURED_TABLE_ANALYSIS_RULES_PROPERTY: &str = "AnalysisRules";
const ASSOCIATION_ANALYSIS_RULES_PROPERTY: &str = "ConfiguredTableAssociationAnalysisRules";
const ANALYSIS_RULE_TYPE_PROPERTY: &str = "Type";
const ANALYSIS_RULE_POLICY_PROPERTY: &str = "Policy";

/// The members each analysis-rule call takes the rule's type and its policy in.
const ANALYSIS_RULE_TYPE_MEMBER: &str = "analysisRuleType";
const ANALYSIS_RULE_POLICY_MEMBER: &str = "analysisRulePolicy";

/// The error code Clean Rooms answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read, update and delete of one, and
/// of the create that resolves the membership or the configured table a declaration names).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code Clean Rooms answers for a create that would make a second resource where only
/// one may stand — a membership holds at most one privacy budget template per budget type — and
/// for a name or alias another resource of the same scope already carries
/// (`ConflictException`, the modelled 409 of each of these creates).
pub(super) const CLEANROOMS_CONFLICT: &str = "ConflictException";

/// The properties `GetConfiguredTable` reports under the names the type declares them as, for
/// drift detection. The composite and list properties are not among them: what a read reports
/// are that service's own member names, and the comparison is over SCALARS ([`super::drift`]).
const REPORTED_CONFIGURED_TABLE: &[(&str, &str)] = &[
    ("AnalysisMethod", "analysisMethod"),
    ("Description", "description"),
    ("Name", "name"),
];

/// The properties `GetConfiguredTableAssociation` reports the same way.
const REPORTED_ASSOCIATION: &[(&str, &str)] = &[
    ("ConfiguredTableIdentifier", "configuredTableId"),
    ("Description", "description"),
    (MEMBERSHIP_IDENTIFIER_PROPERTY, "membershipId"),
    ("Name", "name"),
];

/// The properties `GetAnalysisTemplate` reports the same way.
const REPORTED_ANALYSIS_TEMPLATE: &[(&str, &str)] = &[
    ("Description", "description"),
    ("Format", "format"),
    (MEMBERSHIP_IDENTIFIER_PROPERTY, "membershipId"),
    ("Name", "name"),
];

/// The properties `GetPrivacyBudgetTemplate` reports the same way.
const REPORTED_PRIVACY_BUDGET_TEMPLATE: &[(&str, &str)] = &[
    ("AutoRefresh", "autoRefresh"),
    (MEMBERSHIP_IDENTIFIER_PROPERTY, "membershipId"),
    (PRIVACY_BUDGET_TYPE_PROPERTY, "privacyBudgetType"),
];

// ---------------------------------------------------------------------------
// AWS::CleanRooms::ConfiguredTable
// ---------------------------------------------------------------------------

/// Create the configured table an `AWS::CleanRooms::ConfiguredTable` declares, so a client that
/// deployed the stack reads it back through Clean Rooms' own `GetConfiguredTable` for the id
/// the stack published, and can associate it with a membership, rather than an identifier that
/// resolves to nothing.
///
/// The declaration IS the request once its member names are re-cased, with the declared tags
/// beside the ones CloudFormation gives the resource as the tag MAP that create takes. Each
/// inline analysis rule is a call of its own on the created table, that being how Clean Rooms
/// takes one ([`reconcile_analysis_rules`]).
pub(super) async fn create_configured_table(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = declared_members(&resource.properties, CONFIGURED_TABLE_PROPERTIES)?;
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        CREATE_CONFIGURED_TABLE,
        "POST",
        CONFIGURED_TABLES_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, CONFIGURED_TABLE_MEMBER)?;
    let id = reported_identifier(&record, CONFIGURED_TABLE_MEMBER)?;
    let attributes = record_attributes(
        &record,
        CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE,
        &id,
        CONFIGURED_TABLE_ATTRIBUTES,
    );
    reconcile_analysis_rules(
        ctx,
        region,
        &configured_table_uri(&id),
        AnalysisRuleScope::ConfiguredTable,
        &Value::Null,
        &resource.properties,
    )
    .await?;
    Ok(Created {
        physical_resource_id: Some(id),
        attributes,
    })
}

/// Apply a changed declaration to the configured table the stack created, through
/// `UpdateConfiguredTable` — the one call that changes a table that exists — and reconcile its
/// inline analysis rules against the ones the declaration now states.
///
/// The table keeps the uuid Clean Rooms minted, so the handle the stack publishes is unchanged.
pub(super) async fn update_configured_table(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let id = resource.physical_resource_id.clone();
    let uri = configured_table_uri(&id);
    let request = declared_members(declared, CONFIGURED_TABLE_UPDATE_PROPERTIES)?;
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        UPDATE_CONFIGURED_TABLE,
        "PATCH",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, CONFIGURED_TABLE_MEMBER)?;
    reconcile_analysis_rules(
        ctx,
        region,
        &uri,
        AnalysisRuleScope::ConfiguredTable,
        &resource.properties,
        declared,
    )
    .await?;
    Ok(Created::attributes(record_attributes(
        &record,
        CONFIGURED_TABLE_IDENTIFIER_ATTRIBUTE,
        &id,
        CONFIGURED_TABLE_ATTRIBUTES,
    )))
}

/// Delete the configured table a stack created, by the uuid it was created under — this
/// resource's physical id. One Clean Rooms no longer holds is already in the state the delete
/// asks for.
pub(super) async fn delete_configured_table(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    delete_at(
        ctx,
        region,
        DELETE_CONFIGURED_TABLE,
        &configured_table_uri(physical_resource_id),
    )
    .await
}

/// The table's configuration as Clean Rooms reports it, for drift detection
/// ([`REPORTED_CONFIGURED_TABLE`]). One that service no longer holds was deleted, which is what
/// `None` reports.
pub(super) async fn describe_configured_table(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_record(
        ctx,
        region,
        GET_CONFIGURED_TABLE,
        &configured_table_uri(physical_resource_id),
        CONFIGURED_TABLE_MEMBER,
    )
    .await?
    .map(|record| reported_as_properties(&record, REPORTED_CONFIGURED_TABLE)))
}

// ---------------------------------------------------------------------------
// AWS::CleanRooms::ConfiguredTableAssociation
// ---------------------------------------------------------------------------

/// Create the association an `AWS::CleanRooms::ConfiguredTableAssociation` declares, so a
/// client that deployed the stack finds it in Clean Rooms' own
/// `ListConfiguredTableAssociations` for the membership it was made under and can query the
/// table through the alias it gave.
///
/// The membership the declaration names addresses the collection the association is created in,
/// and the configured table it points at is resolved by that service: one it does not hold is
/// its own `ResourceNotFoundException`, which fails the resource and rolls the stack back with
/// that service's own sentence as the reason.
pub(super) async fn create_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let membership = declared_membership(&resource.properties)?;
    let mut request = declared_members(&resource.properties, ASSOCIATION_PROPERTIES)?;
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        CREATE_ASSOCIATION,
        "POST",
        &membership_collection_uri(&membership, CONFIGURED_TABLE_ASSOCIATIONS_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, ASSOCIATION_MEMBER)?;
    let id = reported_identifier(&record, ASSOCIATION_MEMBER)?;
    let attributes = record_attributes(
        &record,
        CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
        &id,
        CONFIGURED_TABLE_ASSOCIATION_ATTRIBUTES,
    );
    reconcile_analysis_rules(
        ctx,
        region,
        &association_uri(&membership, &id),
        AnalysisRuleScope::Association,
        &Value::Null,
        &resource.properties,
    )
    .await?;
    Ok(Created {
        physical_resource_id: Some(membership_scoped_identity(&id, &membership)),
        attributes,
    })
}

/// Apply a changed declaration to the association the stack created, through
/// `UpdateConfiguredTableAssociation` — the one call that changes one that exists — and
/// reconcile its inline analysis rules against the ones the declaration now states.
pub(super) async fn update_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (id, membership) = membership_scoped_parts(
        resource,
        CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
    );
    let uri = association_uri(&membership, &id);
    let request = declared_members(declared, ASSOCIATION_UPDATE_PROPERTIES)?;
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        UPDATE_ASSOCIATION,
        "PATCH",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, ASSOCIATION_MEMBER)?;
    reconcile_analysis_rules(
        ctx,
        region,
        &uri,
        AnalysisRuleScope::Association,
        &resource.properties,
        declared,
    )
    .await?;
    Ok(Created::attributes(record_attributes(
        &record,
        CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
        &id,
        CONFIGURED_TABLE_ASSOCIATION_ATTRIBUTES,
    )))
}

/// Delete the association a stack created, by the membership and the uuid it was created under
/// — the two parts of this resource's physical id.
pub(super) async fn delete_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (id, membership) = membership_scoped_parts(
        resource,
        CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
    );
    delete_at(
        ctx,
        region,
        DELETE_ASSOCIATION,
        &association_uri(&membership, &id),
    )
    .await
}

/// The association's configuration as Clean Rooms reports it, for drift detection
/// ([`REPORTED_ASSOCIATION`]).
pub(super) async fn describe_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (id, membership) = membership_scoped_parts(
        resource,
        CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
    );
    Ok(read_record(
        ctx,
        region,
        GET_ASSOCIATION,
        &association_uri(&membership, &id),
        ASSOCIATION_MEMBER,
    )
    .await?
    .map(|record| reported_as_properties(&record, REPORTED_ASSOCIATION)))
}

// ---------------------------------------------------------------------------
// AWS::CleanRooms::AnalysisTemplate
// ---------------------------------------------------------------------------

/// Create the analysis template an `AWS::CleanRooms::AnalysisTemplate` declares, so a client
/// that deployed the stack reads it back through Clean Rooms' own `GetAnalysisTemplate` and the
/// other members of the collaboration find it in `ListCollaborationAnalysisTemplates`.
pub(super) async fn create_analysis_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let membership = declared_membership(&resource.properties)?;
    let mut request = declared_members(&resource.properties, ANALYSIS_TEMPLATE_PROPERTIES)?;
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        CREATE_ANALYSIS_TEMPLATE,
        "POST",
        &membership_collection_uri(&membership, ANALYSIS_TEMPLATES_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, ANALYSIS_TEMPLATE_MEMBER)?;
    let id = reported_identifier(&record, ANALYSIS_TEMPLATE_MEMBER)?;
    Ok(Created {
        physical_resource_id: Some(membership_scoped_identity(&id, &membership)),
        attributes: record_attributes(
            &record,
            ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE,
            &id,
            ANALYSIS_TEMPLATE_ATTRIBUTES,
        ),
    })
}

/// Apply a changed declaration to the analysis template the stack created, through
/// `UpdateAnalysisTemplate` — the one call that changes one that exists, whose one member
/// besides the identity is the template's description.
pub(super) async fn update_analysis_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (id, membership) = membership_scoped_parts(resource, ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE);
    let request = declared_members(declared, ANALYSIS_TEMPLATE_UPDATE_PROPERTIES)?;
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        UPDATE_ANALYSIS_TEMPLATE,
        "PATCH",
        &membership_resource_uri(&membership, ANALYSIS_TEMPLATES_SEGMENT, &id),
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, ANALYSIS_TEMPLATE_MEMBER)?;
    Ok(Created::attributes(record_attributes(
        &record,
        ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE,
        &id,
        ANALYSIS_TEMPLATE_ATTRIBUTES,
    )))
}

/// Delete the analysis template a stack created, by the membership and the uuid it was created
/// under.
pub(super) async fn delete_analysis_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (id, membership) = membership_scoped_parts(resource, ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE);
    delete_at(
        ctx,
        region,
        DELETE_ANALYSIS_TEMPLATE,
        &membership_resource_uri(&membership, ANALYSIS_TEMPLATES_SEGMENT, &id),
    )
    .await
}

/// The template's configuration as Clean Rooms reports it, for drift detection
/// ([`REPORTED_ANALYSIS_TEMPLATE`]).
pub(super) async fn describe_analysis_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (id, membership) = membership_scoped_parts(resource, ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE);
    Ok(read_record(
        ctx,
        region,
        GET_ANALYSIS_TEMPLATE,
        &membership_resource_uri(&membership, ANALYSIS_TEMPLATES_SEGMENT, &id),
        ANALYSIS_TEMPLATE_MEMBER,
    )
    .await?
    .map(|record| reported_as_properties(&record, REPORTED_ANALYSIS_TEMPLATE)))
}

// ---------------------------------------------------------------------------
// AWS::CleanRooms::PrivacyBudgetTemplate
// ---------------------------------------------------------------------------

/// Create the privacy budget template an `AWS::CleanRooms::PrivacyBudgetTemplate` declares, so
/// a client that deployed the stack reads it back through Clean Rooms' own
/// `GetPrivacyBudgetTemplate` and the budget it defines is the one that service really spends
/// against.
///
/// A membership holds at most one template per budget type, so a second declaration of one is
/// that service's own conflict — which fails the resource rather than the submission.
pub(super) async fn create_privacy_budget_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let membership = declared_membership(&resource.properties)?;
    let mut request = declared_members(&resource.properties, PRIVACY_BUDGET_TEMPLATE_PROPERTIES)?;
    if let Some(parameters) = privacy_budget_parameters(&resource.properties)? {
        request.insert(PARAMETERS_MEMBER.to_string(), parameters);
    }
    insert_tags(&mut request, resource, propagated);
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        CREATE_PRIVACY_BUDGET_TEMPLATE,
        "POST",
        &membership_collection_uri(&membership, PRIVACY_BUDGET_TEMPLATES_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, PRIVACY_BUDGET_TEMPLATE_MEMBER)?;
    let id = reported_identifier(&record, PRIVACY_BUDGET_TEMPLATE_MEMBER)?;
    Ok(Created {
        physical_resource_id: Some(membership_scoped_identity(&id, &membership)),
        attributes: record_attributes(
            &record,
            PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE,
            &id,
            PRIVACY_BUDGET_TEMPLATE_ATTRIBUTES,
        ),
    })
}

/// Apply a changed declaration to the privacy budget template the stack created, through
/// `UpdatePrivacyBudgetTemplate` — the one call that changes one that exists.
///
/// That call takes the budget TYPE beside the new parameters, the type naming which member of
/// the parameters union carries them, so the declared type travels with the change.
pub(super) async fn update_privacy_budget_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (id, membership) =
        membership_scoped_parts(resource, PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE);
    let mut request = Map::new();
    if let Some(budget_type) = declared_text(declared, PRIVACY_BUDGET_TYPE_PROPERTY) {
        request.insert(
            PRIVACY_BUDGET_TYPE_MEMBER.to_string(),
            Value::String(budget_type),
        );
    }
    if let Some(parameters) = privacy_budget_parameters(declared)? {
        request.insert(PARAMETERS_MEMBER.to_string(), parameters);
    }
    let answered = call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        UPDATE_PRIVACY_BUDGET_TEMPLATE,
        "PATCH",
        &membership_resource_uri(&membership, PRIVACY_BUDGET_TEMPLATES_SEGMENT, &id),
        Some(&Value::Object(request)),
    )
    .await?;
    let record = answered_record(&answered, PRIVACY_BUDGET_TEMPLATE_MEMBER)?;
    Ok(Created::attributes(record_attributes(
        &record,
        PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE,
        &id,
        PRIVACY_BUDGET_TEMPLATE_ATTRIBUTES,
    )))
}

/// Delete the privacy budget template a stack created, by the membership and the uuid it was
/// created under.
pub(super) async fn delete_privacy_budget_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (id, membership) =
        membership_scoped_parts(resource, PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE);
    delete_at(
        ctx,
        region,
        DELETE_PRIVACY_BUDGET_TEMPLATE,
        &membership_resource_uri(&membership, PRIVACY_BUDGET_TEMPLATES_SEGMENT, &id),
    )
    .await
}

/// The template's configuration as Clean Rooms reports it, for drift detection
/// ([`REPORTED_PRIVACY_BUDGET_TEMPLATE`]).
pub(super) async fn describe_privacy_budget_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (id, membership) =
        membership_scoped_parts(resource, PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE);
    Ok(read_record(
        ctx,
        region,
        GET_PRIVACY_BUDGET_TEMPLATE,
        &membership_resource_uri(&membership, PRIVACY_BUDGET_TEMPLATES_SEGMENT, &id),
        PRIVACY_BUDGET_TEMPLATE_MEMBER,
    )
    .await?
    .map(|record| reported_as_properties(&record, REPORTED_PRIVACY_BUDGET_TEMPLATE)))
}

// ---------------------------------------------------------------------------
// The inline analysis rules
// ---------------------------------------------------------------------------

/// Which resource an inline analysis rule belongs to, which decides the property it is declared
/// under and the operations its calls are made as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AnalysisRuleScope {
    /// A rule of a CONFIGURED TABLE: "currently, only one analysis rule may be associated with
    /// a configured table".
    ConfiguredTable,
    /// A rule of a configured table ASSOCIATION.
    Association,
}

impl AnalysisRuleScope {
    /// The property the rules of this scope are declared under.
    fn property(self) -> &'static str {
        match self {
            Self::ConfiguredTable => CONFIGURED_TABLE_ANALYSIS_RULES_PROPERTY,
            Self::Association => ASSOCIATION_ANALYSIS_RULES_PROPERTY,
        }
    }

    /// The create, update and delete of one rule of this scope, as Clean Rooms' own model names
    /// them.
    fn operations(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::ConfiguredTable => (
                CREATE_ANALYSIS_RULE,
                UPDATE_ANALYSIS_RULE,
                DELETE_ANALYSIS_RULE,
            ),
            Self::Association => (
                CREATE_ASSOCIATION_ANALYSIS_RULE,
                UPDATE_ASSOCIATION_ANALYSIS_RULE,
                DELETE_ASSOCIATION_ANALYSIS_RULE,
            ),
        }
    }
}

/// Bring the analysis rules of one created resource to what `declared` states, from what
/// `deployed` stated — the empty document for a resource just created.
///
/// Each rule is a call of its own, that being how Clean Rooms takes one: a rule the declaration
/// adds is a create, one whose policy changed is an update of the rule of that TYPE, and one the
/// declaration no longer states is a delete. A rule the declaration restates unchanged asks for
/// nothing, so no call is made for it.
async fn reconcile_analysis_rules(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_uri: &str,
    scope: AnalysisRuleScope,
    deployed: &Value,
    declared: &Value,
) -> Result<(), Refusal> {
    let was = declared_analysis_rules(deployed, scope);
    let now = declared_analysis_rules(declared, scope);
    let (create, update, delete) = scope.operations();
    for (rule_type, policy) in &now {
        let request = Value::Object(Map::from_iter([
            (
                ANALYSIS_RULE_TYPE_MEMBER.to_string(),
                Value::String(rule_type.clone()),
            ),
            (ANALYSIS_RULE_POLICY_MEMBER.to_string(), policy.clone()),
        ]));
        match was.iter().find(|(held, _)| held == rule_type) {
            // The rule of this type is already there with this very policy, so nothing is
            // asked of that service for it.
            Some((_, held)) if held == policy => {}
            Some(_) => {
                call_rest_json_named(
                    ctx,
                    cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
                    region,
                    update,
                    "PATCH",
                    &analysis_rule_uri(resource_uri, rule_type),
                    Some(&request),
                )
                .await?;
            }
            None => {
                call_rest_json_named(
                    ctx,
                    cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
                    region,
                    create,
                    "POST",
                    &format!("{resource_uri}/{ANALYSIS_RULE_SEGMENT}"),
                    Some(&request),
                )
                .await?;
            }
        }
    }
    for (rule_type, _) in was
        .iter()
        .filter(|(held, _)| !now.iter().any(|(rule_type, _)| rule_type == held))
    {
        delete_at(
            ctx,
            region,
            delete,
            &analysis_rule_uri(resource_uri, rule_type),
        )
        .await?;
    }
    Ok(())
}

/// The analysis rules a property document declares for `scope`, as `(type, policy)` with the
/// policy's member names re-cased into the ones Clean Rooms takes.
///
/// A rule stating no type names no rule of the resource — nothing addresses one — so it is left
/// out, and that service's own validation of the declaration is what judges it.
fn declared_analysis_rules(declared: &Value, scope: AnalysisRuleScope) -> Vec<(String, Value)> {
    let Some(rules) = declared.get(scope.property()).and_then(Value::as_array) else {
        return Vec::new();
    };
    rules
        .iter()
        .filter_map(|rule| {
            let rule_type = declared_text(rule, ANALYSIS_RULE_TYPE_PROPERTY)?;
            let policy = rule
                .get(ANALYSIS_RULE_POLICY_PROPERTY)
                .and_then(|policy| camel_cased(policy, 0).ok())
                .unwrap_or(Value::Null);
            Some((rule_type, policy))
        })
        .collect()
}

/// The URI ONE analysis rule is addressed at: the resource's own URI, the `analysisRule`
/// segment, and the rule's TYPE as the `@httpLabel` past it.
fn analysis_rule_uri(resource_uri: &str, rule_type: &str) -> String {
    format!(
        "{resource_uri}/{ANALYSIS_RULE_SEGMENT}/{}",
        percent_encoded(rule_type)
    )
}

// ---------------------------------------------------------------------------
// Shared reading and addressing
// ---------------------------------------------------------------------------

/// The physical resource id of one of the three MEMBERSHIP-SCOPED types: the resource's own
/// uuid and the membership it belongs to, joined in the order each type's own schema declares its
/// primary identifier in — which is what the type's `Ref` returns.
///
/// Delegates to the one pair join every such identity is built with
/// ([`template::composite_identity_pair`]), so the readings of that separator cannot diverge.
///
/// Not a row of [`template::composite_identity_properties`]' own join: that one builds an
/// identity out of the values a declaration STATES, and the first part of this one is the uuid
/// Clean Rooms assigns, which no declaration carries. So the identity is built here from what
/// the create answered, and as a stand-in by the naming rules until it has — the position an
/// `AWS::Bedrock::DataSource`'s identity is in ([`super::bedrock_data_sources`]).
pub fn membership_scoped_identity(resource_id: &str, membership_id: &str) -> String {
    template::composite_identity_pair(resource_id, membership_id)
}

/// The two parts of such an identity ([`membership_scoped_identity`]); `None` for a value that
/// is not one, which is what keeps a call from being addressed with a value of another shape.
pub fn membership_scoped_identity_parts(identity: &str) -> Option<(&str, &str)> {
    template::composite_identity_pair_parts(identity)
}

/// The resource's own uuid and the membership it belongs to, for a record of one of the three
/// membership-scoped types.
///
/// Read off the physical resource id where that is such an identity — which it is once the
/// create has answered, and for the stand-in the naming rules computed. A record carrying
/// anything else falls back to the identifier the resource publishes and the membership the
/// declaration states, so a resource recorded under another spelling is still addressed.
fn membership_scoped_parts(
    resource: &StoredResource,
    identifier_attribute: &str,
) -> (String, String) {
    let identity = membership_scoped_identity_parts(&resource.physical_resource_id)
        .filter(|(resource_id, membership_id)| {
            !resource_id.is_empty() && !membership_id.is_empty()
        });
    if let Some((resource_id, membership_id)) = identity {
        return (resource_id.to_string(), membership_id.to_string());
    }
    (
        resource
            .attributes
            .get(identifier_attribute)
            .cloned()
            .unwrap_or_default(),
        declared_scalar(&resource.properties, MEMBERSHIP_IDENTIFIER_PROPERTY),
    )
}

/// The membership a declaration names, which addresses the collection the resource is created
/// in. A declaration stating none names no collection, so there is no call to make: that is a
/// failed resource rather than one created under another membership.
///
/// The property is REQUIRED by each of the three types, so a declaration reaching here without
/// it was already refused by CloudFormation's own property validation; this is the arm that
/// keeps a request from being sent to a collection the declaration never named.
fn declared_membership(properties: &Value) -> Result<String, Refusal> {
    declared_text(properties, MEMBERSHIP_IDENTIFIER_PROPERTY).ok_or_else(|| Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the declaration states no {MEMBERSHIP_IDENTIFIER_PROPERTY}, so no membership holds \
             the resource it asks for"
        ),
    })
}

/// The declared properties one of these calls takes, as that call's own members: the catalogued
/// properties the declaration states, with every object key's initial lower-cased
/// ([`camel_cased`]) and every member those models type as a number read as one
/// ([`cleanrooms_modelled`]).
fn declared_members(
    properties: &Value,
    catalogue: &[&str],
) -> Result<Map<String, Value>, Refusal> {
    let properties = properties.as_object().cloned().unwrap_or_else(Map::new);
    let mut declared = Map::new();
    for property in catalogue {
        if let Some(value) = properties.get(*property) {
            declared.insert((*property).to_string(), value.clone());
        }
    }
    let modelled = modelled_declaration("", &Value::Object(declared), &cleanrooms_modelled);
    match camel_cased(&modelled, 0)? {
        Value::Object(members) => Ok(members),
        // `camel_cased` answers an object for an object, so nothing reaches this; a request
        // stating no member is refused by that operation's own validation rather than here.
        _ => Ok(Map::new()),
    }
}

/// What Clean Rooms models one member of these calls as, where that is not TEXT: the epsilon
/// and the noise per query of a differential-privacy budget are `@range`-bounded INTEGERS
/// (`DifferentialPrivacyTemplateParametersInput`'s own members), and an access budget's
/// `Budget` is one too.
fn cleanrooms_modelled(property: &str) -> ModelledScalar {
    match property {
        "Epsilon" | "UsersNoisePerQuery" | "Budget" => ModelledScalar::Number,
        _ => ModelledScalar::AsWritten,
    }
}

/// The budget parameters a privacy budget template declares, as the union member its budget
/// TYPE names ([`PRIVACY_BUDGET_PARAMETER_MEMBERS`]): the type publishes the parameters FLAT —
/// a differential-privacy template states the epsilon and the noise per query directly — while
/// the create and the update each take a union keyed by the budget.
///
/// `None` for a declaration that states no parameters, and for one whose budget type names no
/// member of that union: there is no member to carry them under, so nothing is sent and that
/// service's own validation of the missing member is what judges the request.
fn privacy_budget_parameters(properties: &Value) -> Result<Option<Value>, Refusal> {
    let Some(parameters) = properties.get(PARAMETERS_PROPERTY) else {
        return Ok(None);
    };
    let budget_type = declared_scalar(properties, PRIVACY_BUDGET_TYPE_PROPERTY);
    let Some((_, member)) = PRIVACY_BUDGET_PARAMETER_MEMBERS
        .iter()
        .find(|(declared, _)| *declared == budget_type)
    else {
        return Ok(None);
    };
    let modelled = modelled_declaration("", parameters, &cleanrooms_modelled);
    Ok(Some(Value::Object(Map::from_iter([(
        (*member).to_string(),
        camel_cased(&modelled, 0)?,
    )]))))
}

/// The tags this resource carries, as the tag MAP each of these creates takes, added to
/// `request` where there are any.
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

/// The record one of these calls answers, under the member it carries it in.
///
/// An answer carrying none leaves nothing that identifies the resource, so it is reported as a
/// failed create rather than recorded under an identity nothing minted.
fn answered_record(answered: &Value, member: &str) -> Result<Value, Refusal> {
    answered
        .get(member)
        .cloned()
        .ok_or_else(|| answered_without(member))
}

/// The uuid Clean Rooms minted for one answered record, which is this resource's identity.
///
/// A record carrying none leaves no handle a client could call that service with and nothing
/// for the stack to publish, so this is a failed create rather than a created resource.
fn reported_identifier(record: &Value, member: &str) -> Result<String, Refusal> {
    reported_text(record, ID_MEMBER)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| answered_without(&format!("{member}.{ID_MEMBER}")))
}

/// The return values one answered record publishes: the uuid that service minted under the
/// attribute the type publishes it as, the ARN it built around it, and — for a type that
/// publishes them — the membership the resource belongs to and the collaboration Clean Rooms
/// resolved from it.
///
/// Every value is read off the record rather than recomputed here, so a type publishes what
/// Clean Rooms really holds for the resource. `published` is the type's own catalogue of return
/// values, so a member the record carries that the TYPE does not publish contributes no
/// attribute, and a member the record does not carry contributes none rather than an invented
/// one.
fn record_attributes(
    record: &Value,
    identifier_attribute: &str,
    id: &str,
    published: &[&str],
) -> BTreeMap<String, String> {
    let mut attributes = reported_attributes(
        record,
        &[
            (cleanrooms_estate::ARN_ATTRIBUTE, ARN_MEMBER),
            (
                cleanrooms_estate::COLLABORATION_ARN_ATTRIBUTE,
                COLLABORATION_ARN_MEMBER,
            ),
            (
                cleanrooms_estate::COLLABORATION_IDENTIFIER_ATTRIBUTE,
                COLLABORATION_ID_MEMBER,
            ),
            (MEMBERSHIP_ARN_ATTRIBUTE, MEMBERSHIP_ARN_MEMBER),
        ],
    );
    attributes.retain(|attribute, _| published.contains(&attribute.as_str()));
    attributes.insert(identifier_attribute.to_string(), id.to_string());
    attributes
}

/// The URI ONE configured table is addressed at: its collection, then the
/// `configuredTableIdentifier` `@httpLabel` escaped as a single path segment
/// ([`percent_encoded`]).
fn configured_table_uri(configured_table_id: &str) -> String {
    format!(
        "{CONFIGURED_TABLES_URI}/{}",
        percent_encoded(configured_table_id)
    )
}

/// The collection one membership's resources of a kind live under
/// (`/memberships/{membershipIdentifier}/<segment>`).
fn membership_collection_uri(membership_id: &str, segment: &str) -> String {
    format!(
        "/memberships/{}/{segment}",
        percent_encoded(membership_id)
    )
}

/// The URI ONE such resource is addressed at: that collection, then the resource's own uuid.
fn membership_resource_uri(membership_id: &str, segment: &str, resource_id: &str) -> String {
    format!(
        "{}/{}",
        membership_collection_uri(membership_id, segment),
        percent_encoded(resource_id)
    )
}

/// The URI ONE configured table association is addressed at.
fn association_uri(membership_id: &str, association_id: &str) -> String {
    membership_resource_uri(
        membership_id,
        CONFIGURED_TABLE_ASSOCIATIONS_SEGMENT,
        association_id,
    )
}

/// Clean Rooms' own read of one resource, under the member it answers it in, or `None` where
/// that service no longer holds it (`ResourceNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own values).
async fn read_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
    member: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        operation,
        "GET",
        uri,
        None,
    )
    .await
    {
        Ok(answered) => Ok(answered.get(member).cloned()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Clean Rooms' own delete of one resource; one it no longer holds is already in the state the
/// delete asks for.
async fn delete_at(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        cleanrooms_estate::CLEANROOMS_SIGNING_NAME,
        region,
        operation,
        "DELETE",
        uri,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// A created resource whose owning service answered without the member that IS its identity.
fn answered_without(member: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!("the owning control plane answered a created resource without {member}"),
    }
}

#[cfg(test)]
mod tests {
    //! The pure half of this module: which URI addresses one resource, which analysis-rule calls
    //! a changed declaration asks for, and how a privacy budget's flat parameters reach the union
    //! its budget type names. What the stack really creates, and what Clean Rooms then answers for
    //! it, is pinned over both services in
    //! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
    //! cleanrooms_collaboration_content_provisioning.rs`.

    use super::*;

    /// RULE: each of these resources is addressed at the URI its own operation's `@http`
    /// binding declares, with every identifier escaped as a single path segment so a value
    /// carrying URI structure addresses one resource rather than another path.
    #[test]
    fn each_resource_is_addressed_at_its_own_uri() {
        let table = configured_table_uri("a/b");
        assert_eq!(
            table, "/configuredTables/a%2Fb",
            "case \"a configured table whose id carries a reserved character\": expected \
             /configuredTables/a%2Fb, got {table:?}"
        );
        let cases: &[(&str, String, &str)] = &[
            (
                "an association",
                association_uri("m-1", "a-1"),
                "/memberships/m-1/configuredTableAssociations/a-1",
            ),
            (
                "an analysis template",
                membership_resource_uri("m-1", ANALYSIS_TEMPLATES_SEGMENT, "t-1"),
                "/memberships/m-1/analysistemplates/t-1",
            ),
            (
                "a privacy budget template",
                membership_resource_uri("m-1", PRIVACY_BUDGET_TEMPLATES_SEGMENT, "p-1"),
                "/memberships/m-1/privacybudgettemplates/p-1",
            ),
            (
                "one table's analysis rule of a type",
                analysis_rule_uri(&configured_table_uri("c-1"), "AGGREGATION"),
                "/configuredTables/c-1/analysisRule/AGGREGATION",
            ),
            (
                "one association's analysis rule of a type",
                analysis_rule_uri(&association_uri("m-1", "a-1"), "LIST"),
                "/memberships/m-1/configuredTableAssociations/a-1/analysisRule/LIST",
            ),
        ];
        for (case, uri, expected) in cases {
            assert_eq!(
                uri, expected,
                "case {case:?}: expected the uri {expected:?}, got {uri:?}"
            );
        }
    }

    /// RULE: a declared analysis rule reaches Clean Rooms as its TYPE beside its policy with
    /// every member name re-cased, and a rule stating no type names no rule at all.
    ///
    /// The rows differ along which scope declares the rules, how many there are, and whether
    /// each carries a type and a policy.
    #[test]
    fn declared_analysis_rules_are_read_by_type_with_a_re_cased_policy() {
        let configured = ::serde_json::json!({
            "AnalysisRules": [
                {"Type": "LIST", "Policy": {"V1": {"List": {"JoinColumns": ["id"]}}}},
                {"Policy": {"V1": {"List": {}}}},
            ]
        });
        let rules = declared_analysis_rules(&configured, AnalysisRuleScope::ConfiguredTable);
        assert_eq!(
            rules.len(),
            1,
            "case \"a table declaring one typed rule and one untyped\": expected one rule, got \
             {rules:?}"
        );
        assert_eq!(
            rules[0].0, "LIST",
            "case \"a table declaring one typed rule\": expected the type LIST, got {:?}",
            rules[0].0
        );
        let policy = ::serde_json::json!({"v1": {"list": {"joinColumns": ["id"]}}});
        assert_eq!(
            rules[0].1, policy,
            "case \"a table declaring one typed rule\": expected the policy {policy:?}, got {:?}",
            rules[0].1
        );
        // The same document declares NO rule of the association scope: the property it would
        // be declared under is another one.
        let none = declared_analysis_rules(&configured, AnalysisRuleScope::Association);
        assert!(
            none.is_empty(),
            "case \"a table's rules read in the association scope\": expected none, got {none:?}"
        );
        let association = ::serde_json::json!({
            "ConfiguredTableAssociationAnalysisRules": [
                {"Type": "AGGREGATION", "Policy": {"V1": {"Aggregation": {"AllowedResultReceivers": ["111122223333"]}}}}
            ]
        });
        let rules = declared_analysis_rules(&association, AnalysisRuleScope::Association);
        assert_eq!(
            rules.len(),
            1,
            "case \"an association declaring one rule\": expected one rule, got {rules:?}"
        );
        let policy =
            ::serde_json::json!({"v1": {"aggregation": {"allowedResultReceivers": ["111122223333"]}}});
        assert_eq!(
            rules[0].1, policy,
            "case \"an association declaring one rule\": expected the policy {policy:?}, got {:?}",
            rules[0].1
        );
    }

    /// RULE: a privacy budget template's FLAT parameters reach Clean Rooms under the union
    /// member its budget TYPE names, as the numbers that model types them as; a declaration
    /// stating no parameters, or a budget type naming no member of that union, sends none.
    ///
    /// The rows differ along the budget type, along whether the numbers are written as numbers
    /// or quoted, and along whether the parameters are stated at all.
    #[test]
    fn a_privacy_budgets_parameters_reach_the_member_its_type_names() {
        let rows: &[(&str, ::serde_json::Value, Option<::serde_json::Value>)] = &[
            (
                "a differential-privacy budget stating numbers",
                ::serde_json::json!({
                    "PrivacyBudgetType": "DIFFERENTIAL_PRIVACY",
                    "Parameters": {"Epsilon": 5, "UsersNoisePerQuery": 20}
                }),
                Some(::serde_json::json!({
                    "differentialPrivacy": {"epsilon": 5, "usersNoisePerQuery": 20}
                })),
            ),
            (
                "the same budget whose numbers the template quoted",
                ::serde_json::json!({
                    "PrivacyBudgetType": "DIFFERENTIAL_PRIVACY",
                    "Parameters": {"Epsilon": "1", "UsersNoisePerQuery": "100"}
                }),
                Some(::serde_json::json!({
                    "differentialPrivacy": {"epsilon": 1, "usersNoisePerQuery": 100}
                })),
            ),
            (
                "an access budget",
                ::serde_json::json!({
                    "PrivacyBudgetType": "ACCESS_BUDGET",
                    "Parameters": {"Budget": 7}
                }),
                Some(::serde_json::json!({"accessBudget": {"budget": 7}})),
            ),
            (
                "a declaration stating no parameters",
                ::serde_json::json!({"PrivacyBudgetType": "DIFFERENTIAL_PRIVACY"}),
                None,
            ),
            (
                "a budget type that names no member of the union",
                ::serde_json::json!({
                    "PrivacyBudgetType": "SOMETHING_ELSE",
                    "Parameters": {"Epsilon": 5}
                }),
                None,
            ),
        ];
        for (case, properties, expected) in rows {
            let sent = privacy_budget_parameters(properties)
                .unwrap_or_else(|refusal| panic!("case {case:?}: refused with {refusal:?}"));
            assert_eq!(
                &sent, expected,
                "case {case:?}: expected {expected:?} to be sent, got {sent:?}"
            );
        }
    }
}
