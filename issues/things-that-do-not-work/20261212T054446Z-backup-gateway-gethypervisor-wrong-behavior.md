Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 2e2f07189e36116d0a84992055b1953b838ec150

# GetHypervisor's "every member" read table seeds the store because UpdateHypervisor and StartVirtualMachinesMetadataSync are "still scaffolds answering 501" — a sibling test in this crate asserts no operation is a scaffold, and both handlers are implemented

_Filed: 2026-12-12T05:44:46Z_
_Operation: GetHypervisor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2e2f07189e36116d0a84992055b1953b838ec150`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/hypervisor_reads.rs` is the table that pins what `GetHypervisor` reports for every member of `HypervisorDetails`. Rather than driving the operations that WRITE those members, it imports a hypervisor over the wire and then writes `log_group_arn`, `state`, `online_due`, `latest_metadata_sync_status`, `latest_metadata_sync_status_message` and `last_successful_metadata_sync_time` straight onto the stored record through `hypervisor_mut`.

The stated reason for bypassing the wire is that the operations which write those members are unimplemented: the helper's own doc says they "are written by operations that are still scaffolds answering 501 under their own stub issues, so the store is the only place they can come from until those are implemented."

That reason is false in this crate. `src/ops/update_hypervisor.rs` is a full handler that writes `LogGroupArn` (and is the one writer of it), and `src/ops/start_virtual_machines_metadata_sync.rs` is a full handler that writes the metadata-sync members. A sibling test in the same suite, `tests/all/gateway_lifecycle.rs::no_operation_of_this_service_answers_501`, asserts the opposite of the quoted sentence outright: "No operation of this service answers the scaffold's 501 any more."

The effect is that the one table that claims to "span every member `HypervisorDetails` reports" never exercises the real write path for the members it seeds: a `GetHypervisor` read of `LogGroupArn` after an `UpdateHypervisor`, or of `LatestMetadataSyncStatus` / `LatestMetadataSyncStatusMessage` / `LastSuccessfulMetadataSyncTime` after a `StartVirtualMachinesMetadataSync`, is never checked end to end by this table. The crate also now holds two mutually contradictory statements about whether those two operations are scaffolds, and the false one is load-bearing — it is the justification for a test shortcut.

## Evidence

The false claim, and the shortcut it justifies — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/hypervisor_reads.rs:214-223`:
```
/// Import `seed` over the wire and then set the members no IMPLEMENTED operation writes
/// yet, straight on the stored record.
///
/// `Name`, `Host` and `KmsKeyArn` come from the import request itself. The rest —
/// `LogGroupArn` (`UpdateHypervisor`), a state the service reaches out of band
/// (`OFFLINE`, `ERROR`), and the metadata-sync members
/// (`StartVirtualMachinesMetadataSync`) — are written by operations that are still
/// scaffolds answering 501 under their own stub issues, so the store is the only place
/// they can come from until those are implemented. Seeding them here is what lets this
/// table span every member `HypervisorDetails` reports.
```
and the seeding itself — `tests/all/hypervisor_reads.rs:247-265`:
```
    let record = store
        .hypervisor_mut(&arn)
        .expect("the record just imported must be in the store");
    record.log_group_arn = seed.log_group_arn.map(str::to_string);
    record.state = seed.state.to_string();
    ...
    record.latest_metadata_sync_status = seed.latest_metadata_sync_status.map(str::to_string);
    record.latest_metadata_sync_status_message =
        seed.latest_metadata_sync_status_message.map(str::to_string);
    record.last_successful_metadata_sync_time = seed
        .last_successful_metadata_sync_time
        .map(|secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs));
```

The other side, a pinning test in the same suite — `tests/all/gateway_lifecycle.rs:1217-1224`:
```
/// No operation of this service answers the scaffold's 501 any more.
///
/// `UpdateGatewaySoftwareNow` was the last one still scaffolded, so the row that used to
/// assert a 501 for it now asserts that it is SERVED: a 501 from any operation here would
/// mean a handler had been taken back to a scaffold.
...
async fn no_operation_of_this_service_answers_501() {
```

`UpdateHypervisor` really does write `LogGroupArn` — `src/ops/update_hypervisor.rs:198-218`:
```
        let update = crate::state::HypervisorUpdate {
            name: input.name.clone(),
            host: input.host.clone(),
            ...
            log_group_arn: input.log_group_arn.clone(),
        };
        ...
        let updated = state.lock().update_hypervisor(&input.hypervisor_arn, update);
```
with the store applying it — `src/state.rs:2635-2639`:
```
        if let Some(log_group_arn) = update.log_group_arn {
            // The empty string the member's pattern accepts means "no log group", so it is
            // stored as the absent value a read reports nothing for.
            record.log_group_arn = (!log_group_arn.is_empty()).then_some(log_group_arn);
        }
```

`StartVirtualMachinesMetadataSync` really does write the metadata-sync members — `src/ops/start_virtual_machines_metadata_sync.rs:256-259`:
```
        let started = store.start_metadata_sync(
            &input.hypervisor_arn,
            ::std::time::SystemTime::now(),
        );
```
with the store writing them — `src/state.rs:2748-2752`:
```
        record.last_successful_metadata_sync_time = record.last_successful_metadata_sync_time_as_of(now);
        record.metadata_sync_started = Some(now);
        let (status, message) = sync_status_as_of(now, now);
        record.latest_metadata_sync_status = Some(status.to_string());
        record.latest_metadata_sync_status_message = Some(message.to_string());
```

Test coverage: `tests/all/hypervisor_reads.rs` is the table in question; `tests/all/gateway_lifecycle.rs::no_operation_of_this_service_answers_501` is the test that contradicts its stated reason; `tests/all/hypervisor_update.rs` and `tests/all/metadata_sync.rs` drive the two implemented writers over the wire but are not what the `HypervisorDetails` member census reads from.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/hypervisor_reads.rs:214-223` and read the reason `import_seed` gives for writing six `HypervisorDetails` members straight onto the stored record: the operations that write them "are still scaffolds answering 501 under their own stub issues ... until those are implemented".
2. Open `tests/all/gateway_lifecycle.rs:1217-1224` and read the sibling test's own sentence: "No operation of this service answers the scaffold's 501 any more."
3. Confirm the two operations named at `hypervisor_reads.rs:218-220` are implemented: `grep -n 'SCAFFOLDED, NOT IMPLEMENTED' src/ops/update_hypervisor.rs src/ops/start_virtual_machines_metadata_sync.rs` returns nothing, and both files carry a full `handle` body (`src/ops/update_hypervisor.rs:198-236`, `src/ops/start_virtual_machines_metadata_sync.rs:200-272`).
4. Confirm each member seeded at `tests/all/hypervisor_reads.rs:250-265` has a real writer: `LogGroupArn` at `src/state.rs:2635-2639` (reached from `UpdateHypervisor`), and `latest_metadata_sync_status`, `latest_metadata_sync_status_message`, `last_successful_metadata_sync_time` at `src/state.rs:2748-2752` (reached from `StartVirtualMachinesMetadataSync`).
5. Note the consequence: the table that claims at `:222-223` to "span every member `HypervisorDetails` reports" never drives `UpdateHypervisor` or `StartVirtualMachinesMetadataSync`, so no case checks that a `GetHypervisor` read reports what those implemented handlers wrote.
