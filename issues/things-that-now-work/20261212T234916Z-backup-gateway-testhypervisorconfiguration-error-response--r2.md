Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 70d8294c9ad29bd45dfbc7f8df7665b04526731e

# TestHypervisorConfiguration's `## Errors` census documents only the two errors its handler never/partly answers and omits the ValidationException it answers on three paths

_Filed: 2026-12-12T23:49:16Z_
_Operation: TestHypervisorConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `70d8294c9ad29bd45dfbc7f8df7665b04526731e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other operation of this crate that has an `## Errors` census annotates it with what the handler really answers: it adds an explicit `ValidationException` bullet for the refusals the handler composes itself, and it marks a modelled shape the handler never reaches as not answered. `TestHypervisorConfiguration` is the one remaining outlier.

Its census lists exactly two bullets, both unannotated generated text:

* `ConflictException (HTTP 409)` — but the handler's own comment states that no case here answers it;
* `ResourceNotFoundException (HTTP 404)` — answered, but at HTTP 400 through `MissingResource`.

And it omits `ValidationException` entirely, although this handler is the one that answers it on THREE distinct paths: `resolve_resource_arn` (`ErrorCode` `InvalidResourceARN`), a `GatewayArn` that names no gateway (`ErrorCode` `InvalidParameter`), and stated credentials that are none of the host's configurations (`InvalidParameter` again). The file's own comment beside `extra_errors` says that error is the one this operation refuses with, and the module doc 60 lines above describes those refusals — so the census under the same `//!` block contradicts both the comment and the handler.

A reader using the census to learn what this operation can answer is told about a shape the handler never sends and is not told about the shape it sends most often.

## Evidence

The census, `src/ops/test_hypervisor_configuration.rs:102`-`107` (the whole `## Errors` section, two bullets, nothing else):

```
102 //! ## Errors
103 //!
104 //! * `ConflictException` (HTTP 409) — The operation cannot proceed because it is not
105 //!   supported.
106 //! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
107 //!   wasn't found.
```

The same file's comment, `src/ops/test_hypervisor_configuration.rs:126`-`127`:

```
126 // declared in `types::shared_types`. The common `ValidationException` is what this
127 // operation refuses a request it will not act on with — see the handler.
```

The handler really answers `ValidationException` three times — `src/ops/test_hypervisor_configuration.rs:201`-`206`:

```
        crate::state::resolve_resource_arn(
            &input.gateway_arn,
            &[crate::state::MintedResource::Gateway],
            ctx.parts(),
            TestHypervisorConfigurationErrorModeled::ValidationException,
        )?;
```

`src/ops/test_hypervisor_configuration.rs:241`-`245`:

```
        if store.gateway(&input.gateway_arn).is_none() {
            return Err(crate::state::invalid_request_parameters(
                TestHypervisorConfigurationErrorModeled::ValidationException,
            ));
        }
```

`src/ops/test_hypervisor_configuration.rs:284`-`287`:

```
            return Err(crate::state::invalid_request_parameters(
                TestHypervisorConfigurationErrorModeled::ValidationException,
            ));
```

…and never answers the `ConflictException` the census lists unqualified — `src/ops/test_hypervisor_configuration.rs:293`-`297`:

```
        // No case here answers this operation's `ConflictException` — "the operation cannot
        // proceed because it is not supported" — because nothing about testing a
        // configuration this service can resolve is unsupported
```

The crate convention this file breaks, from its siblings:

`src/ops/start_virtual_machines_metadata_sync.rs:97`-`104` annotates BOTH the `ValidationException` it answers and the `ResourceNotFoundException` it does not:

```
 97 //! * `ValidationException` (HTTP 400) — the service-common validation refusal, answered for
 98 //!   a `HypervisorArn` that identifies no hypervisor of this endpoint at all: …
101 //! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
102 //!   wasn't found. The only resource this operation resolves is the hypervisor, and an ARN
103 //!   of this region naming none takes the recorded permissions refusal above instead, so
104 //!   this shape is not answered here.
```

`src/ops/put_maintenance_start_time.rs:82`-`84` does the same for its unreachable `ConflictException`:

```
 82 //! * `ConflictException` (HTTP 409) — The operation cannot proceed because it is not
 83 //!   supported. No fact of this store establishes it: setting the window is supported for
 84 //!   every gateway the store holds, so this operation never answers it.
```

A `grep` for `^//! \* \`ValidationException\`` over `src/ops/` matches 19 handler files; `test_hypervisor_configuration.rs` is the only file that HAS an `## Errors` section and is not among them (the other, `import_hypervisor_configuration.rs`, is already an open issue).

Test coverage of the behaviour the census misdescribes: `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs:170`-`179` names `TestHypervisorConfiguration` as `CONFIGURATION_UNDER_TEST` and asserts `invalid_parameters()` — `ValidationException` / `InvalidParameter` — for it; `tests/all/configuration_under_test_is_judged_whole.rs:11`-`17` asserts the same answer for a disagreeing credential pair; `tests/all/region_scope_is_an_arn_validation_fault.rs` asserts the `InvalidResourceARN` `ValidationException` for its `GatewayArn`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/test_hypervisor_configuration.rs` and read the `## Errors` section at lines 102-107: it lists only `ConflictException` and `ResourceNotFoundException`.
2. Read lines 201-206, 241-245 and 284-287 of the same file: the handler returns `TestHypervisorConfigurationErrorModeled::ValidationException` on three separate paths.
3. Read lines 293-297: the handler states that no case answers the `ConflictException` the census lists without qualification.
4. Compare with `src/ops/start_virtual_machines_metadata_sync.rs:97-104` and `src/ops/put_maintenance_start_time.rs:82-104`, which annotate every bullet and add the `ValidationException` bullet.
5. Run `grep -n '^//! \* `ValidationException`' src/ops/*.rs`: 19 of the 21 handlers with an `## Errors` section carry the bullet; `test_hypervisor_configuration.rs` does not.
