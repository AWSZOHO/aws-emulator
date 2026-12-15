# Local additions to the Smithy model snapshot

`com-amazonaws-s3tables-s3tablebuckets.json` in this directory is a snapshot of
the published Amazon S3 Tables model and is kept EXACTLY as shipped: it is a
third-party artefact consumed at build time by `#[smithy_macros::smithy]`, so an
edit there would be invisible to a reader of the crate's source and lost on the
next refresh.

AWS answers one of this service's reads with a member set NARROWER than that
snapshot declares: one member the snapshot marks `@required` is absent from the
recorded body. That shape is declared in this crate's own source instead, from a
small overlay model beside the snapshot (`local-additions.json`), so the
declaration is generated the same way every modelled shape is — one member list,
one set of constraint traits, no hand-written schema or serializer. The same
mechanism is used by
`services/service-com-amazonaws-applicationsignals-applicationsignals`
(`smithy-model/local-additions.json` + `src/ops/types/recurrence_rule_types.rs`)
and by `services/service-com-amazonaws-codeconnections-codeconnections-20231201`.

## `GetTableResponse.modifiedBy` on a table nothing has modified

- **What AWS does**: the INSTANT a record last changed is answered on every read
  — a table that still stands as its `CreateTable` left it last changed when it
  was created, so `GetTable` answers `modifiedAt` as the create's instant and
  advances it on every write that changes the table (recorded 200 bodies of
  `GetTable` carry the member on freshly created tables, and `ListTables`, the
  other view of the same record, carries its own `modifiedAt` on every row). The
  IDENTITY of the modifier stands for a modification that actually happened: a
  read of a table nothing has changed since its create is answered 200 with no
  `modifiedBy` at all, and the member appears once something has changed the
  table — a rename, a metadata-location update, a metadata commit — as the
  account that made that change.
- **What the snapshot declares**: `GetTableResponse` with `modifiedBy` (target
  `AccountId`, `@length(12, 12)`, `@pattern("^[0-9].*$")`) `@required`, beside
  the fourteen other members.
- **Where it is declared**: `src/ops/types/get_table_types.rs`, generated from
  `local-additions.json`, which restates the shape with that one member optional
  and against the snapshot's own targets, so every length, pattern and enum value
  set is captured exactly as the snapshot spells it. What the two members CARRY is
  `crate::state::Table::modification`, which a create leaves unset and
  `Table::record_modification` is the one place that writes:
  `Table::last_changed_at` falls back to the create's instant, which is what the
  read and the listing row answer, while the account is reported only from a
  modification the record carries.

## What else is in the overlay

Only the shapes those members target, and only as much of each as codegen reads:
the strings with their length and pattern, the two enums with their value sets,
the namespace list with its element target. `ManagedTableInformation` is reached
only as a member target, where codegen takes the member list from the member's
own Rust type — generated from the snapshot, in `src/ops/types/get_table_types.rs`
— so the overlay declares it as the structure it is and restates no member of it.

`tests/all/table_modification_stamp.rs` pins both halves: the instant and the
identity a read answers before and after every class of write that changes one
record, beside the listing row of the same table, and — in
`the_local_additions_overlay_restates_the_snapshot_but_for_the_modifier_identity`
— that the overlay restates the snapshot in everything else. If the snapshot is
ever refreshed without that `@required` trait, the local declaration should
give way to the modelled shape.
