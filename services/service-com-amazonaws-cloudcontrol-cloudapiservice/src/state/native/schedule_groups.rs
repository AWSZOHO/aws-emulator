// SPDX-License-Identifier: CC0-1.0

//! `AWS::Scheduler::ScheduleGroup`, as it lives in the EventBridge Scheduler service's own
//! store.
//!
//! A schedule group is a resource of EventBridge Scheduler:
//! `scheduler:CreateScheduleGroup` makes one, `scheduler:GetScheduleGroup` reports it,
//! `scheduler:ListScheduleGroups` enumerates them and `scheduler:DeleteScheduleGroup` removes
//! one — together with the schedules it held. The record of it lives in that service's state
//! in the same shared engine, so this provider holds a handle to THAT store and nothing of its
//! own: a group this emulator holds is one Cloud Control API resolves whichever API created
//! it, and one that service no longer holds is one Cloud Control API reports as not found.
//!
//! The resource model is the type's registry schema. Catalog source: the
//! `AWS::Scheduler::ScheduleGroup` resource provider schema's `properties` — the writable
//! `Name` and `Tags`, and the read-only `Arn`, `State`, `CreationDate` and
//! `LastModificationDate`, every one of which the owning record carries and the owning
//! service computes.
//!
//! ## What a LISTING of this type reports
//!
//! The type's LIST handler reads `scheduler:ListScheduleGroups`, which answers each group's
//! whole summary rather than its name alone, so a listing of this type reports the model
//! rather than the primary identifier (`crate::state::listed_resource_description`).

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_scheduler_awschronosservice::ops::types::Tag;
use ::service_com_amazonaws_scheduler_awschronosservice::state as scheduler;

use super::{text, NativeRefusal, NativeResourceProvider, SchedulerState};

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::Scheduler::ScheduleGroup";

/// The property that carries the type's primary identifier, which the schema's
/// `primaryIdentifier` points at (`/properties/Name`).
const IDENTIFIER_PROPERTY: &str = "Name";

/// The group's own ARN (`Arn`), which the schema declares read-only.
const ARN: &str = "Arn";

/// The group's state (`State`), which the schema declares read-only: `ACTIVE` while the group
/// is there, `DELETING` once a delete has started.
const STATE: &str = "State";

/// When the group was created (`CreationDate`), which the schema declares read-only.
const CREATION_DATE: &str = "CreationDate";

/// When the group was last changed (`LastModificationDate`), which the schema declares
/// read-only.
const LAST_MODIFICATION_DATE: &str = "LastModificationDate";

/// The group's tag set (`Tags`), a list of `{ Key, Value }` pairs.
const TAGS: &str = "Tags";

/// EVERY property this type's registry schema declares, which is the set a resource model of
/// it may carry and no more.
pub const DECLARED_PROPERTIES: &[&str] = &[
    ARN,
    CREATION_DATE,
    LAST_MODIFICATION_DATE,
    IDENTIFIER_PROPERTY,
    STATE,
    TAGS,
];

/// The EventBridge Scheduler schedule groups of one engine, as Cloud Control API resources.
pub struct ScheduleGroupProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<SchedulerState>,
}

