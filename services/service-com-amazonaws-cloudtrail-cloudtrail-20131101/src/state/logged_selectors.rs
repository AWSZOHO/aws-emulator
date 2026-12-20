// SPDX-License-Identifier: CC0-1.0

//! What a trail's event selectors admit, as the delivery of one record reads them.
//!
//! A trail's selectors are stored as the API models them and matched as CONDITIONS on the
//! rendered record ([`service_common::data_events::DataEventSelector`]), so this module is
//! the one projection from the stored form onto that match: which management events a trail
//! logs (the category, the read/write class and the serving services its selectors admit or
//! exclude) and which data events it logs (the resource type, the ARN prefixes and the
//! read/write class each selector names).
//!
//! "When an event occurs in your account, CloudTrail evaluates the event selectors or
//! advanced event selectors in all trails. For each trail, if the event matches any event
//! selector, the trail processes and logs the event" (`PutEventSelectors`), which is why every
//! selector that admits a class is projected rather than folded into one: a trail logs what
//! ANY of its selectors admits.

use super::*;

/// Every trail of the account that is LOGGING, as a delivery reads it — the one reading of
/// this store the delivery decision is taken from.
///
/// Both sides read it: the live registry a data-event delivery asks per call
/// ([`delivering_trails`]) and the projection the management-event fan-out is decided
/// against ([`publish_logging_trails`]), so the two cannot answer differently about what a
/// trail logs.
pub fn logging_trails(store: &ComAmazonawsCloudtrailCloudtrail20131101State) -> Vec<DeliveringTrail> {
    store
        .trails
        .values()
        .filter(|trail| trail.status.is_logging)
        .map(delivering_trail)
        .collect()
}

/// One logging trail as the fan-out reads it: where it DELIVERS, where it logs, and which
/// management events its selectors admit.
pub(super) fn delivering_trail(trail: &TrailRecord) -> DeliveringTrail {
    let (management_events, event_class) = logged_management_events(trail);
    DeliveringTrail {
        trail_arn: trail.trail_arn.clone(),
        home_region: trail.home_region.clone(),
        s3_bucket_name: trail.s3_bucket_name.clone(),
        s3_key_prefix: trail.s3_key_prefix.clone(),
        multi_region: trail.is_multi_region_trail,
        global_service_events: trail.include_global_service_events,
        management_events,
        event_class,
        management_event_selectors: logged_management_event_selectors(trail),
        data_event_selectors: logged_data_event_selectors(trail),
    }
}

