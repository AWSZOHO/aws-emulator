// SPDX-License-Identifier: CC0-1.0

//! The CASE EVENT STREAM: the event a change to a case announces, and how it
//! reaches the account's default event bus.
//!
//! A Cases domain whose case event configuration is ENABLED
//! (`PutCaseEventConfiguration`, read back by `GetCaseEventConfiguration`)
//! publishes every change of one of its cases onto the DEFAULT EventBridge bus
//! of the Region the case lives in: one event per change, `source`
//! [`CASE_EVENT_SOURCE`] and `detail-type` [`CASE_EVENT_DETAIL_TYPE`] — the one
//! channel the stream is, so WHICH change it is travels inside, as the event's
//! `eventType` ([`CASE_CREATED_EVENT_TYPE`], [`CASE_UPDATED_EVENT_TYPE`]) —
//! `resources` naming both the DOMAIN whose stream it is and the CASE that
//! changed, and a `detail` carrying the domain and the `case` itself: its
//! identifiers, the template it was created from, when it was created and last
//! changed, and the field values the configuration asks to be included, keyed by
//! field id. A client subscribes to a domain's case events before any of its
//! cases exists, which is why the envelope names the domain as well as the case,
//! and a rule on that source and domain reaches its targets without anything
//! polling the control plane — which is what the event stream is for. A domain
//! whose configuration is DISABLED, or which has none at all, publishes nothing:
//! the configuration is the switch, so the difference between an enabled and a
//! disabled stream is observable.
//!
//! Which field values an event carries is the configuration's
//! `includedData.caseData`: the `fields` it names explicitly, in union with the
//! category `autoIncludeFields` names — "Automatically include a category of
//! fields in case event data, combined as a union with any fields specified in
//! `fields` ... `All` (include all fields on the case), `System` (include all
//! system fields), and `Custom` (include all custom fields)"
//! (`smithy_query(query="shape",shape="CaseEventIncludedData")`). An included
//! field the case holds no value for contributes nothing, and a configuration
//! that names no case data at all publishes the event with no field values at
//! all: the event announces the change either way, the configuration only
//! decides what case DATA travels with it. An edit of a case announces the field
//! ids it WROTE beside them, so a client can tell which of the values it carries
//! this change is about.
//!
//! A case's RELATED ITEMS are part of the case, so a change of one travels the
//! same channel: the same `source` and `detail-type`, with the `eventType`
//! naming the change ([`RELATED_ITEM_CREATED_EVENT_TYPE`],
//! [`RELATED_ITEM_DELETED_EVENT_TYPE`]), `resources` naming the domain and the
//! ITEM, and a `detail.relatedItem` naming the item — its identifiers, the case
//! it is associated with and its type. Whether the item's own CONTENT travels
//! with it is the configuration's second switch,
//! `includedData.relatedItemData.includeContent`
//! (`smithy_query(query="shape",shape="RelatedItemEventIncludedData")`): with it
//! off the change is still announced, carrying no content.
//!
//! Every member of an event is read off the STORED case and the stored
//! configuration, so the values an event announces are the values a read of the
//! same case reports; nothing here is derived from the request that caused the
//! change.
//!
//! ## How a change gets here
//!
//! A change is RECORDED while the store's lock is held
//! ([`ComAmazonawsConnectcasesAmazonconnectcasesState::record_case_event`]) and
//! PUBLISHED once it is released ([`publish_case_events`]), so no lock is held
//! across the in-process call into EventBridge. The queue is what makes the two
//! halves independent: an operation that changes several cases records them
//! together, and the drain takes them off the queue, so no change is announced
//! twice.
//!
//! Publication is BEST EFFORT, as the announcement itself is: the case is
//! already stored and the operation's own answer does not depend on a bus being
//! mounted, so a publication that could not be made is logged and nothing is
//! retried — an emulator with no event bus mounted serves Cases exactly as it
//! did before.

use ::serde_json::{json, Value};
use ::std::collections::HashSet;
use ::std::time::SystemTime;

use super::*;

use crate::ops::types::{
    EventBridgeConfiguration, FieldValueUnion, RelatedItemContent, RelatedItemInputContent,
    UserUnion,
};

/// The `source` every Connect Cases case event carries.
pub const CASE_EVENT_SOURCE: &str = "aws.cases";

/// The `detail-type` every case event carries, whichever change it announces:
/// the case event stream is ONE channel, so a rule written for it names this
/// pair of `source` and `detail-type` and tells the changes apart by the event's
/// own `eventType` ([`CaseEvent::detail`]).
pub const CASE_EVENT_DETAIL_TYPE: &str = "Amazon Connect Cases Change";

/// The `eventType` of the event a newly created case announces: the event states
/// WHICH change of the case it is, since every case event carries the one
/// [`CASE_EVENT_DETAIL_TYPE`].
pub const CASE_CREATED_EVENT_TYPE: &str = "CASE.CREATED";

/// The `eventType` of the event a change to an existing case announces.
pub const CASE_UPDATED_EVENT_TYPE: &str = "CASE.UPDATED";

/// The `eventType` of the event a related item newly associated with a case
/// announces. A case's related items change the case, so their changes travel
/// the SAME channel the case's own do, told apart by this `eventType`.
pub const RELATED_ITEM_CREATED_EVENT_TYPE: &str = "RELATED_ITEM.CREATED";

/// The `eventType` of the event the removal of a case's related item announces,
/// the companion of [`RELATED_ITEM_CREATED_EVENT_TYPE`]: a related item's
/// lifecycle is announced on the one channel, so the end of it is announced as
/// well as its start.
pub const RELATED_ITEM_DELETED_EVENT_TYPE: &str = "RELATED_ITEM.DELETED";

