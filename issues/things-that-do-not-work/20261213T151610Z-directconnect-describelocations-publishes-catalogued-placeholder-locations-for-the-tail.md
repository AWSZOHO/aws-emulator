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
Issue-Commit: 65273a09b3b5a57dc14bdfcef18a3ca9c7506118

# DescribeLocations publishes catalogued placeholder locations for the tail of the us-west-2 list

> _Note: this issue was identified against the code base at commit `65273a09b3b5a57dc14bdfcef18a3ca9c7506118`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocations

## Description
Cause 1 of 1: DescribeLocations answers 200 with the right element COUNT for us-west-2 (ten) but the last three elements of the list are invented catalog rows rather than the locations AWS publishes at those positions. Fixture directconnect-catalog-describe-locations, step task#1.

AWS: Smithy: DescribeLocations takes smithy.api#Unit as input and returns Locations{locations: LocationList}; each Location carries locationCode, locationName, region, availablePortSpeeds, availableProviders, availableMacSecPortSpeeds and availableBillingModes (BillingMode enum: PayAsYouGo, FlatRateTier1..5, PortPairFlatRateTier1..5). The model constrains none of the catalog's CONTENT, so the published catalog is recorded behavior only: the recorded us-west-2 response publishes ten locations in a fixed order, and the elements at index 7, 8 and 9 are locations whose identities the emulator does not hold. The recording discloses element 7 in full: locationCode 'T5aLA', locationName 'Serverfarm LAX1 El Segundo, CA', region 'us-west-2', availablePortSpeeds ['100G','1G','10G'], availableProviders ['Telecom Italia Sparkle'], availableMacSecPortSpeeds [] (no MACsec), and a full five-tier flat-rate ladder (FlatRateTier1 includedRegions ['us-west-1']; FlatRateTier2 ['us-east-2','eu-west-1','us-east-1','us-west-2']; FlatRateTier3, Tier4 and Tier5 naming successively farther disjoint bands) alongside PayAsYouGo on ['100G','1G','10G']. Elements 8 and 9 likewise diverge in the same way.

Emulator: at index 7 the emulator publishes 'EqSe3-EQ' / 'Equinix SE3, Seattle, WA | Equinix, SE3, Seattle, WA' with a sixteen-name provider roster, availableMacSecPortSpeeds ['100G','10G'] and availableBillingModes carrying PayAsYouGo ALONE, i.e. no flat-rate ladder at all; indices 8 and 9 are two further invented rows ('FlexHB1' / 'Flexential Hillsboro, Hillsboro, OR' and 'T5PDX' / 'T5@Portland, Hillsboro, OR'). The status matches (200 expected, 200 actual) and the first seven elements match; the divergence is confined to the tail of the list, reported as $.locations[7], $.locations[8] and $.locations[9] missing.

Why: DescribeLocations is the discovery call a client makes before CreateConnection/CreateInterconnect, and locationCode is the value it carries into that call. A client that picks a location by code off this list asks for a building that does not exist at that position in the real Region, and a client that reads availableBillingModes off a tail element sees only usage-based billing where AWS publishes a five-tier flat-rate ladder — so pricing-mode and MACsec-capability decisions taken from the catalog are wrong for the last three locations of us-west-2.

Fix: the DescribeLocations handler is a pure read of a seeded catalog, so the defect belongs in the service's state, not the handler or the serializer: the three trailing us-west-2 rows of the built-in location table must be replaced with the locations the recording publishes, in the published order, keeping the Region's list ten elements long. The rows in question are the ones the table's own comments mark as catalogued guesses standing where the recording publishes undisclosed elements.

Traces: directconnect-catalog-describe-locations#task#1 (DescribeLocations, us-west-2). Source: services/service-com-amazonaws-directconnect-overtureservice/src/ops/describe_locations.rs (handler, renders from state) and services/service-com-amazonaws-directconnect-overtureservice/src/state/published_locations.rs lines 777-836 (the three catalogued trailing us-west-2 rows).

## Evidence
Fixture directconnect-catalog-describe-locations, step task#1, operation DescribeLocations, verdict mismatch, expected_status 200 / actual_status 200.

divergence_key: service=directconnect|DescribeLocations|status=200->200|keys=$.locations[7],$.locations[8],$.locations[9]

Expected $.locations[7]: {'locationCode': 'T5aLA', 'locationName': 'Serverfarm LAX1 El Segundo, CA', 'region': 'us-west-2', 'availablePortSpeeds': ['100G','1G','10G'], 'availableProviders': ['Telecom Italia Sparkle'], 'availableMacSecPortSpeeds': [], 'availableBillingModes': [PayAsYouGo on ['100G','1G','10G'], FlatRateTier1 includedRegions ['us-west-1'], FlatRateTier2 ['us-east-2','eu-west-1','us-east-1','us-west-2'], FlatRateTier3 ['eu-north-1','eu-west-3','eu-central-1','sa-east-1','ap-northeast-3','eu-west-2','eu-south-1','ap-northeast-1','ap-southeast-1','ca-central-1','ca-west-1','eu-south-2','eu-central-2'], FlatRateTier4 ['ap-south-1','af-south-1','ap-east-1','ap-south-2','ap-northeast-2','ap-southeast-4','mx-central-1','ap-southeast-2','il-central-1'], FlatRateTier5 ['ap-southeast-6','me-south-1','ap-southeast-7','ap-southeast-3','me-central-1','ap-southeast-5','ap-east-2']]}

Got $.locations[7]: {'locationCode': 'EqSe3-EQ', 'locationName': 'Equinix SE3, Seattle, WA | Equinix, SE3, Seattle, WA', 'region': 'us-west-2', 'availablePortSpeeds': ['100G','1G','10G'], 'availableProviders': ['Telstra','Colt','Verizon','Console Connect','Internet2','Megaport','GTT','Allstream','Equinix, Inc.','Zayo Group','CenturyLink','AT&T','Comcast','PacketFabric','Telus','Arelion'], 'availableMacSecPortSpeeds': ['100G','10G'], 'availableBillingModes': [{'billingMode': 'PayAsYouGo', 'availablePortSpeeds': ['100G','1G','10G']}]}

$.locations[8] and $.locations[9] diverge the same way: the emulator serves the catalogued rows 'FlexHB1' / 'Flexential Hillsboro, Hillsboro, OR' and 'T5PDX' / 'T5@Portland, Hillsboro, OR' where the recording publishes two further locations. The emulator's source documents these three rows as guesses: src/state/published_locations.rs says the catalog 'is still SHORT of ... the three locations the recorded response publishes after the Denver building'.

No open issue covers this; the three open directconnect-keyword issues are about CloudFormation resource types, a CloudFormation PROPERTY_VALIDATION message and a service-quotas catalog, none of which touch DescribeLocations.

## Steps to Reproduce
1. Boot the emulator and replay fixture directconnect-catalog-describe-locations, step task#1.
2. The step signs a DescribeLocations request for region us-west-2 (empty body, Unit input) against the directconnect endpoint.
3. Compare the 200 response body against the recorded one: locations[0..6] match, while locations[7], locations[8] and locations[9] carry different locationCode/locationName/availableProviders/availableMacSecPortSpeeds/availableBillingModes than recorded.
4. Equivalently: call DescribeLocations in us-west-2 and look at the last three elements - the emulator serves 'EqSe3-EQ', 'FlexHB1' and 'T5PDX' instead of the locations AWS publishes at those positions (element 7 is 'T5aLA' / 'Serverfarm LAX1 El Segundo, CA' with a five-tier flat-rate ladder and no MACsec).
