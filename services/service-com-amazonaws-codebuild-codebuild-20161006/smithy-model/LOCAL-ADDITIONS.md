# Local additions to the Smithy model snapshot

`com-amazonaws-codebuild-codebuild-20161006.json` in this directory is a snapshot
of the published CodeBuild model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an
edit there would be invisible to a reader of the crate's source and lost on the
next refresh.

AWS answers some operations with members that snapshot does not declare. Each is
declared in this crate's own source instead, from a small overlay model beside
the snapshot (`local-additions.json`), so the declaration is generated the same
way every modelled shape is — one member list, one set of constraint traits, no
hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-arczonalshift-percdataplane`
(`smithy-model/local-additions.json` + `src/ops/types/zonal_shift_types.rs`) and
by `services/service-com-amazonaws-workspaces-workspacesservice`.

All the members below are declared in `src/ops/types/recorded_members_types.rs`,
generated from `local-additions.json`. That overlay restates the members the
snapshot declares — with their own targets, so every length, enum and required
constraint is captured exactly as the snapshot spells it — and adds the ones AWS
carries. One member is deliberately restated with a different REQUIREMENT, for
the same reason the others are declared here at all: the snapshot does not
describe what the wire does (see `computeType` below). The shapes the overlay
declares beyond those are only the shapes those
members target, and only as much of each as codegen reads: the enums carry their
values, the strings their length, and a structure a member targets is declared as
a structure (its own members are generated from the snapshot, beside the other
modelled shapes). A restated member is judged against the overlay's copy of its
target, so a snapshot refresh that widens an enumerated type has to widen the
overlay with it — otherwise the members declared here would refuse a value the
rest of the service takes.

That module's `mod` line lives in `src/ops/types_local/mod.rs`, reached as
`crate::service::types_local`, rather than in the `@generated` `types/mod.rs`: a
model update rewrites that file with only the modules the generator rendered, so
a hand-authored module's declaration cannot live there. The file itself stays
beside the shapes it is rendered with, and the generated `shared_types.rs`
re-exports the four types, so every module rendered against the snapshot resolves
them through `types/mod.rs` exactly as it resolves a shape declared there.

## `type` and the naming members on the artifacts of a build record

- **What AWS does**: a build and a batch build report the destination they ran
  with in `artifacts`, as the WHOLE descriptor the run resolved — its `type` in
  the token form CodeBuild puts on the wire for an artifact it REPORTS (the
  configured value lowercased, `NO_ARTIFACTS` -> `no_artifacts`), and the
  `name`, `path`, `namespaceType` and `packaging` the destination composes its
  location from, the last two in lower camel case (`BUILD_ID` -> `buildId`).
- **What the snapshot declares**: `BuildArtifacts` with `location`, `sha256sum`,
  `md5sum`, `overrideArtifactName`, `encryptionDisabled`, `artifactIdentifier`
  and `bucketOwnerAccess`, and none of the five. (`ProjectArtifacts`, the
  CONFIGURED destination, does declare them, as the modelled `ArtifactsType`,
  `ArtifactNamespace` and `ArtifactPackaging` enums and as plain strings.)
- **The value**: derived from the configured destination
  (`crate::state::wire_artifacts_type`, `crate::state::wire_artifact_token`),
  never written out, so a value this service has not seen before reports in the
  same form. Open `string`s in the overlay, because the token forms are
  published nowhere as a value set.

## `customEntrypoint` on a provisioned build's environment

- **What AWS does**: CodeBuild starts a build container with its own entrypoint —
  the agent that runs the buildspec — rather than the entrypoint of the image, so
  a build that got an environment reports `environment.customEntrypoint`. A build
  whose provisioning never completed never had one and reports none, and neither
  does a project's own configuration.
- **What the snapshot declares**: `ProjectEnvironment` with `type`, `image`,
  `computeType`, `computeConfiguration`, `fleet`, `environmentVariables`,
  `privilegedMode`, `certificate`, `registryCredential`,
  `imagePullCredentialsType`, `dockerServer` and `hostKernel` — and no
  `customEntrypoint`, on this or any other shape.
- **The value**: written when the build's environment is provisioned
  (`crate::state::build_queue`) and cleared for a build that has not been
  provisioned yet (`crate::ops::retry_build`).

## `webhookDeletedStatus` on the delete and the update of a project

- **What AWS does**: a project is connected to its repository's events by the
  webhook record CodeBuild keeps against it, and a call that disconnects it says
  so, so the recorded 200 bodies of `DeleteProject` and `UpdateProject` both
  state the disposition of that webhook — deleting the project takes its webhook
  with it, and an update whose new source has no provider that sends the events
  the webhook was registered for leaves nothing to deliver.
- **What the snapshot declares**: `DeleteProjectOutput` with no members at all,
  and `UpdateProjectOutput` with the project alone.
- **The value**: computed from the project's webhook state inside the same
  critical section as the removal (`crate::state::webhook_deleted_status`, with
  `crate::state::update_disconnects_webhook` deciding it for the update).

## `computeType` on a build environment, and the compute an omitted one resolves to

- **What AWS does**: CodeBuild SERVES a `CreateProject` (and an `UpdateProject`)
  whose `environment` states its type and image and no `computeType` at all: the
  call is answered 200 and the created project reads back
  `environment.computeType` as `BUILD_GENERAL1_SMALL`, the compute an on-demand
  environment that names none runs on — and a build started on that project
  inherits it. A value the type does not declare is still refused.
- **What the snapshot declares**: `ProjectEnvironment$computeType` as
  `@required`, which is a requirement CodeBuild's wire does not apply to the
  member: there is no refusal to word for a request that omits it, because no
  such request is refused.
- **The declaration**: the overlay restates the member with
  `smithy.api#default: "BUILD_GENERAL1_SMALL"` in place of `smithy.api#required`,
  so codegen fills the service's own value in when a request omits the member —
  the mechanism every modelled member with a service-supplied value is served
  through — and the field stays non-`Option`, so every project, build and batch
  build still reports the compute it runs on. The value set is untouched, so the
  validating walk refuses a stated value outside it exactly as before, listing
  that set.
- **What is NOT relaxed**: every other member of the shape keeps the snapshot's
  own requirement. `type` and `image` stay `@required`: CodeBuild publishes no
  value either resolves to, and an environment naming no image describes no
  container a build could be provisioned in.

`tests/all/local_model_additions.rs` pins both halves: the members on the wire,
over a set of inputs each rule generalises over, and the overlay against the
snapshot, shape by shape (type, traits, members, enum values and constraint
traits, documentation aside). If the snapshot is ever refreshed with one of these
members, with a member the overlay does not restate, or with a changed target,
value set or constraint, that suite fails — and the local declaration should then
give way to the modelled shape. The one relaxed requirement is pinned there too,
from both sides: the overlay has to state that default and no `@required`, and
the snapshot has to still state the `@required` it stands in for.

`tests/all/project_environment_compute_default.rs` pins what that default does on
the wire: which compute a project is created, updated and built with when its
environment names one and when it names none.

`tests/all/refreshed_environment_value_sets.rs` pins the other direction: every
value the snapshot declares for the enumerated members of a build environment is
accepted, stored and reported back, and a value it does not declare is refused
listing that set — so an overlay left behind by a refresh is caught on the wire
as well as in the declaration.
