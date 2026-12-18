# Local additions to the Smithy model snapshot

`com-amazonaws-invoicing-invoicing.json` in this directory is a snapshot of the published
AWS Invoicing model and is kept EXACTLY as shipped: it is a third-party artefact consumed
at build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a
reader of the crate's source and lost on the next refresh of the snapshot.

`local-additions.json` beside it is the overlay model such an edit would otherwise have
to be made in: a shape declared there is generated the same way every modelled shape is —
one member list, one set of constraint traits, no hand-written schema, serializer or
validator. The same mechanism is used by
`services/service-com-amazonaws-iot-awsiotservice`
(`smithy-model/local-additions.json` + `src/ops/types/delete_v2_logging_level_types.rs`)
and by `services/service-com-amazonaws-ssm-amazonssm`.

## There are no local additions: the overlay is EMPTY

The overlay carried one shape: `CreateProcurementPortalPreferenceRequest`, restated so its
`ProcurementPortalName` member admitted the set the service serves. An earlier snapshot
declared that enum WITHOUT `JAGGAER`, a portal the service onboards, so against the
snapshot a request naming it would have been refused for a portal AWS serves and a refusal
would have advertised a set narrower than the one the service holds values to.

The snapshot now declares the whole set — `SAP_BUSINESS_NETWORK`, `COUPA`, `JAGGAER`, `ZIP`
and `CUSTOM` — and documents what each of them means, including the member rules a `CUSTOM`
preference follows (`smithy_query(query="shape",
shape="CreateProcurementPortalPreferenceRequest")`). So there is nothing left for an
overlay to restate, and the create request is read by the shape rendered from the snapshot
like every other request of this crate:

- `src/ops/create_procurement_portal_preference.rs` takes its `Input` and `INPUT_SCHEMA`
  from the rendered `CreateProcurementPortalPreferenceInput`, so the value set a refusal
  advertises is the snapshot's own, in the order the snapshot declares it.
- `src/ops/types/procurement_portal_value_set.rs` — still a HAND-WRITTEN module, declared
  from `src/ops/types_local/mod.rs` — no longer declares a shape. What it declares is the
  one distinction the enum's documentation draws and no constraint trait can express:
  `CUSTOM` names NO procurement portal (it asks for an event per matching e-invoice
  "instead of delivering e-invoices to a procurement portal"), so the portal catalog
  `ListProcurementPortals` reports, the suppliers `ListProcurementPortalSuppliers` walks
  and the `PortalIdentifier` resolution in `src/state.rs` are built on
  `PROCUREMENT_PORTAL_NAMES`, the enum's values minus that one, while a WRITE admits every
  value the enum declares. Its own `#[cfg(test)]` test pins that partition against the
  rendered value set, so a refreshed snapshot cannot leave the two disagreeing.
- The members that configure a portal CONNECTION, which the snapshot documents as
  unsupported for a `CUSTOM` preference, are refused by one rule every write of a
  preference reaches (`crate::state::check_custom_preference_members`), beside the contact
  rule both writes state (`crate::state::check_contacts`).

`tests/all/custom_procurement_portal_preference.rs` drives that set and those rules over
the wire, beside `tests/all/aws_supported_procurement_portals.rs` (which portal a write
accepts and a read reports), `tests/all/portal_value_set_advertised.rs` (the correspondence
between the set a refusal advertises and the set a write accepts) and
`tests/all/portal_set_governs_every_portal_surface.rs` (the catalog and the
`PortalIdentifier` resolution).
