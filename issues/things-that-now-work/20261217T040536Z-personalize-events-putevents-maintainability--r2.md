Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb

# The six reserved property keywords are written out a second and third time in the two event-stream exempt-column lists instead of being composed from RESERVED_PROPERTY_KEYS

_Filed: 2026-12-17T04:05:36Z_
_Operation: PutEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the set of keys Amazon Personalize reserves in an event's `properties` map ONCE, as `crate::state::RESERVED_PROPERTY_KEYS`, and `parse_properties` refuses any properties key naming one of them. The SAME six names are then written out verbatim a second time in `StoredEvent::COLUMNS_FILLED_OUTSIDE_PROPERTIES` and a third time in `StoredActionInteraction::COLUMNS_FILLED_OUTSIDE_PROPERTIES`, even though the trait doc immediately above those constants defines their contents as "the six keywords `Event$properties` / `ActionInteraction$properties` reserve ([`super::RESERVED_PROPERTY_KEYS`], reserved precisely because the record carries those fields as its own members) plus the remaining members of the record's own shape". So one rule — which names are reserved — is implemented three times in this crate's own code, and the three copies must stay in lockstep for the two halves of the rule to agree: `parse_properties` forbids a properties key naming a reserved name, while `validate_properties` exempts from the required-value rule only a column named by an entry of the per-stream list. If the reserved set is ever edited in `state.rs`, the two exempt lists silently stop matching it, and a dataset column named after the newly reserved keyword becomes required of a `properties` map that is simultaneously forbidden to carry a key for it — every record of that dataset group is then refused `InvalidInputException` (400) `Schema validation failed with <column>: missing required attribute`. That is exactly the failure mode the two already-open exempt-list issues (PutEvents/metricAttribution, PutActionInteractions/eventId) describe, reached by drift instead of by omission. This is the duplication only; it asks for no behavioural change: composing the six from `RESERVED_PROPERTY_KEYS` and keeping each stream's own extra members (`itemId`, `eventValue` for the item-interaction stream, `actionId` for the action-interaction stream) yields the identical sets, and `filled_from_the_records_own_members` tests membership with `.any`, so order is irrelevant and every response and every existing test stays unchanged. `operation` is `PutEvents` because its handler is the first that reaches this code (`crate::state::ingest_event_stream_records`, put_events.rs:224).

## Evidence

The single source of truth — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:120-134:
```
/// The keys Amazon Personalize reserves in an event's `properties` map, documented
/// case-insensitively on both `Event$properties` and `ActionInteraction$properties`
/// ("The following can't be included as a keyword for properties (case insensitive)":
/// `smithy_query(query="doc", shape="Event", member="properties")`).
///
/// Item, user and action metadata (`PutItems` / `PutUsers` / `PutActions`) document NO
/// reserved keys, so the rule is applied to the two event streams only.
pub const RESERVED_PROPERTY_KEYS: [&str; 6] = [
    "userId",
    "sessionId",
    "eventType",
    "timestamp",
    "recommendationId",
    "impression",
];
```

The declaration that says the per-stream lists ARE those six plus the record's own members — src/state/event_stream.rs:171-182:
```
    /// The columns of that dataset this stream's records state OUTSIDE their `properties`
    /// map — each written as a properties key would spell the column, which is the form
    /// [`super::names_same_field`] matches a schema field by.
    ///
    /// Amazon Personalize fills these from the members the record and the call that
    /// carried it write them in, so no properties map is asked for them
    /// ([`validate_properties`]); every other column of the dataset can only come from the
    /// properties map. They are the six keywords `Event$properties` /
    /// `ActionInteraction$properties` reserve ([`super::RESERVED_PROPERTY_KEYS`], reserved
    /// precisely because the record carries those fields as its own members) plus the
    /// remaining members of the record's own shape.
    const COLUMNS_FILLED_OUTSIDE_PROPERTIES: &'static [&'static str];
```

