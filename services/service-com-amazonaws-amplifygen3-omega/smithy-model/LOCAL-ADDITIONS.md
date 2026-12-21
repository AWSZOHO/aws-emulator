# Local additions to the Smithy model snapshot

`com-amazonaws-amplifygen3-omega.json` in this directory is the upstream model,
kept EXACTLY as the model update wrote it: it is a third-party artefact consumed
at build time by `#[smithy_macros::smithy]`, so an edit there would be invisible
to a reader of the crate's source and lost on the next refresh.

One of its shapes cannot be rendered from that snapshot alone, so it is declared
from the small overlay model `local-additions.json` beside it. The same mechanism
is used by `services/service-com-amazonaws-supportauthz-supportauthz` and
`services/service-com-amazonaws-artifact-artifact`.

## `AccessControlRule$AnyAuthenticatedUser`

- **What the snapshot declares**: `AccessControlRule`, a union whose
  `AnyAuthenticatedUser` member targets the Smithy PRELUDE shape `smithy.api#Unit`
  — the structure with no members, which on the wire is the empty object
  (`{"AnyAuthenticatedUser": {}}`).
- **Why that is not enough**: the Smithy JSON AST does not serialize prelude
  shapes, so `smithy.api#Unit` has no definition in the snapshot. Codegen
  classifies a member from its target's definition and `smithy.api#Unit` is not one
  of the prelude ids it short-circuits, so it cannot type the union — which is the
  reason `src/ops/SKIPPED_STUBS.md` records for the four access-control operations
  that carry it being left modeled-but-unwired.
- **What the overlay carries**: the prelude's own definition of `smithy.api#Unit`,
  plus the union and the list, structure and enum shapes its other member target
  reaches, restated with their own targets so every length and enum constraint is
  captured exactly as the snapshot spells it. Nothing is invented and nothing is
  widened: no member, no target and no constraint differs from the snapshot.
- **Where it is read**: `src/ops/types/access_control_shapes.rs`, which declares
  the union with `model = "smithy-model/local-additions.json"` on the attribute and
  every other shape from the snapshot itself.

`tests/all/environment_access_control.rs` pins both halves of the rule the union
expresses on the wire, through `EnableAccessControl` and the reads. If a snapshot
is ever refreshed with `smithy.api#Unit` in it, the overlay should give way to the
snapshot alone.
