Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__emr-serverless.hive-ipv6-opt-in-on-ipv4-only-subnet-rejected ec2__emr-serverless.ipv6-opt-in-with-ipv4-only-subnet-rejected ec2__emr-serverless.update-application-keeps-omitted-ipv6-opt-in-across-subnet-change
Issue-Key: ec2__emr-serverless.hive-ipv6-opt-in-on-ipv4-only-subnet-rejected|_refusal#27|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {got!r}")
Issue-Key: ec2__emr-serverless.ipv6-opt-in-with-ipv4-only-subnet-rejected|_refusal#29|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: ec2__emr-serverless.update-application-keeps-omitted-ipv6-opt-in-across-subnet-change|_refused#38|AssertionError|raise AssertionError(f"expected a refusal, got an accepted update: {answer!r}")
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# ec2__emr-serverless: an IPv6 opt-in on subnets without IPv6 is accepted — CreateApplication and UpdateApplication never raise the IPv6/subnet addressing ValidationException

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
One cause (Cause 1 of 1), grounded in three failing checks.

Cause 1 of 1 — EMR Serverless does not cross-check an application's IPv6 opt-in against the IPv6 support of the subnets its networkConfiguration names, on either create or update. Failing checks: ec2__emr-serverless.hive-ipv6-opt-in-on-ipv4-only-subnet-rejected, ec2__emr-serverless.ipv6-opt-in-with-ipv4-only-subnet-rejected, ec2__emr-serverless.update-application-keeps-omitted-ipv6-opt-in-across-subnet-change.

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — CreateApplication POST /applications (success 200, errors ConflictException 409 / InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400) and UpdateApplication PATCH /applications/{applicationId} (success 200, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400); both take networkConfiguration (subnetIds, securityGroupIds) and runtimeConfiguration (ConfigurationList, 0-100 entries). The model does not word the refusal, so recorded behavior: when the runtime configuration turns the engine's IPv6 networking on (property "<engine>.emr-serverless.networking.ipv6.enabled" = "true" in the engine's classification — hive-site for HIVE, spark-defaults for SPARK) and any subnet named in networkConfiguration has no IPv6 CIDR association, AWS refuses the call with HTTP 400 ValidationException and message "IPv6 networking is enabled but one or more specified subnets do not support IPv6. All subnets must support IPv6 when IPv6 networking is configured." — the whole two-sentence text is fixed, with no request or state values interpolated. The refusal is produced for a wholly IPv4-only subnet set and for a mixed set that contains one IPv4-only subnet beside a dual-stack one, and it applies on UpdateApplication too, where the opt-in survives as a member the request omits: moving an opted-in application onto an IPv4-only subnet is refused and the application keeps its previous subnets. The same requests without the opt-in are accepted.

Emulator: every one of those requests is accepted. CreateApplication answers HTTP 200 with a new applicationId for the HIVE opt-in on an IPv4-only subnet, for the same opt-in on dual-stack + IPv4-only, and for the SPARK opt-in on an IPv4-only subnet; UpdateApplication answers HTTP 200 and swaps networkConfiguration.subnetIds to the IPv4-only subnet while runtimeConfiguration still carries the opt-in property set to "true". The applications are then listed and readable, so the refused name leaks a live resource.

Why: a client gets a successful create/update for a configuration AWS rejects, so the misconfiguration surfaces only later — as workers that cannot get addresses — instead of as a 400 at the call site. Negative tests of the addressing rule pass vacuously, infrastructure tooling records a resource AWS would never have created, and an UpdateApplication rollback path that relies on the refusal to keep the old subnets in place instead mutates them.

Fix: the networkConfiguration validation shared by the CreateApplication and UpdateApplication handlers in the emr-serverless ops layer — it must resolve each named subnet's IPv6 CIDR associations from the EC2 state and, when the effective runtime configuration (including members the update omits and therefore keeps) enables IPv6, refuse with ValidationException before any application record is written or mutated.

Traces: the three failing check ids listed above, as examples.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 56/77 passed (72.7%). Per-service: ec2__emr-serverless 1/5 (20%) 4 failed (one of the four is OWNED by 20261022T193451Z-ec2-createsubnet-stub.md and is not part of this issue).

