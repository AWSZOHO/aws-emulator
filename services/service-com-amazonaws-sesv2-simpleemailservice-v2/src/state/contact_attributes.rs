// SPDX-License-Identifier: CC0-1.0

//! The contact attributes SCHEMA of a contact list: what a list declares its contacts'
//! attribute data may carry, how an attribute's indexing falls due, and what the schema
//! makes of the attribute data a contact write supplies.
//!
//! "If a contact list has a schema, Amazon SES API v2 validates and indexes the attributes of
//! its contacts, and you can filter contacts by these attributes with `ListContacts`. … If
//! a contact list has no schema, Amazon SES API v2 stores the attribute data as you provide
//! it, and doesn't validate or index it." So the schema is a property of the LIST that
//! decides what every contact write against it accepts, and the two halves — the schema a
//! request declares and the document a contact carries — are read here, once, for every
//! operation that touches either.
//!
//! Split out of the state module root so this one concern lives in its own file; every
//! item is re-exported from [`crate::state`], so a caller still reaches it as
//! `crate::state::…`.

use super::*;

/// How long after an attribute is declared its indexing falls due.
///
/// `ContactAttributesSchemaStatus` is `PENDING` while "Amazon SES API v2 is indexing the
/// existing contacts of the contact list for this attribute" and `ACTIVE` once "you can
/// filter contacts by the attribute". Amazon SES states no instant at which that indexing
/// completes, so the span is CHOSEN, not documented, and it is the span every other
/// transition this service's clock owes falls due after ([`VERIFICATION_SETTLE`]). It is
/// never zero, so a caller that declares an attribute and reads straight back still sees
/// the transient `PENDING` and the refusals that go with it. The due instant is stored on
/// the entry; nothing ever sleeps for it.
pub const CONTACT_ATTRIBUTE_INDEXING_SETTLE: Duration = Duration::from_secs(3);

/// `ContactAttributesSchemaStatus$PENDING`: the list's existing contacts are still being
/// indexed for the attribute, so no listing may filter on it yet.
pub const CONTACT_ATTRIBUTE_STATUS_PENDING: &str = "PENDING";

/// `ContactAttributesSchemaStatus$ACTIVE`: the attribute is indexed, so a listing may
/// filter on it.
pub const CONTACT_ATTRIBUTE_STATUS_ACTIVE: &str = "ACTIVE";

/// The prefix Amazon SES reserves for attributes of its own: "it can't start with
/// `ses:`", so an attribute name a request declares may not carry it.
pub const SES_ATTRIBUTE_PREFIX: &str = "ses:";

/// The attribute name `ListContacts` reserves in `AttributesToGet` for "every attribute",
/// and which a schema therefore may not declare: "an attribute can't be named `*`,
/// because `ListContacts` reserves that name in `AttributesToGet`".
pub const ALL_CONTACT_ATTRIBUTES: &str = "*";

/// What separates the nesting levels of an attribute name: "in an attribute name, a
/// period (.) separates nesting levels. For example, `address.city` names the `city`
/// value inside `address`".
pub const CONTACT_ATTRIBUTE_NESTING: char = '.';

/// One attribute of a list's contact attributes schema.
///
/// The declared type is what every contact write is checked against, and `active_at` is
/// when this attribute's indexing falls due — the pair the modelled
/// `ContactAttributesSchemaDetail` reports.
#[derive(Debug, Clone)]
pub struct ContactAttributeSchemaEntry {
    /// `ContactAttributesSchemaDetail$Type`: one `ContactAttributeType`.
    pub r#type: String,
    /// When this attribute's indexing falls due, [`CONTACT_ATTRIBUTE_INDEXING_SETTLE`]
    /// after it was declared.
    pub active_at: SystemTime,
}

impl ContactAttributeSchemaEntry {
    /// Whether the attribute's indexing has fallen due at `now`, which is what tells
    /// `ACTIVE` from `PENDING`.
    pub fn is_active(&self, now: SystemTime) -> bool {
        now >= self.active_at
    }

    /// The modelled `ContactAttributesSchemaDetail` view of this entry at `now`.
    ///
    /// The status is DERIVED from the due instant rather than stored beside it, so a read
    /// cannot report an attribute as still indexing after the instant its indexing was
    /// owed at — whether or not anything called in between.
    pub fn detail(&self, now: SystemTime) -> crate::ops::types::ContactAttributesSchemaDetail {
        crate::ops::types::ContactAttributesSchemaDetail {
            r#type: self.r#type.clone(),
            status: match self.is_active(now) {
                true => CONTACT_ATTRIBUTE_STATUS_ACTIVE,
                false => CONTACT_ATTRIBUTE_STATUS_PENDING,
            }
            .to_string(),
        }
    }
}

