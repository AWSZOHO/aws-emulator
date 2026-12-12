Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Step: task#21
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-environment-update-configuration-and-operations-role elasticbeanstalk-python-environment-runs-uploaded-version
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeEnvironments|2xx->2xx|$.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.EndpointURL
Issue-Related: 20261212T165726Z-elasticbeanstalk-describeenvironments-publishes-a-cname-on-a-host.md
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f

# elasticbeanstalk DescribeEnvironments publishes CNAME and EndpointURL as host:port/path instead of DNS addresses

> _Note: this issue was identified against the code base at commit `7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironments

## Description
ONE net-new cause in the elasticbeanstalk emulator. The cluster was reported with stub_path empty and owned_by empty, so no open issue carries its replay key; it covers 6 steps across 2 fixtures (affected_count 6).

Cause 1 of 1: the environment address pair DescribeEnvironments publishes (EnvironmentDescription.CNAME and EnvironmentDescription.EndpointURL) is emitted as a bare host:port plus an internal emulator path rather than as a DNS-style address, so neither member is a usable environment address.

AWS: Smithy (com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService): DescribeEnvironments -> EnvironmentDescriptionsMessage / EnvironmentDescription. EnvironmentDescription.CNAME targets DNSCname (string, @length 1..255), documented "The URL to the CNAME for this environment"; EnvironmentDescription.EndpointURL is documented "For load-balanced, autoscaling environments, the URL to the LoadBalancer. For single-instance environments, the IP address of the instance." Recorded behavior (HTTP 200): CNAME is a dot-separated DNS name whose FIRST LABEL is the CNAMEPrefix the environment was created with, followed by the environment's generated 'eba-<id>' label, the region and the service's public suffix — i.e. of the general form '<cname-prefix>.eba-<id>.<region>.elasticbeanstalk.com' — and EndpointURL is likewise a host-only address (a load-balancer DNS name, or the instance IP for a single-instance environment). Neither member ever carries a port, a scheme or a URL PATH. Status for the step is HTTP 200 in both the recording and the emulator; the divergence is purely in the published address values.

Emulator: HTTP 200, but the two members are serialized as an emulator-internal host:port/path string. CNAME comes back as '<emulator-host>:<port>/_aws/elasticbeanstalk/<region>/<cname-prefix>' and EndpointURL as '<emulator-host>:<port>/_aws/elasticbeanstalk/<region>/_environment/<environment-id>'. The fixed defects are (a) a ':<port>' suffix on what must be a DNS name, (b) an '/_aws/elasticbeanstalk/<region>/...' path segment appended to an address member that must be host-only, and (c) the loss of the dot-separated label structure in which the CNAMEPrefix is the leading label. The concrete host, port, cname-prefix and environment id in the recording ('127.0.0.1:33467', 'sim2real-probe-eb-e1e7fc18', 'e-42a82b7ec9') are per-run generated values and are NOT requirements; the requirement is the SHAPE of the two members and that the address they name be one a client of the emulator can actually dial for that environment.

Why: CNAME and EndpointURL are the only addresses a client has for reaching an environment's deployed application. Clients concatenate them into a URL ('http://' + CNAME + '/health'), pass them to DNS resolution, store them in service registries, or compare them against a Route 53 record set. A value that already contains a port and a path produces 'http://127.0.0.1:33467/_aws/elasticbeanstalk/us-west-2/<prefix>/health' — a nonexistent route — and fails outright anywhere the value is treated as a hostname (DNS resolution, TLS SNI, Host header construction, CNAME-swap verification). Every smoke test, health probe, deploy-then-verify pipeline and rolling-deployment check against the environment therefore fails even though the control-plane read succeeded with 200.

Fix: the environment endpoint publication in the elasticbeanstalk environment state module and the EnvironmentDescription serializer used by DescribeEnvironments, under services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/src/. CNAME must be serialized as a dot-separated DNS name led by the environment's CNAMEPrefix, EndpointURL as a host-only address, with no port and no path component in either, and the host announced must be one the emulator itself serves and backs with a responder for that environment.

Related open issues that do NOT carry this replay key: 20261212T165726Z-elasticbeanstalk-describeenvironments-publishes-a-cname-on-a-host.md names the same operation and the CNAME key only, and describes the opposite manifestation (a correctly shaped elasticbeanstalk.com host that the emulator does not serve) — it carries no key for EndpointURL and the replay reported this cluster owned_by: []. 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md owns only the UpdateEnvironment cluster of this same fixture (task#22), a different operation. 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md, 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md and 20261212T032706Z-elasticbeanstalk-logs-reopens-a-ready-environment-s-published.md describe neighbouring ground but are grounded in behavioral check ids and carry no wire fixture step, so a fixer replaying them never exercises this corpus step. 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md says EndpointURL is never published, whereas here it IS published, in the wrong form.

Traces: elasticbeanstalk-environment-update-configuration-and-operations-role#task#21 (also #task#23, #task#27, #task#29) and elasticbeanstalk-python-environment-runs-uploaded-version#task#24, #task#25.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, 39 fixtures replayed, 304 steps, 285 passed, 19 mismatched, 0 errored, 0 blocked, 13 divergence clusters, score 93.8%.

Fixture elasticbeanstalk-environment-update-configuration-and-operations-role, step task#21, operation DescribeEnvironments, expected status 200 / actual status 200, verdict mismatch, affected_count 6, stub_path empty, owned_by [].

Diverging keys:
- $.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.CNAME: value_mismatch — expected 'sim2real-probe-eb-e1e7fc18.eba-iy3pcxtf.us-west-2.elasticbeanstalk.com' (a dot-separated DNS name led by the CNAMEPrefix), got '127.0.0.1:33467/_aws/elasticbeanstalk/us-west-2/sim2real-probe-eb-e1e7fc18' (host:port plus an internal path).
- $.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.EndpointURL: value_mismatch — expected '<shaped-not-asserted>' (a host-only address), got '127.0.0.1:33467/_aws/elasticbeanstalk/us-west-2/_environment/e-42a82b7ec9'.

Fixed vs variable parts of the expected values: the fixed, required structure is the dot-separated DNS form '<cname-prefix>.eba-<id>.<region>.elasticbeanstalk.com' for CNAME with no port and no path, and a host-only address for EndpointURL. The variable parts taken from the request/state are the CNAMEPrefix label ('sim2real-probe-eb-e1e7fc18' here, from the CreateEnvironment request), the generated 'eba-<id>' label, the region, and the environment id ('e-42a82b7ec9'). The recorded host/port '127.0.0.1:33467' and the generated ids differ every run and are not requirements.

Cluster members (same cause, same divergence_key 'service=elasticbeanstalk|DescribeEnvironments|status=200->200|keys=...CNAME,...EndpointURL'):
- elasticbeanstalk-environment-update-configuration-and-operations-role#task#21, #task#23, #task#27, #task#29
- elasticbeanstalk-python-environment-runs-uploaded-version#task#24, #task#25

The sibling UpdateEnvironment cluster of the same fixture (task#22) shows the identical CNAME/EndpointURL values and is already owned by 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md; this DescribeEnvironments cluster was reported owned_by: [].

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. eb.create_application(ApplicationName=<app>); eb.create_application_version(ApplicationName=<app>, VersionLabel=<ver>, SourceBundle=...); eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, CNAMEPrefix=<prefix>, SolutionStackName=<stack>, VersionLabel=<ver>, OptionSettings=[SingleInstance + IamInstanceProfile]); poll describe_environments until Status='Ready'.
3. eb.update_environment(EnvironmentName=<env>, OptionSettings=[...]) and poll until Ready again.
4. eb.describe_environments(EnvironmentNames=[<env>]) -> 200. Read Environments[0].CNAME and Environments[0].EndpointURL: both are '<emulator-host>:<port>/_aws/elasticbeanstalk/<region>/...' — a host:port with an internal path — instead of a dot-separated DNS name led by <prefix> (CNAME) and a host-only address (EndpointURL).
5. Treat the value as a hostname the way a client does: build 'http://' + CNAME + '/' and GET it, or resolve CNAME via DNS. The concatenation yields an invalid route and DNS resolution fails outright because the value carries a port and a path.
6. Re-replay the wire corpus and confirm elasticbeanstalk-environment-update-configuration-and-operations-role#task#21, #task#23, #task#27, #task#29 and elasticbeanstalk-python-environment-runs-uploaded-version#task#24, #task#25 all pass.
