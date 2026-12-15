Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 945950c7188f571231d1aca18016b65c3f061a00

# The blank-value predicate is written twice: voice_events::named re-implements member_form::is_non_empty_string

_Filed: 2026-12-15T07:58:36Z_
_Operation: SendVoiceMessage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `945950c7188f571231d1aca18016b65c3f061a00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states each rule once and says so: `ops/types/member_form.rs` declares itself "the single home of one predicate per shape" for the form a value must take, and `is_non_empty_string` is that predicate for a value that carries no content (whitespace alone counts as empty). The publication module `state/voice_events.rs` needs exactly the same decision when it asks whether a destination member names a resource at all, and instead of calling that predicate it writes the identical computation out a second time in its private `named` helper — `value.filter(|named| !named.trim().is_empty())`, which is literally `value.filter(|v| is_non_empty_string(v))`.

The two copies can drift: a change to what this crate counts as a blank value (for example treating a non-ASCII whitespace character differently) would be applied in `member_form` and silently missed in `voice_events`, so a value the service refuses as blank on the way IN could still be read as naming a topic, stream or log group on the way OUT. `voice_events` already names that predicate as the authority in its own documentation (`voice_events.rs:175-176` cites `ops::types::member_form::is_non_empty_string` for the form `NonEmptyString` admits), so the module agrees where the rule lives while not calling it.

Fix: have `named` delegate to `crate::ops::types::member_form::is_non_empty_string` (or hoist that one predicate so both sides reach it). Every response and every existing test stays byte-for-byte identical — the predicate is the same function.

## Evidence

The rule, stated once and claimed as the single home — `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/member_form.rs:9-12`:
```
//! admits belongs to THE SHAPE, so it is the same for every member targeting it, whichever
//! operation that member belongs to: this module is the single home of one predicate per
//! shape, so two operations cannot admit different values for one shape
```
and `member_form.rs:51-57`:
```
/// Whether `value` is a non-empty string: the form `NonEmptyString` states.
///
/// A value of whitespace alone carries no content, so it is as empty as the empty string —
/// the shape admits neither.
pub fn is_non_empty_string(value: &str) -> bool {
    !value.trim().is_empty()
}
```

The second copy — `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:529-533`:
```
/// The value a destination member names, or `None` when it names nothing: every member of the
/// three destination shapes is optional, and a blank value names no resource either.
fn named(value: Option<&str>) -> Option<&str> {
    value.filter(|named| !named.trim().is_empty())
}
```

The same module already points at the first copy as the authority on that form — `voice_events.rs:175-177`:
```
/// `DestinationPhoneNumber` targets `NonEmptyString`, whose form admits a value whose content is
/// surrounded by whitespace (`ops::types::member_form::is_non_empty_string`) and which is stored
/// exactly as sent
```

`grep -n 'trim()' src/` finds exactly these two sites (`member_form.rs:56`, `voice_events.rs:532`), so the duplication is the whole of it.

Test coverage that must stay green and unchanged: `member_form.rs:123-140` `the_non_empty_form_admits_only_a_value_carrying_content` (covers `""`, space, tab, newline, mixed whitespace, padded content) and `tests/all/voice_event_publication.rs:467-476` the `"named-nothing"` destination row (`SnsDestination: {}`, `KinesisFirehoseDestination: {}`, `CloudWatchLogsDestination: {}`), plus `tests/all/voice_event_country_reading.rs` for the padded-number reading.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/member_form.rs:55-57` and read `is_non_empty_string`: `!value.trim().is_empty()`, documented as this crate's single home of that form.
2. Open `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:531-533` and read `named`: `value.filter(|named| !named.trim().is_empty())` — the same computation, written a second time.
3. Note `voice_events.rs:175-177` cites `ops::types::member_form::is_non_empty_string` as the authority for that very form, so the module names the helper it does not call.
4. Run `grep -n 'trim()' services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src -r`: the only two hits are those two sites, confirming one rule in two copies that can drift.
