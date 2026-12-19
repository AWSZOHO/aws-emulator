// SPDX-License-Identifier: CC0-1.0

//! Addressing a resource of a domain by its NAME rather than by its id.
//!
//! The service lets a request name the resource it is about in two ways, and
//! both of them resolve to the same record, so the resolution lives beside the
//! store rather than in one operation's file:
//!
//! * a request PATH carries an `identifierType`, which "specifies how the
//!   service reads the resource identifiers in the request path. `ID`, the
//!   default, reads them as IDs. `NAME` reads them as names, or as the
//!   reference ID for a case. The domain ID and the related item ID are always
//!   read as IDs" (`smithy_query(query="shape", shape="IdentifierType")`);
//! * an identifier STRUCTURE in a body — a field identifier, a field value, a
//!   case rule identifier — carries an `id` and a `name`, and names the
//!   resource by exactly one of them: "Provide `id` or `name`, not both"
//!   (`smithy_query(query="shape", shape="FieldIdentifier")`).
//!
//! A name is resolved to the id of the record that holds it, and everything
//! downstream keeps working in ids: the store keys every resource by its id, so
//! a name is a way of ADDRESSING a record, never a second key for it.

use super::*;

use crate::ops::types::{
    CaseRuleIdentifier, FieldIdentifier, FieldItem, FieldValue, RequiredField,
    IDENTIFIER_TYPE_VALUES,
};

/// The `IdentifierType` that reads the identifiers in a request's path as ids:
/// the default, which is also how a request that carries no `identifierType` at
/// all is read.
pub const IDENTIFIER_TYPE_ID: &str = "ID";

/// The `IdentifierType` that reads them as names — or, for a case, as its
/// reference id.
pub const IDENTIFIER_TYPE_NAME: &str = "NAME";

/// The two members an identifier STRUCTURE of this service addresses a resource
/// by: `FieldIdentifier`, `FieldValue` and `CaseRuleIdentifier` all spell the
/// pair the same way.
pub const IDENTIFIER_FORMS: (&str, &str) = ("id", "name");

/// The two members `CreateCase` addresses its template by.
pub const TEMPLATE_IDENTIFIER_FORMS: (&str, &str) = ("templateId", "templateName");

/// The two members a template's `requiredFields` entry addresses a field by:
/// "In a request, provide `fieldId` or `name`, not both"
/// (`smithy_query(query="shape", shape="RequiredField")`).
pub const REQUIRED_FIELD_FORMS: (&str, &str) = ("fieldId", "name");

/// The two members an SLA's input configuration addresses the field it tracks
/// by: "You can provide `fieldName` instead of `fieldId`, but not both"
/// (`smithy_query(query="shape", shape="SlaInputConfiguration")`).
pub const SLA_FIELD_FORMS: (&str, &str) = ("fieldId", "fieldName");

/// The two members a template's layout configuration addresses its default
/// layout by: "In a request, provide `defaultLayout` or `defaultLayoutName`,
/// not both" (`smithy_query(query="shape", shape="LayoutConfiguration")`).
pub const LAYOUT_CONFIGURATION_FORMS: (&str, &str) = ("defaultLayout", "defaultLayoutName");

/// The modelled 400 for a layout NAME the domain holds no layout under, as
/// [`unknown_field_name`] renders a field's.
pub fn unknown_layout_name(name: &str) -> ValidationException {
    ValidationException {
        message: format!("No layout in this domain has the name '{name}'."),
    }
}

/// A template's `requiredFields` as this service stores it: one entry per
/// resolved field id, addressing the field by that id, so a read hands back the
/// reference the store can follow whichever form the write used.
pub fn required_fields_of(field_ids: &[String]) -> Vec<RequiredField> {
    field_ids
        .iter()
        .map(|field_id| RequiredField {
            field_id: Some(field_id.clone()),
            name: None,
        })
        .collect()
}

/// Resolved field references as this service stores a list of them: each
/// addressing its field by the id it resolved to.
pub fn field_identifiers_of(field_ids: Vec<String>) -> Vec<FieldIdentifier> {
    field_ids
        .into_iter()
        .map(|field_id| FieldIdentifier {
            id: Some(field_id),
            name: None,
        })
        .collect()
}