### ec2__emr-serverless
[mismatch] ec2__emr-serverless.hive-ipv6-opt-in-on-ipv4-only-subnet-rejected
  AssertionError: the request was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'applicationId': '0000000000000003', 'name': 'sim2real-xsvc-hive-bad-...', 'arn': 'arn:aws:emr-serverless:us-west-2:000000000000:/applications/0000000000000003'}
  Request: CreateApplication(type='HIVE', releaseLabel='emr-7.13.0', networkConfiguration={'subnetIds': [<IPv4-only subnet>], 'securityGroupIds': [sg]}, runtimeConfiguration=[{'classification': 'hive-site', 'properties': {..., 'hive.emr-serverless.networking.ipv6.enabled': 'true'}}])
  Expected: ('ValidationException', 'IPv6 networking is enabled but one or more specified subnets do not support IPv6. All subnets must support IPv6 when IPv6 networking is configured.')

[mismatch] ec2__emr-serverless.ipv6-opt-in-with-ipv4-only-subnet-rejected
  AssertionError: expected the request to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'applicationId': '0000000000000002', 'name': 'sim2real-xsvc-emrs-v6opt-...-v4', ...}
  Request: CreateApplication(type='SPARK', releaseLabel='emr-7.14.0', subnetIds=[<IPv4-only subnet>], runtimeConfiguration with 'spark.emr-serverless.networking.ipv6.enabled': 'true')
  Expected: the same ValidationException code and message as above.

[mismatch] ec2__emr-serverless.update-application-keeps-omitted-ipv6-opt-in-across-subnet-change
  AssertionError: expected a refusal, got an accepted update: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'application': {..., 'networkConfiguration': {'subnetIds': ['subnet-...'], ...}, 'runtimeConfiguration': [{'classification': 'hive-site', 'properties': {'hive.emr-serverless.networking.ipv6.enabled': 'true', ...}}]}}
  Request: UpdateApplication(applicationId, networkConfiguration={'subnetIds': [<IPv4-only subnet>], 'securityGroupIds': [sg]}) on a CREATED HIVE application whose kept runtimeConfiguration enables IPv6.
  Expected: ('ValidationException', 'IPv6 networking is enabled but one or more specified subnets do not support IPv6. All subnets must support IPv6 when IPv6 networking is configured.') and the application's subnets left unchanged.

Generated subnet/sg/application ids, names and timestamps above are per-run values and are not part of the requirement; the HTTP 400, the ValidationException code and the fixed message text are.

## Steps to Reproduce
1. Boot the emulator from this checkout and point botocore at it.
2. ec2 CreateVpc(CidrBlock='10.52.0.0/16', AmazonProvidedIpv6CidrBlock=True); wait for the IPv6 association; CreateSubnet one dual-stack subnet (CidrBlock + Ipv6CidrBlock from the VPC /56) and one IPv4-only subnet (CidrBlock only); CreateSecurityGroup in the VPC. Confirm DescribeSubnets reports one IPv6 association for the dual-stack subnet and none for the IPv4-only one.
3. emr-serverless CreateApplication(type='HIVE', releaseLabel='emr-7.13.0', networkConfiguration={'subnetIds': [<dual-stack>], 'securityGroupIds': [sg]}, runtimeConfiguration=[{'classification': 'hive-site', 'properties': {'hive.emr-serverless.networking.ipv6.enabled': 'true', 'hive.metastore.warehouse.dir': 's3://<bucket>/warehouse', 'hive.exec.scratchdir': 's3://<bucket>/scratch'}}]) — this one is correctly accepted and reaches CREATED.
4. Repeat step 3 with subnetIds=[<IPv4-only>]. Observe HTTP 200 and a new applicationId. Expected: HTTP 400 ValidationException 'IPv6 networking is enabled but one or more specified subnets do not support IPv6. All subnets must support IPv6 when IPv6 networking is configured.' and no application created (ListApplications must not report the refused name).
5. Repeat with subnetIds=[<dual-stack>, <IPv4-only>] — same expected refusal; observe acceptance.
6. Repeat step 4 for type='SPARK' with the opt-in property 'spark.emr-serverless.networking.ipv6.enabled' = 'true' under classification 'spark-defaults' — same expected refusal.
7. Take an accepted opted-in HIVE application on a dual-stack subnet, then UpdateApplication(applicationId, clientToken, networkConfiguration={'subnetIds': [<IPv4-only>], 'securityGroupIds': [sg]}) WITHOUT resending runtimeConfiguration. Observe HTTP 200 and the subnets swapped. Expected: the same ValidationException, with GetApplication still reporting the previous subnets; the identical update on a twin application WITHOUT the opt-in must still be accepted.