/// The schema a `CreateContactList` or `UpdateContactList` request declared, resolved
/// against the one the list already holds — or the sentence the request is refused with.
///
/// Every attribute name is checked against the rules the member documents beyond the ones
/// the model binds (a name may not be the reserved [`ALL_CONTACT_ATTRIBUTES`], may not
/// start with [`SES_ATTRIBUTE_PREFIX`] and may not carry an empty nesting level), and
/// every type against `ContactAttributeType`. The whole schema is read BEFORE anything is
/// stored, so a refused request leaves the list exactly as it was.
///
/// An attribute the list already declares with the same type keeps the instant its
/// indexing fell due: re-declaring an attribute that is already indexed does not put it
/// back into `PENDING`, because nothing about it changed and so nothing has to be indexed
/// again. One whose type changed is indexed afresh, as a newly declared one is.
pub fn resolved_contact_attributes_schema(
    supplied: ::std::collections::HashMap<String, String>,
    held: &BTreeMap<String, ContactAttributeSchemaEntry>,
    now: SystemTime,
) -> Result<BTreeMap<String, ContactAttributeSchemaEntry>, String> {
    // Read in name order, so a request declaring two unacceptable attributes is refused
    // with the same sentence however its map happened to be ordered.
    let declared: BTreeMap<String, String> = supplied.into_iter().collect();
    let mut schema = BTreeMap::new();
    for (name, declared_type) in declared {
        if !contact_attribute_name_is_valid(&name) {
            return Err(contact_attribute_name_invalid(&name));
        }
        if !crate::ops::types::CONTACT_ATTRIBUTE_TYPE_VALUES.contains(&declared_type.as_str()) {
            return Err(contact_attribute_type_invalid(&name));
        }
        let active_at = match held.get(&name) {
            Some(entry) if entry.r#type == declared_type => entry.active_at,
            _ => now
                .checked_add(CONTACT_ATTRIBUTE_INDEXING_SETTLE)
                .unwrap_or(now),
        };
        schema.insert(
            name,
            ContactAttributeSchemaEntry {
                r#type: declared_type,
                active_at,
            },
        );
    }
    Ok(schema)
}

/// Whether `name` is a name a schema may declare.
///
/// The model bounds the length and binds the pattern that keeps out whitespace, control
/// and format characters and the dollar sign, so what is left to the service are the rules
/// the member states in prose: the reserved name for every attribute, the prefix Amazon
/// SES keeps for attributes of its own, and a nesting level with no name in it (a name
/// that starts or ends with the separator, or carries two of them in a row).
pub fn contact_attribute_name_is_valid(name: &str) -> bool {
    name != ALL_CONTACT_ATTRIBUTES
        && !name.starts_with(SES_ATTRIBUTE_PREFIX)
        && name
            .split(CONTACT_ATTRIBUTE_NESTING)
            .all(|level| !level.is_empty())
}

/// How this service words `BadRequestException` for an attribute name a schema may not
/// declare, stated once for every operation that declares one.
pub fn contact_attribute_name_invalid(name: &str) -> String {
    format!("Attribute name: {name} is not a valid contact attribute name.")
}

/// How this service words `BadRequestException` for an attribute whose declared type is
/// not a `ContactAttributeType`.
///
/// The offending value is withheld and the attribute it was declared for is named, which
/// is how this service words a refusal about one member of a map
/// ([`contact_attribute_name_invalid`] names the same part of the request).
pub fn contact_attribute_type_invalid(name: &str) -> String {
    format!(
        "Attribute name: {name} must have one of the types {}.",
        crate::ops::types::CONTACT_ATTRIBUTE_TYPE_VALUES.join(", ")
    )
}

/// The modelled `ContactAttributesSchemaDetailsMap` view of `schema` at `now`, as
/// `GetContactList` reports it — and no member at all for a list that declares no schema,
/// exactly as every other configuration this service reports only where a caller
/// configured it.
pub fn contact_attributes_schema_details(
    schema: &BTreeMap<String, ContactAttributeSchemaEntry>,
    now: SystemTime,
) -> Option<::std::collections::HashMap<String, crate::ops::types::ContactAttributesSchemaDetail>> {
    if schema.is_empty() {
        return None;
    }
    Some(
        schema
            .iter()
            .map(|(name, entry)| (name.clone(), entry.detail(now)))
            .collect(),
    )
}

