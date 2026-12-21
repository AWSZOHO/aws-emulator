Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-managed-prefix-lists
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-managed-prefix-lists ec2-catalog-describe-prefix-lists ec2-catalog-get-managed-prefix-list-entries
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeManagedPrefixLists|2xx->2xx|$.DescribeManagedPrefixListsResponse.prefixListSet.item[*]
Issue-Key: ec2|DescribePrefixLists|2xx->2xx|$.DescribePrefixListsResponse.prefixListSet.item[*]
Issue-Key: ec2|GetManagedPrefixListEntries|2xx->2xx|$.GetManagedPrefixListEntriesResponse.entrySet.item[*]
Issue-Key: ec2|GetManagedPrefixListEntries|2xx->2xx|$.GetManagedPrefixListEntriesResponse.entrySet.item
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2 AWS-managed prefix-list catalog serves documentation-range placeholder CIDRs and a different list membership

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedPrefixLists

## Description
Four net-new causes with one shared fault: the AWS-managed prefix-list catalog the emulator serves is locally authored — its list membership/order differs from AWS's and its entry CIDRs are synthetic documentation-range blocks (2001:db8::/32 for IPv6, 198.18.0.0/15 for IPv4) instead of the address space AWS publishes for each service. All four clusters are reported with an empty owned_by.

Cause 1 of 4 — DescribeManagedPrefixLists returns a different set of managed lists, in a different order.
AWS: recorded behavior only (a read-only AWS-owned catalog; the model fixes only the shape). For us-west-2 the recorded page carries entries such as com.amazonaws.us-west-2.ipv6.ec2-instance-connect (addressFamily IPv6, prefixListId pl-00bf361b333242028), com.amazonaws.us-west-2.ec2-instance-connect and com.amazonaws.us-west-2.secretsmanager-managed-external-secrets, each with ownerId 'AWS', state 'create-complete' and a prefixListArn of the form arn:aws:ec2:<region>:aws:prefix-list/<prefixListId>.
Emulator: the same positions carry different lists altogether (com.amazonaws.global.cloudfront.origin-facing, com.amazonaws.us-west-2.vpc-lattice, com.amazonaws.us-west-2.ipv6.route53-healthchecks ...) under locally minted pl- ids, so eleven of the page's positions diverge.
Why: a client resolving a managed prefix list by name (to put it in a security-group rule or a route) either does not find it or binds to an id that names a different service's address space.
Fix: the ec2 managed-prefix-list catalog data the DescribeManagedPrefixLists handler reads — membership, ids and order must be the published catalog, not a generated set.
Traces: ec2-catalog-describe-managed-prefix-lists#task#1.

Cause 2 of 4 — DescribePrefixLists rows are mis-paired with their CIDR sets and carry placeholder blocks.
AWS: for com.amazonaws.us-west-2.ipv6.dynamodb (pl-2f866346) the cidrSet is the single published block 2600:1fbb:4000::/39; com.amazonaws.us-west-2.s3express (pl-14bc597d) carries 18.35.244.0/22 and 18.35.48.0/20; com.amazonaws.us-west-2.dynamodb (pl-00a54069) carries 52.94.28.0/23, 52.94.10.0/24 and 35.71.64.0/22.
Emulator: the ipv6.dynamodb row carries four documentation-range blocks (2001:db8:5::/50, 2001:db8:5:4000::/50, 2001:db8:5:8000::/50, 2001:db8:5:c000::/50), the s3express row carries 198.18.112.0/23 ... 198.18.118.0/23, and the rows appear at different positions than the recorded page.
Why: documentation/benchmark ranges are not routable AWS service address space; a security-group or route built from these entries would permit or route the wrong prefixes, and nothing that checks for a published AWS range matches.
Fix: the same catalog data behind DescribePrefixLists (the legacy gateway prefix-list view) — real published CIDRs, and rows emitted in the recorded order.
Traces: ec2-catalog-describe-prefix-lists#task#1.

