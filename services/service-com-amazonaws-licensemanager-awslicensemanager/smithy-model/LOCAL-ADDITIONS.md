# Local additions to the Smithy model snapshot

`com-amazonaws-licensemanager-awslicensemanager.json` in this directory is a
snapshot of the published License Manager model and is kept EXACTLY as shipped:
it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh.

When AWS answers an operation with a member that snapshot does not declare, the
member is declared in this crate's own source instead, from the small overlay
model `local-additions.json` beside the snapshot, so the declaration is
generated the same way every modelled shape is — one member list, one set of
constraint traits, no hand-written schema or serializer. The same mechanism is
used by `services/service-com-amazonaws-workspaces-workspacesservice`
(`smithy-model/local-additions.json` +
`src/ops/types/workspace_properties_types.rs`) and by
`services/service-com-amazonaws-xray-awsxray`.

## `TokenData$CreationTime`

- **What AWS does**: `ListTokens` reports every token it lists with the instant
  that token was created, recorded in the `simparity-wire-aws-v1` wire fixture
  `license-manager-refresh-token-lifecycle-for-own-license` (steps `task#3`,
  `task#4` and `task#8`), where each listed token carries a populated
  `CreationTime` beside its `ExpirationTime`. Its value is that run's clock
  reading; what the recording establishes is that the member is reported for
  every token.
- **What the snapshot declares**: `com.amazonaws.licensemanager#TokenData` with
  seven members — `TokenId`, `TokenType`, `LicenseArn`, `ExpirationTime`,
  `TokenProperties`, `RoleArns` and `Status` — and no `CreationTime` among
  them, so the creation instant this service already stores for every token
  could not reach the wire.
- **Where it is declared**: `src/ops/types/token_data_types.rs`, whose
  `TokenData` is the single type this crate reports a token through
  (`ListTokens`). Its `mod` line lives in `src/ops/types_local/mod.rs`, reached
  as `crate::service::types_local`, rather than in the `@generated`
  `types/mod.rs` — a model refresh rewrites that file from the model and lists
  only the modules the generator rendered, which would drop a hand-authored
  module's line and stop the crate building. The generated
  `types/list_tokens_types.rs` re-exports the declaration, so every module
  rendered against the snapshot still resolves the type through `types/mod.rs`.
- **What else is in the overlay**: only the shapes those eight members target,
  and only as much of each as codegen reads — the two strings their type, the
  calendar instant and the ARN their length bound and pattern, the two lists
  their element and (for the capped one) its length — all restated exactly as
  the snapshot spells them. `CreationTime` targets the same
  `ISO8601DateTime` the modelled `ExpirationTime` does, so both calendar
  instants of a token carry one form.

`tests/all/refresh_token_members.rs` pins both halves: the overlay against the
snapshot, declaration for declaration, so a restatement that drops a member, a
bound or a pattern fails; and the wire, where every listed token carries the
member. If the snapshot is ever refreshed with `CreationTime`, that suite fails
— and the local declaration should then give way to the modelled shape.

## Keeping the two models in step

`smithy_model!` reads the overlay during macro expansion, and a file a proc
macro reads is invisible to cargo's change detection. `token_data_types.rs`
therefore `include_str!`s the overlay as well, so editing it recompiles the
declaration rather than leaving the previous build's schema in place.