/// The sentence a contact write is refused with when `attributes_data` is not something
/// `schema` admits — or `None` when the document is acceptable.
///
/// The rules are the ones the schema member states: a list with a schema rejects a
/// contact "whose attribute data isn't a single JSON object, has a key at any nesting
/// level that isn't in the schema, has a schema attribute whose value isn't of its
/// declared type, or has a nested attribute sent as one dotted key. Attribute values
/// can't be arrays." A list with NO schema admits whatever document the caller supplies,
/// which is why an empty schema accepts everything here.
pub fn contact_attributes_data_refusal(
    attributes_data: &str,
    schema: &BTreeMap<String, ContactAttributeSchemaEntry>,
) -> Option<String> {
    if schema.is_empty() {
        return None;
    }
    let document: ::serde_json::Value = ::serde_json::from_str(attributes_data).ok()?;
    let ::serde_json::Value::Object(members) = &document else {
        // "Attribute data isn't a single JSON object": a document that is a bare value,
        // or a list of objects, is not one.
        return Some(ATTRIBUTES_DATA_NOT_AN_OBJECT.to_string());
    };
    attributes_refusal_within(members, "", schema)
}

/// How this service words the refusal of attribute data that is not a single JSON object.
pub const ATTRIBUTES_DATA_NOT_AN_OBJECT: &str = "Attribute data must be a single JSON object.";

