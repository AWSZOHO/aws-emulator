# Local additions to the Smithy model snapshot

`com-amazonaws-connect-amazonconnectservice.json` in this directory is a snapshot of the
published Amazon Connect model and is kept EXACTLY as shipped: it is a third-party artefact
consumed at build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a
reader of the crate's source and lost on the next refresh of the snapshot.

One member this service SERVES is not declared by the published snapshot. The shape that
carries it is declared in this crate's own source instead, from a small overlay model beside
the snapshot (`local-additions.json`), so the declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no hand-written schema or
serializer. The same mechanism is used by `services/service-com-amazonaws-aiops-aiops`
(`smithy-model/local-additions.json` + `src/ops/types/create_investigation_group_types.rs`),
by `services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend` and by
`services/service-com-amazonaws-eks-awswesleyfrontend`.

## `ContactFlow$IsDefault`

- **What AWS does**: a read of a flow (`DescribeContactFlow`) carries an `IsDefault` member
  beside the flow's other metadata, as the WORD rather than as a JSON boolean — the recorded
  read of a flow a caller created carries `"IsDefault": "false"`. A client that reads
  `response.ContactFlow.IsDefault` therefore gets a value, and one that distinguishes the
  flows the service provisions from the flows a caller created has something to read it from.
- **What the snapshot declares**: nothing — the published `ContactFlow` structure has no such
  member, so the generated wire type cannot carry it and the member is dropped on the way out.
- **Where it is declared**: `src/ops/types/shared_types.rs`, the module holding the shared
  `ContactFlow` type, which names `local-additions.json` for that one shape. The overlay
  restates `ContactFlow` against the snapshot's own members and targets, with `IsDefault`
  added last and targeting the snapshot's own unconstrained `String` — the type the recorded
  value has. Every other member, every length bound, pattern and enum is the snapshot's own,
  so that one member is the only thing this declaration decides for itself.
- **Where the value comes from**: `ContactFlowRecord::is_default` in `src/state.rs`, set when
  the flow is stored — true for the DEFAULT flows an instance is provisioned with
  (`DEFAULT_CONTACT_FLOWS`), false for the samples beside them and for every flow a caller
  creates. It is read off the stored flow, never taken from the request.
- **What is NOT in the overlay**: `ContactFlowSummary`, which `ListContactFlows` returns, and
  every other shape of the flow plane; they keep the snapshot's own declaration, since no
  recorded listing carries this member.

`tests/all/contact_flow_and_queue_mutations.rs` pins the member on the wire — that a read of
each provisioned default flow, of each sample and of a caller-created flow reports the value
the stored flow carries.

## Retiring the overlay

A declaration here SHADOWS the snapshot's shape of the same name, so while the overlay stands,
a refresh that adds a member to `ContactFlow`, or re-marks one, has to be mirrored into
`local-additions.json` — nothing else reads the refreshed member list. That is the whole cost
of keeping it, and it is why the overlay holds no more than that one shape and the shapes it
targets.

The overlay exists for the one member, so retire it once the published model declares
`ContactFlow$IsDefault`: drop the `model = …` argument from the declaration, delete
`local-additions.json`, and delete this file. Run the suite above afterwards, because it
decides what a flow read reports.
