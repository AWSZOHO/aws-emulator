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
Issue-Commit: 8771d35588552b2c1c703eca19741b5ee651f961

# GetVpnConnectionDeviceTypes returns synthesized device type ids and a divergent catalog

> _Note: this issue was identified against the code base at commit `8771d35588552b2c1c703eca19741b5ee651f961`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVpnConnectionDeviceTypes

## Description
1 cause.

Cause 1 of 1: the customer-gateway device-type catalog served by GetVpnConnectionDeviceTypes does not match AWS's catalog — neither in the identifiers it assigns nor in the rows and their order (fixture ec2-catalog-get-vpn-connection-device-types, step task#1).
AWS: Smithy: GetVpnConnectionDeviceTypes -> GetVpnConnectionDeviceTypesResult$VpnConnectionDeviceTypes (xmlName vpnConnectionDeviceTypeSet), items of VpnConnectionDeviceType {vpnConnectionDeviceTypeId ("Customer gateway device identifier"), vendor, platform, software}; paginated (NextToken/MaxResults, GVCDMaxResults range 200-1000). The identifier is a FIXED, service-assigned value per (vendor, platform, software) row — it is the handle a caller passes to GetVpnConnectionDeviceSampleConfiguration, so it is part of the catalog, not a per-call value. Recorded behavior: the response lists the catalog ordered by vendor then platform/software, each row carrying its stable id (e.g. AXGate/NF/'aos 3.2+' -> '681ac807', AXGate/UTM/'aos 2.1+' -> '9af4506c', Barracuda/NextGen Firewall F-Series/'6.2+' -> '36ef5d04', Checkpoint/Gaia/'R77.10+' -> 'feabc07e', Checkpoint/Gaia/'R80.10+' -> '1b270706', Cisco Meraki/MX Series/'15.12+ (WebUI)' -> '42ff1bfc', ... 55 rows in all).
Emulator: HTTP 200 with a vpnConnectionDeviceTypeSet whose every item diverges: the ids are generated values that match no AWS device type ('6edf2732' where AWS has '681ac807', '6a442cdf' where AWS has '9af4506c', ...), and the row sequence itself differs because the emulator's catalog carries rows AWS's does not at that position (item[2] is Barracuda/CloudGen Firewall/'8.0+' where AWS has Barracuda/NextGen Firewall F-Series/'6.2+'), shifting every later row by one. All 55 items of the set mismatch.
Why: vpnConnectionDeviceTypeId is the key a client feeds to GetVpnConnectionDeviceSampleConfiguration, and clients pin device types by that id or by (vendor, platform, software). Against this emulator every id is unknown to AWS and every id-keyed lookup, snapshot test or cached mapping over the catalog is wrong; paginating the set also yields a different membership than AWS.
Fix: the operation's state/catalog data (the baked customer-gateway device-type table behind services/service-com-amazonaws-ec2-amazonec2/src/ops/get_vpn_connection_device_types.rs) — the table must carry AWS's own vpnConnectionDeviceTypeId for each (vendor, platform, software) row and the same row set in the same order, rather than deriving ids or inventing rows.
Traces: ec2-catalog-get-vpn-connection-device-types#task#1.

The replay report lists owned_by = [] for this cluster, and list_existing_issues finds no issue mentioning VpnConnectionDeviceTypes.

## Evidence
Fixture ec2-catalog-get-vpn-connection-device-types, step task#1 (HTTP 200 both sides, body diverges on all 55 items):
  $.GetVpnConnectionDeviceTypesResponse.vpnConnectionDeviceTypeSet.item[0]: expected {vendor 'AXGate', platform 'NF', software 'aos 3.2+', vpnConnectionDeviceTypeId '681ac807'}, got {vendor 'AXGate', platform 'NF', software 'aos 3.2+', vpnConnectionDeviceTypeId '6edf2732'}
  item[1]: expected {'AXGate','UTM','aos 2.1+','9af4506c'}, got {'AXGate','UTM','aos 2.1+','6a442cdf'}
  item[2]: expected {'Barracuda','NextGen Firewall F-Series','6.2+','36ef5d04'}, got {'Barracuda','CloudGen Firewall','8.0+','7ec8f46a'}
  item[3]: expected {'Checkpoint','Gaia','R77.10+','feabc07e'}, got {'Barracuda','NextGen Firewall F-Series','6.2+','a737750a'}
  item[4]: expected {'Checkpoint','Gaia','R80.10+','1b270706'}, got {'Checkpoint','Gaia','R77.10+','13c124a3'}
  item[5]: expected {'Cisco Meraki','MX Series','15.12+ (WebUI)','42ff1bfc'}, got {'Checkpoint','Gaia','R80.10+','6d650827'}
  ... divergence_key lists item[0] through item[54].
The (vendor, platform, software) triples themselves are AWS catalog data, as are the ids; nothing here is a per-run value.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture ec2-catalog-get-vpn-connection-device-types, step task#1: GetVpnConnectionDeviceTypes with no filters.
3. Compare vpnConnectionDeviceTypeSet against the recorded response: every vpnConnectionDeviceTypeId differs from AWS's stable id, and from item[2] on the rows themselves are shifted/substituted (Barracuda 'CloudGen Firewall 8.0+' appears where AWS lists 'NextGen Firewall F-Series 6.2+').
