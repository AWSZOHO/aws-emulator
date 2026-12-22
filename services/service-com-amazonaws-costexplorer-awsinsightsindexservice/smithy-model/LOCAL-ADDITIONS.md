# Local additions to the Smithy model snapshot

`com-amazonaws-costexplorer-awsinsightsindexservice.json` in this directory is a snapshot of
the published AWS Cost Explorer model and is kept EXACTLY as shipped: it is a third-party
artefact consumed at build time by `#[smithy_macros::smithy]`, so an edit there would be
invisible to a reader of the crate's source and lost on the next refresh of the snapshot.

ONE ENUMERATED TYPE of this service admits values the snapshot does not declare. The shapes
that carry it are declared in this crate's own source from a small overlay model beside the
snapshot (`local-additions.json`), so the declaration is generated the same way every
modelled shape is — one member list, one set of constraint traits, no hand-written schema,
serializer or validator. The same mechanism is used by
`services/service-com-amazonaws-iot-awsiotservice`,
`services/service-com-amazonaws-eks-awswesleyfrontend` and
`services/service-com-amazonaws-pcs-awsparallelcomputingservice`.

## `Metric` admits four more metrics

- **What AWS does**: the two forecast operations take a metric of `BLENDED_COST`,
  `UNBLENDED_COST`, `AMORTIZED_COST`, `NET_UNBLENDED_COST`, `NET_AMORTIZED_COST`,
  `USAGE_QUANTITY`, `NORMALIZED_USAGE_AMOUNT`, `LIST_COST`, `CONTRACTED_COST`,
  `BILLED_COST`, `PUBLIC_EQUIVALENT_BILLED_COST`, `PUBLIC_ON_DEMAND_COST`,
  `ESTIMATED_CONTRACTED_COST`, `ESTIMATED_SAVINGS_AMOUNT`,
  `PUBLIC_EQUIVALENT_EFFECTIVE_COST`, `EFFECTIVE_COST` or `RECOMMENDED_COMMITMENT_AMOUNT`,
  and a value outside that set is refused with the whole set listed in the clause — which is
  how a caller discovers it.
- **What the snapshot declares**: `Metric` with the first thirteen values only, so a request
  naming one of the last four would be refused for a metric the service accepts, and a
  refusal would advertise a set narrower than the one the service holds values to.
- **Where it is declared**: the two inputs that carry the type —
  `src/ops/types/get_cost_forecast_types.rs` and
  `src/ops/types/get_usage_forecast_types.rs` — each naming `local-additions.json`, which
  restates those shapes against the snapshot's own members and `@required` markings so each
  request is read exactly as the snapshot binds it, with the wider value set on the one enum.
  `ops::types::METRIC_VALUES`, the catalog this crate renders of that set, carries the same
  values. The value set a caller reads off a refusal is stated in the order the front door
  walks its table of the admissible values
  (`service_common::validation_message::in_hashed_enum_order`), which is derived from the
  values themselves — so an added value needs nothing beyond this declaration.

## What else is in the overlay

Only the shapes those member lists target, and only as much of each as codegen reads:
`Granularity` with the three values the snapshot declares, `BillingViewArn` and
`PredictionIntervalLevel` with the constraints the snapshot spells for them, and
`DateInterval` and `Expression` as the structures they are — each of those two is declared
in full from the SNAPSHOT in `src/ops/types/`, and a member that targets a structure carries
only its target's shape type, so the overlay needs no member list for either.

`tests/all/granularity_refusal.rs` pins the wider set on the wire — every metric the
operations that take one admit, and a value outside the set refused with the whole set listed
in the order the service lists it. If the snapshot is ever refreshed with the four values,
the local declarations should give way to it: drop the `model = …` argument from the two
declarations and delete the overlay entries.