/// Resolved field values as this service stores them: each addressing its field
/// by the id it resolved to, so a later read of the record hands back a
/// reference the store can follow whichever form the write used.
pub fn field_values_of(values: Vec<ResolvedFieldValue>) -> Vec<FieldValue> {
    values
        .into_iter()
        .map(|value| FieldValue {
            id: Some(value.id),
            value: value.value,
            name: None,
        })
        .collect()
}

/// Whether a request reads the identifiers in its path as NAMES rather than as
/// ids, or the modelled 400 for an `identifierType` that is not an
/// `IdentifierType` at all.
///
/// Checked in the handler as well as at the boundary, as every other enum-typed
/// member of this service is, so the resolution below is only ever asked about
/// a form this service knows.
pub fn addresses_by_name(identifier_type: Option<&str>) -> Result<bool, ValidationException> {
    match identifier_type {
        None | Some(IDENTIFIER_TYPE_ID) => Ok(false),
        Some(IDENTIFIER_TYPE_NAME) => Ok(true),
        Some(other) => Err(ValidationException {
            message: format!(
                "identifierType carries {other}, which is not an IdentifierType; the accepted \
                 values are {}",
                IDENTIFIER_TYPE_VALUES.join(", ")
            ),
        }),
    }
}

/// Which of the two forms an identifier structure addresses a resource by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressedBy<'a> {
    Id(&'a str),
    Name(&'a str),
}

/// Which form the structure in `member` addresses a resource by, or the
/// modelled 400 for one that names BOTH forms or NEITHER.
///
/// `forms` is the pair of member names the structure spells them with, so the
/// refusal names what a client has to fix. Naming both says two things at once
/// and naming neither says nothing at all: neither is resolvable by an
/// arbitrary choice, exactly as two values for one field id are not on the
/// write paths.
pub fn addressed_by<'a>(
    member: &str,
    forms: (&str, &str),
    by_id: Option<&'a str>,
    by_name: Option<&'a str>,
) -> Result<AddressedBy<'a>, ValidationException> {
    let (id_form, name_form) = forms;
    match (by_id, by_name) {
        (Some(_), Some(_)) => Err(ValidationException {
            message: format!(
                "{member} carries both {id_form} and {name_form}; provide {id_form} or \
                 {name_form}, not both."
            ),
        }),
        (Some(id), None) => Ok(AddressedBy::Id(id)),
        (None, Some(name)) => Ok(AddressedBy::Name(name)),
        (None, None) => Err(ValidationException {
            message: format!(
                "{member} carries neither {id_form} nor {name_form}; provide {id_form} or \
                 {name_form}."
            ),
        }),
    }
}

/// Which form the structure in `member` addresses a REQUIRED resource reference by, or the
/// modelled 400 for one that names BOTH forms or NEITHER.
///
/// The same resolution as [`addressed_by`], for a reference the API requires: a request that
/// names NEITHER form has left out the member the API demands, so it is refused as the
/// absent member it is — in the clause the framework's own validator states for one
/// ([`missing_required_member`], naming the id form, which is the member the API requires) —
/// rather than with a sentence about the pair. A reference the API does not require is
/// [`addressed_by`]'s: leaving it out asks for nothing and is not a missing member.
pub fn addressed_by_a_required_reference<'a>(
    member: &str,
    forms: (&str, &str),
    by_id: Option<&'a str>,
    by_name: Option<&'a str>,
) -> Result<AddressedBy<'a>, ValidationException> {
    if by_id.is_none() && by_name.is_none() {
        return Err(missing_required_member(forms.0));
    }
    addressed_by(member, forms, by_id, by_name)
}

/// The modelled 400 for a request that left out a member the API requires: the clause the
/// framework's own boundary validator states for an absent required member, in the envelope
/// it states one in.
///
/// Neither the clause nor the envelope is spelled here: the clause is the framework's
/// ([`::smithy_server_runtime::Violation::message`] over
/// [`::smithy_server_runtime::ViolationKind::MissingRequiredMember`]) and the envelope is the
/// shared one every service on a JSON protocol states a boundary refusal in
/// ([`::service_common::validation_message::envelope_over`]), so a refusal a handler raises
/// for a member the model cannot mark required reads exactly as the one the validator raises
/// for a member it can.
pub fn missing_required_member(member: &str) -> ValidationException {
    let clause = ::smithy_server_runtime::Violation {
        path: member.to_string(),
        kind: ::smithy_server_runtime::ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    }
    .message();
    ValidationException {
        message: ::service_common::validation_message::envelope_over(::std::slice::from_ref(
            &clause,
        ))
        .unwrap_or(clause),
    }
}

