# Local additions to the Smithy model snapshot

`com-amazonaws-customerprofiles-customerprofiles-20200815.json` in this directory is a
snapshot of the published Customer Profiles model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there
would be invisible to a reader of the crate's source and lost on the next refresh.

AWS answers two operations with members that snapshot does not declare, and admits values two
of its enumerated types do not carry. They are declared in this crate's own source instead,
from the small overlay model `local-additions.json` beside the snapshot, so the declaration is
generated the same way every modelled shape is — one member list, one set of traits, no
hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-workspaces-workspacesservice`
(`smithy-model/local-additions.json` + `src/ops/types/workspace_properties_types.rs`) and by
`services/service-com-amazonaws-xray-awsxray`, whose overlay widens an enumerated type the
same way this one does.

## `DomainStats$PendingIngestionObjectCount`

- **What AWS does**: `GetDomain` reports `Stats.PendingIngestionObjectCount` beside the
  other counters of `DomainStats` — recorded in the `simparity-wire-aws-v1` wire fixtures
  (`customer-profiles-get-stream-for-segments-not-found-without-an-associated-stream`,
  step `task#2`, and
  `get-stream-for-segments-rejects-a-domain-name-outside-its-pattern`, step `task#4`),
  where the body carries it at `0` for a domain with nothing queued.
- **What the snapshot declares**: `com.amazonaws.customerprofiles#DomainStats` with four
  members — `ProfileCount`, `MeteringProfileCount`, `ObjectCount`, `TotalSize` — and no
  `PendingIngestionObjectCount`.
- **Where it is declared**: `src/ops/types/domain_stats_types.rs`, whose `DomainStats` is
  the single type this crate counts and reports those statistics through. It is generated
  from `local-additions.json`, which restates the four modelled members — with their own
  target and `@default`, so the wire form is captured exactly as the snapshot spells it —
  and adds the fifth, a `long` defaulting to `0` like the others.
- **What else is in the overlay**: only the shape those five members target
  (`com.amazonaws.customerprofiles#long`), and only as much of it as codegen reads.
- **What backs the counter**: `crate::state::Domain::pending_ingestion_objects` — the
  records of the files written to this domain's upload jobs that no call has started yet.
  Profile data reaches a domain to be ingested by being written to an upload job's upload
  target, and it is `StartUploadJob` that performs the ingest, so those records are what the
  domain still owes an ingest; a domain with nothing waiting counts none.

`tests/all/domain_stats_local_member.rs` pins both halves: the counter on the wire, and the
snapshot's own `DomainStats` declaration, which the overlay must restate in full and which
must still not declare the member. If the snapshot is ever refreshed with
`PendingIngestionObjectCount`, with a member the overlay does not restate, or with a changed
target or default, that suite fails — and the local declaration should then give way to the
modelled shape.

## `GetIntegrationResponse$Stats` and `IntegrationStats`

- **What AWS does**: `GetIntegration` answers 200 with a top-level `Stats` object beside the
  members of the stored integration, carrying one counter — `PendingIngestionObjectCount` —
  recorded in the `simparity-wire-aws-v1` wire fixtures (`cp-put-integration-s3-flow`, step
  `task#9`, and `customer-profiles-delete-integration-removes-an-s3-flow-integration`, step
  `task#8`), where it is `0` for an integration of a domain with nothing queued.
- **What the snapshot declares**: `com.amazonaws.customerprofiles#GetIntegrationResponse`
  with twelve members — `DomainName`, `Uri`, `ObjectTypeName`, `CreatedAt`, `LastUpdatedAt`,
  `Tags`, `ObjectTypeNames`, `WorkflowId`, `IsUnstructured`, `RoleArn`, `EventTriggerNames`,
  `Scope` — and no `Stats`; it declares no statistics shape for an integration at all.
- **Where it is declared**: `src/ops/types/integration_stats_types.rs`, which declares the
  response and the `IntegrationStats` structure its `Stats` member targets. Both are
  generated from `local-additions.json`, which restates the twelve modelled members — with
  their own targets and traits, so the wire form is captured exactly as the snapshot spells
  it — and adds the thirteenth.
- **What else is in the overlay**: only the shapes those members target, restated as the
  snapshot declares them, and `IntegrationStats` itself, whose one member is the same `long`
  defaulting to `0` that the domain's counters target.
- **What backs the counter**: `crate::state::Domain::integration_stats`, which counts the
  domain's own ingestion backlog (`Domain::pending_ingestion_objects`, the records of the
  files written to its upload jobs that no call has started). This service queues profile
  data for ingestion per DOMAIN rather than per source, so a read of an integration and a
  read of its domain agree about how much is waiting.

