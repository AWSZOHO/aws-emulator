// SPDX-License-Identifier: CC0-1.0

//! The VALUE one customer profile has for one calculated attribute: the aggregate a stored
//! calculated attribute definition computes over THAT profile's own ingested objects.
//!
//! RULE: a calculated attribute is a definition, never a stored number. `AttributeDetails`
//! names the attribute aggregated — "[m]athematical expression that is performed on
//! attribute items provided in the attribute list[; e]ach element in the expression should
//! follow the structure of `{ObjectTypeName.AttributeName}`" — and `Statistic` names the
//! aggregation, so a profile's value is DERIVED, on every read, from the objects the domain
//! already holds for that profile under that object type. Nothing about a value is
//! persisted, which is what makes one profile's value its own: two profiles reading the same
//! definition each get the aggregate of their own objects, and an object ingested, expired or
//! deleted afterwards changes the next read of it.
//!
//! What an aggregation covers is narrowed by the definition's own members, each applied here:
//!
//! * `UseHistoricalData` — "[w]hether historical data ingested before the Calculated
//!   Attribute was created should be included in calculations" — so an object ingested before
//!   the definition existed counts only for a definition that asked for it.
//! * `Conditions$Range`, "[t]he relative time period over which data is included in the
//!   aggregation", as a window of days ending at the instant of the read, which a
//!   `ConditionOverrides` on the request replaces ("[o]verrides the condition block within the
//!   original calculated attribute definition").
//! * `Conditions$ObjectCount`, "[t]he number of profile objects used for the calculated
//!   attribute", which keeps the most recent that many objects of the window.
//! * `Filter`, which "[d]efines how to filter the objects coming in for calculated
//!   attributes": one condition per attribute of an object, combined within a group by its
//!   `Type` and across the groups by `Filter$Include`.
//! * `Conditions$Threshold`, "[t]he threshold for the calculated attribute": a definition
//!   stating one answers whether the aggregate stands in the stated relation to it, which is
//!   what lets a definition report a standing (a frequent buyer, a lapsed customer) rather
//!   than a quantity.
//!
//! Beside the value, a reading reports whether it rests on complete data: it does only when
//! the definition's historical data is indexed AND at least one object of the profile is
//! covered, because an aggregate over no object rests on no data.
//!
//! The reading is bounded by the state it reads: one profile's objects under one object type,
//! each already capped by [`super::MAX_PROFILE_OBJECTS_PER_DOMAIN`], so no stored definition
//! can make one read cost unbounded work.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{ConditionOverrides, Conditions, Filter, Range};

use super::segment_membership::{attribute_condition, combined, number};
use super::{
    attribute_source, source_value, Domain, StoredCalculatedAttribute, StoredObjectType,
    StoredProfileObject, SECONDS_PER_DAY,
};

/// `Statistic` reporting the attribute of the first object covered.
const FIRST_OCCURRENCE: &str = "FIRST_OCCURRENCE";
/// `Statistic` reporting the attribute of the most recent object covered.
const LAST_OCCURRENCE: &str = "LAST_OCCURRENCE";
/// `Statistic` counting the objects covered.
const COUNT: &str = "COUNT";
/// `Statistic` totalling the attribute over the objects covered.
const SUM: &str = "SUM";
/// `Statistic` reporting the smallest value the attribute takes over the objects covered.
const MINIMUM: &str = "MINIMUM";
/// `Statistic` reporting the largest value the attribute takes over the objects covered.
const MAXIMUM: &str = "MAXIMUM";
/// `Statistic` averaging the attribute over the objects covered.
const AVERAGE: &str = "AVERAGE";
/// `Statistic` reporting the value the attribute takes most often over the objects covered.
const MAX_OCCURRENCE: &str = "MAX_OCCURRENCE";
/// `Statistic` reporting the attribute of each of the most recent objects covered.
const RECENT_OCCURRENCES: &str = "RECENT_OCCURRENCES";