/// One field value of a request with the field it is written against already
/// resolved to that field's ID, whichever form the request addressed it by.
///
/// The store keys a case's values by field id, so every write path works in
/// resolved values: the reference rules a create or an update applies next —
/// a duplicate reference, a deleted field, a declared type a value does not fit
/// — are all about the FIELD, not about how the request spelled it.
#[derive(Debug, Clone)]
pub struct ResolvedFieldValue {
    pub id: String,
    pub value: FieldValueUnion,
}

/// The modelled 400 for a case rule NAME the domain holds no rule under.
///
/// The sentence names the name rather than an id, because a name is what the
/// request carried — the same frame [`unknown_field_name`] renders for a field.
pub fn unknown_case_rule_name(name: &str) -> ValidationException {
    ValidationException {
        message: format!("No case rule in this domain has the name '{name}'."),
    }
}

/// The modelled 400 for an identifier that addresses a field by NAME where the
/// operation reads ids only: "`PutCaseEventConfiguration` and `StartMergeCases`
/// don't support `name`" (`smithy_query(query="shape", shape="FieldIdentifier")`,
/// member `name`).
pub fn name_not_supported(member: &str, operation: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "{member} addresses a field by name, which {operation} does not support; address it \
             by its id instead."
        ),
    }
}

/// The field ids `identifiers` name, for an operation that reads field
/// identifiers as IDS only: the whole request is refused when one of them
/// carries a name ([`name_not_supported`]) or names no form at all.
pub fn field_ids_addressed<'a, I: IntoIterator<Item = &'a FieldIdentifier>>(
    member: &str,
    operation: &str,
    identifiers: I,
) -> Result<Vec<String>, ValidationException> {
    identifiers
        .into_iter()
        .map(|identifier| {
            match addressed_by(
                member,
                IDENTIFIER_FORMS,
                identifier.id.as_deref(),
                identifier.name.as_deref(),
            )? {
                AddressedBy::Id(id) => Ok(id.to_string()),
                AddressedBy::Name(_) => Err(name_not_supported(member, operation)),
            }
        })
        .collect()
}

impl Domain {
    /// The field RECORD this domain holds under `name`, live or deleted, or
    /// `None` when it holds none: a name addresses the live field that holds it
    /// where there is one, and a tombstone keeps the name it was deleted under,
    /// so a read that survives a delete still resolves it. Ordered by field id
    /// among equally eligible records, so the choice is never the store's hash
    /// order.
    pub fn field_record_named(&self, name: &str) -> Option<&Field> {
        self.fields
            .values()
            .filter(|field| field.name == name)
            .min_by(|left, right| {
                (left.deleted, left.field_id.as_str()).cmp(&(right.deleted, right.field_id.as_str()))
            })
    }

    /// The template record this domain holds under `name`, as
    /// [`Self::field_record_named`] resolves a field's.
    pub fn template_named(&self, name: &str) -> Option<&Template> {
        self.templates
            .values()
            .filter(|template| template.name == name)
            .min_by(|left, right| {
                (left.deleted, left.template_id.as_str())
                    .cmp(&(right.deleted, right.template_id.as_str()))
            })
    }

    /// The layout record this domain holds under `name`, as
    /// [`Self::field_record_named`] resolves a field's.
    pub fn layout_named(&self, name: &str) -> Option<&Layout> {
        self.layouts
            .values()
            .filter(|layout| layout.name == name)
            .min_by(|left, right| {
                (left.deleted, left.layout_id.as_str())
                    .cmp(&(right.deleted, right.layout_id.as_str()))
            })
    }

    /// The case rule record this domain holds under `name`, as
    /// [`Self::field_record_named`] resolves a field's.
    pub fn case_rule_named(&self, name: &str) -> Option<&CaseRule> {
        self.case_rules
            .values()
            .filter(|rule| rule.name == name)
            .min_by(|left, right| {
                (left.deleted, left.case_rule_id.as_str())
                    .cmp(&(right.deleted, right.case_rule_id.as_str()))
            })
    }