/// The bus an AWS service's own events go to: the account's default event bus.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// `autoIncludeFields` asking for every field on the case, as the model's
/// `AutoIncludeFields` enum spells it
/// (`smithy_query(query="shape",shape="AutoIncludeFields")` = `All | System |
/// Custom`).
pub const AUTO_INCLUDE_ALL: &str = "All";

/// `autoIncludeFields` asking for the domain's `System`-namespace fields.
pub const AUTO_INCLUDE_SYSTEM: &str = "System";

/// `autoIncludeFields` asking for the domain's `Custom`-namespace fields.
pub const AUTO_INCLUDE_CUSTOM: &str = "Custom";

/// How many entries one `PutEvents` request carries: EventBridge models
/// `PutEvents$Entries` as `length 1..10`, so a drain holding more is published
/// over several requests rather than one the bus would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// How many recorded changes one drain publishes. The companion of
/// [`MAX_PENDING_CASE_EVENTS`]: that bounds what the queue holds, this bounds
/// what one operation's drain turns into in-process requests. What a drain
/// leaves behind stays queued and is published by the next one, so a burst is
/// spread over calls rather than dropped. The figure is above the changes one
/// request can make (a batch update's cases, itself capped by
/// [`MAX_BATCH_CASES`]).
const MAX_PUBLISHED_PER_DRAIN: usize = 200;

/// How many recorded changes the queue holds before the oldest make room for a
/// new one.
///
/// The queue is drained by the very operation that fills it, so it holds a
/// request's worth of changes and not a workload's; this is the backstop for a
/// store whose events nothing ever drains (an emulator with no bus mounted), so
/// the records cannot grow without end.
pub const MAX_PENDING_CASE_EVENTS: usize = 10_000;

/// One change of a case, as the case event stream announces it.
///
/// Built from the stored records by [`CaseEvent::of`] and
/// [`CaseEvent::of_related_item`], which answer `None` for a domain whose
/// configuration does not enable the stream — so a disabled domain records
/// nothing to publish.
#[derive(Debug, Clone)]
pub struct CaseEvent {
    /// The Region the case's own ARN names, which is the Region the event is
    /// published in.
    region: String,
    /// WHICH change of the case this is, as the event's own `eventType` states
    /// it ([`CASE_CREATED_EVENT_TYPE`], [`CASE_UPDATED_EVENT_TYPE`]).
    event_type: String,
    domain_id: String,
    domain_arn: String,
    case_id: String,
    case_arn: String,
    template_id: String,
    /// When the case was created, and when it was last changed, as the case
    /// itself records them.
    created_time: SystemTime,
    last_modified_time: SystemTime,
    /// The field values the configuration includes, in the order
    /// [`included_field_ids`] resolves them.
    fields: Vec<(String, FieldValueUnion)>,
    /// The entity the case records as having performed the change, when it
    /// records one.
    performed_by: Option<UserUnion>,
    /// The field ids the change WROTE, in the order the request named them: what
    /// an edit of a case changed, as against the values the event carries, which
    /// are the ones the configuration includes. Empty on a change that wrote no
    /// field value of the case itself.
    changed_field_ids: Vec<String>,
    /// The related item the change is about, on a change of one of the case's
    /// related items; `None` on a change of the case itself.
    related_item: Option<RelatedItemEvent>,
    /// WHEN the case changed, which is the instant the event is stamped with.
    at: SystemTime,
}

/// One related item of a case, as an event of the `RELATED_ITEM.*` types names
/// it.
#[derive(Debug, Clone)]
pub struct RelatedItemEvent {
    related_item_id: String,
    related_item_arn: String,
    /// The item's type as the event states it: the member of
    /// `RelatedItemContent` the item's content travels in
    /// (`smithy_query(query="shape",shape="RelatedItemContent")` =
    /// `contact | comment | file | sla | connectCase | custom`), which is the
    /// `RelatedItemType` the write named with its first letter in lower case.
    related_item_type: String,
    /// The item's CONTENT, as the one-member object the type names it under
    /// (`{"comment": {...}}`), when the domain's configuration asks for it —
    /// `RelatedItemEventIncludedData$includeContent`
    /// (`smithy_query(query="shape",shape="RelatedItemEventIncludedData")`).
    /// `None` is a configuration that does not include it: the event is still
    /// published, and carries no content.
    content: Option<Value>,
}

impl RelatedItemEvent {
    /// The item as the event's `detail.relatedItem` names it: its own
    /// identifiers, the case it is associated with, its type, and — where the
    /// configuration includes it — its content, under the member its type names.
    fn detail(&self, case_id: &str) -> Value {
        let mut named = json!({
            "relatedItemId": self.related_item_id,
            "relatedItemArn": self.related_item_arn,
            "caseId": case_id,
            "relatedItemType": self.related_item_type,
        });
        if let (Some(content), Some(members)) = (self.content.as_ref(), named.as_object_mut()) {
            for (member, value) in content.as_object().into_iter().flatten() {
                members.insert(member.clone(), value.clone());
            }
        }
        named
    }
}

impl CaseEvent {
    /// The event the change `event_type` of `case` announces, or `None` when
    /// `domain`'s case event configuration does not enable the stream.
    ///
    /// `changed_field_ids` are the field ids the change wrote, which an edit of
    /// a case announces beside the values it now holds.
    pub fn of(
        domain: &Domain,
        case: &Case,
        event_type: &str,
        changed_field_ids: &[String],
        at: SystemTime,
    ) -> Option<Self> {
        let mut event = Self::envelope(domain, case, event_type, at)?;
        event.changed_field_ids = changed_field_ids.to_vec();
        Some(event)
    }