`tests/all/integration_stats_local_member.rs` pins both halves, the way the suite above does
for the domain's counter: the `Stats` object on the wire, and the overlay's restatement of
the snapshot's `GetIntegrationResponse`, which must stay in full and must keep adding exactly
one member. If the snapshot is ever refreshed with `Stats`, the local declaration should give
way to the modelled shape.

## `LayoutType` and `WorkflowType`

- **What AWS does**: the live service admits — and lists in its own constraint refusals —
  more values than the snapshot declares for two enumerated types, recorded in the
  `simparity-wire-aws-v1` wire fixtures:
  - `LayoutType`: `[PROFILE_EXPLORER, INSIGHTS]`, from the `CreateDomainLayout` refusal of a
    layout type outside the set (`customer-profiles-create-domain-layout-input-refusals`,
    steps `task#2` and `task#3`);
  - `WorkflowType`: `[APPFLOW_INTEGRATION, GLUE_INTEGRATION, REPLACE]`, from the
    `ListWorkflows` refusal of a workflow type outside the set
    (`customer-profiles-list-workflows-on-a-domain-without-integrations`, step `task#4`).

  The same set decides ACCEPTANCE, so the value the snapshot omits is one the live service
  takes: a layout created at `INSIGHTS`, a workflow listing filtered by `GLUE_INTEGRATION`.
- **What the snapshot declares**: `LayoutType` with `PROFILE_EXPLORER` alone and
  `WorkflowType` with `APPFLOW_INTEGRATION` alone — both narrower than what the service
  publishes, i.e. the bundled model is behind the service.
- **Where it is declared**: the two enumerated types are declared in `local-additions.json`
  with the published sets, together with the INPUT shapes whose members target them —
  `CreateDomainLayoutRequest`, `UpdateDomainLayoutRequest` and `ListWorkflowsRequest` — and
  the operations those inputs belong to, whose `@http` trait the generated input schema
  carries (`vendor/smithy-macros`: an input shape's method and URI are read off the operation
  that takes it, so an input restated without its operation would bind no `@httpLabel`
  member). Those three inputs are declared from the overlay in
  `src/ops/types/create_domain_layout_types.rs`, `.../update_domain_layout_types.rs` and
  `.../list_workflows_types.rs`, each hand-written at a generated path for that reason.
- **What else is in the overlay**: only the shapes those members target, restated exactly as
  the snapshot declares them.
- **What is NOT restated**: the OUTPUT shapes that report either type, and
  `CreateIntegrationWorkflowRequest`. An enumerated value set is a bound on what a request may
  CARRY — the validating walk reads the operation's input schema alone
  (`vendor/smithy-server-runtime/src/operation.rs`) — so a response reports the value the
  store kept whatever the snapshot declares. `CreateIntegrationWorkflow` is left on the
  snapshot's set because no recording shows that create taking a second workflow type: its
  own documentation states that the only supported value is `APPFLOW_INTEGRATION`, and
  restating it would mean restating the whole `IntegrationConfig` tree beneath it.

`tests/all/service_enum_value_sets.rs` pins all of it: the overlay against the snapshot (every
modelled value restated, and the set the recordings publish), every admitted value through a
create, a read and an edit, and the whole set in the refusal of a value outside it. If a
refreshed snapshot declares the published set itself, that suite fails and the local
declaration should give way to the modelled shape.

## Keeping the two models in step

Two things follow from the overlay being a second model file:

- The scaffold generator renders this service's types from the snapshot AND this overlay
  together, so a refresh can write `DomainStats` or `GetIntegrationResponse` back into the
  `@generated` `src/ops/types/get_domain_types.rs` and `.../get_integration_types.rs`
  carrying the member the overlay adds. That rendering cannot compile there: those modules
  are generated against the snapshot alone, which declares neither member nor its target
  shape. Each shape therefore stays declared once — in `src/ops/types/domain_stats_types.rs`
  and `src/ops/types/integration_stats_types.rs` against the overlay — and the duplicate a
  refresh writes is removed, leaving the comment that points at this file.
- `smithy_model!` reads the overlay during macro expansion, and a file a proc macro reads is
  invisible to cargo. `domain_stats_types.rs`, `integration_stats_types.rs` — and each of the
  three input modules declared from the overlay — therefore `include_str!`s the overlay as
  well, so editing it recompiles the declaration rather than leaving the previous build's in
  place.
