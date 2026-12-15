# service-com-amazonaws-deadline-deadline

Emulator implementation for the `com-amazonaws-deadline-deadline` service. This crate is
self-contained: building it does NOT rebuild the other services.

```bash
cargo build -p service-com-amazonaws-deadline-deadline
cargo test  -p service-com-amazonaws-deadline-deadline
```

## Layout

```
service-com-amazonaws-deadline-deadline/
├── build.rs              # calls emulator_core_build_support::generate(...)
├── smithy-model/
│   ├── com-amazonaws-deadline-deadline.json      # the Smithy model — drives routing + wire shapes
│   ├── local-additions.json  # overlay model for the one `context` entry AWS answers with as a list
│   └── LOCAL-ADDITIONS.md    # what that overlay restates, and why
├── OPERATIONS.md         # every operation's contract, re-rendered from the model
├── tests/
│   └── state_roundtrip.rs  # compiled example of the state API
└── src/
    ├── lib.rs            # #[smithy_service] decl (generated — do not hand-edit)
    ├── service.rs        # impl Service — can_handle + routing/refusal overrides (yours to edit)
    ├── state.rs          # ComAmazonawsDeadlineDeadlineState — this service's in-memory state
    ├── scaffolded.rs     # Scaffolded<E> — the 501 stubs return, and `validation` for a 400
    └── ops/              # ONE FILE PER OPERATION
        ├── types/        # the shapes, rendered from the model (@generated — do not hand-edit)
        └── types_local/  # the `mod` lines of the HAND-WRITTEN shapes, which no update rewrites
```

## Where the wire differs from the model snapshot

`OPERATIONS.md` is re-rendered from `smithy-model/com-amazonaws-deadline-deadline.json`, so
it reports what the snapshot declares — which in two places is not what this service answers.
Read the answer this service serves from the handler, never from the re-rendered contract:

- **The status `CreateJob` answers a minted job with.** The snapshot's `@http` binding for
  `CreateJob` declares `201`; every other create this model binds declares `200`, and the
  recorded wire answers `200` for `CreateJob` too. `200` is therefore what this service
  serves: it is stated in `SUCCESS_STATUS` in `src/ops/create_job.rs` and pinned on the wire
  by `tests/all/create_success_status.rs`, `tests/all/create_job_answer.rs` and
  `tests/all/create_job_status_over_declared_work.rs`. A client or a test that takes the
  `201` from the snapshot — or from the `CreateJob` route line of `OPERATIONS.md`, which is
  rendered from it — is expecting a status this service does not serve.
- **The `context` of a `ConflictException`.** See `smithy-model/LOCAL-ADDITIONS.md` for the
  member the wire carries as a list and the overlay that declares it.

## Implementing an operation

Each file in `src/ops/` owns exactly one operation and declares which one
via an `@op` header comment. `build.rs` globs this directory and generates
both the module list and the operation set, so adding a file is all that
is needed — there is no central registry to update.

Every generated stub starts out **scaffolded, not implemented**: it is fully typed
and registered, and it answers **HTTP 501 `NotImplemented`** until you write it. It
deliberately does not return an empty success — a hollow `200` with a zeroed body is
indistinguishable from a real implementation to a client, and to any check that only
asserts the call succeeded.

Each operation is a struct that owns the shared engine (constructor-injected) and
implements `smithy_server_runtime::Operation`. The framework constructs one per
service via `OpName::new(engine)` and drives it through the centralized request walk:
deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.

To implement an operation, replace the `Err(..)` in `handle` with real behaviour and
delete the `SCAFFOLDED, NOT IMPLEMENTED` marker line at the top of the file. That
marker is how the still-stubbed operations are counted:

```sh
grep -rl '^//! SCAFFOLDED, NOT IMPLEMENTED:' */src/ops/
```

```rust
//! @op CreateThing

impl<Eng: Send + Sync + 'static> smithy_server_runtime::Operation for CreateThing<Eng> {
    type Input = CreateThingInput;
    type Output = CreateThingOutput;
    type Error = CreateThingError;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Scaffolded: `Err(crate::scaffolded::Scaffolded::not_implemented("CreateThing"))`.
        // Modeled failures: `Err(CreateThingErrorModeled::Variant(..).into())`.
        /* ... */
    }
}
```

## State

A handler reaches this service's store through the engine held on `self`
(constructor-injected). The framework builds ONE shared engine and hands it to every
operation of this crate through its `new(engine)` constructor, so every handler in
this crate sees the same store:

```rust
async fn handle(
    &self,
    input: Self::Input,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> Result<Self::Output, Self::Error> {
    let Some(state) = crate::state::service_state(&*self.engine) else {
        return Err(/* mounted on an engine that holds no state: a modelled server error */);
    };
    // A LOCKABLE handle, not the value — read and mutate through the guard:
    state.lock().your_field = /* ... */;
}
```

> **Never write `engine::InMemoryEngine::new()` inside a handler.** `engine` is the
> name of a CRATE as well as of the field, so that line compiles — and silently
> gives the request a private, empty store that is dropped when it returns. The write
> looks like it succeeded and the next call sees nothing. Reach the shared store
> through `self.engine`, never a fresh engine.

State lives in the SINGLE shared engine, keyed by type. Reach it through
`crate::state::service_state`, which `src/state.rs` generates.

Do not add a second engine crate — the router and every service must share
one `InMemoryEngine` type or the engine the router injects cannot be handed to this
service's operations.