    /// The field id the identifier structure in `member` addresses: the `id` it
    /// carries, or the id of the field this domain holds under the `name` it
    /// carries.
    ///
    /// An `id` is handed back unresolved: whether an id names a field the
    /// request may use is each operation's own reference rule — a create takes
    /// out a new reference and a read may follow one to a tombstone — and that
    /// rule is applied to the resolved ids as a set. A NAME that this domain
    /// holds no field under resolves to nothing at all, so it is refused here,
    /// naming the name the request carried.
    pub fn referenced_field_id(
        &self,
        member: &str,
        id: Option<&str>,
        name: Option<&str>,
    ) -> Result<String, ValidationException> {
        match addressed_by(member, IDENTIFIER_FORMS, id, name)? {
            AddressedBy::Id(id) => Ok(id.to_string()),
            AddressedBy::Name(name) => {
                if let Some(refusal) = field_name_not_addressable(name) {
                    return Err(refusal);
                }
                self.field_record_named(name)
                    .map(|field| field.field_id.clone())
                    .ok_or_else(|| unknown_field_name(name))
            }
        }
    }

    /// `configuration` with its default layout resolved to that layout's id: a
    /// template's layout configuration addresses it by `defaultLayout` or by
    /// `defaultLayoutName`, and the record is stored addressing it by id so a
    /// read hands back a reference the store can follow.
    pub fn resolved_layout_configuration(
        &self,
        member: &str,
        configuration: LayoutConfiguration,
    ) -> Result<LayoutConfiguration, ValidationException> {
        let default_layout = if configuration.default_layout.is_none()
            && configuration.default_layout_name.is_none()
        {
            None
        } else {
            match addressed_by(
                member,
                LAYOUT_CONFIGURATION_FORMS,
                configuration.default_layout.as_deref(),
                configuration.default_layout_name.as_deref(),
            )? {
                AddressedBy::Id(layout_id) => Some(layout_id.to_string()),
                AddressedBy::Name(name) => Some(
                    self.layout_named(name)
                        .map(|layout| layout.layout_id.clone())
                        .ok_or_else(|| unknown_layout_name(name))?,
                ),
            }
        };
        Ok(LayoutConfiguration {
            default_layout,
            default_layout_name: None,
        })
    }

    /// The field id an OPTIONAL field reference in `member` addresses, or
    /// `None` when it names NEITHER of its two forms: a reference the model
    /// leaves out entirely addresses no field, which is a request the model
    /// admits rather than one to refuse. Naming both forms is still the
    /// modelled 400 ([`addressed_by`]).
    pub fn optional_referenced_field_id(
        &self,
        member: &str,
        forms: (&str, &str),
        id: Option<&str>,
        name: Option<&str>,
    ) -> Result<Option<String>, ValidationException> {
        if id.is_none() && name.is_none() {
            return Ok(None);
        }
        match addressed_by(member, forms, id, name)? {
            AddressedBy::Id(id) => Ok(Some(id.to_string())),
            AddressedBy::Name(name) => {
                if let Some(refusal) = field_name_not_addressable(name) {
                    return Err(refusal);
                }
                self.field_record_named(name)
                    .map(|field| Some(field.field_id.clone()))
                    .ok_or_else(|| unknown_field_name(name))
            }
        }
    }

    /// The case rule id the identifier structure in `member` addresses, as
    /// [`Self::referenced_field_id`] resolves a field's.
    pub fn referenced_case_rule_id(
        &self,
        member: &str,
        id: Option<&str>,
        name: Option<&str>,
    ) -> Result<String, ValidationException> {
        match addressed_by(member, IDENTIFIER_FORMS, id, name)? {
            AddressedBy::Id(id) => Ok(id.to_string()),
            AddressedBy::Name(name) => self
                .case_rule_named(name)
                .map(|rule| rule.case_rule_id.clone())
                .ok_or_else(|| unknown_case_rule_name(name)),
        }
    }

