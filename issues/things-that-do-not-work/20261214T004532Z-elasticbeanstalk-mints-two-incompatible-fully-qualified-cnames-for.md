Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected|run#31|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix|run#35|AssertionError|assert freed["FullyQualifiedCNAME"] == cname, (
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: d52cc1e9d838b5a4162671db3c19496cb720df2c

# elasticbeanstalk mints two incompatible fully qualified CNAMEs for one prefix: CheckDNSAvailability and the duplicate-prefix refusal say '<prefix>.<region>.elasticbeanstalk.com' while the environment publishes '<host>:<port>/_aws/elasticbeanstalk/<region>/<prefix>' (1 cause)

> _Note: this issue was identified against the code base at commit `d52cc1e9d838b5a4162671db3c19496cb720df2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckDNSAvailability

## Description
This issue carries 1 net-new root cause in the elasticbeanstalk emulator, grounded in the only two failing behavioral checks of this replay that the suite marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: the service contradicts itself about what fully qualified CNAME a CNAME prefix names. The paths that return a CNAME *as a name* (CheckDNSAvailability.FullyQualifiedCNAME, and the CreateEnvironment refusal message for an already-held prefix) compose '<prefix>.<region>.elasticbeanstalk.com', while the path that publishes the environment's own CNAME (CreateEnvironment/DescribeEnvironments/TerminateEnvironment EnvironmentDescription.CNAME) emits the dialled authority plus the internal routing path, '<host>:<port>/_aws/elasticbeanstalk/<region>/<prefix>'. For one and the same prefix the client is handed two different strings.

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): CheckDNSAvailability input CheckDNSAvailabilityMessage{CNAMEPrefix -> DNSCnamePrefix, @required, @length 4..63}, output CheckDNSAvailabilityResultMessage{Available -> CnameAvailability, FullyQualifiedCNAME -> DNSCname @length 1..255}, no modeled errors; CreateEnvironment input CreateEnvironmentMessage{CNAMEPrefix -> DNSCnamePrefix @length 4..63}, output EnvironmentDescription{CNAME -> DNSCname @length 1..255, EndpointURL}, modeled errors only InsufficientPrivilegesException (403) and TooManyEnvironmentsException (400); TerminateEnvironment and DescribeEnvironments return the same EnvironmentDescription/CNAME member. Note that FullyQualifiedCNAME and EnvironmentDescription.CNAME target the SAME shape, DNSCname — the model itself says these are one kind of value. The model documents FullyQualifiedCNAME as the fully qualified CNAME that will be reserved when CreateEnvironment is called with that prefix, i.e. it is by definition the name the created environment then holds. Recorded behavior: exactly ONE name exists per prefix. CheckDNSAvailability(P).FullyQualifiedCNAME equals the CNAME the environment created on P publishes, equals the name quoted when a second CreateEnvironment on P is refused, and still equals it after the environment is terminated and the prefix is free again. The refusal is the query-protocol client error 'InvalidParameterValue' (HTTP 400) with message 'DNS name (<fully qualified CNAME held by the live environment>) is not available.' — the fixed text is 'DNS name (' and ') is not available.'; the one variable part is the hostname the holding environment actually publishes, read from state, not recomposed. The DNS-name form itself ('<prefix>' as the leftmost label, the signed region as the next label, the elasticbeanstalk service domain as the suffix; no ':' and no '/') is a requirement of that shape; no literal host, port, prefix or region from any one run is.

Emulator: the status codes and the error code are right on both paths and both calls answer HTTP 200/400 as AWS does, but the two compositions disagree. (a) With an environment Ready on prefix P whose EnvironmentDescription.CNAME is '<host>:<port>/_aws/elasticbeanstalk/<region>/P' and which is genuinely serving its bundle on that address, a second CreateEnvironment on P is correctly refused 400 InvalidParameterValue but the message reads 'DNS name (P.<region>.elasticbeanstalk.com) is not available.' — a host that appears nowhere in the account's own state — instead of quoting the held name. (b) After TerminateEnvironment settles the environment to Terminated and frees P, CheckDNSAvailability(P) answers 200 Available=true with FullyQualifiedCNAME='P.<region>.elasticbeanstalk.com' while the environment that held P had published the host:port/path value. The loopback host, the ephemeral port and the generated prefixes are per-run values and are not the finding; the finding is that three values the model binds to one shape are produced by two different builders and can never be equal.

Why: a client pre-flights a prefix with CheckDNSAvailability, writes the answer into DNS, a certificate SAN, an ingress host or a config file, then reads the environment's CNAME back and dials or asserts it — against AWS these are the same string, against the emulator they never match, so DNS-cutover and blue/green flows cannot confirm which host name they reserved. A client that parses the duplicate-prefix refusal to learn which environment blocked it is pointed at a name it can neither resolve nor find among its environments. And a client that frees a prefix and re-checks it cannot tie the freed name back to the environment that held it.

Fix: single-home the CNAME composition in the elasticbeanstalk service so one helper mints the fully qualified CNAME for CheckDNSAvailability's FullyQualifiedCNAME, for the EnvironmentDescription.CNAME written by the CreateEnvironment/UpdateEnvironment/SwapEnvironmentCNAMEs handlers and reported by DescribeEnvironments/TerminateEnvironment, and for the InvalidParameterValue duplicate-prefix message — and have that message read the held environment's recorded CNAME out of the CNAME-reservation state rather than recomposing it. Belongs in the CheckDNSAvailability and CreateEnvironment handlers plus the shared environment/CNAME-reservation state module; it must not be closed by changing only the name-shaped half, because the environment's published CNAME must stay an address the emulator actually answers on (the two checks below reach the application successfully at the published value today, via the harness's endpoint routing, and must keep doing so).

Relation to already-filed work. The FIXED issue 20261208T081338Z-elasticbeanstalk-4-net-new-causes-the-cname-in.md carried exactly these two check ids for exactly this disagreement; its fix removed only the extra 'eba-<id>' label from the name-shaped composition ('P.eba-<id>.<region>.elasticbeanstalk.com' is now 'P.<region>.elasticbeanstalk.com') and left the two builders un-merged, so the disagreement reproduces on this checkout and these checks have no open replay key. Open neighbours that do NOT carry these check ids and do not cover this: 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md, 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md, 20261212T185242Z-elasticbeanstalk-describeenvironments-publishes-cname-and-endpointurl-as-host.md, 20261212T165726Z-elasticbeanstalk-describeenvironments-publishes-a-cname-on-a-host.md, 20261211T024544Z and 20261211T140333Z (CheckDNSAvailability's FullyQualifiedCNAME form on its own) and 20261212T032706Z/20261212T073213Z (a published AWS-shaped host nothing serves) — each is about the form of ONE of the two values; this cause is their DISAGREEMENT, and a fix for either one alone leaves these two checks failing.

Traces: elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected (refusal message), elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix (freed-prefix FullyQualifiedCNAME).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 180/192 passed (93.8%), 10 mismatched, 2 errored, 0 skipped, 0 unloadable, bootstrap_signal=false. elasticbeanstalk 172/177 (5 failed). Of all 12 failures, 10 are marked OWNED by an open issue and were skipped; the 2 below are carried by no open issue.

Cause 1 (2 checks):

[mismatch] elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected
  File "check_elasticbeanstalk_eb_create_environment_with_a_cname_prefix_already_in_use_rejected.py", line 391, in run
    assert message == expected, f"expected message {expected!r}, got {message!r}"
  AssertionError: expected message 'DNS name (127.0.0.1:36863/_aws/elasticbeanstalk/us-west-2/sim2real-eb-dup-a-f878870b3808) is not available.', got 'DNS name (sim2real-eb-dup-a-f878870b3808.us-west-2.elasticbeanstalk.com) is not available.'
  The check built `expected` from the LIVE environment's own CNAME (cname = describe_environments(...)['CNAME']) after proving the environment really holds the prefix: it fetched http://<cname>/ and got 200 with its own nonce body. The error code and status were correct (InvalidParameterValue, HTTP 400). Fixed text of the message: 'DNS name (' ... ') is not available.'; the single variable part is the fully qualified CNAME the holding environment publishes, taken from state. '127.0.0.1', the port 36863 and the generated prefix are per-run values and are NOT the requirement — the requirement is that the quoted name is the one the environment publishes.

[mismatch] elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix
  File "check_elasticbeanstalk_eb_terminated_environment_stops_serving_and_frees_its_cname_prefix.py", line 409, in run
    assert freed["FullyQualifiedCNAME"] == cname
  AssertionError: the released prefix must resolve to the hostname the environment held; CheckDNSAvailability named 'sim2real-eb-term-env-0801342a9bac.us-west-2.elasticbeanstalk.com', the environment had '127.0.0.1:40435/_aws/elasticbeanstalk/us-west-2/sim2real-eb-term-env-0801342a9bac'
  Everything before this point passed: the environment reached Ready, served its nonce at the published CNAME (200), CheckDNSAvailability reported Available=false while it was live, TerminateEnvironment settled it to exactly 'Terminated', and the prefix became Available=true again. Both calls answered HTTP 200; the divergence is purely the two incompatible CNAME values for one prefix.

Expected (AWS), shape not literals: CheckDNSAvailability(P).FullyQualifiedCNAME == EnvironmentDescription.CNAME for the environment created on P == the hostname quoted in the InvalidParameterValue duplicate-prefix message, all three in the dot-separated DNS form '<P>.<signed region>.<elasticbeanstalk service domain>' with no ':' and no '/'.
Actual (emulator): the name-shaped paths emit '<P>.<region>.elasticbeanstalk.com' while the environment publishes '<dialled host>:<port>/_aws/elasticbeanstalk/<region>/<P>'.

## Steps to Reproduce
Boot the emulator built from this checkout and point an AWS client at it (region us-west-2).

Setup (both halves share it):
1. eb.create_application(ApplicationName=A); bucket = eb.create_storage_location()['S3Bucket'].
2. s3.put_object a zip bundle that serves a nonce on port 80; eb.create_application_version(ApplicationName=A, VersionLabel=V, SourceBundle={'S3Bucket': bucket, 'S3Key': K}, Process=True) and poll describe_application_versions until Status='Processed'.
3. eb.create_environment(ApplicationName=A, EnvironmentName=E1, VersionLabel=V, CNAMEPrefix=P, SolutionStackName=<a stack from list_available_solution_stacks>, OptionSettings=[EnvironmentType, IamInstanceProfile, ServiceRole]); poll describe_environments until Status='Ready'; record cname = the environment's CNAME and confirm http://<cname>/ returns 200 with the nonce.

Half (a) — the refusal message:
4. eb.create_environment with the SAME CNAMEPrefix=P and a new EnvironmentName E2.
   Emulator: 400 InvalidParameterValue, message 'DNS name (P.us-west-2.elasticbeanstalk.com) is not available.'
   Expected: 400 InvalidParameterValue, message 'DNS name (<cname>) is not available.' — the name E1 actually publishes.
5. Assert the identity, not a literal: the string inside the parentheses must be byte-equal to the CNAME describe_environments reports for E1.

Half (b) — the freed prefix:
6. eb.terminate_environment(EnvironmentName=E1); poll until Status='Terminated'; confirm nothing answers at <cname> any more.
7. eb.check_dns_availability(CNAMEPrefix=P).
   Emulator: 200, Available=true, FullyQualifiedCNAME='P.us-west-2.elasticbeanstalk.com' != <cname>.
   Expected: 200, Available=true, FullyQualifiedCNAME == <cname>, the hostname the environment held.
8. Also call check_dns_availability(P) BEFORE step 3 and confirm the same value is returned there, before and after the environment's life, and that it contains no ':' and no '/'.

Re-replay elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected and elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix. Both continue past these assertions into further graded steps (the positive-control create on a fresh prefix, the post-termination serving and prefix-release checks), so expect new ground to become observable once the two compositions agree.
