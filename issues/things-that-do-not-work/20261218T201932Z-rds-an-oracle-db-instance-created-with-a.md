Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1|run#20|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted|run#20|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 51318f96df90cf3727d6ad9027ead937a879d2bb

# rds: an Oracle DB instance created with a non-default CharacterSetName publishes Endpoint.Address as an unserved *.rds.amazonaws.com host, so no Oracle session can be opened

> _Note: this issue was identified against the code base at commit `51318f96df90cf3727d6ad9027ead937a879d2bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: an Oracle DB instance publishes a real-AWS-shaped endpoint host the emulator does not serve, so the character-set behavior of the Oracle data plane cannot be exercised at all. Failing checks: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1, rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted.

AWS: Smithy (com.amazonaws.rds) — CreateDBInstance/DescribeDBInstances return DBInstance.Endpoint of shape com.amazonaws.rds#Endpoint, whose members are documented as Address = "Specifies the DNS address of the DB instance" and Port = "Specifies the port that the database engine is listening on"; the shape's own doc says it "represents the information you need to connect to an Amazon RDS DB instance". On AWS that Address resolves to, and accepts TCP connections on, the instance's live Oracle TNS listener (Port 1521 by default), and a client that reads Address:Port opens a session as the master user. Recorded behavior: an oracledb client connects to the published Address:Port and then exercises the instance's CharacterSetName — storing a fullwidth tilde in a JA16EUCTILDE database as EUC A1C1, and reading back Greek text from an EL8MSWIN1253 database (with EL8PC737 refused at create time).

Emulator: for the Oracle engines the emulator synthesises an AWS-shaped hostname of the form <db-instance-identifier>.<hash>.<region>.rds.amazonaws.com and publishes it in Endpoint.Address with Port 1521. That host is not one of the emulator's own hosts and nothing in the emulator listens on it, so the published target is refused before any TNS traffic:

  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<hash>.<region>.rds.amazonaws.com:1521 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The fixed text of that diagnosis is the requirement being violated; the instance identifier, the hash label, the region and the port in it are per-run values from the request and the emulator's state and are not part of the requirement. The requirement is only that Endpoint.Address name an address the emulator itself serves and that an Oracle listener answer there.

Why: a client doing exactly what AWS documents — read Endpoint.Address/Endpoint.Port and open an Oracle connection — is handed an address that does not resolve to the emulator (and, on a machine with public DNS, resolves toward real AWS). Every Oracle character-set behavior is therefore unverifiable: whether a JA16EUCTILDE database really stores U+FF5E as EUC A1C1 rather than as the JA16EUC tilde, and whether an EL8MSWIN1253 database round-trips Greek text, are both invisible because no session can be opened.

Fix: the DB-instance endpoint projection/state for the Oracle engines — the component that mints Endpoint.Address at CreateDBInstance and answers DescribeDBInstances — must publish the emulator's own host and the port its Oracle listener is bound to, and the emulator must stand up an Oracle-protocol listener there, as it already does for the engines whose native endpoints are served.

Related open issue, named rather than assumed to cover this: 20261109T225353Z-rds-an-oracle-db-instance-publishes-endpoint-address.md describes the same endpoint publication defect but carries only the replay keys of rds.oracle-admin-user-contract and rds.oracle-rollback-unique-constraint-and-dynamic-parameter-apply, and 20261217T130249Z-rds-an-oracle-cdb-instance-and-its-tenant.md covers the CDB/tenant-database variant; the suite marks neither of this issue's two character-set checks as owned, so their replay keys are carried here.

Traces: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 and rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted, both failing in context.py endpoint_host with PublishedUrlRejected on the published <...>.rds.amazonaws.com:1521 address.

## Evidence
Expected (AWS): CreateDBInstance(Engine="oracle-*", CharacterSetName="JA16EUCTILDE" / "EL8MSWIN1253") followed by DescribeDBInstances returns Endpoint.Address = a DNS name that resolves to the instance's live TNS listener and Endpoint.Port = 1521; an oracledb client connects to Address:Port, authenticates as the master user, and the database stores/returns text in the requested character set (fullwidth tilde stored as EUC A1C1 for JA16EUCTILDE; Greek text round-tripping for EL8MSWIN1253).

Actual (emulator): the published endpoint is an unserved real-AWS-shaped host and the harness refuses it before any connection is attempted:

  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-orajp-db-057687cda70d.01j66cd1h2r3.us-west-2.rds.amazonaws.com:1521 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The EL8MSWIN1253 check fails identically on sim2real-oragr-db-47469d90ff4b.7p1qpmlb4m3n.us-west-2.rds.amazonaws.com:1521. The identifier, hash label and region in those strings are per-run values; the defect is that the host is not one the emulator serves.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. rds.CreateDBInstance with an Oracle engine and a non-default character set, e.g. Engine="oracle-se2", CharacterSetName="JA16EUCTILDE" (or "EL8MSWIN1253"), DBName set, MasterUsername/MasterUserPassword set, a db.t3/db.m5 class and allocated storage; wait for DBInstanceStatus "available".
3. Read DBInstance.Endpoint.Address and DBInstance.Endpoint.Port from DescribeDBInstances.
4. Observe Address is <identifier>.<hash>.<region>.rds.amazonaws.com with Port 1521 — not an address the emulator listens on.
5. Attempt an oracledb connection to Address:Port as the master user: nothing on the emulator serves that host, so no session can be opened and no character-set behavior can be observed.
6. Replay rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 and rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted to confirm.