    /// Every field id the identifier list in `member` addresses, in the order
    /// the request gave them.
    pub fn referenced_field_ids(
        &self,
        member: &str,
        identifiers: &[FieldIdentifier],
    ) -> Result<Vec<String>, ValidationException> {
        identifiers
            .iter()
            .map(|identifier| {
                self.referenced_field_id(
                    member,
                    identifier.id.as_deref(),
                    identifier.name.as_deref(),
                )
            })
            .collect()
    }

    /// Every field id the required-field references in `member` name, in the
    /// order the request gave them: each entry names its field by `fieldId` or
    /// by `name`, as [`Self::referenced_field_id`] resolves either form.
    pub fn referenced_required_field_ids(
        &self,
        member: &str,
        required: &[RequiredField],
    ) -> Result<Vec<String>, ValidationException> {
        required
            .iter()
            .map(|entry| {
                match addressed_by(
                    member,
                    REQUIRED_FIELD_FORMS,
                    entry.field_id.as_deref(),
                    entry.name.as_deref(),
                )? {
                    AddressedBy::Id(id) => Ok(id.to_string()),
                    AddressedBy::Name(name) => self.referenced_field_id(member, None, Some(name)),
                }
            })
            .collect()
    }

    /// Every case rule id the identifier list in `member` addresses, in the
    /// order the request gave them.
    pub fn referenced_case_rule_ids(
        &self,
        member: &str,
        identifiers: &[CaseRuleIdentifier],
    ) -> Result<Vec<String>, ValidationException> {
        identifiers
            .iter()
            .map(|identifier| {
                self.referenced_case_rule_id(
                    member,
                    identifier.id.as_deref(),
                    identifier.name.as_deref(),
                )
            })
            .collect()
    }

    /// Every field value the list in `member` writes, with the field each one
    /// is written against resolved to its id and the value kept exactly as it
    /// arrived.
    pub fn referenced_field_values(
        &self,
        member: &str,
        values: &[FieldValue],
    ) -> Result<Vec<ResolvedFieldValue>, ValidationException> {
        values
            .iter()
            .map(|value| {
                Ok(ResolvedFieldValue {
                    id: self.referenced_field_id(
                        member,
                        value.id.as_deref(),
                        value.name.as_deref(),
                    )?,
                    value: value.value.clone(),
                })
            })
            .collect()
    }

    /// The case id a request PATH addresses: `addressed` itself when the
    /// request reads its path identifiers as ids, else the id of the case whose
    /// reference id is `addressed` — "`NAME` reads them as names, or as the
    /// reference ID for a case".
    ///
    /// `wording` is the sentence the calling operation words a missing case
    /// with, so a name that resolves to no case is refused exactly as the id of
    /// a case the domain does not hold is by that same operation.
    pub fn addressed_case_id(
        &self,
        addressed: &str,
        by_name: bool,
        wording: NotFoundWording,
    ) -> Result<String, ResourceNotFoundException> {
        if !by_name {
            return Ok(addressed.to_string());
        }
        self.case_with_reference_id(addressed)
            .map(|case| case.case_id.clone())
            .ok_or_else(|| not_found_worded(ResourceKind::Case, addressed, wording))
    }

    /// The field id a request PATH addresses, as [`Self::addressed_case_id`]
    /// resolves a case's: a name this domain holds no field record under
    /// addresses no field, so it is the kind's modelled 404.
    pub fn addressed_field_id(
        &self,
        addressed: &str,
        by_name: bool,
    ) -> Result<String, ResourceNotFoundException> {
        if !by_name {
            return Ok(addressed.to_string());
        }
        self.field_record_named(addressed)
            .map(|field| field.field_id.clone())
            .ok_or_else(|| not_found(ResourceKind::Field, addressed))
    }

    /// The template id a request PATH addresses, as
    /// [`Self::addressed_field_id`] resolves a field's.
    pub fn addressed_template_id(
        &self,
        addressed: &str,
        by_name: bool,
    ) -> Result<String, ResourceNotFoundException> {
        if !by_name {
            return Ok(addressed.to_string());
        }
        self.template_named(addressed)
            .map(|template| template.template_id.clone())
            .ok_or_else(|| not_found(ResourceKind::Template, addressed))
    }

