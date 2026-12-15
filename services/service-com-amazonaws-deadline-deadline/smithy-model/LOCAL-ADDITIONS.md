# Local additions to the Smithy model snapshot

`com-amazonaws-deadline-deadline.json` in this directory is a snapshot of the published AWS
Deadline Cloud model and is kept EXACTLY as shipped: it is a third-party artefact consumed at
build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh of the snapshot.

One shape of this service differs on the wire from what the snapshot declares, and so does
every shape that reports a resource. The declarations that carry them live in this crate's own
source and name a small overlay model beside the snapshot (`local-additions.json`), so they are
generated the same way every modelled shape is — one member list, one set of constraint traits,
no hand-written schema, serializer or validator. The same mechanism is used by
`services/service-com-amazonaws-cloudwatchlogs-logs-20140328`
(`smithy-model/local-additions.json` + `src/ops/types/shared_types.rs`) and by
`services/service-com-amazonaws-codedeploy-codedeploy-20141006`.

## A `ConflictException`'s `context` carries a list, not only strings

- **What AWS does**: the 409 the worker-facing data plane answers when the status a worker is
  in does not permit the call states, in `context`, both the status the worker is in and
  `validStatuses` — the `WorkerStatus` values the call WOULD have been accepted in — and the
  recorded body carries that second entry as a JSON LIST, so a client reads the statuses as
  values rather than parsing them out of one string.
- **What the snapshot declares**: `ExceptionContext` as `map<String, String>`, whose value can
  carry no list at all, so the entry could not be stated in the shape the wire carries.
- **Where it is declared**: `src/ops/types_local/conflict_exception_wire.rs`, naming
  `local-additions.json`, which restates `ConflictException` against the snapshot's own
  member targets and
  `@required` markings — `message`, `reason`, `resourceId`, `resourceType` and `context`,
  under `@error("client")` and `@httpError(409)` — with the map's value a `Document`. The
  crate's other exception shapes keep the snapshot's string-valued `context`, which is all
  their recorded refusals carry. The declaration lives OUTSIDE the rendered `types/` modules
  (its `mod` line is in `src/ops/types_local/mod.rs`, and `types/mod.rs` re-exports it)
  because `shared_types.rs`, where it used to live, carries `@generated` and is rewritten
  from the snapshot by every model update.

## Every answer that reports a resource names that resource's `arn`

- **What AWS does**: the recorded 200 of every create, read and listing of a farm, fleet,
  queue, job, worker, budget or license endpoint carries an `arn` member beside the
  resource's ids — the
  resource's own Amazon Resource Name, whose resource field is the hierarchical path the
  model's own URIs nest the resource under (`farm/<farmId>`,
  `farm/<farmId>/fleet/<fleetId>`, `farm/<farmId>/queue/<queueId>/job/<jobId>`,
  `license-endpoint/<licenseEndpointId>` for the one resource that hangs off nothing, and so
  on).
  A client that tags a resource, shares it or names it in a policy takes that value straight
  from the create or the read.
- **What the snapshot declares**: no `arn` member on any of those shapes, so a schema-driven
  serializer cannot emit one.
- **Where it is declared**: `local-additions.json` restates each of those response and summary
  shapes against the snapshot's own member targets and `@required` markings, with `arn`
  appended, and the Rust declaration of each one
  (`src/ops/types/{create,get,list,batch_get}_*_types.rs`) names the overlay. The shapes whose
  schema this crate writes out by hand for another reason — the worker shapes and the budget
  shapes, whose `date-time` members the vendored codegen cannot express — carry the member by
  hand instead (`src/ops/types_local/recorded_arn_wire.rs`'s `recorded_arn_member`, declared
  outside the rendered `types/` modules for the same reason as the shape above), which puts
  the same `arn` on the wire. `src/state/resource_arns.rs` builds every one of those values,
  from the Region the call was signed for, the account this emulator presents and the ids the
  resource is stored under.

## What else is in the overlay

Only the shapes those member lists target, and only as much of each as codegen reads:
`ExceptionContext` (restated with a `Document` value), `ConflictExceptionReason` with the five
values the snapshot spells, `String`, and the id, name, timestamp, number, enum, structure,
union, map and list shapes the resource shapes target, each with the type codegen classifies
its members by.

`tests/all/worker_scheduler_lifecycle.rs` pins the `context` entry on the wire — the refusal of
each worker-facing call in each status that does not permit it, asserted against the status and
the list of accepted statuses the handlers decide on — and `tests/all/resource_arn_members.rs`
pins the `arn` of every resource kind, depth and Region, including that the value ADDRESSES the
resource it was reported for. If the snapshot is ever refreshed with a `context` the wire's
values fit, or with the `arn` members, the local declarations should give way to it: drop the
`model = …` argument from those declarations and delete this file with the overlay.