impl ScheduleGroupProvider {
    /// The provider for the EventBridge Scheduler store THIS engine carries, or `None` when it
    /// carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        scheduler::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for ScheduleGroupProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["scheduler:CreateScheduleGroup"];
        const REMOVE: &[&str] = &["scheduler:DeleteScheduleGroup"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The group's own ARN, as the OWNING service builds it from the Region and the name.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(scheduler::schedule_group_arn(region, identifier))
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        self.state
            .lock()
            .group_record(region, identifier)
            .as_ref()
            .map(model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        // The owning store's own total order over the groups — which includes the `default`
        // group every account holds without having created it — is the order a Cloud Control
        // listing of this type pages over, so the window below is the page it reports.
        self.state
            .lock()
            .groups_in_name_order(region)
            .iter()
            .filter(|group| after.is_none_or(|after| group.name.as_str() > after))
            .take(limit)
            .map(|group| (group.name.clone(), model(group)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let arn = scheduler::schedule_group_arn(region, identifier);
        let desired = DesiredModel::read(identifier, properties, None)?;
        let mut store = self.state.lock();
        // What the clock already owes that store, so a create never collides with a group
        // whose removal has already fallen due.
        store.settle(at);
        if store.group_exists(identifier) {
            return Err(NativeRefusal::AlreadyExists);
        }
        // The quota that service states for the groups one account may hold, in its own
        // words, with the bound read from its own constant.
        if store.groups.len() >= scheduler::MAX_SCHEDULE_GROUPS {
            return Err(NativeRefusal::AtCapacity(format!(
                "The number of schedule groups has reached the quota of {}.",
                scheduler::MAX_SCHEDULE_GROUPS
            )));
        }
        let mut record = scheduler::ScheduleGroupRecord {
            name: identifier.to_string(),
            arn,
            // A group that service creates is answered `ACTIVE`: only its delete moves one to
            // `DELETING`.
            state: scheduler::SCHEDULE_GROUP_STATE_ACTIVE.to_string(),
            creation_date: Some(at),
            last_modification_date: Some(at),
            tags: Vec::new(),
            deletion_due: None,
        };
        // Merged rather than stored verbatim, so a tag set is a map keyed by tag key here
        // exactly as it is after that service's own `TagResource`.
        record.merge_tags(tags_of(&desired.tags));
        store.groups.insert(identifier.to_string(), record);
        store
            .groups
            .get(identifier)
            .map(model)
            .ok_or(NativeRefusal::NotFound)
    }

    /// A group's `Name` is its identity and every other writable property is its tag set, so
    /// an update applies the tags and nothing else.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let mut store = self.state.lock();
        store.settle(at);
        let held = store
            .group_record(region, identifier)
            .ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredModel::read(identifier, properties, Some(&held))?;
        // The implicit `default` group has no stored row until a write puts one there, which
        // is what the owning service's own tagging of it does.
        let group = store.groups.entry(identifier.to_string()).or_insert(held);
        group.tags = tags_of(&desired.tags);
        group.last_modification_date = Some(at);
        Ok(model(group))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = region;
        let mut store = self.state.lock();
        store.settle(at);
        // "You can't delete the default schedule group": the owning service refuses it, and
        // so does the handler that calls it.
        if identifier == scheduler::DEFAULT_SCHEDULE_GROUP {
            return Err(NativeRefusal::Rejected(
                "The default schedule group cannot be deleted.".to_string(),
            ));
        }
        store
            .groups
            .remove(identifier)
            .map(|_| {
                // "Deleting a schedule group results in EventBridge Scheduler deleting all
                // schedules associated with the group", which is what that service's own
                // removal does when it falls due.
                store.schedules.retain(|(group, _), _| group != identifier);
            })
            .ok_or(NativeRefusal::NotFound)
    }
}

/// The resource model one schedule group renders as — the schema's properties the owning
/// record carries, and only those it HAS.
fn model(group: &scheduler::ScheduleGroupRecord) -> Value {
    let mut model = Map::new();
    model.insert(
        IDENTIFIER_PROPERTY.to_string(),
        Value::from(group.name.clone()),
    );
    model.insert(ARN.to_string(), Value::from(group.arn.clone()));
    model.insert(STATE.to_string(), Value::from(group.state.clone()));
    if let Some(created) = group.creation_date {
        model.insert(CREATION_DATE.to_string(), instant(created));
    }
    if let Some(modified) = group.last_modification_date {
        model.insert(LAST_MODIFICATION_DATE.to_string(), instant(modified));
    }
    if !group.tags.is_empty() {
        let tags: BTreeMap<&String, &String> = group
            .tags
            .iter()
            .map(|tag| (&tag.key, &tag.value))
            .collect();
        model.insert(TAGS.to_string(), super::tag_list(tags));
    }
    Value::Object(model)
}

/// An instant as this service reports one in a resource model: the resolution every instant
/// of this API is stated at (`crate::state::reported_instant`), rendered as the text a
/// document carries.
fn instant(at: SystemTime) -> Value {
    Value::from(
        crate::state::reported_instant(at)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
    )
}

/// What a resource model asks a schedule group to be: the properties this path APPLIES.
struct DesiredModel {
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredModel {
    /// Read `properties` as the model of the group `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// `held` is the record the owning service already holds, where one is there: the
    /// read-only properties may be CARRIED — every read reports them — but only with the
    /// value the group already answers to.
    fn read(
        identifier: &str,
        properties: &Value,
        held: Option<&scheduler::ScheduleGroupRecord>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self {
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => super::require_value(property, value, identifier)?,
                ARN => {
                    super::require_held(TYPE_NAME, property, value, held.map(|held| held.arn.as_str()))?;
                }
                STATE => {
                    super::require_held(
                        TYPE_NAME,
                        property,
                        value,
                        held.map(|held| held.state.as_str()),
                    )?;
                }
                // The two instants the OWNING service stamps: a model may carry the value the
                // group already reports and nothing else.
                CREATION_DATE => require_instant(property, value, held.and_then(|held| held.creation_date))?,
                LAST_MODIFICATION_DATE => require_instant(
                    property,
                    value,
                    held.and_then(|held| held.last_modification_date),
                )?,
                TAGS => desired.tags = super::tag_set(value)?,
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }
}

/// Hold a model's value for an instant the OWNING service stamps to the one the group already
/// reports — and refuse any value at all where the record holds none, which asks for work no
/// handler here performs.
fn require_instant(
    property: &str,
    value: &Value,
    held: Option<SystemTime>,
) -> Result<(), NativeRefusal> {
    let reported = held.map(instant);
    let carried = text(property, value)?;
    match reported.as_ref().and_then(Value::as_str) {
        Some(reported) if reported == carried => Ok(()),
        _ => Err(super::unsupported(TYPE_NAME, property)),
    }
}

/// The owning service's tag list, from the tag set a resource model carries.
fn tags_of(tags: &BTreeMap<String, String>) -> Vec<Tag> {
    tags.iter()
        .map(|(key, value)| Tag {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}
