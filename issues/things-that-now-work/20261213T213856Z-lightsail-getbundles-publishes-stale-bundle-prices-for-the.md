Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-catalog-get-bundles
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-catalog-get-bundles
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetBundles|2xx->2xx|$.bundles[*]
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 634cb7afa8c0f62bdc369eb28255e6d26c0c8e21

# lightsail GetBundles publishes stale bundle prices for the larger and Windows bundles

> _Note: this issue was identified against the code base at commit `634cb7afa8c0f62bdc369eb28255e6d26c0c8e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBundles

## Description
1 net-new wire cause, service=lightsail, an HTTP 200 vs 200 body divergence: the static bundle catalog the emulator serves from GetBundles diverges from AWS's catalog from list index 49 onward — every bundle in that tail is served with a different `price` than AWS publishes for the same `bundleId`, so the comparator reports each expected bundle element as missing and each served element as extra even though every other member of the element matches. A fixer MUST close this cause before submitting.

Cause 1 of 1: GetBundles serves the wrong price for the large Linux/Unix and the Windows bundles (fixture lightsail-catalog-get-bundles, step task#1).
AWS: Smithy GetBundles returns bundles -> BundleList of Bundle, whose `price` member targets float and is documented "The price in US dollars (5.0) of the bundle", keyed by `bundleId` (NonEmptyString, "The bundle ID (micro_x_x)"). The catalog is reference data the service publishes, not per-request state: for a given bundleId every other member (cpuCount, diskSizeInGb, instanceType, isActive, name, power, ramSizeInGb, transferPerMonthInGb, supportedPlatforms, publicIpv4AddressCount) matches the recording exactly, so the only divergence is the price AWS quotes for that bundleId. Recorded behavior: the recording shows the per-bundleId prices AWS serves — e.g. m_12xlarge_1_0 at 1764.0, m_16xlarge_1_0 at 2344.0, m_large_win_1_0 at 134.0 — and the divergence spans bundles[49] through bundles[99], i.e. the whole tail of the list covering the large Linux/Unix bundles and the WINDOWS-platform bundles.
Emulator: the same bundleIds are served with lower prices — m_12xlarge_1_0 at 1684.0 (80 less), m_16xlarge_1_0 at 2244.0 (100 less), m_large_win_1_0 at 104.0 (30 less) — and the gap is not a constant offset, so the emulator's price table for this tail is simply a different (stale) set of figures rather than a uniform adjustment. Hypothesis: the catalog was seeded from an older Lightsail price list, or the per-bundle public-IPv4/Windows-licence component was omitted when the table was built.
Why: a client that reads GetBundles to price a plan, to pick the cheapest bundle meeting a power/RAM requirement, or to reconcile projected against billed cost gets a figure AWS does not quote for that bundleId, so cost estimation and bundle-selection logic silently produce wrong answers; because the divergence is confined to the large and Windows bundles, a client that validates against a small bundle sees nothing wrong.
Fix: the static bundle catalog in the lightsail service's state/catalog data (the table behind GetBundles) must carry AWS's published price for every bundleId in the tail from index 49 onward, including the WINDOWS-platform bundles; the GetBundles handler serves that table unchanged. The 51 affected bundleIds are those reported under the cluster's divergence key.
Traces: lightsail-catalog-get-bundles#task#1.

This cluster is a 200 vs 200 body divergence: no HTTP status, error code or error message diverged for GetBundles in this sweep, so no message-text requirement is at stake here.

Open issue 20261207T191606Z-lightsail-getblueprints-publishes-a-blueprint-catalog-whose-membership.md covers the sibling BLUEPRINT catalog (GetBlueprints membership and order) and owns that operation's clusters in this sweep; it carries no GetBundles replay key and does not gate this step (this cluster is reported with owned_by empty), and the price table is separate data from the blueprint list, so fixing the blueprint catalog does not close this cause.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-dc9d7b9acca74c798881117b548a2b42-1797195770762): 71 fixtures replayed, steps_total 561, steps_passed 444, steps_mismatched 116, steps_errored 1, steps_blocked 0, score_pct 79.1, emulator_up true ("/__admin/health answered 200 and the :43047 data listener accepts"), bootstrap_signal false. 79 divergence clusters, every one service=lightsail; this one is net-new (owned_by empty, stub_path empty).

GetBundles — fixture lightsail-catalog-get-bundles, step task#1, expected 200 / actual 200, verdict mismatch, affected_count 1.

Divergence key: "service=lightsail|GetBundles|status=200->200|keys=$.bundles[49],$.bundles[50],$.bundles[51],$.bundles[52],$.bundles[53],...,$.bundles[99]" — 51 consecutive list positions.

Detail (first three elements, verbatim):
- "$.bundles[49]: missing (expected {'bundleId': 'm_12xlarge_1_0', 'cpuCount': 48, 'diskSizeInGb': 1280, 'instanceType': '12xlarge', 'isActive': True, 'name': '12Xlarge', 'power': 7500, 'price': 1764.0, 'publicIpv4AddressCount': 1, 'ramSizeInGb': 384.0, 'supportedPlatforms': ['LINUX_UNIX'], 'transferPerMonthInGb': 10240}, got {'price': 1684.0, ...same other members...})"
- "$.bundles[50]: missing (expected {'bundleId': 'm_16xlarge_1_0', ..., 'price': 2344.0, ...}, got {'price': 2244.0, ...same other members...})"
- "$.bundles[51]: missing (expected {'bundleId': 'm_large_win_1_0', ..., 'price': 134.0, 'supportedPlatforms': ['WINDOWS'], ...}, got {'price': 104.0, ...same other members...})"

In each pair every member other than `price` is identical between expected and actual, which is what identifies the price table — not the catalog's membership or ordering — as the diverging data. The figures above are AWS's published prices for those bundleIds as recorded, not per-run values.

Model citations from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Bundle.price (float, "The price in US dollars (5.0) of the bundle"), Bundle.bundleId (NonEmptyString, "The bundle ID (micro_x_x)"), Bundle.supportedPlatforms (InstancePlatformList), Bundle.publicIpv4AddressCount (integer).

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect lightsail-catalog-get-bundles#task#1.
3. By hand: call GetBundles and compare the returned list against AWS's catalog by bundleId. Every element up to index 48 matches; from index 49 onward (the large Linux/Unix bundles and all WINDOWS-platform bundles) the `price` member differs while every other member is identical — e.g. m_12xlarge_1_0 is served at 1684.0 instead of 1764.0, m_16xlarge_1_0 at 2244.0 instead of 2344.0, m_large_win_1_0 at 104.0 instead of 134.0.
4. Confirm the scope by filtering the response to supportedPlatforms == ['WINDOWS'] — every Windows bundle's price diverges.

## Resolution (partial — what was fixed, and what is still open)

Fixed: the bundle catalog in `services/service-com-amazonaws-lightsail-lightsail-20161128/src/state/bundles.rs` now carries the published figure for every bundleId this report, the replay and the model give evidence for — `m_12xlarge_1_0` at 1764.0, `m_16xlarge_1_0` at 2344.0 and `m_large_win_1_0` at 134.0 — and the derivation behind the stale tail is gone: that family's Windows column is no longer computed as its Linux/Unix price plus the general-purpose family's per-vCPU licence (the recorded 16 GB Windows row is $60 above its Linux/Unix row where the general-purpose row of the same size and vCPU count is $30 above its own), and its two largest Linux/Unix rows are no longer extrapolated from the 256 GB row. Replay of `lightsail-catalog-get-bundles#task#1` confirms `$.bundles[49]`, `[50]` and `[51]` now match; the suite `tests/all/bundle_published_prices.rs` pins the rule over both families and every column.

Still open, and the reason this report's replay key `lightsail|GetBundles|2xx->2xx|$.bundles[*]` has not cleared: the recorded list runs on past the rows this checkout can identify. After the fix the divergence starts at `$.bundles[52]` and continues to `[71]` and beyond, i.e.

- the memory-optimized Windows rows above the 16 GB one (`m_xlarge_win_1_0` through `m_16xlarge_win_1_0`): nothing available here prices them, so they carry known-unverified placeholder figures, marked as such in that table's doc comment, to be replaced row by row as a recording prices them; and
- the positions from `$.bundles[58]` on, where this catalog's 58 rows end and the recorded one continues: the bundleIds of those rows are named nowhere in this checkout, so the rows cannot be published yet.

A later sweep that reports those bundleIds and figures should reopen this cluster with them.
