Issue-Source: trace-sweep-divergence
Issue-Trace: directconnect-catalog-describe-locations
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: directconnect-catalog-describe-locations
Issue-Shape-Id: com.amazonaws.directconnect#OvertureService
Issue-Key: directconnect|DescribeLocations|2xx->2xx|$.locations[*]
Issue-Finder-Service: com.amazonaws.directconnect#OvertureService
Issue-Trace-Services: com.amazonaws.directconnect#OvertureService
Issue-Commit: 871198f180af7bc12808ad88a1ef6d7718e180a2

# DescribeLocations publishes placeholder us-west-2 rows at the tail of the location catalog

> _Note: this issue was identified against the code base at commit `871198f180af7bc12808ad88a1ef6d7718e180a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocations

## Description
Cause 1 of 1 — the last two elements of the `us-west-2` location list are catalogued guesses rather than the locations AWS publishes (fixture `directconnect-catalog-describe-locations`, step `task#1`).

AWS: `DescribeLocations` takes `smithy.api#Unit` and answers 200 with `Locations.locations` (`LocationList` of `Location`), each row carrying `locationCode`, `locationName`, `region`, `availablePortSpeeds`, `availableProviders`, `availableMacSecPortSpeeds` and `availableBillingModes` (Smithy: `com.amazonaws.directconnect#DescribeLocations` -> output `Locations`; shape `Location`; errors `DirectConnectClientException` (400) / `DirectConnectServerException` (500)). The model does not enumerate WHICH locations exist, so the contents and the ORDER of the list are recorded behavior only: the recorded `us-west-2` response publishes ten locations in a fixed order, and its 9th element (`$.locations[8]`) is the location whose `locationCode` is `DBLV1` and whose `locationName` is `DataBank LAS1`, in `region` `us-west-2`, landing `10G` and `100G` with MACsec on both, publishing the delivery partners `TDS`, `Cogent`, `Verizon`, `zayo`, `Fusion`, `COX`, `CenturyLink / Lumen`, and publishing `PayAsYouGo` plus the five-tier flat-rate ladder whose nearest band is `us-west-1` (`FlatRateTier1` -> `us-west-1`, `FlatRateTier2` -> `us-east-2`/`eu-west-1`/`us-east-1`/`us-west-2`, and so on). The 10th element (`$.locations[9]`) likewise diverges. Each of the first eight recorded elements matches, so this is not an ordering or a rendering fault: the rendering of port speeds, MACsec speeds, provider order and billing modes all agree on the elements the catalog does hold, and only the identities of the tail rows are wrong.

Emulator: the replay reports `$.locations[8]` as the catalogued placeholder row `locationCode` `FlexHB1` / `locationName` `Flexential Hillsboro, Hillsboro, OR` (`1G`,`10G`,`100G`,`400G`, a seven-name Megaport/Zayo/CenturyLink/AT&T/PacketFabric/Telus/Arelion roster, and only the first two Pacific Northwest flat-rate tiers) where the recording publishes `DBLV1` / `DataBank LAS1`, and `$.locations[9]` is the second placeholder row (`T5PDX` / `T5@Portland, Hillsboro, OR`) where the recording publishes a different location again. Both responses are 200 with a ten-element list, so the divergence is purely in the two tail rows' content. The catalog source itself documents these two rows as placeholders standing where the recorded elements belong.

Why: `DescribeLocations` is the operation a client uses to choose a `location` for `CreateConnection` / `CreateInterconnect` / `CreateLag`, and its answer is the authoritative set of codes those calls accept. A client that enumerates the Region's locations and then creates a connection at a code it read back — or that asserts on a location's port speeds, MACsec eligibility, delivery partners or flat-rate tiers before provisioning — is handed two location codes AWS does not publish in `us-west-2` and never sees the two it does, so capacity/partner/billing selection driven off the catalog picks a site that does not exist and misses one that does. Tests that pin the published list or count per-location capability also diverge.

Fix: the seeded location catalog in this service's state, not the handler. `DescribeLocations` is a pure read that renders whatever the store holds for the signed Region, so the two tail `CatalogLocation` rows of the `us-west-2` block must be replaced with the locations the recording publishes at those positions, in the recorded order, keeping the Region's list ten elements long — `DBLV1` / `DataBank LAS1` at index 8 with the recorded speeds, MACsec eligibility, provider roster and the `us-west-1`-nearest five-tier ladder, and the recorded 10th element after it. Any new provider names the recorded roster introduces must also be added to the shared delivery-partner ordering the renderer publishes rosters from, so they are emitted in published order.