/// `Operator` asking whether the aggregate equals the threshold.
const EQUAL_TO: &str = "EQUAL_TO";
/// `Operator` asking whether the aggregate differs from the threshold.
const NOT_EQUAL_TO: &str = "NOT_EQUAL_TO";
/// `Operator` asking whether the aggregate is above the threshold.
const GREATER_THAN: &str = "GREATER_THAN";
/// `Operator` asking whether the aggregate is below the threshold.
const LESS_THAN: &str = "LESS_THAN";

/// `Range$TimestampFormat` for an object timestamp written as a Unix epoch instant.
const TIMESTAMP_FORMAT_EPOCHMILLI: &str = "EPOCHMILLI";

/// The longest a reported value may be: the `@length` maximum of `string1To255`, the shape
/// every calculated attribute value travels on the wire as.
const MAX_VALUE_LENGTH: usize = 255;

/// What separates an object type from the attribute of it a calculated attribute names —
/// the `.` of `{ObjectTypeName.AttributeName}`.
const MEMBER_SEPARATOR: char = '.';

/// One profile's value of one calculated attribute definition, as every projection of a
/// calculated attribute value reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalculatedValue {
    /// `Value`: the aggregate, or `None` when the definition covers no object of this
    /// profile and the aggregation says nothing about an empty set.
    pub value: Option<String>,
    /// `LastObjectTimestamp`: "[t]he timestamp of the newest object included in the
    /// calculated attribute calculation", absent when no object was included.
    pub last_object_timestamp: Option<SystemTime>,
    /// Whether the value is "based on partial data": the data behind it is not the complete
    /// data the definition configures — either the definition's historical data is still
    /// being indexed, so a later read of the same state can cover more objects, or no object
    /// of this profile is covered at all, so the aggregate rests on no data.
    pub is_data_partial: bool,
}

impl CalculatedValue {
    /// `IsDataPartial` as the wire carries it: the member is a `string1To255`, so the flag
    /// travels as the text of the boolean it is.
    pub fn is_data_partial_text(&self) -> String {
        self.is_data_partial.to_string()
    }
}

/// The value `profile_id` has for `definition` in `domain`, as of `now`.
///
/// `overrides` are the condition overrides the request carried, which replace the
/// definition's own `Range` for this read alone and change nothing stored.
pub fn profile_calculated_attribute(
    domain: &Domain,
    definition: &StoredCalculatedAttribute,
    profile_id: &str,
    overrides: Option<&ConditionOverrides>,
    now: SystemTime,
) -> CalculatedValue {
    let covered = covered_objects(domain, definition, profile_id, overrides, now);
    let aggregate = aggregate(&definition.statistic, &covered);
    // A threshold turns the aggregate into the standing it states, so it is applied to the
    // aggregate rather than to the objects it was computed from.
    let value = match threshold(definition.conditions.as_ref()) {
        Some((operator, bound)) => aggregate.map(|value| stands(&value, operator, bound)),
        None => aggregate,
    };
    CalculatedValue {
        value,
        last_object_timestamp: covered.last().map(|object| object.at),
        // "Indicates whether the calculated attribute's value is based on partial data. If
        // data is partial, it is set to true": a reading is complete only when the data
        // behind it is. Indexing still under way leaves objects out of every reading of the
        // definition, and a profile none of whose objects is covered leaves the aggregate
        // resting on no data at all — so an empty aggregate is reported as the partial
        // reading it is rather than as an authoritative answer.
        is_data_partial: !definition.is_indexed(now) || covered.is_empty(),
    }
}

/// One object covered by a definition, as the aggregation reads it: when the object is
/// placed in time, and the value it carries for the attribute aggregated.
#[derive(Debug, Clone)]
struct Covered {
    /// The instant this object is placed at — see [`object_timestamp`].
    at: SystemTime,
    /// The text the object carries at the attribute's source path.
    value: String,
}

