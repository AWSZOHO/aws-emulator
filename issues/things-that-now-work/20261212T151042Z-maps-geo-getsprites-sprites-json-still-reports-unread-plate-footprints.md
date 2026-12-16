Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-sprites-style-color-variants
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-sprites-style-color-variants geo-maps-vector-basemap-style-workflow
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.shield-md:national.height
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: e5e9447f28e9fd89d7f9b20d1e3826d2cb3a37f3

# GetSprites sprites.json still reports unread plate footprints at the shield family box, shifting every entry packed after them

## Resolution

The published footprint of the Moldovan national plate is now READ in both dimensions, and so are
the published footprints of the plates of the kite run whose figures this checkout carries, in the
per-icon footprint catalog in
`services/service-com-amazonaws-geomaps-mapsservice/src/state.rs` (`ROUTE_SHIELD_BOXES`, read by
`route_shield_box`):

  - `shield-md:national` 23x26 — the catalog carried the published width and reported the shield
    family's constant for the height, which is the row this report names; the published height is
    read now, so `$.shield-md:national.height` matches the recorded index on BOTH steps;
  - `shield-blue-pentagon` 22x23, `shield-blue-red-kite-3` 25x23 and `shield-green-red-kite-long`
    32x27, three plates that had no row at all and were reported at the box their name's digit
    capacity states at the family's height.

The catalog's doc comment no longer says a dimension may be left at the family's constant until it
is read: a dimension the published index gives a figure of its own is read like any other.

`$.shield-md:national.x` and `$.shield-md:national.y` could NOT be closed, and are narrowed out of
the key list above for the same reason the preceding report
(`20261206T090000Z-maps-geo-getsprites-sprite-index-swiss-and-moldovan-plates-and-the-offsets-after-them.md`)
narrowed them out of its own: both are the running sum of the plates packed between the Cypriot
plate and the Moldovan one — the rest of the kite run, the 37-plate `shield-hgv-*` family,
`shield-kite-*` and `shield-mashreq` — and of the row break those same widths move, so neither can
land on its published value before those plates' own published footprints are read. Those
footprints are the Issue-Keys of the open
`20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md`,
which now carries the two offsets as keys of its own, so nothing this report found is left unowned.
The published figures themselves are not reproduced in any report in this checkout and the replay
withholds recorded values.

What the fix adds beyond the catalog rows: the four plates are rows of the existing per-colour-scheme
golden table in `tests/all/map_assets.rs`
(`a_plate_is_reported_at_the_footprint_its_own_sheet_publishes`), which asserts over every style,
both colour schemes and both pixel ratios that each of them is reported at the rectangle its own
sheet publishes. The packing rule the offsets fall out of — an entry abuts the entry before it on
its row, a row is as tall as its tallest icon and a row ends only where the next icon no longer fits
— is already pinned over every entry of every sheet by
`the_iconography_abuts_in_listing_order_and_wraps_at_the_sheet_width` in the same suite, so it is not
restated.

The original report follows, unchanged.