    /// The layout id a request PATH addresses, as [`Self::addressed_field_id`]
    /// resolves a field's.
    pub fn addressed_layout_id(
        &self,
        addressed: &str,
        by_name: bool,
    ) -> Result<String, ResourceNotFoundException> {
        if !by_name {
            return Ok(addressed.to_string());
        }
        self.layout_named(addressed)
            .map(|layout| layout.layout_id.clone())
            .ok_or_else(|| not_found(ResourceKind::Layout, addressed))
    }

    /// The case rule id a request PATH addresses, as
    /// [`Self::addressed_field_id`] resolves a field's.
    pub fn addressed_case_rule_id(
        &self,
        addressed: &str,
        by_name: bool,
    ) -> Result<String, ResourceNotFoundException> {
        if !by_name {
            return Ok(addressed.to_string());
        }
        self.case_rule_named(addressed)
            .map(|rule| rule.case_rule_id.clone())
            .ok_or_else(|| not_found(ResourceKind::CaseRule, addressed))
    }

    /// `content` with every field item of a layout resolved to the id of the
    /// field it names: a layout's items address a field by `id` or by `name`,
    /// as every other field reference of this service does, and the record is
    /// stored addressing each field by its id so a read hands back a reference
    /// the store can follow.
    ///
    /// One pass over the content, so it is linear in the number of field items.
    pub fn resolved_layout_content(
        &self,
        member: &str,
        content: LayoutContent,
    ) -> Result<LayoutContent, ValidationException> {
        let LayoutContent::Basic(basic) = content;
        Ok(LayoutContent::Basic(BasicLayout {
            top_panel: basic
                .top_panel
                .map(|panel| self.resolved_layout_panel(member, panel))
                .transpose()?,
            more_info: basic
                .more_info
                .map(|panel| self.resolved_layout_panel(member, panel))
                .transpose()?,
        }))
    }

    /// One panel of [`Self::resolved_layout_content`].
    fn resolved_layout_panel(
        &self,
        member: &str,
        panel: LayoutSections,
    ) -> Result<LayoutSections, ValidationException> {
        let sections = panel
            .sections
            .map(|sections| {
                sections
                    .into_iter()
                    .map(|section| {
                        let Section::fieldGroup(group) = section;
                        Ok(Section::fieldGroup(FieldGroup {
                            name: group.name,
                            fields: group
                                .fields
                                .into_iter()
                                .map(|item| {
                                    Ok(FieldItem {
                                        id: Some(self.referenced_field_id(
                                            member,
                                            item.id.as_deref(),
                                            item.name.as_deref(),
                                        )?),
                                        name: None,
                                    })
                                })
                                .collect::<Result<Vec<FieldItem>, ValidationException>>()?,
                        }))
                    })
                    .collect::<Result<Vec<Section>, ValidationException>>()
            })
            .transpose()?;
        Ok(LayoutSections { sections })
    }

    /// The name this domain holds for `field_id`, or `None` when it holds no    /// record for it: what a read reports beside a case's field value, since
    /// "in `GetCase` and `SearchCases` responses, this is the name of the
    /// field" (`smithy_query(query="shape", shape="FieldValue")`, member
    /// `name`).
    pub fn field_name(&self, field_id: &str) -> Option<String> {
        self.field_record(field_id).map(|field| field.name.clone())
    }

    /// Every field id `case` holds a value for, in the order this domain's
    /// field records were created: what a read that names no field at all
    /// reports, since "to return all fields on the case, omit this list or
    /// provide an empty list" (`smithy_query(query="shape",
    /// shape="GetCaseRequest")`, member `fields`).
    ///
    /// Ordered by the same key the listings of this service order their records
    /// by, so one read's answer never depends on the store's hash iteration
    /// order; a value held against a field this domain holds no record for is
    /// reported after them, by id.
    pub fn case_field_ids_in_order(&self, case: &Case) -> Vec<String> {
        let mut ordered: Vec<(bool, String, &String)> = case
            .field_values
            .keys()
            .map(|field_id| match self.field_record(field_id) {
                Some(field) => (
                    false,
                    order_key(field.created_time, &field.field_id),
                    field_id,
                ),
                None => (true, String::new(), field_id),
            })
            .collect();
        ordered.sort_unstable();
        ordered
            .into_iter()
            .map(|(_, _, field_id)| field_id.clone())
            .collect()
    }
}