/// Every object of `profile_id` that `definition` covers, oldest first.
///
/// An object is covered when it is held under the object type the definition names, has not
/// expired, is within the data the definition includes (its history and its time window),
/// is admitted by the definition's filter, and carries a value for the attribute at all: an
/// object carrying nothing for the attribute contributes nothing to aggregate.
fn covered_objects(
    domain: &Domain,
    definition: &StoredCalculatedAttribute,
    profile_id: &str,
    overrides: Option<&ConditionOverrides>,
    now: SystemTime,
) -> Vec<Covered> {
    let Some((object_type_name, attribute_name)) = aggregated_attribute(definition) else {
        return Vec::new();
    };
    let object_type = domain.object_types.get(object_type_name);
    let source = attribute_path(object_type, attribute_name);
    let expiration_days = domain.object_expiration_days(object_type_name);
    let window = window(definition.conditions.as_ref(), overrides, now);

    let mut covered: Vec<Covered> = Vec::new();
    for stored in domain.profile_objects_of(object_type_name, profile_id) {
        if stored.is_expired(expiration_days, now) || !includes_history(definition, stored) {
            continue;
        }
        let Ok(object) = ::serde_json::from_str::<::serde_json::Value>(&stored.object) else {
            continue;
        };
        let at = object_timestamp(definition.conditions.as_ref(), &object, stored);
        if !window.covers(at) || !filter_admits(definition.filter.as_ref(), object_type, &object) {
            continue;
        }
        let Some(value) = source_value(&object, &source) else {
            continue;
        };
        covered.push(Covered { at, value });
    }

    // Oldest first, so the first and the last of them are the first and the most recent
    // object covered. The walk above is in unique-key order, and the sort is stable, so two
    // objects placed at the same instant keep that order.
    covered.sort_by_key(|object| object.at);

    // `ObjectCount` covers that many objects, counted from the most recent: a definition
    // over "the last three orders" is about the three most recent ones of the window.
    if let Some(count) = definition
        .conditions
        .as_ref()
        .and_then(|conditions| conditions.object_count)
    {
        let count = usize::try_from(count).unwrap_or_default();
        if covered.len() > count {
            covered.drain(..covered.len() - count);
        }
    }
    covered
}

/// The object type a definition aggregates over and the attribute of it that is aggregated:
/// the two halves of the first `{ObjectTypeName.AttributeName}` element its
/// `AttributeDetails` states, or `None` when it qualifies no attribute with an object type.
///
/// The expression is read first, because that is where the model documents the form; an
/// attribute item qualified with its object type names one the same way
/// ([`super::attribute_details_object_types`] resolves the same two halves to check the
/// object type a create names).
fn aggregated_attribute(definition: &StoredCalculatedAttribute) -> Option<(&str, &str)> {
    let details = &definition.attribute_details;
    let in_expression = details
        .expression
        .split('{')
        .skip(1)
        .filter_map(|element| element.split_once('}'))
        .filter_map(|(element, _)| qualified_attribute(element));
    let named = details
        .attributes
        .iter()
        .filter_map(|item| qualified_attribute(&item.name));
    in_expression.chain(named).next()
}

/// One `{ObjectTypeName.AttributeName}` element split into its two halves, or `None` when
/// the element qualifies no attribute with an object type.
fn qualified_attribute(element: &str) -> Option<(&str, &str)> {
    let (object_type_name, attribute_name) = element.split_once(MEMBER_SEPARATOR)?;
    (!object_type_name.is_empty() && !attribute_name.is_empty())
        .then_some((object_type_name, attribute_name))
}

/// Where the data of `attribute_name` sits inside an object ingested under
/// `object_type_name`.
///
/// The path is the object type field's own `Source`, resolved by the one definition the
/// INGEST reads a field with ([`super::attribute_source`]), so an aggregation reads an
/// attribute exactly where the write that stored it put it. A type declaring no field of
/// that name is read at the member the reference itself spells, which is the path
/// [`super::field_source`] resolves for a field reference nothing declares.
fn attribute_path(object_type: Option<&StoredObjectType>, attribute_name: &str) -> String {
    object_type
        .and_then(|object_type| attribute_source(object_type, attribute_name))
        .unwrap_or_else(|| attribute_name.to_string())
}

/// Whether `definition` includes `stored`, given when each came to exist.
///
/// An object ingested before the definition was created is historical data, included only
/// by a definition that asked for it; one ingested since is covered by every definition.
fn includes_history(definition: &StoredCalculatedAttribute, stored: &StoredProfileObject) -> bool {
    definition.use_historical_data == Some(true) || stored.created_at >= definition.created_at
}