    /// The event the change `event_type` of `item`, a related item of `case`,
    /// announces, or `None` when `domain`'s case event configuration does not
    /// enable the stream.
    ///
    /// The item's CONTENT travels with the event only where the configuration
    /// asks for it ([`include_related_item_content`]): the switch is the
    /// configuration's, so the event itself is published either way.
    pub fn of_related_item(
        domain: &Domain,
        case: &Case,
        item: &RelatedItem,
        event_type: &str,
        at: SystemTime,
    ) -> Option<Self> {
        let mut event = Self::envelope(domain, case, event_type, at)?;
        let configuration = domain.event_bridge.as_ref()?;
        event.related_item = Some(RelatedItemEvent {
            related_item_id: item.related_item_id.clone(),
            related_item_arn: item.related_item_arn.clone(),
            related_item_type: event_related_item_type(&item.content),
            content: include_related_item_content(configuration).then(|| {
                related_item_content_json(&case.related_item_content(item, at))
            }),
        });
        // The item is what changed, so the entity that performed the change is
        // the one the ITEM records, not the one the case last recorded.
        event.performed_by = item.performed_by.clone();
        Some(event)
    }

    /// The envelope every event of this stream carries: the domain whose stream
    /// it is, the case the change is about, and the field values the
    /// configuration includes. `None` for a domain whose configuration does not
    /// enable the stream.
    fn envelope(
        domain: &Domain,
        case: &Case,
        event_type: &str,
        at: SystemTime,
    ) -> Option<Self> {
        let configuration = domain.event_bridge.as_ref()?;
        if !configuration.enabled {
            return None;
        }
        let fields = included_field_ids(domain, configuration)
            .into_iter()
            .filter_map(|field_id| {
                case.field_values
                    .get(&field_id)
                    .map(|value| (field_id, value.clone()))
            })
            .collect();
        Some(Self {
            region: arn_region(&case.case_arn),
            event_type: event_type.to_string(),
            domain_id: domain.domain_id.clone(),
            domain_arn: domain.domain_arn.clone(),
            case_id: case.case_id.clone(),
            case_arn: case.case_arn.clone(),
            template_id: case.template_id.clone(),
            created_time: case.created_time,
            last_modified_time: case.last_modified_time,
            fields,
            performed_by: case.performed_by.clone(),
            changed_field_ids: Vec::new(),
            related_item: None,
            at,
        })
    }

    /// The resource the change is ABOUT, beside the domain whose stream it is:
    /// the related ITEM on a change of one, and the case itself on a change of
    /// the case.
    fn subject_arn(&self) -> &str {
        match self.related_item.as_ref() {
            Some(item) => &item.related_item_arn,
            None => &self.case_arn,
        }
    }

    /// The event's `detail`: WHICH change this is, the domain whose stream it is
    /// and the resource that changed — the CASE (its identifiers, the template
    /// it was created from, the field values the configuration includes and the
    /// field ids the change wrote), or the RELATED ITEM on a change of one.
    ///
    /// `eventType` is what tells the changes of a case apart, since every case
    /// event carries the one [`CASE_EVENT_DETAIL_TYPE`]. The case's field values
    /// are an OBJECT KEYED BY FIELD ID, each carrying the value under `value` in
    /// the `FieldValueUnion` variant the case holds it in: the event states one
    /// value per field, so the field id is the member name rather than a member
    /// of a list element.
    pub fn detail(&self) -> Value {
        let mut detail = json!({
            "eventType": self.event_type,
            "domainId": self.domain_id,
            "domainArn": self.domain_arn,
        });
        if let Some(item) = self.related_item.as_ref() {
            detail["relatedItem"] = item.detail(&self.case_id);
        } else {
            let mut fields = ::serde_json::Map::new();
            for (field_id, value) in &self.fields {
                fields.insert(
                    field_id.clone(),
                    json!({ "value": field_value_json(value) }),
                );
            }
            detail["case"] = json!({
                "caseId": self.case_id,
                "caseArn": self.case_arn,
                "templateId": self.template_id,
                "createdDateTime": instant(self.created_time),
                "lastModifiedDateTime": instant(self.last_modified_time),
                "fields": Value::Object(fields),
            });
            // The fields the change WROTE, and nothing else: a change that wrote
            // none of the case's own field values (a create, which writes the
            // whole case) states none.
            if !self.changed_field_ids.is_empty() {
                detail["changedFieldIds"] = json!(self.changed_field_ids);
            }
        }
        if let Some(performed_by) = self.performed_by.as_ref() {
            detail["performedBy"] = user_json(performed_by);
        }
        detail
    }
}

/// Whether `configuration` asks the stream to carry a related item's content:
/// `includedData.relatedItemData.includeContent`
/// (`smithy_query(query="shape",shape="RelatedItemEventIncludedData")`, a
/// `@required` Boolean). A configuration naming no related item data at all
/// carries no content, which is the same reading as naming it with the switch
/// off.
fn include_related_item_content(configuration: &EventBridgeConfiguration) -> bool {
    configuration
        .included_data
        .as_ref()
        .and_then(|included| included.related_item_data.as_ref())
        .is_some_and(|related_item_data| related_item_data.include_content)
}

/// The `relatedItemType` an event states for an item carrying `content`: the
/// member of `RelatedItemContent` that content travels in
/// (`smithy_query(query="shape",shape="RelatedItemContent,RelatedItemType")`),
/// which is the `RelatedItemType` the write named with its first letter in lower
/// case.
///
/// DERIVED from the one table over that union ([`related_item_content_type`])
/// rather than enumerated a second time, so a seventh member of the model's
/// union cannot be spelled here and nowhere else.
pub fn event_related_item_type(content: &RelatedItemInputContent) -> String {
    let named = related_item_content_type(content);
    let mut spelled = String::with_capacity(named.len());
    let mut characters = named.chars();
    if let Some(first) = characters.next() {
        spelled.extend(first.to_lowercase());
    }
    spelled.push_str(characters.as_str());
    spelled
}