> _Note: this issue was identified against the code base at commit `e5e9447f28e9fd89d7f9b20d1e3826d2cb3a37f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
The sprite index `GetSprites` serves for `sprites.json` reports a per-icon footprint (`width`/`height`) and sheet offset (`x`/`y`) that diverge from the published index, on BOTH sprite sheets the corpus exercises. This bundles the 2 net-new replay clusters for that one fault (one per sheet).

SHARED ROOT CAUSE

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetSprites as `GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}` with `FileName` `@httpLabel @required @pattern ^sprites(@2x)?\.(png|json)$`, output `Blob` on `@httpPayload` plus the `Content-Type`/`Cache-Control`/`ETag` headers, and NO modeled errors; the success code is the defaulted 200. So the model says nothing about the index document's structure and the recorded index IS the requirement. The published index gives every icon its own pixel `width`/`height`, and packs it so that an entry's `x` is the running sum of the footprints of the icons packed before it on its row and its `y` the sum of the heights of the rows above it. Both replayed steps answer the expected status 200 with status 200, so no HTTP status, error code or error message is involved in this divergence.

Emulator: the per-icon footprint catalog `ROUTE_SHIELD_BOXES` (services/service-com-amazonaws-geomaps-mapsservice/src/state.rs, read by `route_shield_box`) does not carry the published footprint for every plate the sheet publishes, and for one plate it carries only one of the two dimensions. Where a dimension has not been read, `route_shield_box` substitutes the shield family's constants — the width the icon name's digit capacity states at `SHIELD_HEIGHT` (= 20), and for the `shield-hgv-*` signs the family's square restriction box (= 24) — so the emulator reports a rectangle the published artwork never had. Because the packer sums footprints along a row, every entry packed AFTER a substituted plate is then reported at the offset those substituted figures add up to, and the row break that decides which entries sit on the following row moves with them, so the trailing place icons' `x`/`y` diverge too. A dimension left at the family constant is visible in the catalog itself: row `(None, "shield-md:national", 23, SHIELD_HEIGHT)` carries a read width of 23 but leaves the height at the family's 20, and the catalog's own doc comment above `ROUTE_SHIELD_BOXES` states that `shield-md:national`'s height is a figure the published index gives but this catalog has not read. That member (`$.shield-md:national.height`, with the `$.shield-md:national.x`/`.y` the packer then derives) is NOT among the replay keys carried by the open issue 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md, which is why these clusters replay unowned; that open issue is related but does not cover them, and the replay reports both clusters as net-new.

Why: a map client reads sprites.json to know where each icon lives on the sheet. A wrong `width`/`height` makes it crop the wrong rectangle out of the PNG and a wrong `x`/`y` makes it crop from the wrong place entirely, so route shields, HGV restriction signs and place icons render as fragments of their neighbours. Because the error propagates along the packing, one unread footprint corrupts every icon after it, not just its own.

Fix: the service's asset-catalog state and the sprite-index derivation that packs it — read each plate's PUBLISHED `(width, height)` into `ROUTE_SHIELD_BOXES` in state.rs (per colour scheme where the two schemes publish different figures for one plate, as the United States highway plates already are), completing `shield-md:national`'s height rather than leaving it at `SHIELD_HEIGHT`, and let the offsets fall out of the packer. Do NOT derive any dimension from the icon's name, from `SHIELD_HEIGHT` or from the restriction-sign box, and do not guess one: a footprint is the published artwork's own size. The published figures are not reproduced in this report and the replay withholds recorded values, so they must be taken from the recorded index itself; without them neither cause can be closed.

Cause 1 of 2: fixture geo-maps-sprites-style-color-variants, step task#3 — the style/colour-scheme sprite-index sheet. Expected 200, actual 200, verdict mismatch. Diverging members include `$.shield-blue-pentagon.{width,height}`, `$.shield-blue-red-kite-3.{width,height,x}`, `$.shield-green-red-kite{,-long}.{width,height,x}`, `$.shield-green-square-kite.{width,height,x}`, the 37-member `$.shield-hgv-*` family's `{width,height,x}` (and `.y` on the weight/width restriction signs), `$.shield-kite-white{,-long}`, `$.shield-mashreq`, `$.shield-md:national.{height,x,y}`, `$.shield-na`, `$.shield-rectangle-*`, `$.shield-sadc`, `$.shield-white-red-square-kite`, `$.stadium.{width,height,x,y}` and the trailing place icons' `x`/`y` (`shopping`, `ski`, `swimming`, `taxi`, `theater`, `toll-booth`, `train`, `truck-parking`, `truck-services`, `truck-weigh-station`).

Cause 2 of 2: fixture geo-maps-vector-basemap-style-workflow, step task#3 — the sprite index fetched as part of the vector-basemap style workflow, a different sheet. Expected 200, actual 200, verdict mismatch. The same plates diverge in `width`/`height`, with this sheet's own offsets (e.g. `$.shield-blue-red-kite-3.x`, `$.shield-green-red-kite.x`, `$.shield-green-square-kite.x`) and `$.truck-parking.{width,height,x,y}` rather than `$.stadium`'s, plus the same `$.shield-md:national.{height,x,y}`. This cause has its own replay step and must be re-replayed separately: fixing one sheet's catalog rows does not close the other's.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, 12 of 12 steps mismatched, 7 divergence clusters). Two clusters come back with an empty `owned_by` and an empty `stub_path`, i.e. net-new:

1. service=maps.geo | GetSprites | expected_status 200 -> actual_status 200 | verdict mismatch | fixture_id geo-maps-sprites-style-color-variants | step_key task#3 | affected_count 1.
   detail (excerpt, expected vs actual): `$.shield-blue-pentagon.width` expected 22, got 20; `$.shield-blue-pentagon.height` expected 23, got 20; `$.shield-blue-red-kite-3.width` expected 25, got 27; `$.shield-blue-red-kite-3.height` expected 23, got 20; `$.shield-blue-red-kite-3.x` expected 750, got 748; `$.shield-green-red-kite-long.width` expected 32, got 27; `$.shield-green-red-kite-long.height` expected 27, got 20; `$.shield-green-red-kite.x` expected 922, got 917; `$.shield-green-square-kite.x` expected 945, got 937; `$.shield-hgv-axle_number_restriction.width` expected 30, got 24; `$.shield-hgv-axle_number_restriction.height` expected 38, got 24; `$.shield-hgv-axle_number_restriction.x` expected 968, got 957; `$.shield-hgv-general_truck_restriction_usa.x` expected 1062, got 1029. The cluster's key list also carries `$.shield-md:national.height`, `$.shield-md:national.x`, `$.shield-md:national.y` (its `.width` does NOT diverge).

2. service=maps.geo | GetSprites | expected_status 200 -> actual_status 200 | verdict mismatch | fixture_id geo-maps-vector-basemap-style-workflow | step_key task#3 | affected_count 1.
   detail (excerpt): `$.shield-blue-pentagon.width` expected 22, got 20; `$.shield-blue-pentagon.height` expected 23, got 20; `$.shield-blue-red-kite-3.x` expected 746, got 744; `$.shield-green-red-kite.x` expected 918, got 913; `$.shield-green-square-kite.x` expected 941, got 933; `$.shield-hgv-axle_number_restriction.x` expected 964, got 953; `$.shield-hgv-general_truck_restriction_usa.x` expected 1058, got 1025. Key list likewise carries `$.shield-md:national.{height,x,y}` and `$.truck-parking.{width,height,x,y}`.

The substituted figures the emulator reports are exactly the family constants in state.rs: `SHIELD_HEIGHT = 20` (state.rs:1314) for the unread plate heights, and the restriction-sign box 24 for the `shield-hgv-*` family. state.rs:1433 shows `(None, "shield-md:national", 23, SHIELD_HEIGHT)`, and the doc comment at state.rs:1361-1367 states outright that `shield-md:national`'s height is a published figure this catalog has not read and leaves at the family's. `route_shield_box` (state.rs:1445-1455) performs the substitution via `map_or_else(|| (route_shield_width(name), SHIELD_HEIGHT), ...)`.

The GetGlyphs/GetSprites raw-asset-bytes clusters and all three GetStyleDescriptor clusters in the same replay came back with a non-empty `owned_by` and are deliberately NOT re-filed here.

## Steps to Reproduce
1. Clone this checkout, build the emulator from it and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1 — replay fixture `geo-maps-sprites-style-color-variants`, step `task#3`: `GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.json`. Compare every entry's `width`, `height`, `x` and `y` against the recorded index.
3. Observe that the plates with no published footprint in `ROUTE_SHIELD_BOXES` (and `shield-md:national`'s height, which the catalog leaves at `SHIELD_HEIGHT`) are reported at the shield family's box or the restriction-sign box, and that every entry packed after them — the rest of the shield run, the row break, and the trailing place icons' `x`/`y` — is reported at the offset those substituted figures sum to. Status is 200 as recorded; only the body diverges.
4. Cause 2 — replay fixture `geo-maps-vector-basemap-style-workflow`, step `task#3` and compare the same members against that sheet's recorded index; the same plates diverge with that sheet's own offsets.
5. Both causes are confirmed fixed only when EACH of the two steps replays with no `width`/`height`/`x`/`y` divergence on any index entry — including `$.shield-md:national.height` — so re-replay both steps, not just one.