/// The relative time period objects are included over, as two instants.
#[derive(Debug, Clone, Copy)]
struct Window {
    /// The earliest instant an included object may be placed at, or `None` for a period
    /// with no earliest instant.
    from: Option<SystemTime>,
    /// The latest instant an included object may be placed at, or `None` for a period with
    /// no latest instant.
    until: Option<SystemTime>,
}

impl Window {
    /// A period stating no bound at all: every object of the profile is within it.
    fn unbounded() -> Self {
        Self {
            from: None,
            until: None,
        }
    }

    /// Whether an object placed at `at` is within this period.
    fn covers(&self, at: SystemTime) -> bool {
        self.from.is_none_or(|from| at >= from) && self.until.is_none_or(|until| at <= until)
    }
}

/// The period `conditions` state, as `overrides` replace it.
///
/// `RangeOverride` is the whole period when the request carries one, because it "[o]verrides
/// the condition block within the original calculated attribute definition"; within the
/// definition's own `Range`, `ValueRange` wins over `Value` ("ValueRange overrides Value").
/// A `Value` of zero days states no period, so it bounds nothing: it is the value the model
/// defaults the member to, which a definition carrying a `Range` for its timestamp
/// configuration alone leaves it at.
fn window(
    conditions: Option<&Conditions>,
    overrides: Option<&ConditionOverrides>,
    now: SystemTime,
) -> Window {
    if let Some(range) = overrides.and_then(|overrides| overrides.range.as_ref()) {
        return days_before(range.start, range.end, now);
    }
    let Some(range) = conditions.and_then(|conditions| conditions.range.as_ref()) else {
        return Window::unbounded();
    };
    if let Some(value_range) = &range.value_range {
        return days_before(value_range.start, value_range.end, now);
    }
    match range.value.unwrap_or_default() {
        0 => Window::unbounded(),
        days => days_before(days, 0, now),
    }
}

/// The period starting `start` and ending `end` days from `now`.
///
/// "Use positive numbers to indicate that the endpoint is in the past, and negative numbers
/// to indicate it is in the future" (`ValueRange`), so a positive endpoint counts back from
/// `now` and a negative one counts forward. Days is the only unit either `Unit` or
/// `RangeUnit` declares, so the unit a request carries selects nothing further.
fn days_before(start: i32, end: i32, now: SystemTime) -> Window {
    Window {
        from: Some(shifted(now, start)),
        until: Some(shifted(now, end)),
    }
}

/// `now` moved `days` into the past (or, for a negative count, into the future).
fn shifted(now: SystemTime, days: i32) -> SystemTime {
    let span = Duration::from_secs(u64::from(days.unsigned_abs()) * SECONDS_PER_DAY);
    if days >= 0 {
        now.checked_sub(span).unwrap_or(SystemTime::UNIX_EPOCH)
    } else {
        now + span
    }
}

/// The instant an object is placed at: the timestamp its own data carries when the
/// definition says where to read one, and otherwise when the domain last ingested it.
///
/// `Range$TimestampSource` is "[a]n expression specifying the field in your JSON object from
/// which the date should be parsed ... `{ObjectTypeName.<Location of timestamp field in JSON
/// pointer format>}`", read with the same path walk every other field of an object is read
/// with. An object whose stated field holds nothing readable falls back to its ingest
/// instant, which is the only instant the service knows it by.
fn object_timestamp(
    conditions: Option<&Conditions>,
    object: &::serde_json::Value,
    stored: &StoredProfileObject,
) -> SystemTime {
    conditions
        .and_then(|conditions| conditions.range.as_ref())
        .and_then(|range| stated_timestamp(range, object))
        .unwrap_or(stored.last_updated_at)
}

/// The instant the field `range` names holds inside `object`.
fn stated_timestamp(range: &Range, object: &::serde_json::Value) -> Option<SystemTime> {
    let source = range.timestamp_source.as_deref()?.trim();
    let source = source
        .strip_prefix('{')
        .and_then(|source| source.strip_suffix('}'))
        .unwrap_or(source);
    let carried = source_value(object, source)?;
    parsed_instant(&carried, range.timestamp_format.as_deref())
}