/// The selectors of `trail` a MANAGEMENT event is matched against: one per selector that
/// admits management events at all.
///
/// A selector says more about a management event than whether it is logged and which
/// read/write class it falls in — it says which SERVING SERVICE's calls the trail logs — and
/// both kinds of selector state that:
///
/// * an ADVANCED selector states it as `eventSource` conditions, under any of the six
///   operators the model gives that field, so it is carried through as the client wrote it;
/// * a BASIC one states it as the sources it EXCLUDES
///   (`EventSelector$ExcludeManagementEventSources`: "an optional list of service event
///   sources from which you do not want management events to be logged on your trail"), which
///   is the same condition spelled `NotEquals` on `eventSource`.
///
/// Every selector that admits the category is projected, including one that narrows the
/// source by nothing: a trail logs what ANY of its selectors admits ("if the event matches
/// any event selector, the trail processes and logs the event"), so a trail carrying one
/// unrestricted selector beside one that excludes a source still logs that source's calls.
/// A trail carrying no selector at all contributes none, which leaves the class alone to
/// decide — the default "log all read and write management events".
pub(super) fn logged_management_event_selectors(trail: &TrailRecord) -> Vec<DataEventSelector> {
    match &trail.event_selectors {
        None => Vec::new(),
        Some(EventSelectorConfig::Basic(selectors)) => selectors
            .iter()
            .filter(|selector| selector.include_management_events.unwrap_or(false))
            .map(basic_management_event_selector)
            .collect(),
        Some(EventSelectorConfig::Advanced(selectors)) => selectors
            .iter()
            .filter(|selector| selects_management_category(selector))
            .map(|selector| DataEventSelector {
                field_selectors: selector
                    .field_selectors
                    .iter()
                    .map(|field| DataEventFieldSelector {
                        field: field.field.clone(),
                        equals: field.equals.clone().unwrap_or_default(),
                        starts_with: field.starts_with.clone().unwrap_or_default(),
                        ends_with: field.ends_with.clone().unwrap_or_default(),
                        not_equals: field.not_equals.clone().unwrap_or_default(),
                        not_starts_with: field.not_starts_with.clone().unwrap_or_default(),
                        not_ends_with: field.not_ends_with.clone().unwrap_or_default(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// One BASIC selector that includes management events, as the one match the delivery makes:
/// the `Management` category, the read/write class its `ReadWriteType` names, and the event
/// sources it excludes as `NotEquals` on the record's `eventSource`.
pub(super) fn basic_management_event_selector(selector: &EventSelector) -> DataEventSelector {
    let mut field_selectors = vec![selects(
        ::service_common::data_events::EVENT_CATEGORY_FIELD,
        &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
    )];
    // One member spelling one set of three values, read by the one reader of it.
    match ManagementEventClass::from_read_write_type(selector.read_write_type.as_deref()) {
        ManagementEventClass::ReadOnly => field_selectors.push(selects(
            ::service_common::data_events::READ_ONLY_FIELD,
            &["true"],
        )),
        ManagementEventClass::WriteOnly => field_selectors.push(selects(
            ::service_common::data_events::READ_ONLY_FIELD,
            &["false"],
        )),
        ManagementEventClass::All => {}
    }
    let excluded: Vec<String> = selector
        .exclude_management_event_sources
        .iter()
        .flatten()
        .filter(|source| !source.is_empty())
        .cloned()
        .collect();
    if !excluded.is_empty() {
        field_selectors.push(DataEventFieldSelector {
            field: ADVANCED_SELECTOR_EVENT_SOURCE_FIELD.to_string(),
            not_equals: excluded,
            ..DataEventFieldSelector::default()
        });
    }
    DataEventSelector { field_selectors }
}

/// The selectors of `trail` a DATA event is matched against: one per ADVANCED event selector
/// the trail carries, and one per DATA RESOURCE of each basic one.
///
/// Data events are logged only where a selector says so — "trails created without specific
/// event selectors will be configured to log all read and write management events, and no
/// data events" (`EventSelector`) — so a trail carrying no selector at all contributes
/// nothing here. Both kinds of selector state which data events a trail logs, and they state
/// it in the same three facts, so both are projected onto the one match the delivery makes
/// ([`service_common::data_events::DataEventSelector`]): an ADVANCED selector states them as
/// field selectors, and a BASIC one as a `DataResource` ([`basic_data_event_selectors`]).
///
/// Every field selector of an advanced one is carried through as the client wrote it, so the
/// match is made against the record rather than against a projection that might admit an
/// event the selector excludes.
pub(super) fn logged_data_event_selectors(trail: &TrailRecord) -> Vec<DataEventSelector> {
    match &trail.event_selectors {
        None => Vec::new(),
        Some(EventSelectorConfig::Basic(selectors)) => basic_data_event_selectors(selectors),
        Some(EventSelectorConfig::Advanced(selectors)) => selectors
            .iter()
            .filter(|selector| !selects_management_category(selector))
            .map(|selector| DataEventSelector {
                field_selectors: selector
                    .field_selectors
                    .iter()
                    .map(|field| DataEventFieldSelector {
                        field: field.field.clone(),
                        equals: field.equals.clone().unwrap_or_default(),
                        starts_with: field.starts_with.clone().unwrap_or_default(),
                        ends_with: field.ends_with.clone().unwrap_or_default(),
                        not_equals: field.not_equals.clone().unwrap_or_default(),
                        not_starts_with: field.not_starts_with.clone().unwrap_or_default(),
                        not_ends_with: field.not_ends_with.clone().unwrap_or_default(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The data events the BASIC selectors `selectors` log, as the one match the delivery makes:
/// one projected selector per `DataResource` any of them carries.
///
/// A basic selector states a class of data events in exactly the facts an advanced one states
/// as field selectors, so it is projected onto them rather than matched by a second rule:
///
/// * the `Data` category, which is what a `DataResource` is about at all;
/// * the resource TYPE it names (`DataResource$Type`: "the resource type in which you want to
///   log data events", one of the three basic types), as the record's `resources.type`;
/// * the ARN PREFIXES it names (`DataResource$Values`: "an array of Amazon Resource Name (ARN)
///   strings or partial ARN strings for the specified resource type" — "to log data events for
///   all objects in an S3 bucket, specify the bucket and an empty object prefix such as
///   `arn:aws:s3:::amzn-s3-demo-bucket1/`"), as `StartsWith` on the record's `resources.ARN`.
///   A resource that names no value at all narrows by no ARN, which is the configuration of
///   "resource logging for all data events" the member's own limits note sets apart;
/// * and the READ/WRITE class the selector's `ReadWriteType` names ("specify if you want your
///   trail to log read-only events, write-only events, or all"), as `Equals` on the record's
///   `readOnly` — the one value that field takes. `All` pins nothing, so both classes are
///   logged, which is the member's documented default.
///
/// A resource naming no TYPE is projected to nothing: the type is what names the class of data
/// events, and a selector this emulator cannot read admits nothing rather than everything.
pub(super) fn basic_data_event_selectors(selectors: &[EventSelector]) -> Vec<DataEventSelector> {
    let mut projected: Vec<DataEventSelector> = Vec::new();
    for selector in selectors {
        // `ReadWriteType` is one member spelling one set of three values, whichever class of
        // event it narrows, so it is read by the one reader of that member.
        let read_only = match ManagementEventClass::from_read_write_type(
            selector.read_write_type.as_deref(),
        ) {
            ManagementEventClass::ReadOnly => Some("true"),
            ManagementEventClass::WriteOnly => Some("false"),
            ManagementEventClass::All => None,
        };
        for resource in selector.data_resources.iter().flatten() {
            let Some(resource_type) = resource
                .r#type
                .as_deref()
                .filter(|resource_type| !resource_type.is_empty())
            else {
                continue;
            };
            let mut field_selectors = vec![
                selects(
                    ::service_common::data_events::EVENT_CATEGORY_FIELD,
                    &[::service_common::management_events::EVENT_CATEGORY_DATA],
                ),
                selects(
                    ::service_common::data_events::RESOURCES_TYPE_FIELD,
                    &[resource_type],
                ),
            ];
            let values: Vec<&str> = resource
                .values
                .iter()
                .flatten()
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .collect();
            if !values.is_empty() {
                field_selectors.push(DataEventFieldSelector {
                    field: ::service_common::data_events::RESOURCES_ARN_FIELD.to_string(),
                    starts_with: values.iter().map(ToString::to_string).collect(),
                    ..DataEventFieldSelector::default()
                });
            }
            if let Some(read_only) = read_only {
                field_selectors.push(selects(
                    ::service_common::data_events::READ_ONLY_FIELD,
                    &[read_only],
                ));
            }
            projected.push(DataEventSelector { field_selectors });
        }
    }
    projected
}

/// One projected field selector stating `Equals` over `values`.
pub(super) fn selects(field: &str, values: &[&str]) -> DataEventFieldSelector {
    DataEventFieldSelector {
        field: field.to_string(),
        equals: values.iter().map(ToString::to_string).collect(),
        ..DataEventFieldSelector::default()
    }
}

/// Whether `trail`'s selectors log management events at all, and which read/write class of
/// them.
///
/// The three cases are the three a trail can be in:
///
/// * NOTHING configured — "trails created without specific event selectors will be
///   configured to log all read and write management events" ([`default_event_selector`]),
///   so every management call is logged;
/// * BASIC selectors — a selector logs management events when its
///   `IncludeManagementEvents` is set, in the class its `ReadWriteType` names, so the trail
///   logs what any one of its selectors admits;
/// * ADVANCED selectors — a selector admits management events when its `eventCategory`
///   field equals `Management`, and narrows the class when it also pins `readOnly`.
pub(super) fn logged_management_events(trail: &TrailRecord) -> (bool, ManagementEventClass) {
    let selectors = match &trail.event_selectors {
        None => return (DEFAULT_INCLUDE_MANAGEMENT_EVENTS, ManagementEventClass::All),
        Some(EventSelectorConfig::Basic(selectors)) => {
            let logging: Vec<&EventSelector> = selectors
                .iter()
                .filter(|selector| selector.include_management_events.unwrap_or(false))
                .collect();
            let class = logging
                .iter()
                .map(|selector| {
                    ManagementEventClass::from_read_write_type(selector.read_write_type.as_deref())
                })
                .fold(None, widest_class);
            return (!logging.is_empty(), class.unwrap_or_default());
        }
        Some(EventSelectorConfig::Advanced(selectors)) => selectors,
    };
    let class = selectors
        .iter()
        .filter(|selector| selects_management_category(selector))
        .map(advanced_event_class)
        .fold(None, widest_class);
    (class.is_some(), class.unwrap_or_default())
}

/// The class two selectors log between them: a trail logging both read-only and write-only
/// management events logs all of them.
pub(super) fn widest_class(
    carried: Option<ManagementEventClass>,
    class: ManagementEventClass,
) -> Option<ManagementEventClass> {
    match carried {
        None => Some(class),
        Some(carried) if carried == class => Some(carried),
        Some(_) => Some(ManagementEventClass::All),
    }
}

/// Whether an advanced selector admits the `Management` event category — the field every
/// advanced selector pins, and the one that says whether a selector is about management
/// events at all.
pub(super) fn selects_management_category(selector: &AdvancedEventSelector) -> bool {
    selector.field_selectors.iter().any(|field| {
        field.field == ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD
            && field
                .equals
                .as_ref()
                .is_some_and(|values| {
                    values
                        .iter()
                        .any(|value| value == ::service_common::management_events::EVENT_CATEGORY_MANAGEMENT)
                })
    })
}

/// The read/write class an advanced selector logs: the one its `readOnly` field pins, or
/// both when it pins none.
pub(super) fn advanced_event_class(selector: &AdvancedEventSelector) -> ManagementEventClass {
    for field in &selector.field_selectors {
        if field.field != ADVANCED_SELECTOR_READ_ONLY_FIELD {
            continue;
        }
        let Some(values) = field.equals.as_ref() else {
            continue;
        };
        return match values.first().map(String::as_str) {
            Some("true") => ManagementEventClass::ReadOnly,
            Some("false") => ManagementEventClass::WriteOnly,
            _ => ManagementEventClass::All,
        };
    }
    ManagementEventClass::All
}

/// The advanced-selector field that names an event's category
/// (`AdvancedFieldSelector$Field`: "eventCategory").
pub(super) const ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD: &str = "eventCategory";

/// The advanced-selector field that names an event's read/write kind
/// (`AdvancedFieldSelector$Field`: "readOnly").
pub(super) const ADVANCED_SELECTOR_READ_ONLY_FIELD: &str = "readOnly";

/// The advanced-selector field that names the SERVING SERVICE of an event
/// (`AdvancedFieldSelector$Field`: "eventSource").
pub(super) const ADVANCED_SELECTOR_EVENT_SOURCE_FIELD: &str = "eventSource";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{AdvancedFieldSelector, DataResource};

    /// A management-event record of `event_source`, as the fan-out renders one
    /// (`service_common::management_events::ManagementEvent::to_cloudtrail_event_json`): the
    /// fields a trail's management selectors are matched on.
    fn management_record(event_source: &str, event_name: &str, read_only: bool) -> serde_json::Value
    {
        ::serde_json::json!({
            "eventCategory": ::service_common::management_events::EVENT_CATEGORY_MANAGEMENT,
            "eventSource": event_source,
            "eventName": event_name,
            "readOnly": read_only,
            "awsRegion": "us-east-1",
        })
    }

    /// A trail homed in `us-east-1` carrying `selectors`, as the fan-out reads it.
    fn trail_with(selectors: Option<EventSelectorConfig>) -> DeliveringTrail {
        delivering_trail(&TrailRecord {
            name: "audited".to_string(),
            trail_arn: "arn:aws:cloudtrail:us-east-1:000000000000:trail/audited".to_string(),
            s3_bucket_name: "audit-logs".to_string(),
            home_region: "us-east-1".to_string(),
            event_selectors: selectors,
            status: TrailStatus {
                is_logging: true,
                ..TrailStatus::default()
            },
            ..TrailRecord::default()
        })
    }

    /// One advanced field selector stating `Equals` over `values`.
    fn equals(field: &str, values: &[&str]) -> AdvancedFieldSelector {
        AdvancedFieldSelector {
            field: field.to_string(),
            equals: Some(values.iter().map(ToString::to_string).collect()),
            ..AdvancedFieldSelector::default()
        }
    }

    /// One advanced field selector stating `NotEquals` over `values`.
    fn not_equals(field: &str, values: &[&str]) -> AdvancedFieldSelector {
        AdvancedFieldSelector {
            field: field.to_string(),
            not_equals: Some(values.iter().map(ToString::to_string).collect()),
            ..AdvancedFieldSelector::default()
        }
    }

    /// One advanced selector over `field_selectors`.
    fn advanced(field_selectors: Vec<AdvancedFieldSelector>) -> Option<EventSelectorConfig> {
        Some(EventSelectorConfig::Advanced(vec![AdvancedEventSelector {
            name: None,
            field_selectors,
        }]))
    }

    /// RULE: a trail delivers a management event only where its own selectors admit the
    /// record — its `eventSource` above all — so a selector excluding a service's source
    /// delivers that service's calls to the trail not at all, while the other sources' calls
    /// keep arriving.
    ///
    /// The rows differ along what the rule generalises over: which KIND of selector states the
    /// condition (advanced field selectors, and a basic selector's excluded sources), which
    /// OPERATOR it states it under, how many sources it names, whether the record's source is
    /// among them, and the record's read/write class.
    #[test]
    fn a_trail_logs_a_management_event_only_where_its_selectors_admit_its_source() {
        // Three sources: the one a basic selector may exclude, and two it may not.
        let kms = "kms.amazonaws.com";
        let s3 = "s3.amazonaws.com";
        let own = "cloudtrail.amazonaws.com";

        // (case, the trail's selectors, the record's source, whether it is logged)
        let rows: Vec<(String, Option<EventSelectorConfig>, &str, bool)> = vec![
            (
                "no selector at all logs every source".to_string(),
                None,
                kms,
                true,
            ),
            (
                "an advanced selector naming no source logs every source".to_string(),
                advanced(vec![equals(
                    ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD,
                    &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
                )]),
                kms,
                true,
            ),
            (
                "an advanced selector excluding the record's source".to_string(),
                advanced(vec![
                    equals(
                        ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD,
                        &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
                    ),
                    not_equals(ADVANCED_SELECTOR_EVENT_SOURCE_FIELD, &[kms]),
                ]),
                kms,
                false,
            ),
            (
                "an advanced selector excluding another source".to_string(),
                advanced(vec![
                    equals(
                        ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD,
                        &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
                    ),
                    not_equals(ADVANCED_SELECTOR_EVENT_SOURCE_FIELD, &[kms]),
                ]),
                s3,
                true,
            ),
            (
                "an advanced selector excluding two sources, the record's among them"
                    .to_string(),
                advanced(vec![
                    equals(
                        ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD,
                        &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
                    ),
                    not_equals(ADVANCED_SELECTOR_EVENT_SOURCE_FIELD, &[kms, s3]),
                ]),
                s3,
                false,
            ),
            (
                "an advanced selector admitting one source only, the record's".to_string(),
                advanced(vec![
                    equals(
                        ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD,
                        &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
                    ),
                    equals(ADVANCED_SELECTOR_EVENT_SOURCE_FIELD, &[own]),
                ]),
                own,
                true,
            ),
            (
                "an advanced selector admitting one source only, not the record's".to_string(),
                advanced(vec![
                    equals(
                        ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD,
                        &[::service_common::management_events::EVENT_CATEGORY_MANAGEMENT],
                    ),
                    equals(ADVANCED_SELECTOR_EVENT_SOURCE_FIELD, &[own]),
                ]),
                kms,
                false,
            ),
            (
                "a DATA-category selector logs no management event".to_string(),
                advanced(vec![
                    equals(ADVANCED_SELECTOR_EVENT_CATEGORY_FIELD, &["Data"]),
                    equals(
                        ::service_common::data_events::RESOURCES_TYPE_FIELD,
                        &["AWS::S3::Object"],
                    ),
                ]),
                s3,
                false,
            ),
            (
                "a basic selector including management events and excluding none".to_string(),
                Some(EventSelectorConfig::Basic(vec![EventSelector {
                    read_write_type: Some("All".to_string()),
                    include_management_events: Some(true),
                    data_resources: Some(Vec::new()),
                    exclude_management_event_sources: Some(Vec::new()),
                }])),
                kms,
                true,
            ),
            (
                "a basic selector excluding the record's source".to_string(),
                Some(EventSelectorConfig::Basic(vec![EventSelector {
                    read_write_type: Some("All".to_string()),
                    include_management_events: Some(true),
                    data_resources: Some(Vec::new()),
                    exclude_management_event_sources: Some(vec![kms.to_string()]),
                }])),
                kms,
                false,
            ),
            (
                "a basic selector excluding a source that is not the record's".to_string(),
                Some(EventSelectorConfig::Basic(vec![EventSelector {
                    read_write_type: Some("All".to_string()),
                    include_management_events: Some(true),
                    data_resources: Some(Vec::new()),
                    exclude_management_event_sources: Some(vec![kms.to_string()]),
                }])),
                own,
                true,
            ),
            (
                "one basic selector excluding a source beside one that excludes none"
                    .to_string(),
                Some(EventSelectorConfig::Basic(vec![
                    EventSelector {
                        read_write_type: Some("All".to_string()),
                        include_management_events: Some(true),
                        exclude_management_event_sources: Some(vec![kms.to_string()]),
                        ..EventSelector::default()
                    },
                    EventSelector {
                        read_write_type: Some("All".to_string()),
                        include_management_events: Some(true),
                        ..EventSelector::default()
                    },
                ])),
                kms,
                true,
            ),
            (
                "a basic selector that logs data events only".to_string(),
                Some(EventSelectorConfig::Basic(vec![EventSelector {
                    read_write_type: Some("All".to_string()),
                    include_management_events: Some(false),
                    data_resources: Some(vec![DataResource {
                        r#type: Some("AWS::S3::Object".to_string()),
                        values: Some(vec!["arn:aws:s3:::audit-logs/".to_string()]),
                    }]),
                    exclude_management_event_sources: Some(Vec::new()),
                }])),
                s3,
                false,
            ),
        ];

        // Every row holds for a read and for a write alike: the source condition is about
        // which service served the call, not about what the call did.
        for (case, selectors, event_source, logged) in rows {
            let trail = trail_with(selectors);
            for read_only in [true, false] {
                let record = management_record(event_source, "ListAliases", read_only);
                let actual = trail.logs_management_event("us-east-1", read_only, &record);
                assert_eq!(
                    actual, logged,
                    "case {case:?} (readOnly {read_only}): expected logged = {logged}, got \
                     {actual} for {record}"
                );
            }
        }
    }

    /// The read/write class a selector names still narrows what it logs, source conditions or
    /// not: a basic selector of one class admits that class and excludes the other, whichever
    /// service served the call.
    #[test]
    fn a_selectors_read_write_class_still_narrows_what_a_trail_logs() {
        for (case, read_write_type, logs_reads, logs_writes) in [
            ("ReadOnly", "ReadOnly", true, false),
            ("WriteOnly", "WriteOnly", false, true),
            ("All", "All", true, true),
        ] {
            let trail = trail_with(Some(EventSelectorConfig::Basic(vec![EventSelector {
                read_write_type: Some(read_write_type.to_string()),
                include_management_events: Some(true),
                exclude_management_event_sources: Some(vec!["kms.amazonaws.com".to_string()]),
                ..EventSelector::default()
            }])));
            for (read_only, expected) in [(true, logs_reads), (false, logs_writes)] {
                let record = management_record("s3.amazonaws.com", "ListBuckets", read_only);
                let actual = trail.logs_management_event("us-east-1", read_only, &record);
                assert_eq!(
                    actual, expected,
                    "case {case:?} (readOnly {read_only}): expected logged = {expected}, got \
                     {actual} for {record}"
                );
            }
        }
    }
}
