Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: aa09159304a73eb97581b75e62ba41e7914191f1

# The refusal census claims one answer per condition "whichever operation reached it", while "a hypervisor that carries no property mappings" has two answers in this crate and the table carries only one

_Filed: 2026-12-13T00:40:31Z_
_Operation: GetHypervisorPropertyMappings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `aa09159304a73eb97581b75e62ba41e7914191f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/refusals_name_the_condition.rs` is this crate's census of the refusals it answers "a request for a resource it cannot resolve" with: one row per condition, with the suite's rule stating that the status, the `ErrorCode` and the sentence belong to the CONDITION and not to the operation that reached it. Its module doc enumerates the class as seven conditions, the third of which is "a hypervisor that carries no property mappings".

This crate answers that one described condition TWO different ways, with two shapes, two `ErrorCode`s and two sentences, depending on which operation resolved it:

* `GetHypervisorPropertyMappings` -> the modelled `ResourceNotFoundException`, `ErrorCode` `HypervisorPropertyMappingsNotFound`, "The hypervisor property mappings is not found." (`crate::state::MissingResource::PropertyMappings`);
* `StartVirtualMachinesMetadataSync` -> the modelled `AccessDeniedException`, `ErrorCode` `MappingsNotConfigured`, "HypervisorPropertyMappings is not configured for the Hypervisor" (`crate::state::MAPPINGS_NOT_CONFIGURED`), whose own doc describes the same record state ("the record carries no mappings").

The census carries only the first: `MAPPINGS_NOT_CONFIGURED` appears nowhere in the file, the suite drives `StartVirtualMachinesMetadataSync` nowhere as a refusal row, and nothing in the file carves the sync out of the rule its header states.

Both answers are individually documented and recorded, so the behaviour is not what is wrong here; what is wrong is the completeness claim in the one place a reader goes to learn which refusal a condition of this service takes. A maintainer who trusts the sentence "whichever operation and whichever ARN reached it" will conclude that the property-mappings condition has one answer, and the one operation that answers it differently is the one the table does not pin.

## Evidence

The rule the suite states — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/refusals_name_the_condition.rs:5-12`:
```
//! The rule under test: a client refusal of this service answers HTTP 400 — whatever status
//! the modelled error shape's `@httpError` declares — states in `ErrorCode` the condition
//! that was refused (the KIND of resource that was not found, or what made the request
//! invalid), and words it in the FIXED sentence AWS states for that condition, which
//! carries no part of the request: no ARN, no host, no name, no identifier the caller sent.
//! Which modelled shape carries it is the condition's too
```
and restated on the test itself — `tests/all/refusals_name_the_condition.rs:153-155`:
```
/// RULE: every condition is answered with the status, the `ErrorCode` and the fixed
/// sentence that belong to THAT condition, whichever operation and whichever ARN reached
/// it.
```
The census of the class — `tests/all/refusals_name_the_condition.rs:17-23`:
```
//! The table below spans the class: every condition this service refuses a request for a
//! resource it cannot resolve with — a missing gateway, a missing hypervisor, a hypervisor
//! that carries no property mappings, a missing virtual machine, an ARN that identifies no
//! resource of this endpoint at all, a request whose parameters
//! the service will not act on, and a request only a gateway can carry out for a hypervisor
//! no gateway serves — each asked for through the operations that reach it
```
The single row it holds for that condition — `tests/all/refusals_name_the_condition.rs:223-228`:
```
        (
            "a mappings read of a hypervisor that carries none".to_string(),
            "GetHypervisorPropertyMappings",
            json!({ "HypervisorArn": unserved.clone() }),
            not_found(MAPPINGS_NOT_FOUND, MAPPINGS_NOT_FOUND_MESSAGE),
        ),
```
The other answer this crate gives for the same record state — `src/state.rs:472-480`:
```
/// `AccessDeniedException$ErrorCode` for a metadata sync asked for a `HypervisorArn` this
/// store holds no property mappings for.
///
/// A metadata sync has a PRECONDITION: the hypervisor's property mappings
/// ([`StoredPropertyMappings`], what `PutHypervisorPropertyMappings` sets) have to be
/// configured before the sync is started, and a `HypervisorArn` this store holds none
/// under — because the record carries no mappings, or because there is no record at all —
/// is refused rather than synced. The refusal is a PERMISSION matter, the modelled
/// `AccessDeniedException`, so it says nothing about whether the ARN names anything.
```
and the handler that answers it — `src/ops/start_virtual_machines_metadata_sync.rs:244-246`:
```
        if !store.property_mappings_configured(&input.hypervisor_arn) {
            return Err(mappings_not_configured());
        }
```
against the handler that answers the census's row — `src/ops/get_hypervisor_property_mappings.rs:187-193`:
```
        let missing = match stored {
            None => Some(crate::state::MissingResource::Hypervisor),
            Some(hypervisor) if hypervisor.property_mappings.is_none() => {
                Some(crate::state::MissingResource::PropertyMappings)
            }
            Some(_) => None,
        };
```
That the census never mentions the second answer: `grep -n 'MAPPINGS_NOT' tests/all/refusals_name_the_condition.rs` matches only `:38` (the `MAPPINGS_NOT_FOUND, MAPPINGS_NOT_FOUND_MESSAGE` import) and `:227` (the row above); `grep -n 'StartVirtualMachinesMetadataSync' tests/all/refusals_name_the_condition.rs` returns no match.

Coverage elsewhere: the sync answer is pinned by `tests/all/metadata_sync_requires_property_mappings.rs:11-16` ("with the modelled `AccessDeniedException`, `ErrorCode` `MappingsNotConfigured` and the sentence AWS states for the condition"), so the two answers are each tested — just never against one another by the census that claims to span the condition.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/refusals_name_the_condition.rs:17-23` and read the census: "every condition this service refuses a request for a resource it cannot resolve with — ... a hypervisor that carries no property mappings ...".
2. Read the rule on the test at `:153-155`: "every condition is answered with the status, the `ErrorCode` and the fixed sentence that belong to THAT condition, whichever operation and whichever ARN reached it."
3. Find the one row for that condition at `:223-228`: `GetHypervisorPropertyMappings` -> `not_found(MAPPINGS_NOT_FOUND, MAPPINGS_NOT_FOUND_MESSAGE)`.
4. Run `grep -n 'MAPPINGS_NOT\|StartVirtualMachinesMetadataSync' tests/all/refusals_name_the_condition.rs` — only the `MAPPINGS_NOT_FOUND` import (`:38`) and that row (`:227`); the sync is nowhere in the file.
5. Read `src/state.rs:472-480` and `src/ops/start_virtual_machines_metadata_sync.rs:244-246`: the same record state (a hypervisor that carries no property mappings) is refused with `AccessDeniedException` / `MappingsNotConfigured` / "HypervisorPropertyMappings is not configured for the Hypervisor".
6. Confirm the two answers really differ in shape, `ErrorCode` and sentence by comparing `src/state.rs:463-470` with `src/state.rs:493-502` — so the condition the census names has two answers and the table pins one.