/// The instant a timestamp field's text reads as, in the format the definition states.
///
/// `Range$TimestampFormat` "should be one of EPOCHMILLI (for Unix epoch timestamps with
/// second/millisecond level precision) or ISO_8601 (following ISO_8601 format with
/// second/millisecond level precision, with an optional offset of Z or in the format HH:MM
/// or HHMM.)". A definition stating neither is read as whichever the text itself is, so a
/// field holding a number is an epoch instant and one holding a date is a calendar instant.
fn parsed_instant(carried: &str, format: Option<&str>) -> Option<SystemTime> {
    let carried = carried.trim();
    if format == Some(TIMESTAMP_FORMAT_EPOCHMILLI) || format.is_none() {
        if let Ok(millis) = carried.parse::<i64>() {
            return u64::try_from(millis)
                .ok()
                .map(|millis| SystemTime::UNIX_EPOCH + Duration::from_millis(millis));
        }
        if format == Some(TIMESTAMP_FORMAT_EPOCHMILLI) {
            return None;
        }
    }
    // The calendar reading, by the maintained calendar crate: a full instant with an
    // offset, one without, or a date on its own.
    let parsed = ::chrono::DateTime::parse_from_rfc3339(carried)
        .ok()
        .or_else(|| {
            ::chrono::DateTime::parse_from_str(carried, "%Y-%m-%dT%H:%M:%S%.f%#z").ok()
        })
        .map(|instant| instant.timestamp_millis())
        .or_else(|| {
            ::chrono::NaiveDateTime::parse_from_str(carried, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|naive| naive.and_utc().timestamp_millis())
        })
        .or_else(|| {
            ::chrono::NaiveDate::parse_from_str(carried, "%Y-%m-%d")
                .ok()
                .map(|date| date.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc().timestamp_millis())
        })?;
    u64::try_from(parsed)
        .ok()
        .map(|millis| SystemTime::UNIX_EPOCH + Duration::from_millis(millis))
}

/// Whether `filter` admits `object` — "[d]efine[s] whether to include or exclude objects for
/// Calculated Attributed calculation that fit the filter groups criteria".
///
/// One condition per attribute a `FilterDimension` mentions, each on what the object carries
/// at that attribute's own source path, combined within a group by its `Type` ("[t]he type
/// of logical relationship between the dimensions of the Filter group") and across the
/// groups by `Filter$Include` — the same three options, read the same way, as every other
/// place this service combines criteria ([`super::segment_membership`]). A definition
/// stating no filter admits every object.
fn filter_admits(
    filter: Option<&Filter>,
    object_type: Option<&StoredObjectType>,
    object: &::serde_json::Value,
) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    let groups: Vec<bool> = filter
        .groups
        .iter()
        .map(|group| {
            let dimensions: Vec<bool> = group
                .dimensions
                .iter()
                .flat_map(|dimension| dimension.attributes.iter())
                .map(|(attribute_name, dimension)| {
                    let source = attribute_path(object_type, attribute_name);
                    let carried = source_value(object, &source);
                    attribute_condition(
                        &dimension.dimension_type,
                        &dimension.values,
                        carried.as_deref(),
                    )
                })
                .collect();
            combined(&group.r#type, &dimensions)
        })
        .collect();
    combined(&filter.include, &groups)
}

/// The aggregate `statistic` computes over the objects covered, or `None` when it says
/// nothing about them — an aggregation of an attribute over no object at all, or over
/// objects none of whose values is a number where the aggregation is arithmetic.
///
/// `COUNT` is the one aggregation of an empty set that has an answer: no object covered is
/// a count of none.
fn aggregate(statistic: &str, covered: &[Covered]) -> Option<String> {
    let numbers = || -> Vec<f64> {
        covered
            .iter()
            .filter_map(|object| number(&object.value))
            .collect()
    };
    match statistic {
        COUNT => Some(covered.len().to_string()),
        SUM => sum(&numbers()).map(number_text),
        MINIMUM => extreme(&numbers(), true).map(number_text),
        MAXIMUM => extreme(&numbers(), false).map(number_text),
        AVERAGE => {
            let numbers = numbers();
            sum(&numbers).map(|total| number_text(total / numbers.len() as f64))
        }
        FIRST_OCCURRENCE => covered.first().map(|object| object.value.clone()),
        LAST_OCCURRENCE => covered.last().map(|object| object.value.clone()),
        MAX_OCCURRENCE => most_frequent(covered),
        RECENT_OCCURRENCES => recent_occurrences(covered),
        // Every modelled `Statistic` is answered above, and a value outside the enum cannot
        // reach a stored definition: the boundary refuses one before a handler runs.
        _ => None,
    }
}