/// One related item's content as the event carries it: the ONE member of
/// `RelatedItemContent` the item's type names, carrying what a read of the same
/// item reports — the projection every related-item reader reports
/// ([`Case::related_item_content`]), so the content an event announces is the
/// content a read hands back.
fn related_item_content_json(content: &RelatedItemContent) -> Value {
    match content {
        RelatedItemContent::Comment(comment) => json!({
            "comment": { "body": comment.body, "contentType": comment.content_type },
        }),
        RelatedItemContent::Contact(contact) => json!({
            "contact": {
                "contactArn": contact.contact_arn,
                "channel": contact.channel,
                "connectedToSystemTime": date_time(&contact.connected_to_system_time),
            },
        }),
        RelatedItemContent::File(file) => json!({ "file": { "fileArn": file.file_arn } }),
        RelatedItemContent::connectCase(link) => {
            json!({ "connectCase": { "caseId": link.case_id } })
        }
        RelatedItemContent::Custom(custom) => json!({
            "custom": {
                "fields": custom
                    .fields
                    .iter()
                    .map(|field| json!({
                        "id": field.id,
                        "value": field_value_json(&field.value),
                    }))
                    .collect::<Vec<Value>>(),
            },
        }),
        RelatedItemContent::Sla(sla) => {
            let configuration = &sla.sla_configuration;
            let mut stated = json!({
                "name": configuration.name,
                "type": configuration.r#type,
                "status": configuration.status,
                "targetTime": date_time(&configuration.target_time),
            });
            if let Some(field_id) = configuration.field_id.as_deref() {
                stated["fieldId"] = json!(field_id);
            }
            if let Some(values) = configuration.target_field_values.as_deref() {
                stated["targetFieldValues"] =
                    json!(values.iter().map(field_value_json).collect::<Vec<Value>>());
            }
            if let Some(completed) = configuration.completion_time.as_ref() {
                stated["completionTime"] = date_time(completed);
            }
            json!({ "sla": { "slaConfiguration": stated } })
        }
    }
}

/// The field identifiers `configuration` asks the stream to include, in the
/// order they are resolved: the ones it names explicitly first, in the order it
/// named them, then the category `autoIncludeFields` names in the domain's own
/// field order, with each id reported once.
///
/// Linear in the fields named plus the domain's own fields, and bounded with
/// them by [`MAX_EVENT_INCLUDED_FIELD_IDS`] and [`MAX_FIELDS_PER_DOMAIN`].
fn included_field_ids(domain: &Domain, configuration: &EventBridgeConfiguration) -> Vec<String> {
    let Some(case_data) = configuration
        .included_data
        .as_ref()
        .and_then(|included| included.case_data.as_ref())
    else {
        return Vec::new();
    };
    let mut resolved: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    // The configuration is STORED with each field addressed by its id, so an
    // identifier that carries none names no field of the domain to include.
    for field_id in case_data
        .fields
        .iter()
        .filter_map(|identifier| identifier.id.clone())
    {
        if seen.insert(field_id.clone()) {
            resolved.push(field_id);
        }
    }
    if let Some(category) = case_data.auto_include_fields.as_deref() {
        for (_, field) in domain.live_fields() {
            if auto_includes(category, &field.namespace) && seen.insert(field.field_id.clone()) {
                resolved.push(field.field_id.clone());
            }
        }
    }
    resolved
}

/// Whether the category `autoIncludeFields` names covers a field of
/// `namespace`. A value outside the model's enum covers nothing, which is the
/// honest reading of a category this code does not know.
fn auto_includes(category: &str, namespace: &str) -> bool {
    match category {
        AUTO_INCLUDE_ALL => true,
        AUTO_INCLUDE_SYSTEM => namespace == FIELD_NAMESPACE_SYSTEM,
        AUTO_INCLUDE_CUSTOM => namespace == FIELD_NAMESPACE_CUSTOM,
        _ => false,
    }
}

/// One stored field value as the event states it: the `FieldValueUnion` variant
/// it is held in, carrying the value it holds.
fn field_value_json(value: &FieldValueUnion) -> Value {
    match value {
        FieldValueUnion::stringValue(text) => json!({ "stringValue": text }),
        FieldValueUnion::doubleValue(number) => json!({ "doubleValue": number }),
        FieldValueUnion::booleanValue(flag) => json!({ "booleanValue": flag }),
        FieldValueUnion::emptyValue(_) => json!({ "emptyValue": {} }),
        FieldValueUnion::userArnValue(arn) => json!({ "userArnValue": arn }),
    }
}

