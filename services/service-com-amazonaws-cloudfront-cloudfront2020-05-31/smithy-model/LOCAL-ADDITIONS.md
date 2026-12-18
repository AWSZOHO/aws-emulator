# Local additions to the Smithy model snapshot

`com-amazonaws-cloudfront-cloudfront2020-05-31.json` in this directory is a
snapshot of the published CloudFront model and is kept EXACTLY as shipped: it is
a third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so
an edit there would be invisible to a reader of the crate's source and lost on
the next refresh.

Three things the service's wire carries are not in the snapshot: one origin type it
admits beyond the published value set, two elements AWS serializes on every
distribution summary, and the three elements AWS serializes a continuous
deployment policy's traffic configuration in. Each is declared in this crate's own
source instead, from a
small overlay model beside the snapshot — `local-additions.json` for the origin
type, `local-additions-distribution-summary.json` for the summary and
`local-additions-continuous-deployment-policy-config.json` for the traffic
configuration — so the
declaration is generated the same way every modelled shape is: one member list,
one set of constraint traits, no hand-written schema or serializer. One file per
concern, because the overlays state different KINDS of difference and each
one's suite holds it to its own rule. The same mechanism is used by
`services/service-com-amazonaws-xray-awsxray`
(`smithy-model/local-additions.json` +
`src/ops/types/update_trace_segment_destination_types.rs`), by
`services/service-com-amazonaws-ecrpublic-spencerfrontendservice` and by
`services/service-com-amazonaws-connectcampaigns-amazonconnectcampaignservice`.

## `OriginAccessControlOriginTypes$execute-api`

