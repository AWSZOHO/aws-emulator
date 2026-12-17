Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# A value posted in ValueAsString for a feature the group declares with a CollectionType is accepted, though the crate states the member rule as symmetric

_Filed: 2026-12-17T03:17:52Z_
_Operation: PutRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every write of this data plane holds a posted record against the "which value member does this feature's value belong in" rule through one helper, `record_schema::scalar_member_refusal_declared`. That helper implements only ONE direction of the rule: it refuses a value that is NOT in `ValueAsString` when the group declares the feature as holding one value. The converse — a value in `ValueAsString` (or in NEITHER member) for a feature the group declares WITH a `CollectionType` — is not held against anything and is accepted.

Consequences, all reachable with input the model allows:

* `PutRecord` (and, through the same `prepare_record`, each `BatchWriteRecord` entry, and `UpdateRecord` through its own direct call to `scalar_member_refusal`) answers 200 and stores a List/Set/Vector-typed feature as a single scalar string. `GetRecord`/`BatchGetRecord` then serve that column back as `ValueAsString`, so one declared collection column is served in two incompatible shapes depending on how it was written.
* The replicated offline-store Parquet row holds the bare string for that column, where the same column written correctly holds the JSON array the module documents — so the offline column's values are not even self-consistent across two writes of the same feature group.
* A `FeatureValue` naming a collection feature with neither value member is stored as a feature with no value at all, while the same shape for a scalar feature is refused (`value_as_string_required`'s own doc names "in `ValueAsStringList`, or in neither value member" as the refused class).

The schema index the check would need is already built and already consulted one line away (`scalar_feature` reads `declared.collection_type.is_none()`), and `undefined_feature_refusal` has already guaranteed every posted name is a feature the group declares, so the group's `CollectionType` for every posted feature is in hand at the point of the check.

## Evidence

The crate states the rule symmetrically, then implements half of it.

Crate doc (`src/state/record_schema.rs:307-316`), on the helper every write uses:
```
/// The refusal a write answers for a feature the group declares as holding ONE value whose
/// value the request states anywhere but in `ValueAsString` ...
/// Read by every write of this data plane, whole-record or partial: the member a value
/// belongs in is a property of the FEATURE, so a value in the wrong one is refused the same
/// way whichever call states it.
```
and the module header (`src/state/record_schema.rs:24-26`):
```
//! * a value stated in the wrong one of a `FeatureValue`'s two value members
//!   ([`value_as_string_required`]): `ValueAsString` is "used when your CollectionType is
//!   None".
```

The code under it (`src/state/record_schema.rs:326-337`) fires only when the feature is SCALAR:
```rust
fn scalar_member_refusal_declared(... ) -> Option<String> {
    held.iter()
        .find(|posted| {
            posted.value_as_string.is_none()
                && scalar_feature(definition, declared, &posted.feature_name)
        })
        .map(|posted| value_as_string_required(&posted.feature_name))
}
```
with (`src/state/record_schema.rs:349-362`):
```rust
    declared
        .get(feature_name)
        .is_some_and(|declared| declared.collection_type.is_none())
```
so a posted feature whose `collection_type` is `Some("List")` is never examined, whichever member carries its value.

The model's two members are documented symmetrically — `smithy_query(query="doc", shape="FeatureValue", member="ValueAsStringList")`: "The list of values in string format associated with a feature. Used when your `CollectionType` is a `List`, `Set`, or `Vector`." against `FeatureValue$ValueAsString`: "The value in string format associated with a feature. Used when your `CollectionType` is `None`." The crate quotes the second sentence as its rule and never reads the first.

The offline inconsistency this produces (`src/state/offline_store.rs:96-98` and `:113-119`):
```
/// A `ValueAsStringList` — what a collection-typed feature carries — is held as the
/// JSON array of its values, so a list column keeps every value it was written with and
/// one element is distinguishable from a list of one.
```
```rust
let value = match (&feature.value_as_string, &feature.value_as_string_list) {
    (Some(value), _) => value.clone(),
    (None, Some(values)) => ::serde_json::to_string(values).unwrap_or_default(),
    (None, None) => String::new(),
};
```

Call chain reaching the one-sided check: `src/ops/put_record.rs:258-264` (`crate::state::prepare_record`) -> `src/state.rs:655` (`record_schema::whole_record_refusal`) -> `src/state/record_schema.rs:304`. `src/ops/update_record.rs:347` calls `scalar_member_refusal` directly.

Test coverage: `tests/all/batch_write_record_schema_validation.rs:13-15` declares the rule only in the scalar direction ("so is a value stated anywhere but in `ValueAsString` for a feature the group declares with no `CollectionType`"), and its feature group declares the collection features `collection("tags", "String", "List")` and `collection("counts", "Integral", "Set")` (lines 86-87) but no row ever posts either of them through `ValueAsString` — the accepted-control table only posts them as lists (`list_feature("tags", &["solo"])`, `list_feature("counts", &[])`, lines 617-627). So nothing pins the accepted behaviour.

## Steps to Reproduce

1. Register a feature group through the shared directory with `FeatureDefinitions` containing a collection feature, e.g. `collection("tags", "String", "List")`, as `tests/all/batch_write_record_schema_validation.rs:86` does.
2. `PUT /FeatureGroup/orders` with `Record` = `[{"FeatureName":"sku","ValueAsString":"A1"}, {"FeatureName":"placed","ValueAsString":"2035-01-01T00:00:00Z"}, {"FeatureName":"tags","ValueAsString":"solo"}]` — a scalar value for the List-typed feature.
3. Observe HTTP 200: no refusal is produced, because `scalar_member_refusal_declared` only inspects features whose `collection_type` is `None`.
4. `GET /FeatureGroup/orders?RecordIdentifierValueAsString=A1` and observe `tags` served back as `ValueAsString`, not `ValueAsStringList`.
5. Repeat with `{"FeatureName":"tags"}` (neither value member) and observe the same 200, while the identical shape for the scalar feature `label` is refused with "Validation Error: ValueAsString required for feature [label]."
6. Give the group an `OfflineStoreConfig` and repeat: the Parquet `tags` column holds the bare string `solo`, where a write posting `ValueAsStringList: ["solo"]` writes the JSON array `["solo"]` into the same column.
