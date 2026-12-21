Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.rds-private-instance-endpoint-resolves-to-an-address-in-its-own-subnets
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.rds-private-instance-endpoint-resolves-to-an-address-in-its-own-subnets|run#12|AssertionError|assert not outside, (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 14b8609b99e184d3c52fd653007d61ccd9da1142

# rds: a non-public DB instance's endpoint name resolves to 127.0.0.1, an address outside every subnet of its DB subnet group

> _Note: this issue was identified against the code base at commit `14b8609b99e184d3c52fd653007d61ccd9da1142`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: the A record published for a DB instance created with PubliclyAccessible=false is answered with the loopback address 127.0.0.1 instead of an address drawn from one of the subnets of the instance's DB subnet group.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19) models Endpoint$Address as "Specifies the DNS address of the DB instance." The model does not state the resolution rule, so the rest is recorded behavior only: AWS places a DB instance into the subnets of its DBSubnetGroup and, for PubliclyAccessible=false, answers the instance's endpoint name with exactly the instance's private VPC address(es) — every A answer is an RFC1918 address lying inside the CIDR of one of the subnets DescribeDBInstances reports under DBSubnetGroup.Subnets[*].SubnetIdentifier (as DescribeSubnets reports those subnets' CidrBlock). The answer section carries only A and CNAME records, and no non-private address appears. (AWS docs: Working with a DB instance in a VPC.)

Emulator: resolving the published Endpoint.Address of a non-public instance from inside the VPC yields a single A answer of 127.0.0.1. The check reports: "the answer holds 1 address(es) outside the subnet group's subnets ['172.31.0.0/20', '172.31.16.0/20', '172.31.32.0/20', '172.31.48.0/20']: ['127.0.0.1']". 127.0.0.1 is private, so the non-public assertion passes, but it belongs to no subnet of the group — the address is the emulator's own loopback listener rather than an address allocated out of the instance's subnets. The general defect: the endpoint name is resolved to a fixed serving address with no relation to the instance's DB subnet group, so the address is identical whatever subnets the instance was placed in.

Why: a client that resolves a private DB endpoint and relies on the answer being inside its own VPC gets a wrong answer. Any consumer that routes, firewalls, or allocates on the basis of that address — security-group/NACL rules keyed to the subnet CIDRs, route tables, connectivity checks, in-VPC peers resolving the endpoint from a different host — is sent to its own loopback instead of the database. Nothing outside the emulator's own process can reach the instance through its published name, and the VPC placement the API reports is unobservable.

Fix: the DB instance's address allocation and the DNS zone that publishes the endpoint name — the component that mints Endpoint.Address and the record served for it must take an address from one of the subnets of the instance's DBSubnetGroup (and, for PubliclyAccessible=false, publish only that private address), instead of serving the emulator's loopback address.

Related open issues that name 127.0.0.1 / unserved endpoint hosts but do not carry this check's replay key: 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md and 20261221T125233Z-rds-every-db-instance-and-db-proxy-endpoint.md. Neither covers the subnet-membership contract asserted here.

Traces: rds.rds-private-instance-endpoint-resolves-to-an-address-in-its-own-subnets (check_rds_rds_private_instance_endpoint_resolves_to_an_address_in_its_own_subnets.py line 387).

## Evidence
Expected: every A record returned for the endpoint name of a PubliclyAccessible=false DB instance is a private address contained in the CIDR of one of the subnets listed under DBInstances[0].DBSubnetGroup.Subnets (here: one of 172.31.0.0/20, 172.31.16.0/20, 172.31.32.0/20, 172.31.48.0/20); the answer section holds only A and CNAME records.
Actual: AssertionError — "the answer holds 1 address(es) outside the subnet group's subnets ['172.31.0.0/20', '172.31.16.0/20', '172.31.32.0/20', '172.31.48.0/20']: ['127.0.0.1']". The single A answer is the loopback address 127.0.0.1, which is in none of the group's subnets. (The CIDR list and the particular instance id are this run's values; the requirement is membership in whatever subnets the instance's DB subnet group holds.)

## Steps to Reproduce
1. Create a DB subnet group over the VPC's subnets (CreateDBSubnetGroup).
2. CreateDBInstance with PubliclyAccessible=false and that DBSubnetGroupName; wait for DBInstanceStatus='available'.
3. DescribeDBInstances: read Endpoint.Address and the subnet ids under DBSubnetGroup.Subnets; DescribeSubnets those ids to get their CidrBlock values.
4. From inside the VPC, send a DNS A query for Endpoint.Address (the check relays one UDP query via a Lambda function to its own resolver).
5. Observe the answer: a single A record 127.0.0.1, which lies in none of the subnet CIDRs from step 3.
