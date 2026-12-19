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

## `GetLicenseConfigurationResponse$ConsumedLicensesByStoppedInstances` and `LicenseConfiguration$ConsumedLicensesByStoppedInstances`

- **What AWS does**: every successful read of a license configuration reports the
  licenses held by resources that are STOPPED beside the modelled
  `ConsumedLicenses` — recorded in the `simparity-wire-aws-v1` wire fixtures
  `license-manager-license-configuration-create-read-delete` (the
  `GetLicenseConfiguration` at `task#2` and the `ListLicenseConfigurations` at
  `task#3`) and `license-manager-license-configuration-update-changes-count-and-status`
  (the reads at `task#3` and `task#6`), where the member is present and `0` for a
  configuration no resource has consumed a license through. What the recordings
  establish is that the member is reported on every read, not only when it is
  non-zero; the `0` is that configuration's own count.
- **What the snapshot declares**: `ConsumedLicenses` on both shapes and no
  `ConsumedLicensesByStoppedInstances` on either, so the count this service holds
  per configuration could not reach the wire.
- **Where it is declared**: `src/ops/types/license_configuration_wire.rs`, which
  declares both shapes a configuration is read through — the
  `GetLicenseConfigurationResponse` of the single-resource read and the
  `LicenseConfiguration` every `ListLicenseConfigurations` element carries, which
  is the same projection. Its `mod` line lives in `src/ops/types_local/mod.rs` for
  the reason given above; the generated `types/get_license_configuration_types.rs`
  and `types/shared_types.rs` re-export the declarations, so every module rendered
  against the snapshot still resolves both types.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads — a scalar its type and constraint traits, a
  list its element target, an `enum` its membership, and a structure a member
  targets only its KIND, because codegen writes a structure member through the
  Rust type's own schema (rendered from the snapshot) rather than from the
  overlay. `ConsumedLicensesByStoppedInstances` targets the same `BoxLong` the
  modelled `ConsumedLicenses` does, so both counts carry one form.

`tests/all/stopped_instance_consumption.rs` pins both halves: the overlay against
the snapshot for both shapes, declaration for declaration, and the wire, where
each read path reports the member off the stored record. If the snapshot is ever
refreshed with the member, that suite fails — and the local declarations should
then give way to the modelled shapes.

## Keeping the two models in step

`smithy_model!` reads the overlay during macro expansion, and a file a proc
macro reads is invisible to cargo's change detection. `token_data_types.rs` and
`license_configuration_wire.rs` therefore `include_str!` the overlay as well, so
editing it recompiles the declarations rather than leaving the previous build's
schemas in place.
