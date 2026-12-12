Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-calculate-isolines-distance-threshold
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-calculate-isolines-distance-threshold
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|CalculateIsolines|2xx->2xx|$.SnappedOrigin[*]
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 06ceeeac5e52354f5d4c2d4a152028c359896970

# CalculateIsolines SnappedOrigin is a point on the synthetic grid network, not the road-network match of the requested Origin

> _Note: this issue was identified against the code base at commit `06ceeeac5e52354f5d4c2d4a152028c359896970`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CalculateIsolines

## Description
This issue carries ONE cause (Cause 1 of 1), in service geo-routes. The replay reports its cluster with stub_path "" and owned_by [] — no unimplemented operation blocks it and no OPEN issue carries its replay key. The two OPEN geo-routes issues cover other clusters and are listed as owned_by on those: 20261210T113129Z-geo-routes-route-matrix-cells-waypoint-sequencing-and-snap-results.md (CalculateRouteMatrix cells, OptimizeWaypoints sequencing, SnapToRoads results) and 20261208T171215Z-geo-routes-calculateroutes-leg-place-coordinates-are-synthesized-originalposition-is.md (CalculateRoutes leg Place coordinates); neither names CalculateIsolines or SnappedOrigin, so neither covers this. Several RESOLVED issues report this same member (20261114T030203Z, 20261123T182046Z, 20261129T220209Z, all "CalculateIsolines SnappedOrigin is the request origin rounded/quantized"); being fixed, they cover nothing, and the cluster is live against this checkout, so it is filed here as the remainder/regression. The cluster is HTTP 200 -> 200: no error code and no error message participate, so no message wording is at issue.

=== Cause 1 of 1: CalculateIsolines SnappedOrigin is not the road-network match of the requested Origin — fixture geo-routes-calculate-isolines-distance-threshold, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#CalculateIsolines (http POST /v2/isolines, code 200 [defaulted], readonly; input Origin -> Position @length 2..2 @sensitive, Destination -> Position @length 2..2, Thresholds @required, TravelMode, TravelModeOptions, OptimizeIsolineFor, OptimizeRoutingFor, IsolineGranularity, OriginOptions/DestinationOptions; output Isolines @required @length 1..5, IsolineGeometryFormat @required, PricingBucket @required header x-amz-geo-pricing-bucket, SnappedOrigin -> Position @length 2..2, SnappedDestination -> Position @length 2..2; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). SnappedOrigin is documented verbatim as "The actual point on the road network used for calculations, which may differ from the requested origin if Origin was not directly on a road." The requirement is value-independent: the two returned coordinates must be the position of the point the routing engine actually anchored the isoline search at — i.e. the nearest point of the road network, on a road the requested TravelMode may use, to the submitted Origin — so it lies ON a real road geometry and is the same anchor every threshold's reachability search starts from. It is NOT the requested Origin transformed (rounded, quantized, nudged by a fixed epsilon) and NOT a point on a synthetic lattice independent of where roads actually run.

Emulator: for the same request the emulator returns a SnappedOrigin whose longitude agrees to ~1e-7 degrees but whose latitude is displaced by ~3.7e-5 degrees (about 4 m) from the point AWS reports — replay detail for this step: "$.SnappedOrigin[0]: value_mismatch (expected -122.3421045, got -122.3421048)" and "$.SnappedOrigin[1]: value_mismatch (expected 47.6097019, got 47.6096652)". The response shape, the member presence and the HTTP status (200) are all correct; only the snapped position's value diverges. The handler obtains it from the shared road model rather than synthesizing it directly (services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_isolines.rs anchors on `state.snap(anchor.position, travel_mode)` and reports `matched` as snapped_origin/snapped_destination), and that model is documented as a UNIFORM GRID of axis-aligned roads within mapped territory (services/service-com-amazonaws-georoutes-routesservice/src/state.rs module docs: "within a mapped territory the grid below is uniform", "no road of the grid runs diagonally"). Snapping onto that lattice therefore returns the nearest lattice line rather than the nearest real road, which is why the latitude lands on a grid-spaced value instead of on the road the Origin actually sits beside.

Why: SnappedOrigin is what a client uses to show the caller where the calculation was actually anchored and to reconcile the isoline with a separately computed route or a map rendering. A point taken from a synthetic lattice is not on any road the client's basemap draws, so markers are placed off-road, the isoline boundary does not line up with the anchor a CalculateRoutes call for the same Origin would report, and any client that round-trips SnappedOrigin as a routing input (a common pattern for "use the snapped point next time") feeds back a position that was never matched to a road. Because the displacement is a property of the lattice and not of the request, it is systematic rather than a per-run jitter: the same Origin always yields the same wrong anchor.

Fix: the geo-routes shared routing state's position-matching step — the `snap` path in services/service-com-amazonaws-georoutes-routesservice/src/state.rs (and the road graph it consults, state/road_graph.rs), which is where every operation of this service derives its matched points. The CalculateIsolines handler itself only forwards what that match returns, so the correction belongs in the state/model layer and will keep the isoline search, SnappedOrigin and SnappedDestination consistent with one another; no serializer or validation change is implied (the member is emitted correctly and in range).

Traces: geo-routes-calculate-isolines-distance-threshold#task#1 (the only member of this cluster; affected_count 1).

## Evidence
Fixture geo-routes-calculate-isolines-distance-threshold, step task#1, operation CalculateIsolines, service geo-routes. Expected status 200, actual status 200 (status and response shape agree). Verdict: mismatch on the SnappedOrigin position:
  $.SnappedOrigin[0]: expected -122.3421045, got -122.3421048
  $.SnappedOrigin[1]: expected 47.6097019, got 47.6096652
The recorded (AWS) values are the road-network match of the requested Origin; the emulator's latitude is displaced by ~3.7e-5 deg (~4 m), i.e. onto its uniform synthetic grid rather than onto a road. divergence_key: service=geo-routes|CalculateIsolines|status=200->200|keys=$.SnappedOrigin[0],$.SnappedOrigin[1]. stub_path: "" (not blocked by an unimplemented operation); owned_by: [] (no open issue carries this replay key).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Take fixture geo-routes-calculate-isolines-distance-threshold, step task#1: a POST /v2/isolines CalculateIsolines request carrying an Origin position near -122.3421 / 47.6097 and a distance Thresholds entry.
3. Compare the 200 response's SnappedOrigin against the recorded one: $.SnappedOrigin[0] expected -122.3421045 vs got -122.3421048 and $.SnappedOrigin[1] expected 47.6097019 vs got 47.6096652.
4. The emulator's point is reproducible run to run (the model reads no clock or random source), so the divergence is systematic: any Origin snapped by the service's grid-based matcher comes back off the real road geometry.
