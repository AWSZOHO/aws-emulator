# Local additions to the Smithy model snapshot

`com-amazonaws-aiops-aiops.json` in this directory is a snapshot of the published AWS AIOps
model and is kept EXACTLY as shipped: it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of the crate's
source and lost on the next refresh of the snapshot.

One member of this service is held to a character class WIDER than the published snapshot
states. The shapes that carry it are declared in this crate's own source instead, from a
small overlay model beside the snapshot (`local-additions.json`), so the declaration is
generated the same way every modelled shape is — one member list, one set of constraint
traits, no hand-written schema, serializer or validator. The same mechanism is used by
`services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend`
(`smithy-model/local-additions.json` + `src/ops/types/create_view_types.rs`), by
`services/service-com-amazonaws-eks-awswesleyfrontend` and by
`services/service-com-amazonaws-pcs-awsparallelcomputingservice`.

## `CreateInvestigationGroup$name` admits `!`, `?`, `@` and `;`

- **What AWS does**: an investigation group name is one or more characters drawn from the
  alphanumerics, the hyphen, the underscore, the three bracket pairs, the period, the colon,
  the space AND `!`, `?`, `@` and `;` — which is the class a refusal of a name outside it
  advertises (`[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+`, matched against the whole value), and so
  the rule a client that compiles that expression derives. Names carrying those four
  characters (`My Group!`) are served.
- **What the snapshot declares**: `@pattern("^[\-_A-Za-z0-9\[\]\(\)\{\}\.: ]+$")` on
  `StringWithPatternAndLengthLimits`. Held to that narrower class, the request boundary
  refuses names the service serves while the refusal quotes the wider class — so a caller is
  told a requirement the refused value meets. The class the wire admits is therefore declared
  here, and it is the one class both halves read: the expression a clause quotes is the
  `@pattern` of the member that was refused, rendered without the anchors a model spells a
  whole-value match with (`crate::state::applied_pattern`), so the sentence follows the
  declaration instead of restating it.
- **Where it is declared**: `src/ops/types/create_investigation_group_types.rs`, the module
  holding this operation's input type, which names `local-additions.json`. The overlay
  restates `CreateInvestigationGroupInput` against the snapshot's own members, targets and
  `@required` markings, with the four characters inside `StringWithPatternAndLengthLimits`.
  Every length bound, range, tag class and ARN class is the snapshot's own, so that one
  character class is the only thing this declaration decides for itself.
- **What else is in the overlay**: only the shapes those members target, and only as much of
  each as codegen reads — the role and key ARN strings, the retention long, the tag map with
  its key and value shapes, the tag-key list, the chat channel map with its topic ARN key and
  its ARN list, the encryption configuration with its enum, and the cross-account list with
  its structure. The `isCloudTrailEventHistoryEnabled` flag targets the Smithy prelude's
  `Boolean`, which no model file declares. No operation shape is restated, so this input
  schema carries no `@http` URI: every member of this request is a body member, and that URI
  is read only to fill `@httpLabel` placeholders.
- **What is NOT in it**: the name member of every READ of a group
  (`GetInvestigationGroupResponse`, `ListInvestigationGroups`), which keeps the snapshot's own
  shape — a response carries the name a create already admitted, and no constraint is applied
  on the way out.

`tests/all/applied_name_class.rs` pins both halves on the wire — which names a create admits
and stores, and that the class a refusal advertises decides exactly those names — beside
`tests/all/error_message_rules.rs`, which holds the refusal's sentence to the one the service
words every boundary refusal through.

## Retiring the overlay

A declaration here SHADOWS the snapshot's shape of the same name, so while the overlay stands,
a refresh that adds a member to `CreateInvestigationGroupInput`, or re-marks one, has to be
mirrored into `local-additions.json` — nothing else reads the refreshed member list. That is
the whole cost of keeping it, and it is why the overlay holds no more than that one request and
the shapes it targets.

The overlay exists for the one character class, so retire it once the published model is the
source of the wide class — not merely when one snapshot in the tree happens to spell it: drop
the `model = …` argument from the declaration, delete `local-additions.json`, and delete this
file. Run the suites above afterwards, because they decide which names the wire admits.
