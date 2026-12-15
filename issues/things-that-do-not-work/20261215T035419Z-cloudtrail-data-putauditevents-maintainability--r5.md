Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: c20302eac7d409c6401e3a552ae751c8cf9082b7

# The three MemberType::Document rows of AUDIT_EVENT_SCHEMA can never yield a verdict, leaving the Document variant and its description arm dead

_Filed: 2026-12-15T03:54:19Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c20302eac7d409c6401e3a552ae751c8cf9082b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`verdict` decides an event's content against `AUDIT_EVENT_SCHEMA`, a table whose rows each pair a payload path with a JSON type and a `required` flag. Three of those rows — `requestParameters`, `responseElements` and `additionalEventData` — are declared `member_type: MemberType::Document, required: false`, and `MemberType::Document` is the one variant whose `admits` returns `true` for every value. The loop over the table has exactly two branches: the `None` branch acts only `if member.required`, and the `Some(value)` branch acts only `if !member.member_type.admits(value)`. For a row that is both non-required and of a type that admits everything, BOTH branches are unconditional no-ops, so those three rows cannot contribute to any verdict the handler reaches: the same "this member is free-form and optional" rule is written twice over, once as `required: false` and once as `Document => true`.

The consequence is a dead arm of the type's own rendering: `MemberType::description()` returns `"a JSON value"` for `Document`, which can only ever be reached through `member_type_message`, which is only called from the `Some(value)` branch that `Document` can never enter. So the crate carries an unreachable refusal sentence (`eventData carries <path>, which is not a JSON value.`) for a refusal it cannot state.

This is the same shape of defect as the already-fixed `20261207T034656Z-cloudtrail-data-putauditevents-maintainability--r4` ("The `version` requirement is encoded twice in `verdict`, leaving the AUDIT_EVENT_SCHEMA entry for it dead"), which was resolved by deleting the dead table entry: the table is documented to hold "exactly the members whose absence or type is reported per event", and these three are not among them. Removing the three rows, the `Document` variant and its two match arms changes no response and no existing test — the free-form members stay accepted exactly as they are today, because nothing was ever deciding them.

## Evidence

The table rows that decide nothing — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:425-439:
```
    SchemaMember {
        path: "requestParameters",
        member_type: MemberType::Document,
        required: false,
    },
    SchemaMember {
        path: "responseElements",
        member_type: MemberType::Document,
        required: false,
    },
    SchemaMember {
        path: "additionalEventData",
        member_type: MemberType::Document,
        required: false,
    },
```

The variant whose own comment states it refuses nothing — put_audit_events.rs:302-304:
```
    /// Any JSON value: the schema's free-form members carry whatever the event source
    /// put in them, so nothing about their shape can be refused.
    Document,
```
and the predicate that makes it so — put_audit_events.rs:309-315:
```
    fn admits(self, value: &serde_json::Value) -> bool {
        match self {
            Self::Text => value.is_string(),
            Self::Object => value.is_object(),
            Self::Document => true,
        }
    }
```

The loop whose two branches are therefore both no-ops for those rows — put_audit_events.rs:563-582:
```
    for member in AUDIT_EVENT_SCHEMA {
        match member_at(&payload, member.path) {
            None => {
                if member.required {
                    return Verdict::Failed(
                        "FieldNotFound",
                        field_not_found_message(member.path),
                    );
                }
            }
            Some(value) => {
                if !member.member_type.admits(value) {
                    return Verdict::Failed(
                        "InvalidData",
                        member_type_message(member.path, member.member_type),
                    );
                }
            }
        }
    }
```

The rendering arm that is consequently unreachable — put_audit_events.rs:318-324:
```
    fn description(self) -> &'static str {
        match self {
            Self::Text => "a JSON string",
            Self::Object => "a JSON object",
            Self::Document => "a JSON value",
        }
    }
```
reached only from put_audit_events.rs:477-482 `fn member_type_message(path: &str, member_type: MemberType)`, called only from the `Some(value)` branch above.

The table's own contract, which those three rows do not meet — put_audit_events.rs:350-353:
```
/// The member naming the SCHEMA itself ([`SCHEMA_VERSION_MEMBER`]) is NOT among these: it
/// is decided once, before any content is read, as the whole call's refusal (see
/// [`verdict`]), so this table holds exactly the members whose absence or type is reported
/// per event.
```

Test coverage that stays unchanged: services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/tests/all/put_audit_events.rs:1365-1389 — `audit_event_content_decides_each_event` has rows `"every member the schema states"` (carrying `"requestParameters": { "tenant": "t-7" }`, `"responseElements": { "accepted": [1, 2, 3] }`, `"additionalEventData": { "channel": "web" }`) and `"a free-form member carrying a scalar"` (`"additionalEventData": "signed in from the app"`), both expecting `None` (ingested). Every `Some((code, member))` row of that table names a `Text` or `Object` member; no row expects a verdict from a `Document` member, so no assertion moves.

## Steps to Reproduce

1. Read services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:425-439 — `requestParameters`, `responseElements` and `additionalEventData` are each `member_type: MemberType::Document, required: false`.
2. Read put_audit_events.rs:309-315 — `MemberType::Document::admits` returns `true` for every `serde_json::Value`.
3. Read the loop at put_audit_events.rs:563-582 — the `None` arm fires only `if member.required` and the `Some(value)` arm only `if !member.member_type.admits(value)`; for a non-required `Document` row neither condition can hold, so the row contributes no `Verdict`.
4. Conclude that `MemberType::description()`'s `Self::Document => "a JSON value"` arm (put_audit_events.rs:322) and the `member_type_message` sentence it builds (put_audit_events.rs:477-482) are unreachable, since `member_type_message` is called only from the `Some(value)` branch a `Document` row can never enter.
5. Compare with the already-fixed issues/things-that-now-work/20261207T034656Z-cloudtrail-data-putauditevents-maintainability--r4.md, which removed the dead `version` row from the same table for the same reason, and with the table's own contract at put_audit_events.rs:350-353 ("this table holds exactly the members whose absence or type is reported per event").
6. Run `cargo test -p service-com-amazonaws-cloudtraildata-cloudtraildataservice` before and after deleting the three rows, the `Document` variant and its two match arms: `audit_event_content_decides_each_event` (tests/all/put_audit_events.rs:1356) and every other test pass identically, because the free-form members were never decided.