Traces: fixture `directconnect-catalog-describe-locations`, step `task#1` (divergence key `service=directconnect|DescribeLocations|status=200->200|keys=$.locations[8],$.locations[9]`). Catalog rows: `services/service-com-amazonaws-directconnect-overtureservice/src/state/published_locations.rs` lines 816-848 (the two rows the module's own comments mark as catalogued placeholders); handler `services/service-com-amazonaws-directconnect-overtureservice/src/ops/describe_locations.rs` lines 157-174. No open issue covers this operation; the three existing `directconnect`-matching issues are CloudFormation resource-type and Service Quotas catalog findings, not Direct Connect's location catalog.

## Evidence
Fixture `directconnect-catalog-describe-locations`, step `task#1`, verdict `mismatch`, expected status 200, actual status 200.

Expected `$.locations[8]`:
  {"locationCode": "DBLV1", "locationName": "DataBank LAS1", "region": "us-west-2",
   "availablePortSpeeds": ["100G", "10G"], "availableMacSecPortSpeeds": ["100G", "10G"],
   "availableProviders": ["TDS", "Cogent", "Verizon", "zayo", "Fusion", "COX", "CenturyLink / Lumen"],
   "availableBillingModes": [{"billingMode": "PayAsYouGo", "availablePortSpeeds": ["100G", "10G"]},
     {"billingMode": "FlatRateTier1", "availablePortSpeeds": ["10G", "100G"], "includedRegions": ["us-west-1"]},
     {"billingMode": "FlatRateTier2", "availablePortSpeeds": ["10G", "100G"], "includedRegions": ["us-east-2", "eu-west-1", "us-east-1", "us-west-2"]},
     {"billingMode": "FlatRateTier3", ...}, {"billingMode": "FlatRateTier4", ...}, {"billingMode": "FlatRateTier5", ...}]}

Actual `$.locations[8]`:
  {"locationCode": "FlexHB1", "locationName": "Flexential Hillsboro, Hillsboro, OR", "region": "us-west-2",
   "availablePortSpeeds": ["100G", "1G", "10G", "400G"], "availableMacSecPortSpeeds": ["100G", "10G", "400G"],
   "availableProviders": ["Megaport", "Zayo Group", "CenturyLink", "AT&T", "PacketFabric", "Telus", "Arelion"],
   "availableBillingModes": [{"billingMode": "PayAsYouGo", ...}, {"billingMode": "FlatRateTier1", "includedRegions": ["us-west-2"]}, {"billingMode": "FlatRateTier2", ...}]}

Replay detail: "$.locations[8]: missing (expected {...DBLV1/DataBank LAS1...}, got {...FlexHB1...})"; divergence key names both `$.locations[8]` and `$.locations[9]` as the diverging members. Elements `$.locations[0]`..`$.locations[7]` match exactly, and both responses carry ten elements, so the status, the envelope and the per-member rendering agree — only the identities of the final two rows differ.

Source confirmation: `published_locations.rs` declares the row at index 8 as "Catalogued, and one of the TWO rows standing where the recording publishes locations this catalog does not hold the identity of" (`FlexHB1`, line 822) and the row at index 9 as "the second of those two rows" (`T5PDX`, line 841).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `directconnect-catalog-describe-locations`.
2. At step `task#1` the fixture issues `DescribeLocations` (empty body) against the Direct Connect endpoint signed for `us-west-2`.
3. The emulator answers 200 with ten `locations`. Compare the 9th and 10th elements (`$.locations[8]`, `$.locations[9]`) against the recorded response.
4. Observe `$.locations[8].locationCode` is `FlexHB1` / `locationName` `Flexential Hillsboro, Hillsboro, OR` instead of the recorded `DBLV1` / `DataBank LAS1` (with its own port speeds, MACsec speeds, provider roster and five-tier `us-west-1`-nearest flat-rate ladder), and `$.locations[9]` is the placeholder `T5PDX` / `T5@Portland, Hillsboro, OR` rather than the recorded 10th element. Elements 0-7 match.
Equivalently, call `aws directconnect describe-locations --region us-west-2` against the emulator and inspect the last two entries of the returned list.
