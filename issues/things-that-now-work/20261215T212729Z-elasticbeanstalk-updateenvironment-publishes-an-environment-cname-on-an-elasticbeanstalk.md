Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Step: task#22
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|UpdateEnvironment|2xx->2xx|$.UpdateEnvironmentResponse.UpdateEnvironmentResult.CNAME
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 7d3e57be621a3a587a284c0c79a761f29e619b57

# UpdateEnvironment publishes an environment CNAME on an elasticbeanstalk.com host the emulator does not serve

> _Note: this issue was identified against the code base at commit `7d3e57be621a3a587a284c0c79a761f29e619b57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
1 net-new cause in the elasticbeanstalk emulator. The cluster was reported with stub_path empty and owned_by empty: the issue that previously carried this replay key, 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md, is RESOLVED (it described the earlier host:port/path shape, which is fixed), so nothing open covers this step.

Cause 1 of 1: the CNAME UpdateEnvironment returns in its EnvironmentDescription is an AWS-shaped elasticbeanstalk.com DNS name that is not an address this emulator answers on. The replay verdict is host_not_own — the emulator announced a host other than the one it is reached on — not a value mismatch.
AWS: Smithy: UpdateEnvironment -> EnvironmentDescription.CNAME, target DNSCname (string, @length 1..255), documented 'The URL to the CNAME for this environment'; the operation models only InsufficientPrivilegesException (403) and TooManyBucketsException (400), and the recorded response is HTTP 200. Recorded behavior: the CNAME returned by an accepted update is the environment's existing dot-separated address whose first label is the CNAMEPrefix the environment was created with, and it is an address a client of the service can actually dial — an HTTP GET of http://<CNAME>/ reaches the deployed application version. The generated 'eba-<id>' label and the environment-name prefix are per-run values and are not the requirement; the requirement is that the announced host be one the service itself serves.
Emulator: HTTP 200 with a CNAME of the general form '<cname-prefix>.eba-<generated-id>.<region>.elasticbeanstalk.com'. The value is correctly SHAPED (and the shape fix from the resolved issue above has landed) but names a real-AWS host the emulator does not listen on, so the address handed back is undialable against the emulator.
Why: the CNAME is the only address a client holds for an environment's application. A deploy-then-verify pipeline calls UpdateEnvironment, takes the CNAME out of the response and immediately probes it for health or for the new version; handed an elasticbeanstalk.com host nothing local serves, that probe is refused or resolves off-box, so a successful control-plane update reports an application reachable nowhere. CNAME-swap and rolling-update verification break the same way.
Fix: the environment endpoint publication in the elasticbeanstalk environment state module and the EnvironmentDescription serializer used by UpdateEnvironment (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/src/): the CNAME (and EndpointURL) it announces must name a host the emulator serves, backed by a responder for that environment. The sibling DescribeEnvironments cluster of this same fixture (task#21 and others) carries the identical cause and is already owned by the open issue 20261212T165726Z-elasticbeanstalk-describeenvironments-publishes-a-cname-on-a-host.md; this issue covers the UpdateEnvironment response, which that issue's replay key does not exercise. The open behavioral issues 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md and 20261212T032706Z-elasticbeanstalk-logs-reopens-a-ready-environment-s-published.md describe the same unserved-host ground but are grounded in check ids and carry no wire fixture step, so a fixer replaying them never exercises this corpus step.
Traces: elasticbeanstalk-environment-update-configuration-and-operations-role#task#22.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 39 fixtures, 304 steps, 294 passed, 10 mismatched, score 96.7%, bootstrap_signal false, emulator_up true.

Fixture elasticbeanstalk-environment-update-configuration-and-operations-role, step task#22, operation UpdateEnvironment, expected status 200 / actual status 200, verdict mismatch, affected_count 1, stub_path empty, owned_by empty. Divergence key: service=elasticbeanstalk|UpdateEnvironment|status=200->200|keys=$.UpdateEnvironmentResponse.UpdateEnvironmentResult.CNAME. Reported detail (verbatim):
- $.UpdateEnvironmentResponse.UpdateEnvironmentResult.CNAME: host_not_own (expected 'sim2real-probe-eb-fccaa7e7.eba-iy3pcxtf.us-west-2.elasticbeanstalk.com', got 'sim2real-probe-eb-fccaa7e7.eba-ed76759d.us-west-2.elasticbeanstalk.com')
The two values differ only in the generated 'eba-<id>' label, which is a per-run value and NOT the requirement — which is why the verdict is host_not_own rather than value_mismatch: the emulator's value is a real-AWS elasticbeanstalk.com host, and the requirement that diverges is that the announced host be an address the emulator is reached on and that serves the environment.
Smithy consulted: UpdateEnvironment input (ApplicationName/EnvironmentName/EnvironmentId/VersionLabel/TemplateName/OptionSettings/OptionsToRemove/OperationsRole...), output shape EnvironmentDescription with CNAME -> DNSCname @length 1..255 and EndpointURL, errors InsufficientPrivilegesException (403) and TooManyBucketsException (400).

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. eb.create_application(ApplicationName=<app>); eb.create_application_version(ApplicationName=<app>, VersionLabel=<ver>, SourceBundle=...); eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, CNAMEPrefix=<prefix>, SolutionStackName=<stack>, VersionLabel=<ver>, OptionSettings=[SingleInstance + IamInstanceProfile]); poll describe_environments until Status='Ready'.
3. eb.update_environment(EnvironmentName=<env>, OptionSettings=[...]) -> 200. Read the response's CNAME: it is '<prefix>.eba-<generated-id>.<region>.elasticbeanstalk.com'.
4. From a client of the emulator, HTTP GET http://<that CNAME>/ : the host is not one the emulator serves, so the request never reaches it (resolves off-box / egress refusal), even though the update succeeded.
5. Re-replay the wire corpus and confirm elasticbeanstalk-environment-update-configuration-and-operations-role#task#22 passes.

## Resolution

FIXED. `UpdateEnvironment` no longer announces a host in the zone Amazon Web Services serves: the
`EnvironmentDescription` it answers with is composed in the one place every operation reporting an
environment composes it (`src/state.rs`, `environment_description!`), whose `CNAME` is the address
THIS EMULATOR answers the name the environment carries at — the `host:port` of the socket opened for
that name, and the address derived from the prefix in its Region where the engine vends no listener
(`src/state/published_addresses.rs`). That publication landed with the sibling
`DescribeEnvironments` cluster of this same fixture
(`20261212T165726Z-elasticbeanstalk-describeenvironments-publishes-a-cname-on-a-host.md`), which
`UpdateEnvironment` shares, so the step's `CNAME` divergence was already closed by the time this
report was worked; nothing in the code path mints the `elasticbeanstalk.com` name for this member
any more — that name is reported only for a FREE prefix, by `CheckDNSAvailability`.

Pinned by
`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/updated_environment_cname_names_an_own_host.rs`,
which drives `UpdateEnvironment` over the wire for each way an environment comes to carry the name it
announces — a stated prefix, a generated prefix, and each side of a `SwapEnvironmentCNAMEs` — and
holds the announced value to being a host of this machine, never the name that prefix forms in the
zone Amazon Web Services serves, and one a dial is answered on for that environment.

The same fixture's `EndpointURL` member is a DIFFERENT cause, owned by the open report
`20261217T001832Z-elasticbeanstalk-environmentdescription-endpointurl-is-published-as-a-loopback-host.md`,
and is untouched here.