/// One stored instant as the event states it: the RFC 3339 form every instant of
/// this service's API is reported in ([`timestamp`]).
fn instant(at: SystemTime) -> Value {
    json!(timestamp(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default())
}

/// One instant a reader already projected as the event states it, in the same
/// RFC 3339 form [`instant`] states a stored one in.
fn date_time(at: &::aws_smithy_types::DateTime) -> Value {
    json!(at
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default())
}

/// One stored `UserUnion` as the event states it, in the variant it is held in.
fn user_json(user: &UserUnion) -> Value {
    match user {
        UserUnion::userArn(arn) => json!({ "userArn": arn }),
        UserUnion::customEntity(entity) => json!({ "customEntity": entity }),
    }
}

/// The Region an ARN this service minted names, or [`DEFAULT_REGION`] when the
/// value is not an ARN this service could have minted.
///
/// The case's own ARN is where the Region a case lives in is kept: it was minted
/// from the request that created the case, so the event is published in the
/// Region the ARN a client already holds names.
fn arn_region(arn: &str) -> String {
    ::service_common::arn::parse(arn)
        .map(|parsed| parsed.region.to_string())
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

impl ComAmazonawsConnectcasesAmazonconnectcasesState {
    /// Record the event the change `detail_type` of the case `case_id` in the
    /// domain `domain_id` announces, for the next drain to publish.
    ///
    /// Called with the store's lock held, by the operation that made the change,
    /// once the change is stored: the event is built from the stored case, so it
    /// announces what a read of that case reports. `changed_field_ids` are the
    /// field ids the change wrote, which the event announces beside the values
    /// the case now holds. A domain whose configuration
    /// does not enable the stream records nothing, and so does a change to a
    /// case this store no longer holds.
    pub fn record_case_event(
        &mut self,
        domain_id: &str,
        case_id: &str,
        event_type: &str,
        changed_field_ids: &[String],
        at: SystemTime,
    ) {
        let Some(domain) = self.domains.get(domain_id) else {
            return;
        };
        let Some(case) = domain.cases.get(case_id) else {
            return;
        };
        let Some(event) = CaseEvent::of(domain, case, event_type, changed_field_ids, at) else {
            return;
        };
        self.enqueue_case_event(event);
    }

    /// Record the event the change `event_type` of the related item
    /// `related_item_id` of the case `case_id` announces, for the next drain to
    /// publish.
    ///
    /// The companion of [`Self::record_case_event`] for a change of one of a
    /// case's RELATED ITEMS, and called the same way: with the store's lock
    /// held, by the operation that made the change, off the STORED item — so a
    /// removal records its event while the item it is about is still held.
    /// Nothing is recorded for a domain whose configuration does not enable the
    /// stream, nor for a case or an item this store no longer holds.
    pub fn record_related_item_event(
        &mut self,
        domain_id: &str,
        case_id: &str,
        related_item_id: &str,
        event_type: &str,
        at: SystemTime,
    ) {
        let recorded = {
            let Some(domain) = self.domains.get(domain_id) else {
                return;
            };
            let Some(case) = domain.cases.get(case_id) else {
                return;
            };
            let Some(item) = case.related_items.get(related_item_id) else {
                return;
            };
            CaseEvent::of_related_item(domain, case, item, event_type, at)
        };
        if let Some(event) = recorded {
            self.enqueue_case_event(event);
        }
    }

    /// Record the event the change `event_type` of `item`, a related item of the
    /// case `case_id`, announces.
    ///
    /// The companion of [`Self::record_related_item_event`] for a change that
    /// takes the item out of the case it is held in: the event is built from the
    /// record that was removed, which is the item the change is about.
    pub fn record_related_item_change(
        &mut self,
        domain_id: &str,
        case_id: &str,
        item: &RelatedItem,
        event_type: &str,
        at: SystemTime,
    ) {
        let recorded = {
            let Some(domain) = self.domains.get(domain_id) else {
                return;
            };
            let Some(case) = domain.cases.get(case_id) else {
                return;
            };
            CaseEvent::of_related_item(domain, case, item, event_type, at)
        };
        if let Some(event) = recorded {
            self.enqueue_case_event(event);
        }
    }

    /// Hold `event` for the next drain, dropping the oldest recorded change once
    /// the queue is full ([`MAX_PENDING_CASE_EVENTS`]).
    fn enqueue_case_event(&mut self, event: CaseEvent) {
        if self.pending_case_events.len() >= MAX_PENDING_CASE_EVENTS {
            self.pending_case_events.pop_front();
        }
        self.pending_case_events.push_back(event);
    }

    /// Take at most `limit` recorded changes off the queue, oldest first: what
    /// one drain publishes. Taking them is what keeps a change from being
    /// announced twice.
    pub fn take_pending_case_events(&mut self, limit: usize) -> Vec<CaseEvent> {
        let taken = limit.min(self.pending_case_events.len());
        self.pending_case_events.drain(..taken).collect()
    }
}

/// Announce every recorded change this store holds, on the caller's own path.
///
/// The ENTRY POINT every operation that changed a case calls, once it has
/// written the change AND released the store's lock: a lock over state shared
/// between requests may not be held across an await. Nothing is spawned — the
/// announcement is made on the request's own task — so a change is on the bus by
/// the time the operation answers and nothing can be left unannounced by a task
/// that never ran.
pub async fn publish_case_events<Eng: Send + Sync + 'static>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
) {
    publish_case_events_through(ctx.callback(), engine).await;
}

/// Publish every recorded change this store holds onto the account's default
/// event bus, and leave the queue empty.
///
/// EventBridge is reached the way any emulated service reaches another, through
/// the request's own callback and the one shared construction of that client
/// ([`service_common::eventbridge_client`]), so this crate names no other
/// service crate.
pub async fn publish_case_events_through<Eng: Send + Sync + 'static>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    // The guard is taken and dropped inside this statement: the records move out
    // here, so nothing is announced twice and no lock is held across the await
    // below.
    let events = state.lock().take_pending_case_events(MAX_PUBLISHED_PER_DRAIN);
    if events.is_empty() {
        return;
    }
    // One client per Region the changes name: the bus an event goes to is the
    // one in the Region the changed case lives in.
    let mut regions: BTreeMap<String, Vec<CaseEvent>> = BTreeMap::new();
    for event in events {
        regions.entry(event.region.clone()).or_default().push(event);
    }
    for (region, events) in regions {
        let client = ::service_common::eventbridge_client::eventbridge_client(callback, &region);
        for window in events.chunks(MAX_PUT_EVENTS_ENTRIES) {
            let mut request = client.put_events();
            for event in window {
                let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                    .event_bus_name(DEFAULT_EVENT_BUS)
                    .source(CASE_EVENT_SOURCE)
                    .detail_type(CASE_EVENT_DETAIL_TYPE)
                    // The event's `time` is WHEN the case changed, not when the
                    // queue was drained: `PutEventsRequestEntry$Time` is "the
                    // time stamp of the event, per RFC3339. If no time stamp is
                    // provided, the time stamp of the PutEvents call is used."
                    .time(::aws_sdk_eventbridge::primitives::DateTime::from(event.at))
                    // The resources the event is ABOUT as a rule names them: the
                    // DOMAIN whose stream this is and the resource that changed
                    // — the CASE, or the RELATED ITEM on a change of one. A
                    // client subscribes to a domain's case events before any of
                    // its cases exists, so the domain is what such a rule can be
                    // written against, while the resource that changed is what
                    // one rule per resource matches on.
                    .resources(&event.domain_arn)
                    .resources(event.subject_arn())
                    .detail(event.detail().to_string())
                    .build();
                request = request.entries(entry);
            }
            match request.send().await {
                Ok(answer) if answer.failed_entry_count() == 0 => {}
                Ok(answer) => ::tracing::warn!(
                    failed_entry_count = answer.failed_entry_count(),
                    "the event bus refused a case event"
                ),
                Err(error) => ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a case event could not be published to the event bus"
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{
        CaseEventIncludedData, CommentContent, Contact, ConnectCaseInputContent, CustomInputContent,
        EventIncludedData, FieldIdentifier, FieldValue, FileContent, RelatedItemEventIncludedData,
        SlaInputConfiguration, SlaInputContent,
    };

    /// A domain holding one custom field, with `configuration` as its case event
    /// configuration.
    fn domain(configuration: Option<EventBridgeConfiguration>) -> Domain {
        let mut domain = Domain {
            domain_id: "d-1".to_string(),
            domain_arn: domain_arn("us-west-2", "d-1"),
            name: "acme".to_string(),
            created_time: SystemTime::UNIX_EPOCH,
            last_modified_time: SystemTime::UNIX_EPOCH,
            domain_status: DOMAIN_STATUS_ACTIVE.to_string(),
            tags: HashMap::new(),
            fields: HashMap::new(),
            templates: HashMap::new(),
            layouts: HashMap::new(),
            cases: HashMap::new(),
            case_rules: HashMap::new(),
            merges: Vec::new(),
            event_bridge: configuration,
        };
        for (field_id, namespace) in [
            ("title", FIELD_NAMESPACE_SYSTEM),
            ("note", FIELD_NAMESPACE_CUSTOM),
        ] {
            domain.fields.insert(
                field_id.to_string(),
                Field {
                    field_id: field_id.to_string(),
                    field_arn: field_arn("us-west-2", "d-1", field_id),
                    name: field_id.to_string(),
                    field_type: "Text".to_string(),
                    namespace: namespace.to_string(),
                    description: None,
                    attributes: None,
                    options: BTreeMap::new(),
                    deleted: false,
                    tags: HashMap::new(),
                    created_time: SystemTime::UNIX_EPOCH,
                    last_modified_time: SystemTime::UNIX_EPOCH,
                },
            );
        }
        domain
    }

    /// A stored case holding a value for both of [`domain`]'s fields.
    fn case() -> Case {
        Case {
            case_id: "c-1".to_string(),
            case_arn: case_arn("us-west-2", "d-1", "c-1"),
            domain_id: "d-1".to_string(),
            template_id: "t-1".to_string(),
            field_values: HashMap::from([
                (
                    "title".to_string(),
                    FieldValueUnion::stringValue("a case title".to_string()),
                ),
                (
                    "note".to_string(),
                    FieldValueUnion::stringValue("a customer note".to_string()),
                ),
            ]),
            tags: HashMap::new(),
            created_time: SystemTime::UNIX_EPOCH,
            last_modified_time: SystemTime::UNIX_EPOCH,
            performed_by: None,
            audit_events: VecDeque::new(),
            audit_events_recorded: 0,
            related_items: HashMap::new(),
        }
    }

    /// The configuration enabling the stream with `fields` named explicitly and
    /// `auto` as its category.
    fn enabled(fields: &[&str], auto: Option<&str>) -> EventBridgeConfiguration {
        EventBridgeConfiguration {
            enabled: true,
            included_data: Some(EventIncludedData {
                case_data: Some(CaseEventIncludedData {
                    fields: fields
                        .iter()
                        .map(|id| FieldIdentifier {
                            id: Some((*id).to_string()),
                            name: None,
                        })
                        .collect(),
                    auto_include_fields: auto.map(str::to_string),
                }),
                related_item_data: None,
            }),
        }
    }

    /// RULE: the configuration decides whether an event exists at all — an
    /// enabled domain records one, a disabled domain and one with no
    /// configuration record none.
    #[test]
    fn the_configuration_gates_the_event() {
        let rows: [(&str, Option<EventBridgeConfiguration>, bool); 4] = [
            ("no configuration", None, false),
            ("disabled", Some(event_bridge_disabled()), false),
            ("enabled, no included data", {
                Some(EventBridgeConfiguration {
                    enabled: true,
                    included_data: None,
                })
            }, true),
            ("enabled with fields", Some(enabled(&["title"], None)), true),
        ];
        for (case_name, configuration, expected) in rows {
            let recorded = CaseEvent::of(
                &domain(configuration),
                &case(),
                CASE_CREATED_EVENT_TYPE,
                &[],
                SystemTime::UNIX_EPOCH,
            );
            assert_eq!(
                recorded.is_some(),
                expected,
                "case {case_name:?}: expected an event to be recorded: {expected}, got \
                 {recorded:?}"
            );
        }
    }

    /// RULE: the field values an event carries are the configuration's named
    /// fields in union with the category `autoIncludeFields` names, each once.
    #[test]
    fn the_included_data_decides_which_field_values_travel() {
        let rows: [(&str, EventBridgeConfiguration, Vec<&str>); 6] = [
            ("no included data", EventBridgeConfiguration { enabled: true, included_data: None }, vec![]),
            ("one named field", enabled(&["note"], None), vec!["note"]),
            ("two named fields", enabled(&["note", "title"], None), vec!["note", "title"]),
            ("auto All", enabled(&[], Some(AUTO_INCLUDE_ALL)), vec!["note", "title"]),
            ("auto System", enabled(&[], Some(AUTO_INCLUDE_SYSTEM)), vec!["title"]),
            ("a named field in union with auto Custom", enabled(&["title"], Some(AUTO_INCLUDE_CUSTOM)), vec!["title", "note"]),
        ];
        for (case_name, configuration, expected) in rows {
            let event = CaseEvent::of(
                &domain(Some(configuration)),
                &case(),
                CASE_CREATED_EVENT_TYPE,
                &[],
                SystemTime::UNIX_EPOCH,
            )
            .unwrap_or_else(|| panic!("case {case_name:?}: an enabled domain records an event"));
            let carried: Vec<&str> = event
                .fields
                .iter()
                .map(|(field_id, _)| field_id.as_str())
                .collect();
            assert_eq!(
                carried, expected,
                "case {case_name:?}: expected the field values {expected:?}, got {carried:?}"
            );
        }
    }

    /// RULE: the event states WHICH change of the case it announces in its own
    /// `eventType`, and names the domain and the `case` that changed — its
    /// identifiers, its template and the included field values keyed by field
    /// id.
    #[test]
    fn the_detail_states_the_change_and_the_case_it_changed() {
        for event_type in [CASE_CREATED_EVENT_TYPE, CASE_UPDATED_EVENT_TYPE] {
            let detail = CaseEvent::of(
                &domain(Some(enabled(&["title"], None))),
                &case(),
                event_type,
                &[],
                SystemTime::UNIX_EPOCH,
            )
            .unwrap_or_else(|| panic!("case {event_type:?}: an enabled domain records an event"))
            .detail();
            for (pointer, expected) in [
                ("/eventType", json!(event_type)),
                ("/domainId", json!("d-1")),
                ("/domainArn", json!(domain_arn("us-west-2", "d-1"))),
                ("/case/caseId", json!("c-1")),
                ("/case/caseArn", json!(case_arn("us-west-2", "d-1", "c-1"))),
                ("/case/templateId", json!("t-1")),
                (
                    "/case/fields",
                    json!({ "title": { "value": { "stringValue": "a case title" } } }),
                ),
            ] {
                let actual = detail.pointer(pointer).cloned().unwrap_or(Value::Null);
                assert_eq!(
                    actual, expected,
                    "case {event_type:?}: expected {pointer} to be {expected}, got {actual} in \
                     {detail}"
                );
            }
        }
    }

    /// A stored related item of [`case`] carrying `content`.
    fn related_item(content: RelatedItemInputContent) -> RelatedItem {
        RelatedItem {
            related_item_id: "r-1".to_string(),
            related_item_arn: related_item_arn("us-west-2", "d-1", "c-1", "r-1"),
            case_id: "c-1".to_string(),
            item_type: related_item_content_type(&content).to_string(),
            content,
            association_time: SystemTime::UNIX_EPOCH,
            performed_by: None,
            tags: HashMap::new(),
        }
    }

    /// The configuration enabling the stream with `include_content` as its
    /// `includedData.relatedItemData.includeContent`, or with no related item
    /// data at all when it is `None`.
    fn enabled_for_related_items(include_content: Option<bool>) -> EventBridgeConfiguration {
        EventBridgeConfiguration {
            enabled: true,
            included_data: Some(EventIncludedData {
                case_data: None,
                related_item_data: include_content.map(|include_content| {
                    RelatedItemEventIncludedData { include_content }
                }),
            }),
        }
    }

    /// RULE: an edit of a case announces the field ids it WROTE and nothing
    /// else, and a change that wrote none of the case's own field values states
    /// none.
    #[test]
    fn the_detail_states_the_field_ids_the_change_wrote() {
        let rows: [(&str, &str, Vec<String>, Value); 4] = [
            (
                "a create writes the whole case",
                CASE_CREATED_EVENT_TYPE,
                vec![],
                Value::Null,
            ),
            (
                "one field written",
                CASE_UPDATED_EVENT_TYPE,
                vec!["title".to_string()],
                json!(["title"]),
            ),
            (
                "two fields written, in the order the request named them",
                CASE_UPDATED_EVENT_TYPE,
                vec!["note".to_string(), "title".to_string()],
                json!(["note", "title"]),
            ),
            (
                // A field the configuration does NOT include is still a field
                // the change wrote, so it is still announced as changed.
                "a written field the configuration does not include",
                CASE_UPDATED_EVENT_TYPE,
                vec!["note".to_string()],
                json!(["note"]),
            ),
        ];
        for (case_name, event_type, written, expected) in rows {
            let detail = CaseEvent::of(
                &domain(Some(enabled(&["title"], None))),
                &case(),
                event_type,
                &written,
                SystemTime::UNIX_EPOCH,
            )
            .unwrap_or_else(|| panic!("case {case_name:?}: an enabled domain records an event"))
            .detail();
            let actual = detail
                .pointer("/changedFieldIds")
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case_name:?}: expected changedFieldIds to be {expected}, got {actual} in \
                 {detail}"
            );
        }
    }

    /// RULE: a change of a case's related item is announced on the same channel,
    /// naming the ITEM's ARN beside the domain's and carrying a
    /// `detail.relatedItem` whose `relatedItemType` is the member its content
    /// travels in — for every one of the six types an item can be.
    #[test]
    fn a_related_item_change_names_the_item_and_its_type() {
        let rows: [(&str, RelatedItemInputContent, &str); 6] = [
            (
                "a comment",
                RelatedItemInputContent::Comment(CommentContent {
                    body: "an agent note".to_string(),
                    content_type: "Text/Plain".to_string(),
                }),
                "comment",
            ),
            (
                "a contact",
                RelatedItemInputContent::Contact(Contact {
                    contact_arn: "arn:aws:connect:us-west-2:111111111111:instance/i/contact/c"
                        .to_string(),
                }),
                "contact",
            ),
            (
                "a file",
                RelatedItemInputContent::File(FileContent {
                    file_arn: "arn:aws:connect:us-west-2:111111111111:instance/i/file/f"
                        .to_string(),
                }),
                "file",
            ),
            (
                "a linked case",
                RelatedItemInputContent::connectCase(ConnectCaseInputContent {
                    case_id: "c-2".to_string(),
                }),
                "connectCase",
            ),
            (
                "a custom item",
                RelatedItemInputContent::Custom(CustomInputContent {
                    fields: vec![FieldValue {
                        id: Some("note".to_string()),
                        value: FieldValueUnion::stringValue("a custom value".to_string()),
                        name: None,
                    }],
                }),
                "custom",
            ),
            (
                "an SLA",
                RelatedItemInputContent::Sla(SlaInputContent::slaInputConfiguration(
                    SlaInputConfiguration {
                        name: "first response".to_string(),
                        r#type: "CaseField".to_string(),
                        field_id: Some("title".to_string()),
                        field_name: None,
                        target_field_values: Some(vec![FieldValueUnion::stringValue(
                            "done".to_string(),
                        )]),
                        target_sla_minutes: 30,
                    },
                )),
                "sla",
            ),
        ];
        for (case_name, content, expected_type) in rows {
            let item = related_item(content);
            let event = CaseEvent::of_related_item(
                &domain(Some(enabled_for_related_items(Some(true)))),
                &case(),
                &item,
                RELATED_ITEM_CREATED_EVENT_TYPE,
                SystemTime::UNIX_EPOCH,
            )
            .unwrap_or_else(|| panic!("case {case_name:?}: an enabled domain records an event"));
            assert_eq!(
                event.subject_arn(),
                item.related_item_arn,
                "case {case_name:?}: the event is about the item, so it names the item's ARN, got \
                 {}",
                event.subject_arn()
            );
            let detail = event.detail();
            for (pointer, expected) in [
                ("/eventType", json!(RELATED_ITEM_CREATED_EVENT_TYPE)),
                ("/relatedItem/relatedItemId", json!("r-1")),
                ("/relatedItem/relatedItemArn", json!(item.related_item_arn)),
                ("/relatedItem/caseId", json!("c-1")),
                ("/relatedItem/relatedItemType", json!(expected_type)),
            ] {
                let actual = detail.pointer(pointer).cloned().unwrap_or(Value::Null);
                assert_eq!(
                    actual, expected,
                    "case {case_name:?}: expected {pointer} to be {expected}, got {actual} in \
                     {detail}"
                );
            }
            // The content travels under the member the type names, and nothing
            // of the case's own field values does: the event is about the item.
            let carried = detail
                .pointer(&format!("/relatedItem/{expected_type}"))
                .cloned()
                .unwrap_or(Value::Null);
            assert!(
                carried.is_object(),
                "case {case_name:?}: expected the content under relatedItem.{expected_type}, got \
                 {carried} in {detail}"
            );
        }
    }

    /// RULE: whether a related item's CONTENT travels is the configuration's
    /// `includedData.relatedItemData.includeContent` — the change is announced
    /// either way.
    #[test]
    fn the_included_data_decides_whether_the_item_s_content_travels() {
        let rows: [(&str, EventBridgeConfiguration, bool); 4] = [
            (
                "includeContent true",
                enabled_for_related_items(Some(true)),
                true,
            ),
            (
                "includeContent false",
                enabled_for_related_items(Some(false)),
                false,
            ),
            ("no related item data", enabled_for_related_items(None), false),
            ("no included data at all", {
                EventBridgeConfiguration {
                    enabled: true,
                    included_data: None,
                }
            }, false),
        ];
        for (case_name, configuration, expected) in rows {
            let item = related_item(RelatedItemInputContent::Comment(CommentContent {
                body: "an agent note".to_string(),
                content_type: "Text/Plain".to_string(),
            }));
            let detail = CaseEvent::of_related_item(
                &domain(Some(configuration)),
                &case(),
                &item,
                RELATED_ITEM_CREATED_EVENT_TYPE,
                SystemTime::UNIX_EPOCH,
            )
            .unwrap_or_else(|| panic!("case {case_name:?}: an enabled domain records an event"))
            .detail();
            // The announcement itself is made in every row: only the content
            // depends on the configuration.
            assert_eq!(
                detail.pointer("/relatedItem/relatedItemId").cloned(),
                Some(json!("r-1")),
                "case {case_name:?}: the change is announced whatever the configuration includes, \
                 got {detail}"
            );
            let body = detail
                .pointer("/relatedItem/comment/body")
                .cloned()
                .unwrap_or(Value::Null);
            let expected_body = if expected {
                json!("an agent note")
            } else {
                Value::Null
            };
            assert_eq!(
                body, expected_body,
                "case {case_name:?}: expected the comment body to be {expected_body}, got {body} \
                 in {detail}"
            );
        }
    }
}
