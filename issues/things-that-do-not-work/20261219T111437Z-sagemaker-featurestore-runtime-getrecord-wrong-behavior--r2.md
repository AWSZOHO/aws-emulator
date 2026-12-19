Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 264aab65c582d0e3d8f420ce4cad2c075876eb5a

# A deleted feature group's records stay in the OnlineStore and are served as the records of a new group created under the same name

_Filed: 2026-12-19T11:14:37Z_
_Operation: GetRecord | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `264aab65c582d0e3d8f420ce4cad2c075876eb5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service's OnlineStore is a `HashMap<String, FeatureGroupStore>` keyed by the feature group NAME, and the state module exposes exactly two ways to reach it: `group_mut` (read paths) and `group_or_create` (write paths). Nothing in the crate ever drops a group's `FeatureGroupStore` — there is no `forget`/`remove_group` on the state at all — so the records written under a name outlive the feature group they were written to.

The SageMaker control plane deletes a feature group by dropping its record from the SHARED directory this service resolves names against; its own handler states that dropping the directory record is precisely what is supposed to withdraw the OnlineStore from the group. That works only while the name is unregistered: `resolve_group` answers 400 for a name the directory holds nothing under. As soon as a NEW feature group is created under the SAME name (a legal and ordinary sequence: create -> ingest -> delete -> create again), the name resolves again, `group_mut` finds the OLD group's store, and every read of this plane serves the deleted group's records as the new group's:

* `GetRecord` answers 200 with a record for an identifier nobody ever wrote to the new group (`get_record.rs:233`), including its `ExpiresAt`.
* `BatchGetRecord` (`batch_get_record.rs:276-302`) and `ListRecords` (`list_records.rs:239-242`) report the same stale identifiers.
* `UpdateRecord` (`update_record.rs:478-486`) finds a `live_record` and merges into it, instead of the `ResourceNotFound` its own doc promises for a record that does not exist in this group.
* A later `PutRecord` whose `EventTime` is not greater than the dead record's is judged `Historic` and silently stores nothing (`state.rs:235-248`), so the first write to the NEW group can be dropped on the floor.

It also contradicts the crate's own read-side schema rule: the stale record carries whatever features the OLD group declared, so `GetRecord` with no `FeatureNames` serves a column that the very same handler refuses with `ValidationError` when the caller names it, because the NEW group's `FeatureDefinitions` do not declare it (`projection_refusal`, state.rs:1301-1334).

The defect is in the state module (no way to drop a group's store); `GetRecord` is named here as the first read whose handler reaches it.

## Evidence

The store has no removal path. `services/.../src/state.rs:85-118`:
```rust
pub struct ComAmazonawsSagemakerfeaturestoreruntimeAmazonsagemakerfeaturestoreruntimeState {
    /// OnlineStore per feature group, keyed by [`group_key`] ...
    groups: HashMap<String, FeatureGroupStore>,
}
impl ... {
    pub fn group_mut(&mut self, name_or_arn: &str) -> Option<&mut FeatureGroupStore> { ... }
    /// The OnlineStore of `name_or_arn`, created empty when this is the first record
    /// ingested into that feature group. The runtime API has no "create feature group"
    /// call, so a group's online store comes into existence with its first `PutRecord`.
    pub fn group_or_create(&mut self, name_or_arn: &str) -> Option<&mut FeatureGroupStore> { ... }
}
```
Those two methods are the whole API of the store: it comes into existence with a `PutRecord` and is never removed (no `forget`, `remove_group` or equivalent exists anywhere in the crate — `grep -n 'forget' services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src` matches nothing).

The control plane's deletion relies on the directory alone. `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/delete_feature_group.rs:212-220`:
```rust
        // LOCK ORDER (`crate::state::feature_group_directory`): this service's own store
        // first, the shared directory second. The registration goes NOW rather than when
        // the clock completes the removal, because "Data cannot be accessed from the
        // OnlineStore immediately after DeleteFeatureGroup is called": the data plane
        // resolves a feature group only through that directory, so dropping the record is
        // what withdraws the OnlineStore from it.
        if let Some(directory) = crate::state::feature_group_directory(&*self.engine) {
            directory.lock().forget(&name);
        }
```
and re-registering the same name brings the name — and with it the surviving store — straight back (`services/common/src/feature_store_groups.rs:210-220`, `register` keys by `group.name`; `:236-238`, `get` keys by `group_name(name_or_arn)`; this crate's `group_key` delegates to the same function, `src/state.rs:757-759`).

The read that serves the stale record, `src/ops/get_record.rs:226-235`:
```rust
        let mut store = state.lock();
        let group = store.group_mut(&input.feature_group_name);
        ...
        let Some(record) = group.and_then(|group| group.live_record(&identifier)) else {
            return Ok(GetRecordOutput::default());
        };
```
Resolution before it is by NAME only (`src/state.rs:1226-1239`, `classify_group`: `Some(group) => Ok(group)`), so a recreated group is indistinguishable from the one whose records are still in the map.

The self-contradiction the stale record produces, `src/state.rs:1301-1306` (doc of `projection_refusal`, which `GetRecord` applies at `get_record.rs:217-223`):
```
/// The rule a projection is held to: a feature group serves only the features its
/// `FeatureDefinitions` declare, so a name outside them names no column of that group and
/// is a defect of the REQUEST
```
yet the record served above carries exactly such columns, so the unprojected read returns a feature the projected read is refused 400 for.

Test coverage: none. `grep -n 'forget|recreat|deleted feature group' services/.../tests` returns no matches — no suite in `tests/all` ever drops a group from the directory, and `tests/all/feature_group_resolution.rs:123-142` shows that registering a `FeatureGroupRecord` is the whole of "create a feature group" for this plane, so the sequence below is reachable with the existing harness.

## Steps to Reproduce

1. Boot the emulator with this service mounted, as `tests/all/feature_group_resolution.rs:111-118` does.
2. Register feature group `orders` in the shared `FeatureGroupDirectory` (the helper at `tests/all/feature_group_resolution.rs:123-142`), with `FeatureDefinitions` declaring a feature `colour`.
3. `PUT /FeatureGroup/orders` with a `Record` identified `C1` that carries `colour` — 200, the record is stored in this service's `groups` map under key `orders`.
4. `GET /FeatureGroup/orders?RecordIdentifierValueAsString=C1` — 200 with the record (sanity check).
5. Delete the group the way `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/delete_feature_group.rs:219` does: `directory.lock().forget("orders")`. Repeat the GET — 400 `ValidationError` ("can't find a FeatureGroup with name ..."), which is correct.
6. Create a NEW group under the same name: register `orders` again, this time with `FeatureDefinitions` that do NOT declare `colour`. Write nothing to it.
7. `GET /FeatureGroup/orders?RecordIdentifierValueAsString=C1` — observe 200 and the DELETED group's record, including its `colour` value, although nothing was ever written to the new group. `POST /FeatureGroup/orders/ListRecords` lists `C1`, and `BatchGetRecord` returns it.
8. `GET /FeatureGroup/orders?RecordIdentifierValueAsString=C1&FeatureName=colour` — observe 400 "Provided FeatureName(s) [colour] doesn't exist in FeatureGroup [orders].", i.e. the same handler refuses by name the very column it just served.
9. `POST /FeatureGroup/orders/Record` (UpdateRecord) for `C1` — observe a 200 merge onto the dead record instead of the documented `ResourceNotFound` for a record that does not exist in this feature group.