Copy two — src/state/event_stream.rs:204-213:
```
    const COLUMNS_FILLED_OUTSIDE_PROPERTIES: &'static [&'static str] = &[
        "userId",
        "sessionId",
        "eventType",
        "timestamp",
        "itemId",
        "eventValue",
        "recommendationId",
        "impression",
    ];
```

Copy three — src/state/event_stream.rs:234-242:
```
    const COLUMNS_FILLED_OUTSIDE_PROPERTIES: &'static [&'static str] = &[
        "actionId",
        "userId",
        "sessionId",
        "eventType",
        "timestamp",
        "recommendationId",
        "impression",
    ];
```

The two consumers that must agree — src/state.rs:164-169 (the forbidding half):
```
pub fn reserved_property_key(key: &str) -> Option<&'static str> {
    RESERVED_PROPERTY_KEYS
        .into_iter()
        .find(|reserved| names_same_field(reserved, key))
}
```
and src/state/schema.rs:322-323 / 379-383 (the exempting half):
```
        let requires_a_value = !column.admits_null()
            && !filled_from_the_records_own_members(filled_outside_properties, &column.name);
```
```
fn filled_from_the_records_own_members(filled_outside_properties: &[&str], name: &str) -> bool {
    filled_outside_properties
        .iter()
        .any(|member| names_same_field(member, name))
}
```

The crate states the anti-duplication principle it breaks here — src/state.rs:9-14:
```
//! rules the five handlers share — the registry lookups, the `properties` JSON rule, the
//! server-generated event id and the whole ingestion pass of each kind of put
//! ([`put_metadata_records`] for the three metadata puts,
//! [`ingest_event_stream_records`] for the two event streams) — so the operation files
//! agree on one implementation of each instead of carrying five copies that can drift
//! apart.
```

Tests that pin both halves and would keep passing unchanged after composing the lists: `a_reserved_properties_keyword_is_refused_with_the_documented_sentence` (tests/all/ingestion.rs:2730), `a_reserved_properties_keyword_is_reserved_in_every_spelling_of_its_field` (tests/all/ingestion.rs:3180), `a_column_named_like_an_event_keyword_is_judged_like_any_other_column` (tests/all/ingestion.rs:4202), and `the columns an event-stream record states in its OWN MEMBERS ... a record carrying no `properties` at all is ingested` (src/state/event_stream/properties_follow_the_schema.rs:555-559), which declares `USER_ID, SESSION_ID, EVENT_TYPE, TIMESTAMP, ITEM_ID, EVENT_VALUE, RECOMMENDATION_ID, IMPRESSION` required and asserts 200.

## Steps to Reproduce

1. Read `RESERVED_PROPERTY_KEYS` at services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:127-134 — the six reserved keyword names, stated once.
2. Read `StoredEvent::COLUMNS_FILLED_OUTSIDE_PROPERTIES` at src/state/event_stream.rs:204-213 and `StoredActionInteraction::COLUMNS_FILLED_OUTSIDE_PROPERTIES` at src/state/event_stream.rs:234-242 — each repeats all six of those names literally, although the trait doc at src/state/event_stream.rs:176-182 declares the constant to BE `RESERVED_PROPERTY_KEYS` plus the record's remaining members.
3. Add a seventh name to `RESERVED_PROPERTY_KEYS` (the only place the reserved rule is supposed to live) and rebuild: neither exempt list changes, so `parse_properties` now refuses a properties key naming it while `validate_properties` still asks the properties map for a schema column of that name — every PutEvents/PutActionInteractions record into a dataset group whose schema declares that column with a non-null Avro type is refused 400 `Schema validation failed with <column>: missing required attribute` and the stream stores nothing.
4. Compose both lists from `RESERVED_PROPERTY_KEYS` plus each stream's own extra members (`itemId`, `eventValue`; `actionId`) and re-run the suite: the sets are element-identical and membership is tested with `.any` (src/state/schema.rs:379-383), so every response and every test above is unchanged.
