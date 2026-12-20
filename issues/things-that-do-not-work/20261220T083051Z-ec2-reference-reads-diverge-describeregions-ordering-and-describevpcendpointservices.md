Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-mr-inv-describe-regions-rejects-unknown-region-name
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-mr-inv-describe-regions-rejects-unknown-region-name ec2-usg-traj-filter-name-and-page-size-validation ec2-catalog-describe-vpc-endpoint-services
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeRegions|2xx->2xx|$.DescribeRegionsResponse.regionInfo.item[*].regionEndpoint
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.privateDnsNameSet.item.privateDnsName
Issue-Related: 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md
Issue-Related: 20261212T010916Z-ec2-published-reference-data-catalogs-serve-synthesized-prefix.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# EC2 reference reads diverge: DescribeRegions ordering and DescribeVpcEndpointServices service ids

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRegions

## Description
Three net-new replay clusters in ec2's read-only reference data. All three answer HTTP 200 with the right element structure but with rows that are not AWS's.

Cause 1 of 3: DescribeRegions returns the region list in a different order than AWS.
AWS: recorded behavior only - DescribeRegions returns regionInfo items in AWS's own, non-alphabetical publication order; the recordings begin ap-south-2, ap-south-1, eu-south-1, eu-south-2, me-central-1, il-central-1, ca-central-1, ap-east-2, mx-central-1, eu-central-1, ... and each item's regionEndpoint is the service endpoint for THAT region (ec2.<regionName>.amazonaws.com in the recording).
Emulator: returns the same region set sorted alphabetically by region name - af-south-1, ap-east-1, ap-east-2, ap-northeast-1, ap-northeast-2, ap-northeast-3, ap-south-1, ap-south-2, ... - so every positional slot carries a different region than the recording, and the replay reports a divergence on essentially every regionInfo.item[N].regionEndpoint. (The endpoint host the emulator prints is ec2.<region>.localhost; the host suffix itself is environment-dependent and is not the finding here - the finding is that item[N] is a different region.)
Why: DescribeRegions is a list whose order AWS fixes; a client that takes the first N regions, or that indexes the list, selects different regions against the emulator than against AWS, and any recorded comparison of the page is positionally wrong.
Fix: the DescribeRegions handler / region table in the ec2 crate - the region set must be emitted in the recorded publication order rather than sorted.
Traces: fixture ec2-mr-inv-describe-regions-rejects-unknown-region-name step task#4; fixture ec2-usg-traj-filter-name-and-page-size-validation step task#9 (a second cluster with the same shape, 17 positions).

Cause 2 of 3: the same ordering fault on the filtered/paged DescribeRegions path.
AWS: recorded behavior only - with a name filter and a page size applied, the retained regions keep AWS's publication order (ap-south-2, eu-south-1, eu-south-2, me-central-1, il-central-1, ap-east-2, mx-central-1, eu-central-2, af-south-1, me-south-1, ap-east-1, ...).
Emulator: again alphabetical (af-south-1, ap-east-1, ap-east-2, ap-south-2, ap-southeast-3, ...), so the filtered page selects a different subset of regions than AWS would return for the same request.
Why: this is where the ordering actually changes WHICH regions a caller receives, not merely their order - a paged client sees regions AWS would not have returned on that page.
Fix: same region table / ordering as cause 1, on the filter+page path.
Traces: fixture ec2-usg-traj-filter-name-and-page-size-validation step task#9.

Cause 3 of 3: DescribeVpcEndpointServices mints serviceId values for AWS-published endpoint services.
AWS: recorded behavior only - each AWS-published endpoint service carries a stable serviceId from AWS's catalog (recorded: vpce-svc-0109061b704c5f476 for the emr-service-cell01 entry; vpce-svc-0ee30985e06084f10 and vpce-svc-071d9fedb23aa1344 for the cassandra-streams entries). The form is 'vpce-svc-' followed by 17 lowercase hex characters, and the value is a property of the named service, identical on every call.
Emulator: answers a freshly synthesized id of a different shape (vpce-svc-2fd9d201a4db8d072), so the id does not identify the service it is attached to. The cluster's privateDnsName / privateDnsNameSet entries are reported under verdict host_not_own but carry IDENTICAL expected and actual values, so they are not value divergences and are not part of this finding.
Why: serviceId is the handle a caller passes to CreateVpcEndpoint and to ServiceId filters; an id that is not the service's published id cannot be correlated with anything a user reads from AWS documentation or from another account.
Fix: the DescribeVpcEndpointServices reference data in the ec2 crate - the serviceId must come from the catalog row, not from an id generator.
Traces: fixture ec2-catalog-describe-vpc-endpoint-services step task#3.

Open issues in the same area that do not carry these replay keys (replay reports owned_by: [] for all three clusters): 20261212T010916Z-ec2-published-reference-data-catalogs-serve-synthesized-prefix.md and 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md own task#1/task#2 of the endpoint-services fixture but not task#3; 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md describes the area generally.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the built emulator, verdict=mismatch, service=ec2, status 200 vs 200.

Cause 1 - ec2-mr-inv-describe-regions-rejects-unknown-region-name#task#4 (DescribeRegions, 33 positions diverge): regionInfo.item[0].regionEndpoint expected 'ec2.ap-south-2.amazonaws.com' got 'ec2.af-south-1.localhost'; item[1] expected 'ec2.ap-south-1.amazonaws.com' got 'ec2.ap-east-1.localhost'; item[2] expected 'ec2.eu-south-1.amazonaws.com' got 'ec2.ap-east-2.localhost'; item[3] expected 'ec2.eu-south-2.amazonaws.com' got 'ec2.ap-northeast-1.localhost'; ... item[11] expected 'ec2.us-west-1.amazonaws.com' got 'ec2.ap-southeast-4.localhost'. The region component, not the host suffix, is what differs position by position: expected order is AWS's publication order, actual order is alphabetical.

Cause 2 - ec2-usg-traj-filter-name-and-page-size-validation#task#9 (DescribeRegions, 17 positions diverge): item[0] expected ap-south-2 got af-south-1; item[1] expected eu-south-1 got ap-east-1; item[2] expected eu-south-2 got ap-east-2; item[3] expected me-central-1 got ap-south-2; item[4] expected il-central-1 got ap-southeast-3; item[9] expected me-south-1 got ca-west-1 - the filtered page therefore contains regions AWS's page does not.

Cause 3 - ec2-catalog-describe-vpc-endpoint-services#task#3 (DescribeVpcEndpointServices): serviceDetailSet.item.serviceId expected 'vpce-svc-0109061b704c5f476' got 'vpce-svc-2fd9d201a4db8d072'; serviceDetailSet.item.privateDnsName and privateDnsNameSet.item.privateDnsName reported host_not_own with expected == actual ('emr-service-cell01.us-west-2.api.aws'), i.e. no value difference. Sibling steps task#1/task#2 of the same fixture show the same serviceId substitution and are owned by existing issues; task#3 is not.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture ec2-mr-inv-describe-regions-rejects-unknown-region-name step task#4 - call DescribeRegions and compare regionInfo.item[N].regionName/regionEndpoint position by position with the recording.
4. Cause 2: replay fixture ec2-usg-traj-filter-name-and-page-size-validation step task#9 - DescribeRegions with the recorded name filter and page size; compare which regions land on the page.
5. Cause 3: replay fixture ec2-catalog-describe-vpc-endpoint-services step task#3 - DescribeVpcEndpointServices for the recorded service name; compare serviceDetailSet.item.serviceId with the recorded value, and re-call to confirm the emulator's id is minted rather than catalogued.