- **What AWS does**: an origin access control is for one kind of origin
  (`OriginAccessControlConfig$OriginAccessControlOriginType`, "the type of
  origin that this origin access control is for"), and every value of that type
  is the signing name of the service the origin belongs to. The service admits
  an API Gateway origin beside the object store, the compute and the two media
  origins, so a create or an update naming `execute-api` is stored, and a value
  outside the type is refused with the constraint clause
  `Member must satisfy enum value set: [s3, execute-api, lambda, mediastore, mediapackagev2]`
  — the service's own statement of the values it admits. Every read of a control
  reports the stored type back like any other.
- **What the snapshot declares**:
  `com.amazonaws.cloudfront#OriginAccessControlOriginTypes` with `s3`,
  `mediastore`, `mediapackagev2` and `lambda` only, so a request naming the API
  Gateway origin type would be refused as a value outside the type and the
  refusal of any other value would state a set short of what the service admits.
- **Where it is declared**: `src/ops/types/origin_access_control_wire.rs` — the
  configuration a create or an update submits and a read reports
  (`OriginAccessControlConfig`) and the summary a listing reports
  (`OriginAccessControlSummary`), the two shapes carrying a member of that type,
  so the set a request may carry and the set an answer reports are one set. The
  value catalogue beside them is `ADMITTED_ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES`.
  The ORDER a refusal states the set in is not a property of the model and lives
  where every other value-set order of this service does, in
  `src/service/envelope.rs`; the signing name each type names lives in
  `src/service/origin_access.rs`.
- **What else is in the overlay**: only the shapes those two structures' members
  target — the other two enums with their values, and the string the text
  members target — all restated exactly as the snapshot spells them.

`tests/all/origin_access_control_origin_type_set.rs` pins both halves: the
overlay against the snapshot, declaration for declaration, so a restatement that
drops a member, a target or a value fails; and the wire, where every admitted
origin type is configured and reported back and a value outside the set is
refused stating the whole set. If the snapshot is ever refreshed with the API
Gateway origin type, that suite fails — and the local declaration should then
give way to the modelled shape.

- **What the rendered value catalogue is NOT**: the generated
  `ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES` in `src/ops/types/shared_types.rs`
  is rendered with this crate's overlay models applied, so it already lists the
  API Gateway origin type while the snapshot in `smithy-model/` does not declare
  it anywhere. That constant is therefore no evidence about the published model:
  what retires this overlay is the SNAPSHOT's own
  `OriginAccessControlOriginTypes` declaration, which the suite above reads
  straight out of the model file (and asserts does not carry the value).

## `DistributionSummary$Logging` and `DistributionSummary$AdminEnabled`

- **What AWS does**: every `DistributionSummary` in the `DistributionList` a
  distribution listing answers with carries, beside the members the snapshot
  declares, a `Logging` block — the four elements `Enabled`, `IncludeCookies`,
  `Bucket` and `Prefix`, bucket and prefix empty while logging is off — and a
  boolean `AdminEnabled`. Both are on every recorded summary, of a page of one
  and of a page of several alike, and both hold the values of the distribution
  being summarized.
- **What the snapshot declares**: `DistributionSummary` with twenty-six members,
  `Id` through `ConnectionFunctionAssociation`, neither `Logging` nor
  `AdminEnabled` among them — so a client reading a listing to learn whether
  access logging is on, or whether the distribution is administratively enabled,
  finds no element and has to read every distribution individually. (The shape
  the first of the two targets, `LoggingConfig`, IS declared: it is what
  `DistributionConfig$Logging` targets.)
- **Where it is declared**: `src/ops/types/distribution_summary_wire.rs` — the
  one `DistributionSummary` type of this crate, the element of the
  `DistributionList` that `ListDistributions` and every filtered distribution
  listing serves, so one declaration decides what all of them carry. It is
  generated from `local-additions-distribution-summary.json`, which restates the
  twenty-six members against the snapshot's own target shapes — so every target
  and `@required` trait is captured exactly as the snapshot spells it — and adds
  the two. Both values are read off the one stored distribution record
  (`crate::state::StoredDistribution::to_summary`), never from the request.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads — the strings, the booleans and the timestamp
  their type, the enums their values, the one list its element name, and every
  structure its type alone (codegen resolves a structure member through the Rust
  field's type, which is the modelled shape in `src/ops/types/shared_types.rs`).

`tests/all/distribution_summary_reported_members.rs` pins both halves: the
overlay against the snapshot, shape by shape, so a restatement that drops a
member or changes a target fails and nothing but those two elements may be added;
and the wire, where distributions whose logging, tenancy and configuration differ
are listed through more than one listing and every summary is read back. If the
snapshot is ever refreshed with either element, that suite fails — and the local
declaration should then give way to the modelled shape.

## `ContinuousDeploymentPolicyConfig$Type`, `$SingleWeightPolicyConfig` and `$SingleHeaderPolicyConfig`

- **What AWS does**: a continuous deployment policy's configuration carries its
  traffic configuration — the configuration type plus that type's own parameters
  — and CloudFront serializes the three values DIRECTLY on the configuration: a
  `Type` (`SingleWeight` | `SingleHeader`) beside a `SingleWeightPolicyConfig`
  (`Weight`, and a `SessionStickinessConfig` with `IdleTTL` and `MaximumTTL`
  where the policy holds sessions) or a `SingleHeaderPolicyConfig` (`Header`,
  `Value`). Recorded in the `simparity-wire-aws-v1` wire fixture
  `cloudfront-traffic-policy-weight-to-header-round-trip`, whose
  `CreateContinuousDeploymentPolicy` (201), `GetContinuousDeploymentPolicy`
  (200), `GetContinuousDeploymentPolicyConfig` (200) and
  `UpdateContinuousDeploymentPolicy` (200) bodies each carry them with the values
  the request supplied, through a round trip that switches a weight policy to a
  header one.
- **What the snapshot declares**: `ContinuousDeploymentPolicyConfig` with
  `StagingDistributionDnsNames`, `Enabled` and `TrafficConfig`, and the three
  values above nested inside that `TrafficConfig` block (as `Type`,
  `SingleWeightConfig` and `SingleHeaderConfig`) — so a client reading the
  configuration where the service writes it finds no element, and a client
  writing it there is understood by the service and by nothing else.
- **Where it is declared**:
  `src/ops/types/continuous_deployment_policy_config_wire.rs` — the one
  `ContinuousDeploymentPolicyConfig` type of this crate, which a create and an
  update submit and which both reads of a policy, the config-only read and every
  listed summary report, so one declaration decides what all of them carry. It is
  generated from `local-additions-continuous-deployment-policy-config.json`,
  which restates the snapshot's three members against the snapshot's own target
  shapes — `TrafficConfig` among them, so the spelling the snapshot declares is
  still understood and still reported — and adds the three, each targeting the
  shape the snapshot gives the same value inside `TrafficConfig`.
- **What holds the two spellings to ONE configuration**:
  `crate::state::resolve_continuous_deployment_policy_config`, which reduces a
  submitted configuration to the member state holds it in before any rule reads
  it and writes it back out in both spellings, so every answer carries the same
  values in both and no rule of this service is written twice. Emitting the
  snapshot's `TrafficConfig` block beside the three elements the recordings carry
  is DELIBERATE and a superset of the recorded wire: it is what keeps a client
  generated from the published model — every AWS SDK — able to read a policy's
  traffic configuration at all. A later byte-level parity check will see that
  extra block; it is this choice, not a regression.
- **What the pairing is**:
  `ComAmazonawsCloudfrontCloudfront20200531State::record_continuous_deployment_policy_association`
  — the create and the update of a policy name the policy back on the STAGING
  distribution the stored configuration names (recorded behaviour: the same
  fixture's two `GetDistribution` reads report it), and a staging distribution the
  policy no longer names names no policy. Not part of this overlay: both members
  are the snapshot's own.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads — the boolean its type, the enum its values,
  and every structure its type alone (codegen resolves a structure member through
  the Rust field's type, which is the modelled shape in
  `src/ops/types/shared_types.rs`).

`tests/all/continuous_deployment_policy_traffic_config_wire.rs` pins both halves:
the overlay against the snapshot, member by member, so a restatement that drops a
member or changes a target fails and nothing but those three elements may be
added; and the wire, where a configuration submitted in either spelling is read
back in both through the create, both reads, a listing and an update. If the
snapshot is ever refreshed with those elements, that suite fails — and the local
declaration should then give way to the modelled shape.

## Where the hand-written modules are DECLARED

Each module above keeps its file in `src/ops/types/`, beside the shapes it is
rendered with — a file at a generated path without the `@generated` marker is
hand-written, and an update neither overwrites nor deletes one. What cannot live
in `src/ops/types/mod.rs` is their `mod` line: that file carries `@generated`, so
a model update rewrites it listing exactly the modules the generator rendered and
drops a hand-written module's declaration from it. The `mod` lines live in
`src/ops/types_local/mod.rs` instead — a module the generator does not write,
declared from `src/service.rs`, one of the files this crate's scaffold emits once
and never regenerates — and are reached as `crate::service::types_local`. The
same arrangement is used by
`services/service-com-amazonaws-connect-amazonconnectservice` and
`services/service-com-amazonaws-opensearch-amazonopensearchservice`. The
projection that decides how a response headers policy's security headers reach
the wire (`src/ops/types/security_headers_wire.rs`) is declared there too, for the
same reason.

## After a model refresh

A refresh rewrites `src/ops/types/shared_types.rs`, into which the generator
renders the snapshot's own `ContinuousDeploymentPolicyConfig`,
`OriginAccessControlConfig` and `DistributionSummary` — the shapes the overlays
declare — and the snapshot's `ResponseHeadersPolicyConfig`, whose security-headers
member holds the projection rather than the rendered shape. Drop each rendered
declaration and leave the re-export of the local one in its place, keep the
projection as that member's type, and restate in the overlay models whatever
members the refreshed snapshot added, which is what the overlay suites above ask
for. `tests/all/hand_written_shape_declarations.rs` is what fails while a rendered
declaration is still in force: it pins that the type every generated module
resolves for each of those shapes IS the hand-written declaration.
