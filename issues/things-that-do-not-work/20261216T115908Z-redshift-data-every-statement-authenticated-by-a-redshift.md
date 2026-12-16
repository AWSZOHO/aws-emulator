Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift-data.list-databases-pages-name-each-database-once
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data.list-databases-pages-name-each-database-once|run#4|AssertionError|assert made["Status"] == "FINISHED", f"CREATE DATABASE {db} ended {made['Status']!r}: {made.get('Error')!r}"
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 9dd9edcf409f8d87ccad2639e3375dc9f2a59741

# redshift-data: every statement authenticated by a redshift-serverless service-managed admin secret (manageAdminPassword=true) ends FAILED with 'FATAL: password authentication failed for user "<adminUsername>"' (1 cause)

> _Note: this issue was identified against the code base at commit `9dd9edcf409f8d87ccad2639e3375dc9f2a59741`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
REOPENS 20261209T113547Z-redshift-data-listtables-and-describetable-through-a-secretarn.md: its fix left the call refused. That issue asked the SecretArn credential-resolution step shared by the redshift-data handlers to authenticate the secret's username/password pair against the target warehouse and refuse a MISMATCH; the resulting password check now also rejects the CORRECT, service-managed admin secret a redshift-serverless namespace mints for itself, so the correct-credential path is refused where it must succeed.

=== Cause 1 of 1: the password held in a namespace's service-managed admin secret (adminPasswordSecretArn, created by manageAdminPassword=true) is not the password the warehouse authenticates that admin user with, so every Data API call carrying that SecretArn fails password authentication ===

