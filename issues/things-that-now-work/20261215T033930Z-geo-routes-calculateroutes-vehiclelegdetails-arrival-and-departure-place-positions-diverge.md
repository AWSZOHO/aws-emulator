Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-calculate-routes-truck-travel-mode-options-wiring-success
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-calculate-routes-truck-travel-mode-options-wiring-success geo-routes-calculate-routes-zero-max-alternatives-returns-single-route
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Arrival.Place.OriginalPosition[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Arrival.Place.Position[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Departure.Place.OriginalPosition[*]
Issue-Key: geo-routes|CalculateRoutes|2xx->2xx|$.Routes[*].Legs[*].VehicleLegDetails.Departure.Place.Position[*]
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 1350a580773b89a684606d5d026dc6d8077c3229

# CalculateRoutes VehicleLegDetails Arrival and Departure Place positions diverge: OriginalPosition quantized, Position not road-snapped

> _Note: this issue was identified against the code base at commit `1350a580773b89a684606d5d026dc6d8077c3229`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CalculateRoutes

## Description
This issue carries ONE cause (Cause 1 of 1), in service geo-routes. A fixer must close it before submitting.

=== Cause 1 of 1: CalculateRoutes leg Place coordinates are synthesized — OriginalPosition is a quantized copy of the request position instead of the position as given, and Position is a small offset from the request point instead of the road-network access point — fixture geo-routes-calculate-routes-truck-travel-mode-options-wiring-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#CalculateRoutes (http POST /v2/routes, code 200 [defaulted], readonly; input Origin -> Position @required @length min 2 max 2 @sensitive, Destination -> Position @required @length min 2 max 2 @sensitive, Waypoints, TravelMode, TravelModeOptions, MaxAlternatives @range 0..5, LegAdditionalFeatures, LegGeometryFormat; output Routes -> RouteList @required, LegGeometryFormat @required, Notices @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). Each leg's VehicleLegDetails carries Departure and Arrival, whose Place is com.amazonaws.georoutes#RouteVehiclePlace. Two of its members are at issue, and the model states each requirement verbatim:
  * OriginalPosition -> Position23 @length min 2 max 3 @sensitive, documented "Position provided in the request." This is an ECHO member: its value is not derived or computed at all, it is the coordinate the caller sent (the request's Origin / Destination / Waypoints[i] entry for that leg endpoint), reproduced with the precision the caller sent it in. Whatever number of decimal places the request coordinate carries, the response carries the same number, because it is the same number.
  * Position -> Position23 @required @length min 2 max 3 @sensitive, documented "Position in World Geodetic System (WGS 84) format: [longitude, latitude]." This is the point the service actually departs from / arrives at after matching the requested coordinate to the road network — the access point on the routable segment (consistent with the sibling members AccessPointDetails and SideOfStreet, which describe that match). It is therefore a point ON a road, displaced from OriginalPosition by however far that coordinate lies from the nearest routable segment: the displacement is a property of the network geometry around the request point, not a fixed epsilon, and it differs between a departure point that already sits on a street and an arrival point set back from one. The two members are consequently independent: OriginalPosition and Position are not expected to be near-copies of each other.
Both clusters are HTTP 200 -> 200, so no error code and no error message participate in this cause and no message wording is at issue.

Emulator: the emulator answers 200 with a structurally correct CalculateRoutes response, but both members are synthesized from the request coordinate rather than echoed and matched.
  * OriginalPosition is QUANTIZED: the request coordinate is rounded to a coarser decimal grid before being emitted, so the trailing precision of the caller's input is destroyed. Replay reports $.Routes[0].Legs[0].VehicleLegDetails.Arrival.Place.OriginalPosition[0] expected -122.3088001, got -122.3088; OriginalPosition[1] expected 47.4501999, got 47.4502; and $.Routes[0].Legs[0].VehicleLegDetails.Departure.Place.OriginalPosition[0] expected -122.3410001, got -122.341. In every instance the emitted value is the expected value with its final significant digit rounded away — the emulator is not echoing the request position, it is re-deriving an approximation of it.
  * Position is an EPSILON OFFSET of that quantized point rather than a road-network match. Replay reports Arrival.Place.Position[0] expected -122.3029601, got -122.3088401 and Position[1] expected 47.45124, got 47.4501978: the emulator's arrival Position sits a four-decimal nudge away from its own OriginalPosition (-122.3088 / 47.4502) while the recorded one is displaced by roughly six-thousandths of a degree of longitude and a thousandth of latitude — a real set-back onto a routable segment. Departure.Place.Position[0] expected -122.3409556, got -122.3408354 and Position[1] expected 47.6089359, got 47.6089085 show the same shape of error at a departure point that genuinely lies close to its street. So the emulator applies one uniform synthetic displacement everywhere, where AWS's displacement varies with the local network.

Why: a client that relies on OriginalPosition to correlate a returned leg endpoint back to the exact coordinate it submitted — the normal use of an echo member, e.g. keying a waypoint by its request position or asserting the service consumed the coordinate it was given — finds the value it sent is not the value it gets back, and a round-trip comparison fails on coordinates of ordinary GPS precision. A client that uses Position as the drivable pick-up/drop-off point (placing a curbside marker, dispatching a vehicle to the access point, measuring the walking leg from the requested address to the road) is sent to a point a fixed epsilon from the requested coordinate instead of to the road, so the access-point semantics the member exists to express — and the SideOfStreet / AccessPointDetails siblings reported alongside it — are not reproducible against the emulator.

Fix: the CalculateRoutes handler's leg-detail construction and the position serialization it feeds. OriginalPosition must be carried through from the parsed request's Origin / Destination / Waypoints entry for that leg endpoint without any rounding, quantization or reformatting step (the defect is a lossy numeric normalization applied on the way out, so removing the rounding is the whole fix for that member). Position must come from the emulator's road-network / snapping component — the same component that produces SnapToRoads' SnappedPosition and CalculateIsolines' SnappedOrigin — resolving the requested coordinate to the nearest routable segment and its access point, instead of from a constant coordinate offset. Note the two OPEN geo-routes issues do NOT cover this cluster and are listed as owned_by on other clusters: 20261212T053159Z-geo-routes-calculateisolines-snappedorigin-is-a-point-on-the-synthetic.md (CalculateIsolines SnappedOrigin) and 20261210T113129Z-geo-routes-route-matrix-cells-waypoint-sequencing-and-snap-results.md (CalculateRouteMatrix cells, OptimizeWaypoints sequencing, SnapToRoads snap results). Several RESOLVED issues report this same CalculateRoutes leg-Place family (20261208T171215Z-..., 20261206T014732Z-..., 20261201T225742Z-..., 20261126T142543Z-...); being fixed they cover nothing, and this cluster is live against this checkout, so it is filed here as the remainder/regression. The replay reports it with stub_path "" and owned_by [], so no unimplemented operation blocks it and no open issue carries its replay key.

Traces: geo-routes-calculate-routes-truck-travel-mode-options-wiring-success#task#1 (representative) and geo-routes-calculate-routes-zero-max-alternatives-returns-single-route#task#1 — both HTTP 200 -> 200, both diverging on the same seven Arrival/Departure Place coordinate members.

## Evidence
Fixture geo-routes-calculate-routes-truck-travel-mode-options-wiring-success, step task#1 (verdict mismatch, expected_status 200, actual_status 200). Divergence key service=geo-routes|CalculateRoutes|status=200->200. Expected vs actual, verbatim from the replay:
  $.Routes[0].Legs[0].VehicleLegDetails.Arrival.Place.OriginalPosition[0]: expected -122.3088001, got -122.3088
  $.Routes[0].Legs[0].VehicleLegDetails.Arrival.Place.OriginalPosition[1]: expected 47.4501999, got 47.4502
  $.Routes[0].Legs[0].VehicleLegDetails.Arrival.Place.Position[0]: expected -122.3029601, got -122.3088401
  $.Routes[0].Legs[0].VehicleLegDetails.Arrival.Place.Position[1]: expected 47.45124, got 47.4501978
  $.Routes[0].Legs[0].VehicleLegDetails.Departure.Place.OriginalPosition[0]: expected -122.3410001, got -122.341
  $.Routes[0].Legs[0].VehicleLegDetails.Departure.Place.Position[0]: expected -122.3409556, got -122.3408354
  $.Routes[0].Legs[0].VehicleLegDetails.Departure.Place.Position[1]: expected 47.6089359, got 47.6089085
Same cluster, second member: geo-routes-calculate-routes-zero-max-alternatives-returns-single-route#task#1.

The pattern, stated independently of these particular numbers: every OriginalPosition component the emulator emits equals the expected component with its last significant decimal digit rounded away, i.e. the request coordinate re-derived at coarser precision rather than echoed (Smithy RouteVehiclePlace$OriginalPosition: "Position provided in the request."). Every Position component the emulator emits sits a fixed four-decimal nudge from its own OriginalPosition, whereas the recorded Position is displaced from the request coordinate by a network-dependent amount (large at the arrival point that is set back from a street, small at the departure point already on one), i.e. an access point on a routable segment (Smithy RouteVehiclePlace$Position @required: "Position in World Geodetic System (WGS 84) format: [longitude, latitude]", with sibling AccessPointDetails / SideOfStreet). Status 200 and the response shape are correct in both fixtures; no error code or message is involved. Host, port, request id and timestamp values in the recordings are per-run and are not part of this requirement.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) and look at fixture geo-routes-calculate-routes-truck-travel-mode-options-wiring-success, step task#1 (and geo-routes-calculate-routes-zero-max-alternatives-returns-single-route, step task#1).
3. Each step POSTs /v2/routes (CalculateRoutes) with an Origin and Destination whose longitude/latitude carry full precision (7 decimal places) and with TravelMode/TravelModeOptions respectively MaxAlternatives=0 set.
4. Read $.Routes[0].Legs[0].VehicleLegDetails.Departure.Place and .Arrival.Place in the 200 response.
5. Compare OriginalPosition against the coordinate sent in the request: the emulator returns it rounded to fewer decimals instead of byte-for-byte as submitted.
6. Compare Position against OriginalPosition and against the recorded response: the emulator's Position is a constant small offset from its own OriginalPosition, while the recording's Position is displaced by a network-dependent distance onto a routable segment (noticeably larger at the arrival endpoint, smaller at the departure endpoint).

## Resolution: cause 1 — both contracts already hold in this checkout; pinned further, no behaviour change

Replay of both fixtures of this cluster passes against this checkout and all four replay keys of
this issue report `fixed`. The two rules the report derives are what the handler implements:

* `OriginalPosition` is the coordinate of the request entry that leg endpoint stands for, carried
  out with nothing applied to it: `src/ops/calculate_routes.rs`
  (`SequencePoint::submitted_position` → `state::echoed_position`, which hands the parsed double
  back unchanged), used by `vehicle_place`, `pedestrian_place` and the pass-through place alike.
  Nothing quantizes it.
* `Position` is the point the road matcher resolved for that same entry:
  `SequencePoint::reported_position` reports `ComAmazonawsGeoroutesRoutesserviceState::snap`'s
  projection onto the nearest carriageway the travel mode may use — the same matcher behind
  `SnapToRoads`' `SnappedPosition` and `CalculateIsolines`' `SnappedOrigin`, and the point the
  leg's own geometry begins and ends at. Nothing offsets the echo; how far the match moves a
  coordinate is decided by the roads near it, which the suites below and `response_detail.rs`
  assert by comparing cases against each other.

The recorded arrival `Position` sits ~470 m from the submitted coordinate because that is where
AWS's own road data carries a routable segment; this network carries one every ~55 m of mapped
territory, so its access point is nearer. That magnitude is a datum of AWS's road graph, not a rule
a matcher can be made to follow, and the report states the rule as a network-dependent displacement
rather than as that number.

Added by this change:

* `tests/all/leg_place_request_correlation.rs` — which REQUEST ENTRY each leg place answers for,
  over six rows (waypoint count, which waypoints are passed through, four travel modes so both
  leg-detail shapes, coordinates on the roads and between them, both hemispheres, four and nine
  decimal places): the echo is the entry's own coordinate by `f64::to_bits`, `WaypointIndex` names
  the waypoint's index IN THE REQUEST — proven apart from the leg's ordinal by rows where a
  pass-through waypoint precedes a stop — and is absent on the route's own origin and destination,
  `Position` agrees with what `SnapToRoads` resolves for that same coordinate and terminates the
  leg's geometry, and a stop shared by two legs reports one echo and one matched point in both.
* `tests/all/response_detail.rs` — the snap-agreement tolerance it already owned is now
  `pub(crate)`, so the new suite reads it rather than keeping a second copy.