/// The total of the numbers covered, or `None` when none of the objects carries one.
fn sum(numbers: &[f64]) -> Option<f64> {
    (!numbers.is_empty()).then(|| numbers.iter().sum())
}

/// The smallest or the largest of the numbers covered.
fn extreme(numbers: &[f64], smallest: bool) -> Option<f64> {
    numbers
        .iter()
        .copied()
        .reduce(|left, right| {
            if (right < left) == smallest {
                right
            } else {
                left
            }
        })
}

/// The value the attribute takes most often over the objects covered.
///
/// A value carried by as many objects as another is reported when it is the more recent of
/// the two, so the answer is the standing the profile's most recent data supports.
fn most_frequent(covered: &[Covered]) -> Option<String> {
    let mut seen: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (position, object) in covered.iter().enumerate() {
        let entry = seen.entry(object.value.as_str()).or_insert((0, position));
        entry.0 += 1;
        entry.1 = position;
    }
    seen.into_iter()
        .max_by_key(|(_, counted)| *counted)
        .map(|(value, _)| value.to_string())
}

/// The attribute of each object covered, most recent first.
///
/// The aggregation reports SEVERAL values through one `string1To255` member, so they travel
/// as the one self-describing form a list of values is written in — a JSON array, the same
/// form a multi-valued attribute of a profile is read from ([`super::segment_membership`]) —
/// and as many of the most recent ones as that member's length admits. The most recent value
/// is always reported, so a profile whose newest value alone is longer than that is answered
/// with its value rather than with an empty list.
fn recent_occurrences(covered: &[Covered]) -> Option<String> {
    let mut recent = covered.iter().rev();
    let mut values: Vec<&str> = vec![recent.next()?.value.as_str()];
    for object in recent {
        values.push(object.value.as_str());
        if rendered_list(&values).len() > MAX_VALUE_LENGTH {
            values.pop();
            break;
        }
    }
    Some(rendered_list(&values))
}

/// `values` as the JSON array a list of them is reported through.
fn rendered_list(values: &[&str]) -> String {
    ::serde_json::Value::Array(
        values
            .iter()
            .map(|value| ::serde_json::Value::String((*value).to_string()))
            .collect(),
    )
    .to_string()
}

/// A number as the text a value carries: a whole number is written without a fractional
/// part, so a total of whole amounts reads as one.
fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        format!("{number}")
    }
}

/// The threshold a definition states, as the relation and the value it is stated against.
fn threshold(conditions: Option<&Conditions>) -> Option<(&str, &str)> {
    let threshold = conditions?.threshold.as_ref()?;
    Some((
        threshold.operator.as_str(),
        threshold.value.as_str(),
    ))
}

/// Whether `aggregate` stands in the relation `operator` to `bound`, as the text of the
/// boolean that answer is.
///
/// The two sides are compared as NUMBERS when both read as numbers and as text otherwise,
/// because an object's attribute is stored as text whatever it holds — the same reading
/// every other comparison of this service makes ([`super::segment_membership`]).
fn stands(aggregate: &str, operator: &str, bound: &str) -> String {
    let order = match (number(aggregate), number(bound)) {
        (Some(left), Some(right)) => left.partial_cmp(&right),
        _ => Some(aggregate.cmp(bound)),
    };
    let holds = match operator {
        EQUAL_TO => order == Some(::std::cmp::Ordering::Equal),
        NOT_EQUAL_TO => order != Some(::std::cmp::Ordering::Equal),
        GREATER_THAN => order == Some(::std::cmp::Ordering::Greater),
        LESS_THAN => order == Some(::std::cmp::Ordering::Less),
        // Every modelled `Operator` is answered above; a value outside the enum cannot reach
        // a stored definition.
        _ => false,
    };
    holds.to_string()
}