/// The refusal of one level of a contact's attribute document, where `path` is the
/// dotted name of the attribute that level sits inside (empty at the top level).
fn attributes_refusal_within(
    members: &::serde_json::Map<String, ::serde_json::Value>,
    path: &str,
    schema: &BTreeMap<String, ContactAttributeSchemaEntry>,
) -> Option<String> {
    for (key, value) in members {
        // "A nested attribute sent as one dotted key" is refused: the separator means
        // nesting in a SCHEMA name, and the document states nesting by nesting objects.
        if key.contains(CONTACT_ATTRIBUTE_NESTING) {
            return Some(attribute_sent_as_a_dotted_key(key));
        }
        let name = match path.is_empty() {
            true => key.clone(),
            false => format!("{path}{CONTACT_ATTRIBUTE_NESTING}{key}"),
        };
        match value {
            // "Attribute values can't be arrays. To store several values, use separate
            // attributes."
            ::serde_json::Value::Array(_) => return Some(attribute_value_is_an_array(&name)),
            ::serde_json::Value::Object(nested) => {
                // An object states the nesting level the schema spells with a separator,
                // so this level's name has to be one a schema name nests under.
                if !schema
                    .keys()
                    .any(|declared| declared.starts_with(&format!("{name}{CONTACT_ATTRIBUTE_NESTING}")))
                {
                    return Some(attribute_not_in_schema(&name));
                }
                if let Some(refusal) = attributes_refusal_within(nested, &name, schema) {
                    return Some(refusal);
                }
            }
            _ => {
                let Some(entry) = schema.get(&name) else {
                    return Some(attribute_not_in_schema(&name));
                };
                if !value_is_of_type(value, &entry.r#type) {
                    return Some(attribute_value_type_mismatch(&name, &entry.r#type));
                }
            }
        }
    }
    None
}

/// Whether `value` is of the `ContactAttributeType` `declared`.
///
/// A `DATE` is carried as text — JSON states no date type — so what makes one is that the
/// text is a timestamp the service can read, which is the same reading every other
/// timestamp of this API arrives as. A JSON null states no value for the attribute at
/// all, so it is of every type.
fn value_is_of_type(value: &::serde_json::Value, declared: &str) -> bool {
    if value.is_null() {
        return true;
    }
    match declared {
        CONTACT_ATTRIBUTE_TYPE_STRING => value.is_string(),
        CONTACT_ATTRIBUTE_TYPE_NUMBER => value.is_number(),
        CONTACT_ATTRIBUTE_TYPE_BOOLEAN => value.is_boolean(),
        CONTACT_ATTRIBUTE_TYPE_DATE => value.as_str().is_some_and(|text| {
            ::aws_smithy_types::DateTime::from_str(
                text,
                ::aws_smithy_types::date_time::Format::DateTime,
            )
            .is_ok()
        }),
        // Every value the enum names is answered above; a type outside it never reaches a
        // stored entry, because the schema that declares one is refused.
        _ => false,
    }
}

/// `ContactAttributeType$STRING`: the attribute carries text.
pub const CONTACT_ATTRIBUTE_TYPE_STRING: &str = "STRING";

/// `ContactAttributeType$NUMBER`: the attribute carries a number.
pub const CONTACT_ATTRIBUTE_TYPE_NUMBER: &str = "NUMBER";

/// `ContactAttributeType$BOOLEAN`: the attribute carries a boolean.
pub const CONTACT_ATTRIBUTE_TYPE_BOOLEAN: &str = "BOOLEAN";

/// `ContactAttributeType$DATE`: the attribute carries a timestamp, as text.
pub const CONTACT_ATTRIBUTE_TYPE_DATE: &str = "DATE";

/// How this service words the refusal of a document key that is not in the list's schema.
pub fn attribute_not_in_schema(name: &str) -> String {
    format!("Attribute: {name} is not in the contact attributes schema of the list.")
}

/// How this service words the refusal of a nesting level sent as one dotted key.
pub fn attribute_sent_as_a_dotted_key(key: &str) -> String {
    format!("Attribute: {key} must be sent as a nested object rather than as one dotted key.")
}

/// How this service words the refusal of an attribute value that is an array.
pub fn attribute_value_is_an_array(name: &str) -> String {
    format!("Attribute: {name} can't have an array value. To store several values, use separate attributes.")
}

/// How this service words the refusal of a value that is not of its declared type.
pub fn attribute_value_type_mismatch(name: &str, declared: &str) -> String {
    format!("Attribute: {name} must have a value of type {declared}.")
}

/// The attribute data `ListContacts` reports for a contact that carries `attributes_data`,
/// narrowed to the attributes `requested` names.
///
/// "In a `ListContacts` response, this value contains only the attributes that the request
/// names in `AttributesToGet`. Without `AttributesToGet`, `ListContacts` doesn't return
/// attribute data" — so a request that names none gets no member at all, the reserved name
/// [`ALL_CONTACT_ATTRIBUTES`] gets the document as the contact carries it, and any other
/// list of names gets a document holding just those attributes, nested exactly as the
/// contact's own document nests them.
pub fn requested_attributes_data(
    attributes_data: Option<&str>,
    requested: Option<&[String]>,
) -> Option<String> {
    let requested = requested?;
    if requested.is_empty() {
        return None;
    }
    let attributes_data = attributes_data?;
    if requested.iter().any(|name| name == ALL_CONTACT_ATTRIBUTES) {
        return Some(attributes_data.to_string());
    }
    let document: ::serde_json::Value = ::serde_json::from_str(attributes_data).ok()?;
    let mut selected = ::serde_json::Map::new();
    for name in requested {
        if let Some(value) = attribute_at(&document, name) {
            place_attribute(&mut selected, name, value.clone());
        }
    }
    Some(::serde_json::Value::Object(selected).to_string())
}

/// The value the dotted attribute `name` stands for in `document`, when it carries one.
fn attribute_at<'doc>(
    document: &'doc ::serde_json::Value,
    name: &str,
) -> Option<&'doc ::serde_json::Value> {
    let mut at = document;
    for level in name.split(CONTACT_ATTRIBUTE_NESTING) {
        at = at.get(level)?;
    }
    Some(at)
}

/// Place `value` in `selected` under the dotted attribute `name`, nesting it the way the
/// contact's own document nests it.
fn place_attribute(
    selected: &mut ::serde_json::Map<String, ::serde_json::Value>,
    name: &str,
    value: ::serde_json::Value,
) {
    let mut levels: Vec<&str> = name.split(CONTACT_ATTRIBUTE_NESTING).collect();
    let Some(leaf) = levels.pop() else {
        return;
    };
    let mut at = selected;
    for level in levels {
        at = match at
            .entry(level.to_string())
            .or_insert_with(|| ::serde_json::Value::Object(::serde_json::Map::new()))
        {
            ::serde_json::Value::Object(nested) => nested,
            // A level the contact carries as a plain value cannot also hold a nested
            // attribute, so there is nothing further to place under it.
            _ => return,
        };
    }
    at.insert(leaf.to_string(), value);
}
