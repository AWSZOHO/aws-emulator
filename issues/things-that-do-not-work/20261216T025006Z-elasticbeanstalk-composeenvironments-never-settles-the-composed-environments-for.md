Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.compose-environments-creates-envs-from-versions-lifecycle
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.compose-environments-creates-envs-from-versions-lifecycle|_wait_all_ready#26|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: c1c4ad1dcedd771b338305a1d2ee00e53b1d867c

# elasticbeanstalk ComposeEnvironments never settles: the composed environments for the requested VersionLabels never reach Ready, so the whole lifecycle hangs

> _Note: this issue was identified against the code base at commit `c1c4ad1dcedd771b338305a1d2ee00e53b1d867c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ComposeEnvironments

## Description
Cause 1 of 1: the ComposeEnvironments group lifecycle never completes. Failing check ids: elasticbeanstalk.compose-environments-creates-envs-from-versions-lifecycle.

AWS: Smithy: ComposeEnvironments (input ComposeEnvironmentsMessage{ApplicationName @length 1-100, GroupName @length 1-19, VersionLabels}, output EnvironmentDescriptionsMessage{Environments: EnvironmentDescriptionsList, NextToken}; modeled errors InsufficientPrivilegesException 403, TooManyEnvironmentsException 400). AWS composes one environment per application version whose source bundle carries an env.yaml manifest, taking the environment's name from the manifest's EnvironmentName (with the GroupName substituted for the trailing '+') and its tier from the manifest's EnvironmentTier (Name and Type). Materialization is asynchronous: the ComposeEnvironments response itself may list none, some or all of the environments, but each composed environment then becomes visible to DescribeEnvironments under the application and advances Launching -> Ready, carrying the VersionLabel it was composed from. The suite's assertion set is exactly that contract: for each requested VersionLabel there is eventually one distinct environment, Status 'Ready', Tier.Name/Tier.Type equal to the manifest's values ('WebServer'/'Standard' for the web bundle, 'Worker'/'SQS/HTTP' for the worker bundle).

Emulator: the check never gets there — it is killed by the harness ('Check timed out after 60.0s') while polling DescribeEnvironments for an environment per VersionLabel in state Ready. The emulator therefore either composes no environment for the manifest-bearing versions at all, or composes environments that never leave their pre-Ready state (and/or never carry the VersionLabel they were composed from, so the poll never matches them). No refusal is returned, so this is not a modeled error path: the call answers and the state it promises simply never appears. This region of the service has been reworked repeatedly (see fixed issues 20261204T093617Z, 20261207T190048Z, 20261208T081338Z and 20261211T140333Z, which pushed ComposeEnvironments toward composing nothing); the composed-environment lifecycle is now unobservable end to end.

Why: a client that composes an environment group gets a 200 and then waits forever. Every tool built on ComposeEnvironments (the `eb compose` workflow, group deployments, any poller that waits on DescribeEnvironments for Status 'Ready') hangs or times out instead of completing, and the tier a manifest declares can never be read back, so multi-tier group deploys cannot be exercised against the emulator at all.

Fix: the ComposeEnvironments handler and the environment state machine it feeds in the elasticbeanstalk service crate — the handler must register one environment per manifest-bearing VersionLabel (name from the manifest EnvironmentName with GroupName substituted, Tier.Name/Tier.Type from EnvironmentTier, VersionLabel set to the version it was composed from) into the shared environment state that DescribeEnvironments reads, and that state must advance those environments from Launching to Ready the same way CreateEnvironment's do.

Traces: elasticbeanstalk.compose-environments-creates-envs-from-versions-lifecycle.

## Evidence
Expected (AWS): after compose_environments(ApplicationName=<app>, GroupName=<group>, VersionLabels=[<web label>, <worker label>]) returns, describe_environments(ApplicationName=<app>, IncludeDeleted=False) eventually lists one distinct environment per requested VersionLabel, each with Status == 'Ready'; the web one with Tier == {'Name': 'WebServer', 'Type': 'Standard'} and the worker one with Tier == {'Name': 'Worker', 'Type': 'SQS/HTTP'}, as declared by each bundle's env.yaml manifest.

Actual (emulator): the check is terminated by the harness with 'Check timed out after 60.0s' while polling for that state; the composed environments never all reach Ready (the poll loop's failure mode is the assertion 'composed environments never all reached Ready; last statuses=...'). No error code or non-2xx is returned by ComposeEnvironments itself — the promised state simply never materializes.

## Steps to Reproduce
1. eb.create_application(ApplicationName=<app>).
2. bucket = eb.create_storage_location()['S3Bucket']; put two zip bundles in it, each containing an env.yaml manifest: one with EnvironmentTier {Name: WebServer, Type: Standard}, one with {Name: Worker, Type: SQS/HTTP}, both with EnvironmentName '<name>+' and a SolutionStack from ListAvailableSolutionStacks.
3. eb.create_application_version(ApplicationName=<app>, VersionLabel=<label>, SourceBundle={S3Bucket: bucket, S3Key: <key>}, Process=True) for each bundle; poll DescribeApplicationVersions until Status is PROCESSED.
4. eb.compose_environments(ApplicationName=<app>, GroupName=<group>, VersionLabels=[<web label>, <worker label>]).
5. Poll eb.describe_environments(ApplicationName=<app>, IncludeDeleted=False) and match environments by VersionLabel. Observe that no set of environments covering both labels ever reaches Status 'Ready'; the poll never terminates.
