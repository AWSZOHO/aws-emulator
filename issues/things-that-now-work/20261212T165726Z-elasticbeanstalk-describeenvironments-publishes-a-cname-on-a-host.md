Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Step: task#21
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-environment-update-configuration-and-operations-role elasticbeanstalk-python-environment-runs-uploaded-version
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeEnvironments|2xx->2xx|$.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.CNAME
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 2d1ae36b696b3e2e9672cb8a0b78e4e57da321ab

# elasticbeanstalk DescribeEnvironments publishes a CNAME on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `2d1ae36b696b3e2e9672cb8a0b78e4e57da321ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironments

## Description
ONE net-new cause in the elasticbeanstalk emulator. The cluster was reported with stub_path empty and owned_by empty, so no open issue carries its replay key; it covers 6 steps across 2 fixtures.

Cause 1 of 1: the CNAME DescribeEnvironments publishes for an environment is an AWS-shaped elasticbeanstalk.com DNS name that is not an address this emulator answers on — the replay verdict is host_not_own, i.e. the emulator announced a host other than the one it is reached on.
AWS: Smithy: DescribeEnvironments -> EnvironmentDescriptionsMessage / EnvironmentDescription.CNAME, target DNSCname (string, @length 1..255), documented 'The URL to the CNAME for this environment'; EnvironmentDescription.EndpointURL is documented 'For load-balanced, autoscaling environments, the URL to the LoadBalancer. For single-instance environments, the IP address of the instance.' Recorded behavior (HTTP 200): the published CNAME is a dot-separated address whose first label is the CNAMEPrefix the environment was created with, and it is an address a client of the service can actually dial — an HTTP GET of http://<CNAME>/ reaches the deployed application version.
Emulator: HTTP 200 with a CNAME of the general form '<cname-prefix>.eba-<generated-id>.<region>.elasticbeanstalk.com'. The value is correctly SHAPED but names a real-AWS host the emulator does not serve, so the replay classifies it host_not_own rather than a value mismatch: the generated 'eba-<id>' label differs run to run and is not the requirement — the requirement is that the announced host be one the emulator itself listens on, so that the address it hands a client is dialable at the emulator.
Why: the CNAME is the only address a client has for reaching an environment's application — smoke tests, health probes, deploy-then-verify pipelines, rolling-deployment checks and CNAME-swap traffic verification all dial it. Handed an elasticbeanstalk.com host that nothing local serves, every one of those requests is refused or resolves off-box, so a successful control-plane read describes an application that is reachable nowhere. DescribeEnvironments is the read where the address is normally discovered and cached.
Fix: the environment endpoint publication in the elasticbeanstalk environment state module and the EnvironmentDescription serializer used by DescribeEnvironments (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/src/): the CNAME (and EndpointURL) announced must name a host the emulator serves, and that host must be backed by a responder for the environment. Adjacent issues describe neighbouring ground but do NOT carry this replay key: 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md owns only the UpdateEnvironment cluster of this same fixture (task#22) and describes the earlier host:port/path shape; 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md and 20261212T032706Z-elasticbeanstalk-logs-reopens-a-ready-environment-s-published.md describe this same unserved-host cause but are grounded in BEHAVIORAL check ids and carry no wire fixture step, so a fixer replaying them never exercises this corpus step; 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md says EndpointURL is never published, whereas here CNAME is published, on an unserved host.
Traces: elasticbeanstalk-environment-update-configuration-and-operations-role#task#21 (also #task#23, #task#27, #task#29) and elasticbeanstalk-python-environment-runs-uploaded-version#task#24, #task#25.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (39 fixtures, 304 steps, 286 passed, 18 mismatched, score 94.1%).

Fixture elasticbeanstalk-environment-update-configuration-and-operations-role, step task#21, DescribeEnvironments, expected status 200 / actual status 200, verdict mismatch, affected_count 6:
- $.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.CNAME: host_not_own — expected 'sim2real-probe-eb-41f0f3ba.eba-iy3pcxtf.us-west-2.elasticbeanstalk.com', got 'sim2real-probe-eb-41f0f3ba.eba-e737d14b.us-west-2.elasticbeanstalk.com'.
- The verdict is host_not_own, not value_mismatch: the emulator's value is a real-AWS elasticbeanstalk.com host, which is not one of the emulator's own hosts. The environment-name prefix 'sim2real-probe-eb-41f0f3ba' and the 'eba-<id>' label are per-run generated values and are not requirements; the diverging requirement is that the announced host be an address the emulator is reached on and that serves the environment.
- Cluster members (same cause, same key): elasticbeanstalk-environment-update-configuration-and-operations-role#task#21, #task#23, #task#27, #task#29; elasticbeanstalk-python-environment-runs-uploaded-version#task#24, #task#25.
- The sibling UpdateEnvironment cluster of the same fixture (task#22) carries the identical CNAME divergence and is already owned by 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md; the DescribeEnvironments cluster above was reported owned_by: [].

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. eb.create_application(ApplicationName=<app>); eb.create_application_version(ApplicationName=<app>, VersionLabel=<ver>, SourceBundle=...); eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, CNAMEPrefix=<prefix>, SolutionStackName=<stack>, VersionLabel=<ver>, OptionSettings=[SingleInstance + IamInstanceProfile]); poll until Status='Ready'.
3. eb.describe_environments(EnvironmentNames=[<env>]) -> 200. Read Environments[0].CNAME: it is '<prefix>.eba-<generated-id>.<region>.elasticbeanstalk.com', a host the emulator does not serve.
4. Attempt an HTTP GET of http://<CNAME>/ from a client of the emulator: the host is not one of the emulator's own hosts, so the request never reaches the emulator (egress refusal / nothing answers).
5. Re-replay the wire corpus and confirm elasticbeanstalk-environment-update-configuration-and-operations-role#task#21, #task#23, #task#27, #task#29 and elasticbeanstalk-python-environment-runs-uploaded-version#task#24, #task#25 pass.

## Resolution

FIXED. `EnvironmentDescription$CNAME` now carries the ADDRESS this emulator answers the name an
environment carries at — an address of the machine it runs on, derived from the CNAME prefix inside
its Region (`src/state/published_addresses.rs::published_cname_address`), exactly as the member
beside it already published a loopback address for an environment's own instance. The same rule is
applied to the other half of the pair: a load-balanced environment's `EndpointURL` now carries the
address this emulator answers its load balancer at instead of a `*.elb.amazonaws.com` host. Both
addresses are served by the environment plane for the environment they belong to — the one the
prefix's name is carried by (which a `SwapEnvironmentCNAMEs` hands over with the name) and the one
the load balancer fronts.

The NAME a prefix forms in Elastic Beanstalk's own zone is unchanged: it stays the identity an
environment's record carries, what `CheckDNSAvailability$FullyQualifiedCNAME` reports for a FREE
prefix (nothing answers at it yet, since no environment holds it), and a host the plane still serves
for a client that points it at this emulator itself.

Covered by
`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/published_addresses_name_own_hosts.rs`.
