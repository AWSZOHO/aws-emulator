# Local additions to the Smithy model snapshot

`com-amazonaws-emr-elasticmapreduce.json` in this directory is a snapshot of the
published Amazon EMR model and is kept EXACTLY as shipped: it is a third-party
artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there
would be invisible to a reader of the crate's source and lost on the next
refresh.

Amazon EMR answers some operations with members that snapshot does not declare.
Each is declared in this crate's own source instead, from a small overlay model
beside the snapshot (`local-additions.json`), so the declaration is generated the
same way every modelled shape is — one member list, one set of constraint traits,
no hand-written schema or serializer. The overlay restates the members the
snapshot declares, with their own targets so every range and enum constraint is
captured exactly as the snapshot spells it, and adds the one Amazon EMR carries;
the shapes it declares beyond the restated structure are only the shapes those
members target, and only as much of each as codegen reads.

## `TimeoutAction` on a fleet's Spot resize specification

- **What AWS does**: an instance fleet that runs under a resize specification
  reports, beside the Spot resize timeout, the action its Spot resize takes when
  that timeout passes — on a plain read of a freshly created fleet and on every
  read after a resize alike, so it is a durable property of the fleet's resize
  specification rather than a transient of a resize.
- **What the snapshot declares**: `SpotResizingSpecification` with
  `TimeoutDurationMinutes` and `AllocationStrategy` only
  (`smithy_query(query="shape", shape="SpotResizingSpecification")`), on this and
  on every other shape — the live API is ahead of the snapshot here.
- **The value**: the action the fleet's configuration named, and otherwise the
  one the service supplies for a fleet it can resize, exactly as the Spot resize
  TIMEOUT defaults
  (`crate::state::effective_resize_specifications`). An open `string` in the
  overlay, because the value set is published nowhere this crate can read.

`tests/all/fleet_resize_specification_timeout_action.rs` pins both halves: the
member on the wire over a set of fleets, and the overlay against the snapshot it
restates, shape by shape. If the snapshot is ever refreshed with this member,
with a member the overlay does not restate, or with a changed target, value set
or constraint, that suite fails — and the local declaration should then give way
to the modelled shape.
