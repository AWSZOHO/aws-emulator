Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-get-vpn-connection-device-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-get-vpn-connection-device-types
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|GetVpnConnectionDeviceTypes|2xx->2xx|$.GetVpnConnectionDeviceTypesResponse.vpnConnectionDeviceTypeSet.item[*]
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18

# EC2 GetVpnConnectionDeviceTypes returns a device-type catalog that does not match AWS

> _Note: this issue was identified against the code base at commit `d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVpnConnectionDeviceTypes

## Description
Cause 1 of 1 - GetVpnConnectionDeviceTypes, fixture ec2-catalog-get-vpn-connection-device-types, step task#1.
AWS: Smithy model services/service-com-amazonaws-ec2-amazonec2 - GetVpnConnectionDeviceTypes returns GetVpnConnectionDeviceTypesResult.VpnConnectionDeviceTypes (ec2QueryName VpnConnectionDeviceTypeSet, serialized as vpnConnectionDeviceTypeSet/item), each item carrying vpnConnectionDeviceTypeId, vendor, platform and software; the operation is paginated (inputToken/outputToken NextToken, items VpnConnectionDeviceTypes, pageSize MaxResults with @range 200..1000) and declares no errors. The published device-type catalog is fixed reference data: AWS returns a specific set of (vendor, platform, software) tuples in a stable order, each bound to a stable vpnConnectionDeviceTypeId. The ids are catalog identifiers, not per-request values - the same tuple always carries the same id. Beyond that the model says nothing about the contents, so the recorded response is the requirement ('recorded behavior only').
Emulator: answers HTTP 200 with the right envelope and member names, but serves a different catalog. Two distinct faults are visible in one cluster: (a) every vpnConnectionDeviceTypeId differs from the recorded one, i.e. the ids are generated rather than being the catalog's stable identifiers; and (b) the list is misaligned against AWS's ordering - from the third element onward the emulator's (vendor, platform, software) tuples are shifted by one position and include an entry that is not in AWS's catalog at that point, so each subsequent index reports a tuple belonging to the previous AWS entry.
Why: a client that looks up a device type by vendor/platform/software to obtain its vpnConnectionDeviceTypeId - the id it must then pass to GetVpnConnectionDeviceSampleConfiguration - gets an id that does not exist in AWS, and a client that indexes or pages the list sees a different device at the same position. Because the status is 200 and the shape is correct there is no signal that the catalog is wrong.
Fix: the GetVpnConnectionDeviceTypes handler's backing catalog data (its state/reference table), not the serializer: seed it with the recorded device-type rows, each with its own stable vpnConnectionDeviceTypeId, in AWS's order, rather than generating ids and deriving rows.
Traces: ec2-catalog-get-vpn-connection-device-types#task#1.

## Evidence
Status: expected 200, actual 200 - verdict 'mismatch'; all diverging keys are under $.GetVpnConnectionDeviceTypesResponse.vpnConnectionDeviceTypeSet.item[0..55].

Replay detail, verbatim (first entries):
"$.GetVpnConnectionDeviceTypesResponse.vpnConnectionDeviceTypeSet.item[0]: missing (expected {'platform': 'NF', 'software': 'aos 3.2+', 'vendor': 'AXGate', 'vpnConnectionDeviceTypeId': '681ac807'}, got {'vpnConnectionDeviceTypeId': '6edf2732', 'vendor': 'AXGate', 'platform': 'NF', 'software': 'aos 3.2+'})" - the tuple matches but the id does not.
"...item[1]: missing (expected {'platform': 'UTM', 'software': 'aos 2.1+', 'vendor': 'AXGate', 'vpnConnectionDeviceTypeId': '9af4506c'}, got {'vpnConnectionDeviceTypeId': '6a442cdf', 'vendor': 'AXGate', 'platform': 'UTM', 'software': 'aos 2.1+'})".
"...item[2]: missing (expected {'platform': 'NextGen Firewall F-Series', 'software': '6.2+', 'vendor': 'Barracuda', 'vpnConnectionDeviceTypeId': '36ef5d04'}, got {'vpnConnectionDeviceTypeId': '7ec8f46a', 'vendor': 'Barracuda', 'platform': 'CloudGen Firewall', 'software': '8.0+'})" - here the tuple itself differs: the emulator serves 'CloudGen Firewall'/'8.0+' where AWS serves 'NextGen Firewall F-Series'/'6.2+'.
"...item[3]: missing (expected {'platform': 'Gaia', 'software': 'R77.10+', 'vendor': 'Checkpoint', ...}, got {... 'vendor': 'Barracuda', 'platform': 'NextGen Firewall F-Series', 'software': '6.2+'})" and "...item[4]: missing (expected {'platform': 'Gaia', 'software': 'R80.10+', 'vendor': 'Checkpoint', ...}, got {... 'vendor': 'Checkpoint', 'platform': 'Gaia', 'software': 'R77.10+'})" and "...item[5]: missing (expected {'platform': 'MX Series', 'software': '15.12+ (WebUI)', 'vendor': 'Cisco Meraki', ...}, got {... 'vendor': 'Checkpoint', 'platform': 'Gaia', 'software': 'R80.10+'})" - from index 3 on, the emulator's entry at index N is AWS's entry at index N-1, i.e. the list is offset by one.

The cluster's divergence_key lists every index from item[0] to item[55], so the whole page diverges. The specific id strings above are the values recorded in that run and are examples: the requirement is that an id is a stable catalog identifier for its (vendor, platform, software) row, not that any particular hex string is returned.

Model grounding: smithy_query of services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json - GetVpnConnectionDeviceTypes input {MaxResults: GVCDMaxResults @range(min 200, max 1000), NextToken, DryRun}, output {VpnConnectionDeviceTypes -> VpnConnectionDeviceTypeList (xmlName vpnConnectionDeviceTypeSet), NextToken}, paginated, no modeled errors - so the catalog contents are recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ec2-catalog-get-vpn-connection-device-types, step task#1 (GetVpnConnectionDeviceTypes).
3. Compare $.GetVpnConnectionDeviceTypesResponse.vpnConnectionDeviceTypeSet.item[*] with the recording: the response is HTTP 200 with the correct envelope, but every item's vpnConnectionDeviceTypeId differs from the catalog's stable id, and from item[3] onward each (vendor, platform, software) tuple is the one AWS returns at the previous index.
4. Confirm the fix by re-replaying the step and checking that each recorded (vendor, platform, software) row appears at its recorded index with its recorded stable id.