AWS: Smithy (com.amazonaws.redshiftserverless#RedshiftServerless) CreateNamespaceRequest.manageAdminPassword: "If true, Amazon Redshift uses Secrets Manager to manage the namespace's admin credentials. You can't use adminUserPassword if manageAdminPassword is true." The secret Redshift creates and reports as namespace.adminPasswordSecretArn therefore HOLDS the admin user's actual credentials: it is the only way a caller can obtain them, since no password was ever supplied by the client. Smithy (com.amazonaws.redshiftdata#RedshiftData) ExecuteStatement takes SecretArn (the Secrets Manager secret holding the database credentials) and, on success, answers 200; its statement then reaches Status FINISHED via DescribeStatement. Passing that namespace's own adminPasswordSecretArn is the documented, supported way to run Data API statements against the namespace's workgroup, and AWS authenticates it successfully — a statement such as `CREATE DATABASE <name>` reaches Status 'FINISHED' with no Error. Recorded behavior only for the engine-level text: the authentication-failure sentence this emulator emits, fixed text `FATAL: password authentication failed for user "` + `"` with the quoted value taken from the named secret's username, is AWS's wording for a WRONG password — AWS never produces it for a secret whose password is correct.

Emulator: redshift-serverless CreateNamespace(adminUsername=<user>, manageAdminPassword=true) succeeds and GetNamespace reports an adminPasswordSecretArn; the workgroup over it reaches AVAILABLE. But redshift-data ExecuteStatement(WorkgroupName=<wg>, Database=dev, SecretArn=<that adminPasswordSecretArn>, Sql='CREATE DATABASE <name>') is accepted (an Id is returned) and the statement then terminates with Status 'FAILED' and Error 'FATAL: password authentication failed for user "pageadmin"' — 'pageadmin' being the adminUsername the request created the namespace with. The secret is found and its username is the namespace's admin user, so the only pair that can mismatch is the password: the generated secret value and the credential the warehouse stores for that admin user are minted independently and never reconciled. No statement can run through a service-managed secret at all, so the whole check (the paged ListDatabases walk it was setting up) never reaches its subject.

Why: a client that follows AWS's recommended credential handling — let Redshift manage the admin password, read adminPasswordSecretArn, hand it to the Data API as SecretArn — cannot execute a single statement against the emulator. Every ExecuteStatement/BatchExecuteStatement/ListDatabases/ListSchemas/ListTables/DescribeTable issued that way fails authentication, so CDK- and console-shaped deployments (which default to manageAdminPassword) have no working data plane, and the failure surfaces as a statement-level FAILED with a database authentication message rather than anything a caller can distinguish from genuinely bad credentials.

Fix: the redshift-serverless namespace admin-credential provisioning in this service's state — when manageAdminPassword is true the generated password must be written BOTH into the Secrets Manager secret reported as adminPasswordSecretArn AND as the admin user's credential on the namespace/workgroup the Data API authenticates against (and must stay in step when the secret is rotated or PutSecretValue'd) — together with the SecretArn credential-resolution step shared by the redshift-data handlers, which must accept that pair and only refuse a true mismatch.

Traces: behavioral check redshift-data.list-databases-pages-name-each-database-once.

Not covered by the open issues on this service: 20261207T172654Z-redshift-data-api-a-statement-run-as-a.md concerns DbUser (not SecretArn) resolution; 20261024T115115Z concerns WithEvent event publication; the open redshift-serverless issues (20261213T183417Z, 20261109T124343Z) concern workgroup endpoint ports and CFN resource types. None of them makes a service-managed admin secret authenticate.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 (94/103 passed). Failing check redshift-data.list-databases-pages-name-each-database-once, [mismatch]:

  File "check_redshift_data_list_databases_pages_name_each_database_once.py", line 130, in run
    assert made["Status"] == "FINISHED", f"CREATE DATABASE {db} ended {made['Status']!r}: {made.get('Error')!r}"
  AssertionError: CREATE DATABASE sim2real_ldp_a_0676789d9536 ended 'FAILED': 'FATAL: password authentication failed for user "pageadmin"'

What ran first and PASSED: redshift-serverless CreateNamespace(namespaceName=<ns>, dbName='dev', adminUsername='pageadmin', manageAdminPassword=True) -> namespace AVAILABLE; CreateWorkgroup(workgroupName=<wg>, namespaceName=<ns>, baseCapacity=8, publiclyAccessible=False) -> workgroup AVAILABLE; GetNamespace returned namespace.adminPasswordSecretArn (so the service-managed secret exists and is reported).

Then, redshift-data ExecuteStatement(WorkgroupName=<wg>, Database='dev', SecretArn=<that adminPasswordSecretArn>, Sql='CREATE DATABASE <db>'):
  Expected (AWS): the statement is accepted and DescribeStatement reaches Status 'FINISHED' with no Error, because the secret holds the admin user's real credentials.
  Actual (emulator): DescribeStatement reaches Status 'FAILED' with Error 'FATAL: password authentication failed for user "pageadmin"'.

Message anatomy: fixed text 'FATAL: password authentication failed for user "' + '"'; the only variable part is the username read from the named secret ('pageadmin' here, the request's adminUsername). The generated namespace/workgroup/database names and the per-run suffixes are not requirements. The requirement is that a secret Redshift itself minted for the namespace authenticates, so this message must not appear for it at all; it is AWS's wording only for a secret whose password does not match.

Because the very first CREATE DATABASE fails, none of the check's actual subject (ListDatabases paging at MaxResults 1 and 2 naming every database exactly once, and a dropped database leaving the paged walk) was exercised; those assertions may hold or diverge once the credential path works.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. redshift-serverless CreateNamespace(namespaceName=<ns>, dbName='dev', adminUsername='pageadmin', manageAdminPassword=True); poll GetNamespace until namespace.status == 'AVAILABLE'.
3. redshift-serverless CreateWorkgroup(workgroupName=<wg>, namespaceName=<ns>, baseCapacity=8, publiclyAccessible=False, subnetIds=<subnets>); poll GetWorkgroup until workgroup.status == 'AVAILABLE'.
4. secret = GetNamespace(namespaceName=<ns>)['namespace']['adminPasswordSecretArn'].
5. redshift-data ExecuteStatement(WorkgroupName=<wg>, Database='dev', SecretArn=secret, Sql='CREATE DATABASE sim2real_ldp_a') and poll DescribeStatement(Id=...) to a terminal status.
6. Observe Status 'FAILED' with Error 'FATAL: password authentication failed for user "pageadmin"'. AWS reaches Status 'FINISHED' with no Error — the service-managed secret holds that admin user's real password.
7. Same divergence for any other SecretArn-authenticated redshift-data call against that workgroup (ListDatabases, ListTables, DescribeTable).
8. Re-replay behavioral check redshift-data.list-databases-pages-name-each-database-once to confirm a fix; it must then also satisfy its own paging assertions (MaxResults 1 and 2 pages naming every database exactly once, matching the unpaged listing, and a dropped database gone from the next walk).