Cause 3 of 4 — GetManagedPrefixListEntries returns placeholder IPv4 entries and the wrong entry count.
AWS: the s3express list's entrySet is exactly two entries, 18.35.244.0/22 and 18.35.48.0/20.
Emulator: four entries, 198.18.112.0/23, 198.18.114.0/23, 198.18.116.0/23 and 198.18.118.0/23 — both the values and the cardinality diverge.
Why: a client that sizes a rule set against MaxEntries, or that enumerates the list to build rules, gets the wrong number of wrong prefixes.
Fix: the same catalog data, read by the GetManagedPrefixListEntries handler.
Traces: ec2-catalog-get-managed-prefix-list-entries#task#11 (cluster also covers #task#13).

Cause 4 of 4 — the IPv6 entry list is expanded into four synthetic /50s instead of the single published /39.
AWS: the ipv6.dynamodb list's entrySet is the single entry 2600:1fbb:4000::/39 (a scalar 'item', not a list).
Emulator: four entries 2001:db8:5::/50, 2001:db8:5:4000::/50, 2001:db8:5:8000::/50, 2001:db8:5:c000::/50, so the member's wire type changes from a single item to a four-element list.
Why: as cause 3, plus the shape change itself — a client that reads entrySet.item as one entry now sees an array.
Fix: same catalog data; IPv6 lists must carry their published prefixes verbatim rather than a generated /50 fan-out of a documentation block.
Traces: ec2-catalog-get-managed-prefix-list-entries#task#12.

Related but NOT covering: 20261101T141251Z-ec2-peering-id-format-prefix-list-and-capacity.md and the DescribeManagedPrefixLists stub issue 20261022T235108Z-ec2-describemanagedprefixlists-stub.md (the operation now answers 200); neither carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1, all steps HTTP 200/200 with body divergences:

1) ec2-catalog-describe-managed-prefix-lists#task#1 — prefixListSet.item[2]: expected com.amazonaws.us-west-2.ipv6.ec2-instance-connect / pl-00bf361b333242028 (IPv6), got com.amazonaws.global.cloudfront.origin-facing / pl-001644f68a884a9b7 (IPv4); item[3]: expected com.amazonaws.us-west-2.ec2-instance-connect / pl-047d464325e7bf465, got com.amazonaws.us-west-2.vpc-lattice / pl-0016556ce458c898e; item[4]: expected com.amazonaws.us-west-2.secretsmanager-managed-external-secrets, got com.amazonaws.us-west-2.ipv6.route53-healthchecks (11 item positions in the cluster key list)

2) ec2-catalog-describe-prefix-lists#task#1 — item[1] pl-2f866346 com.amazonaws.us-west-2.ipv6.dynamodb: cidrSet expected {'item': '2600:1fbb:4000::/39'}, got ['2001:db8:5::/50','2001:db8:5:4000::/50','2001:db8:5:8000::/50','2001:db8:5:c000::/50']; item[2] expected pl-14bc597d s3express ['18.35.244.0/22','18.35.48.0/20'], got pl-35ba5f5c ipv6.s3 ['2001:db8:9::/50', ...]; item[5] expected pl-00a54069 dynamodb ['52.94.28.0/23','52.94.10.0/24','35.71.64.0/22'], got pl-14bc597d s3express ['198.18.112.0/23', ...]

3) ec2-catalog-get-managed-prefix-list-entries#task#11 — entrySet.item[0] expected {'cidr':'18.35.244.0/22'} got {'cidr':'198.18.112.0/23'}; item[1] expected {'cidr':'18.35.48.0/20'} got {'cidr':'198.18.114.0/23'}; item[2] and item[3] extra ('198.18.116.0/23', '198.18.118.0/23') (cluster also covers #task#13)

4) ec2-catalog-get-managed-prefix-list-entries#task#12 — entrySet.item: type_mismatch, expected {'cidr': '2600:1fbb:4000::/39'}, got a four-element list of 2001:db8:5:* /50 blocks

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Fixture ec2-catalog-describe-managed-prefix-lists, step task#1: DescribeManagedPrefixLists and compare the prefixListSet membership, ids and order with the recorded page.
3. Fixture ec2-catalog-describe-prefix-lists, step task#1: DescribePrefixLists and compare each row's cidrSet.
4. Fixture ec2-catalog-get-managed-prefix-list-entries, steps task#11 and task#12: GetManagedPrefixListEntries for the s3express (IPv4) and ipv6.dynamodb lists and compare entry values and counts.
