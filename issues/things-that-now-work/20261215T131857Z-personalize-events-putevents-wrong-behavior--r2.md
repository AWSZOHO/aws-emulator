Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 4019bd7df378585ce685fb0c33f7097a5d594e2a

# The item-interaction stream's exempt-column list omits the record's own metricAttribution member, so a schema declaring that column required refuses every PutEvents record

_Filed: 2026-12-15T13:18:57Z_
_Operation: PutEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4019bd7df378585ce685fb0c33f7097a5d594e2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::ingest_event_stream_records` validates every event's `properties` against the columns of the Item interactions dataset of the tracker's dataset group, and exempts from the required-value rule exactly the columns the record states in its OWN members — the list `StoredEvent::COLUMNS_FILLED_OUTSIDE_PROPERTIES`.

The trait that declares that list defines its contents as "the six keywords `Event$properties` / `ActionInteraction$properties` reserve ... plus the remaining members of the record's own shape". `Event` has one more member the list leaves out: `metricAttribution` (whose single member is `eventAttributionSource`). `PutEvents` DOES read that member off the request and persists it (`put_events.rs:246-250` into `StoredEvent::metric_attribution`), so the record states that column outside its `properties` map exactly the way it states `itemId` or `eventValue` — yet the column is not exempt.

Consequence: if the group's Item interactions schema declares a column named after that member in either spelling (`METRIC_ATTRIBUTION` / `metricAttribution`, or the nested `EVENT_ATTRIBUTION_SOURCE` / `eventAttributionSource`) with a bare Avro type name (which admits no null), `validate_properties` asks the properties map for it, finds no key naming it, and refuses the batch with `InvalidInputException` (400) `Schema validation failed with <column>: missing required attribute` — even for an event that sends `metricAttribution` and nothing is wrong with it. Every `PutEvents` call into such a dataset group is refused and the stream stores nothing, while the same event into a group whose schema omits that column is ingested with the attribution persisted.

The sibling exemptions make the inconsistency plain: `itemId`, `eventValue`, `recommendationId` and `impression` are all OPTIONAL members of `Event` and are each exempt (and pinned as exempt by a test), while `metricAttribution` — also an optional member, also persisted — is not.

## Evidence

The rule the list is declared under — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state/event_stream.rs:176-182:
```
    /// Amazon Personalize fills these from the members the record and the call that
    /// carried it write them in, so no properties map is asked for them
    /// ([`validate_properties`]); every other column of the dataset can only come from the
    /// properties map. They are the six keywords `Event$properties` /
    /// `ActionInteraction$properties` reserve ([`super::RESERVED_PROPERTY_KEYS`], reserved
    /// precisely because the record carries those fields as its own members) plus the
    /// remaining members of the record's own shape.
```
The list as implemented for the item-interaction stream — event_stream.rs:204-213:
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
— `metricAttribution` (and the `eventAttributionSource` it carries) appears in neither spelling.

The handler does state that column in the record's own member — src/ops/put_events.rs:246-250:
```
                metric_attribution: event.metric_attribution.as_ref().map(|attribution| {
                    crate::state::StoredMetricAttribution {
                        event_attribution_source: attribution.event_attribution_source.clone(),
                    }
                }),
```
and the store keeps it — src/state.rs:268: `pub metric_attribution: Option<StoredMetricAttribution>,` (its one member documented at src/state.rs:233 as `/// `eventAttributionSource``).

The refusal mechanism — src/state/schema.rs:322-331:
```
        let requires_a_value = !column.admits_null()
            && !filled_from_the_records_own_members(filled_outside_properties, &column.name);
        let values = property_values(properties, &column.name);
        if values.is_empty() {
            // The record carries no key naming the column: having no value at all is a
            // value the column has to admit.
            if requires_a_value {
                return Err(missing_required_attribute_message(&column.name));
            }
```
and `filled_from_the_records_own_members` matches only by name against the list above (schema.rs:379-383).

The model carries the member on `Event` (`smithy_query(query="shape", shape="Event")`): `"metricAttribution": {"target": "MetricAttribution", "doc": "Contains information about the metric attribution associated with an event."}`, whose member doc is "The source of the event, such as a third party." (`smithy_query(query="doc", shape="MetricAttribution", member="eventAttributionSource")`).

Test coverage leaves it unpinned: `the_columns_a_record_states_in_its_own_members_are_asked_of_no_properties_map` (src/state/event_stream/properties_follow_the_schema.rs:559-589) declares required columns `USER_ID, SESSION_ID, EVENT_TYPE, TIMESTAMP, ITEM_ID, EVENT_VALUE, RECOMMENDATION_ID, IMPRESSION` and asserts the record carrying no `properties` is answered 200 — no row declares a metric-attribution column, and no test in the crate sends one (the only places `metricAttribution` appears in tests are tests/all/ingestion.rs:1284/1352-1357, which assert it is STORED, and tests/all/constraint_refusal_messages.rs:490-504).

## Steps to Reproduce

1. Seed the store as the control plane would, the way src/state/event_stream/properties_follow_the_schema.rs does: register the dataset `arn:aws:personalize:us-east-1:123456789012:dataset/demo/INTERACTIONS` with the schema `{"type":"record","name":"Interactions","namespace":"com.amazonaws.personalize.schema","fields":[{"name":"USER_ID","type":"string"},{"name":"ITEM_ID","type":"string"},{"name":"TIMESTAMP","type":"long"},{"name":"EVENT_TYPE","type":"string"},{"name":"EVENT_ATTRIBUTION_SOURCE","type":"string"}],"version":"1.0"}`.
2. Register a tracker in the same group: `register_event_tracker("tracker-1", Some("arn:aws:personalize:us-east-1:123456789012:dataset-group/demo".to_string()))`.
3. POST /events with `{"trackingId":"tracker-1","sessionId":"session-1","eventList":[{"eventType":"click","sentAt":1764000000,"itemId":"item-1","metricAttribution":{"eventAttributionSource":"thirdPartySite"}}]}`.
4. Observe HTTP 400 `InvalidInputException` with `Schema validation failed with eventattributionsource: missing required attribute`, and `state.event_trackers["tracker-1"].events` empty — although the request states the attribution source in the member the handler persists at put_events.rs:246.
5. Compare with the same schema where `EVENT_ATTRIBUTION_SOURCE` is replaced by `ITEM_ID`/`EVENT_VALUE`/`RECOMMENDATION_ID` (all equally optional members of `Event`, all in COLUMNS_FILLED_OUTSIDE_PROPERTIES): the identical record carrying no `properties` is answered 200 and ingested, as properties_follow_the_schema.rs:559 asserts.
