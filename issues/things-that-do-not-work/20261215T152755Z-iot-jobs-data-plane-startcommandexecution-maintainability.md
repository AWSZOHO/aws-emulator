Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: e01f437c345482348d6fe7ed17377a8497ec5f83

# Fold the seven private test Emulator harnesses onto the shared tests/all/support.rs harness

_Filed: 2026-12-15T15:27:55Z_
_Operation: StartCommandExecution | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e01f437c345482348d6fe7ed17377a8497ec5f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's integration-test tree has ONE shared harness, `tests/all/support.rs`, whose own module doc states that the router construction, the HTTP call, the command-index seeding and the stored-record read "live here once, and each suite keeps only its own table and its own assertions". Sixteen suites do exactly that (`use crate::support::{… Emulator …}`). Seven other suites instead declare a PRIVATE `struct Emulator` that re-implements the same logic: the same `InMemoryEngine` construction, the same `command_registry(...).register(COMMAND_ARN, CommandFacts::default())` seeding, the same `MultiServiceRouter` with `set_request_authentication(false)`, the same `call()` that builds `https://data.jobs.iot.us-east-1.amazonaws.com{path}` with the same `authorization`/`content-type` headers and the same empty-body-to-`Value::Null` parsing, plus their own copies of the `SIGV4` credential-scope constant and the `COMMAND_ARN` constant.

That is one rule — how a request of this plane is put on the wire and how its answer is read back — implemented eight times in this crate's own code, so the copies can drift: a change to the signing scope, the host, the seeded command facts or the empty-body handling in `support.rs` silently leaves seven suites driving the service differently from the other sixteen. The fix is to delete each private harness and `use crate::support::Emulator` (extending `support.rs` with the few accessors a suite needs, e.g. a body-carrying `start_command`), leaving every assertion, every table row and every response byte exactly as they are.

The seven suites: `command_execution_concurrency.rs`, `update_after_a_passed_deadline.rs`, `job_execution_state_machine.rs`, `client_token_replay_outlives_a_state_change.rs`, `command_execution_validation.rs`, `job_execution_lifecycle.rs`, `response_document_completeness.rs`.

## Evidence

Shared harness, tests/all/support.rs:3-11 (module doc):
```
//! The harness the device-facing suites of this test crate share.
//!
//! Every suite that drives this plane needs the same four things: an engine holding
//! the one command its executions are started from, an HTTP call through the
//! multi-service router ..., a way to put a stored execution into the state a row asks about, and a way
//! to read the SHARED record back ...
//! They live here once, and each suite keeps only its own table and
//! its own assertions.
```
and its own copies of the two constants, tests/all/support.rs:26 and :30:
```
const SIGV4: &str = "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/iot-jobs-data/aws4_request, SignedHeaders=host, Signature=0";
pub(crate) const COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/reboot";
```

Duplicate #1, tests/all/job_execution_lifecycle.rs:54-102:
```
const COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/reboot";

/// One emulator holding one shared engine, driven over HTTP.
struct Emulator {
    router: MultiServiceRouter,
    ...
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        command_registry(&*engine)
            .expect("the shared IoT command index")
            .lock()
            .register(COMMAND_ARN, CommandFacts::default())
            .expect("register the command these tests start");
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        ... .uri(format!("https://data.jobs.iot.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGV4)
            .header("content-type", "application/json")
        ...
    }
```

Duplicate #2, tests/all/update_after_a_passed_deadline.rs:46-100 — the same `SIGV4` string at :46, the same `COMMAND_ARN` at :48, the same `struct Emulator { router, engine }` at :60-63, the same `fn new()` seeding at :66-81 and the same `async fn call(...)` at :83-100.

The same private `struct Emulator` is declared at command_execution_concurrency.rs:71, job_execution_state_machine.rs:47, client_token_replay_outlives_a_state_change.rs:46, command_execution_validation.rs:41 and response_document_completeness.rs:47, each with its own `const SIGV4` (:41, :38, :36, :38, :27) and `const COMMAND_ARN` (:43, :40, :40, :288/:421/:505, :29).

The sixteen suites already on the shared harness are the coverage that stays unchanged, e.g. clock_driven_timeout_is_materialised.rs:37 `use crate::support::{error_code, job_ids, Emulator, STATUS_SUCCEEDED};`, describe_job_execution_against_the_clock.rs:51, describe_next_honours_the_execution_number.rs:37, refusals_report_the_execution_state.rs:47, start_next_applies_the_members_it_carries.rs:38, timed_out_execution_settles_the_rollout.rs:27, validation_refusal_wire_form.rs:36, nested_document_completeness.rs:29.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/tests/all/support.rs` and read lines 3-11 and 26-130: the shared harness states it exists so each suite keeps only its own table and assertions.
2. Run `grep -n '^struct Emulator' tests/all/*.rs`: seven suites (command_execution_concurrency.rs:71, update_after_a_passed_deadline.rs:60, job_execution_state_machine.rs:47, client_token_replay_outlives_a_state_change.rs:46, command_execution_validation.rs:41, job_execution_lifecycle.rs:57, response_document_completeness.rs:47) declare their own.
3. Run `grep -n 'const SIGV4: &str' tests/all/*.rs`: the same credential-scope string is written eight times.
4. Diff `tests/all/job_execution_lifecycle.rs:64-102` against `tests/all/support.rs:43-94`: the engine construction, command seeding, router setup, URI/header construction and empty-body handling are the same logic.
5. Change one of them (e.g. the host in `support.rs:108`) and observe that the seven private harnesses keep the old value — the copies have drifted.
