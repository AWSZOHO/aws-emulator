Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds__iam__rds.modify-cluster-domain-role-trusting-only-rds-rejected
Issue-Key: ds__iam__rds.modify-cluster-domain-role-trusting-only-rds-rejected|_refused#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# ModifyDBCluster accepts a Directory Service domain role whose trust policy does not name directoryservice

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBCluster

## Description
Cause 1 of 1: the DomainIAMRoleName handed to ModifyDBCluster is not validated against its trust policy.
AWS: joining an Aurora cluster to a managed Active Directory requires a DomainIAMRoleName whose trust policy admits the Directory Service integration; a role trusting only rds.amazonaws.com is refused synchronously with HTTP 400 and an InvalidParameterValue-class error whose message names the role and the trust it is missing (fixed text per that error class; the role name comes from the request), and the cluster's domain membership is left unchanged. Smithy (rds): ModifyDBCluster models InvalidParameterValueFault/InvalidDBClusterStateFault but no domain-role-specific error — recorded behavior only for the wording.
Emulator: the modify is accepted — HTTP 200 with the full DBCluster echoed back (`'Status': 'available'`, `'AssociatedRoles': []`), no refusal at all.
Why: a client gets a cluster that reports a domain configuration the directory can never actually serve; AWS reports the trust mistake at the API call, the emulator defers it to a join that never happens.
Fix: the request validation of the rds ModifyDBCluster handler — resolve DomainIAMRoleName in IAM and check its trust policy before accepting the domain change.
Traces: ds__iam__rds.modify-cluster-domain-role-trusting-only-rds-rejected.

## Evidence
Expected (AWS): an HTTP 400 refusal naming the domain role and its missing Directory Service trust, with the cluster unchanged.
Actual (emulator): `AssertionError: expected a refusal, but the call succeeded: {'DBCluster': {'DBClusterIdentifier': '<cluster>', 'Status': 'available', 'Engine': 'aurora-postgresql', 'AssociatedRoles': [], ...}}` at HTTP 200. Cluster identifiers, endpoints, ports and timestamps are this run's values only.

## Steps to Reproduce
1. Create an Aurora PostgreSQL cluster and a Directory Service directory.
2. Create an IAM role whose trust policy names only rds.amazonaws.com.
3. Call ModifyDBCluster with Domain set to the directory and DomainIAMRoleName set to that role.
4. Observe HTTP 200 instead of a refusal.
