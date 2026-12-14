# Local additions to the Smithy model snapshot

`com-amazonaws-wellarchitected-wellarchitectedapiservicelambda.json` in this
directory is the upstream Well-Architected Tool model, kept EXACTLY as the model
update wrote it: it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh.

AWS answers the workload reads with one member that snapshot does not declare,
puts a profile at a version its `ProfileVersion` pattern cannot carry, answers
a review template's answer with one member the snapshot does not declare either,
and answers a workload's profile association with two more it does not declare.
All four are declared in this crate's own source instead, from the small overlay
model `local-additions.json` beside the snapshot, so each declaration is generated
the same way every modelled shape is — one member list, one set of constraint
traits, no hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-artifact-artifact`
(`smithy-model/local-additions.json` + `src/ops/types/report_catalog_types.rs`).

## `Workload$FTRSupported`

- **What AWS does**: `GetWorkload`, `UpdateWorkload` and the workload a milestone
  froze all carry `FTRSupported` — `false` for a workload that is not supported
  for a Foundational Technical Review, emitted rather than omitted.
- **What the snapshot declares**: `com.amazonaws.wellarchitected#Workload` with
  twenty-eight members, none of them `FTRSupported`, and no shape of that name.
- **Where it is declared**: `src/ops/types/workload_projection_types.rs`, whose
  `Workload` is the single type every workload read of this crate projects a
  stored workload record through. It is generated from `local-additions.json`,
  which restates the modelled members — with their own targets, so every length,
  pattern, range and enum constraint is captured exactly as the snapshot spells
  it — and adds the one the snapshot lacks, as a `boolean`.
- **What else is in the overlay**: only the shapes those members target, and
  only as much of each as codegen reads — the enums carry their values, the
  scalars their type and their constraint traits, the lists and maps their
  member, key and value.
- **How it reaches callers**: `src/ops/types/mod.rs` re-exports this `Workload`
  explicitly, so it takes precedence over the glob that also re-exports the
  snapshot's shape of the same name from `shared_types`.

`tests/all/workload_ftr_support.rs` pins the member on the wire for every read
that projects a workload. If the snapshot is ever refreshed with `FTRSupported`,
or with a member the overlay does not restate, that suite and
`tests/all/workload_projection_members.rs` fail — and the local declaration
should then give way to the modelled shape.

## `GetProfileInput$ProfileVersion`

- **What AWS does**: the version AWS puts a profile at is a dotted
  `<major>.<minor>.<patch>` string — `CreateProfile` answers the first of them
  and `UpdateProfile` advances the major — and `GetProfile` reads a profile AT
  such a version (`GET /profiles/{ProfileArn}?ProfileVersion=…`), so a caller
  sends back the value the create answered.
- **What the snapshot declares**: `com.amazonaws.wellarchitected#ProfileVersion`
  as `@length(1, 32)` `@pattern("^[A-Za-z0-9-]+$")`, which no dotted version
  satisfies. Enforced on the request before any handler runs, that pattern makes
  the version the service itself mints unreadable: every read at a version would
  be a `400 ValidationException` about a value the service handed the caller.
- **Where it is declared**: `src/ops/types/profile_version_read_types.rs`, whose
  `GetProfileInput` is the input schema the `get_profile` operation walks. It is
  generated from `local-additions.json`, which restates both members with their
  own bindings — `ProfileArn` as the `@required` `@httpLabel`, `ProfileVersion`
  as the `@httpQuery` member — and targets a `ProfileVersion` carrying the
  published `@length(1, 32)` and no pattern. The overlay also carries the
  `GetProfile` operation itself, because an input shape's schema takes its
  method and URI from the operation that names it.
- **How it reaches callers**: `src/ops/types/mod.rs` re-exports this
  `GetProfileInput` explicitly, so it takes precedence over the glob that also
  re-exports the snapshot's shape of the same name.

`tests/all/profile_listing_scope.rs` pins that a read at the version a create
answered resolves, and `tests/all/profile_revisions.rs` that a read at the
version a revision moved the profile to does. If the snapshot is ever refreshed
with a `ProfileVersion` the dotted form satisfies, the local declaration should
give way to the modelled shape.

## `ReviewTemplateAnswer$Status`

- **What AWS does**: `GetReviewTemplateAnswer` and `UpdateReviewTemplateAnswer`
  answer with a `Status` beside the modelled `AnswerStatus` once the template's
  lens review has been moved to a later version of its lens — the
  acknowledgement state of that upgrade, which the answers carried over from the
  previous version are waiting on. An answer of a review nothing has upgraded
  carries no such member.
- **What the snapshot declares**:
  `com.amazonaws.wellarchitected#ReviewTemplateAnswer` with fourteen members,
  none of them `Status`, and no shape of that name; `AnswerStatus` is a different
  member, publishing `ANSWERED` / `UNANSWERED`.
- **Where it is declared**: `src/ops/types/review_template_answer_types.rs`,
  whose `ReviewTemplateAnswer` is the single type every read and write of a
  review template's answer projects the stored answer through. It is generated
  from `local-additions.json`, which restates the modelled members — with their
  own targets, so every length and enum constraint is captured exactly as the
  snapshot spells it — and adds the one the snapshot lacks, targeting the
  prelude's `string`.
- **How it reaches callers**: `src/ops/types/mod.rs` re-exports this
  `ReviewTemplateAnswer` explicitly, so it takes precedence over the glob that
  also re-exports the snapshot's shape of the same name from `shared_types`.

`tests/all/answer_lens_content_members.rs` pins the member on the wire: present
for every answer of an upgraded lens review of a template, and absent while
nothing has upgraded that review. If the snapshot is ever refreshed with the
member, the local declaration should give way to the modelled shape.

## `WorkloadProfile$ProfileName` and `$ProfileDescription`

- **What AWS does**: every read that reports a workload's profile association —
  `GetWorkload`, `UpdateWorkload`, `ListWorkloads`, `GetLensReview`,
  `UpdateLensReview`, `ListLensReviews` and the workload a milestone froze —
  reports the associated profile's own `ProfileName` and `ProfileDescription`
  beside its `ProfileArn` and the `ProfileVersion` the association is pinned at,
  so a client naming a workload's profile needs no second `GetProfile`.
- **What the snapshot declares**:
  `com.amazonaws.wellarchitected#WorkloadProfile` with exactly `ProfileArn` and
  `ProfileVersion`. It does declare the two SHAPES the added members target —
  `ProfileName` and `ProfileDescription`, both `@length(3, 100)`, which
  `ProfileSummary` reports a profile by — so the added members carry the
  snapshot's own constraints.
- **Where it is declared**: `src/ops/types/workload_profile_types.rs`, whose
  `WorkloadProfile` is the single type every read of this crate projects an
  association through; `shared_types` declares no shape of that name, so there is
  one declaration rather than a shadowed pair. It is generated from
  `local-additions.json`, which restates the two modelled members at their own
  targets and adds the two the snapshot lacks.
- **How it reaches callers**: `src/ops/types/mod.rs` re-exports the module, and
  every shape that carries an association (`Workload`, `WorkloadSummary`,
  `LensReview`, `LensReviewSummary`) resolves this type through it.

`tests/all/workload_profile_metadata.rs` pins both members on the wire for every
read that reports an association. If the snapshot is ever refreshed with them, the
local declaration should give way to the modelled shape.
