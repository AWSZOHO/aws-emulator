Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-with-running-environment-must-fail elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 96da4913e7c9b3a831ef2f0a7135b0ad20b2f436

# elasticbeanstalk: the DeleteApplication running-environment refusal is never reached — the plain application/environment lifecycle does not settle inside a client-sized budget

> _Note: this issue was identified against the code base at commit `96da4913e7c9b3a831ef2f0a7135b0ad20b2f436`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplication

## Description
Cause 1 of 1: the Elastic Beanstalk application/environment lifecycle that the DeleteApplication guard rail is observed through never settles, so the refusal that protects a running environment is never exercised and the emulator's behavior for it is unverified. The replay kills the check at its 60 s budget with no response ever compared.

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) DeleteApplication takes ApplicationName (@required, @length min 1 max 100) and TerminateEnvByForce (boolean); its only modeled error is OperationInProgressException (awsQueryError OperationInProgressFailure, HTTP 400), so the running-environment refusal is the service-common InvalidParameterValue. DescribeApplications takes ApplicationNames and returns Applications. Recorded behavior for the rest: (a) DeleteApplication on an application with NO environment succeeds and the application stops being returned by DescribeApplications within seconds; (b) CreateEnvironment answers Status 'Launching' and the environment then reaches Status 'Ready'; (c) DeleteApplication with TerminateEnvByForce absent/false against an application that still has a Ready environment is refused HTTP 400, Error.Code InvalidParameterValue, Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment." — the fixed text is "Unable to delete application " ... " because it has a version that is deployed to a running environment." and the only variable part is <ApplicationName>, taken verbatim from the request; after the refusal the application is still described and the environment still reads Status 'Ready'; (d) the identical call with TerminateEnvByForce=true succeeds and the application verifiably disappears.

Emulator: none of those assertions is reached. The check is killed — "the check timed out: its process outlived its 60s budget and was killed" — with no ClientError and no assertion raised. The only two things it waits on before the refusal are (1) the control application disappearing from DescribeApplications after a plain DeleteApplication on an environment-less application (polled every 5 s under the check's own 60 s cap) and (2) the SingleInstance, enhanced-health environment it launches in a caller-created VPC reaching Status 'Ready' (polled every 15 s). Hypothesis: one of those two never completes — most plausibly the environment never leaves Launching, the stall several other Elastic Beanstalk scenarios in this same replay show; neither the model nor the replay output states which of the two it is.

Why: a client cannot observe the guard rail that makes DeleteApplication safe. Either a Ready environment is never reached (so every client that waits for readiness, including SDK waiters, hangs forever) or a deleted application keeps being listed (so a client polling DescribeApplications to confirm its delete never finishes); in both cases a caller that relies on the refusal to avoid tearing down a live environment gets no signal at all, and a caller that passes TerminateEnvByForce only as a last resort cannot tell the two cases apart.

Fix: the Elastic Beanstalk application/environment lifecycle state machine (the CreateEnvironment → Launching → Ready transition for a SingleInstance web-tier environment with enhanced health in a caller-supplied VPC) plus the DeleteApplication handler's state removal and its running-environment guard, so the plain delete promptly removes an environment-less application from the DescribeApplications read path and a delete against a Ready environment is refused with InvalidParameterValue and AWS's message before anything is destroyed.

Already-filed overlap, declared for the fixer: open issue 20261219T150009Z-elasticbeanstalk-the-deleteapplication-refused-by-a-running-environment.md describes this same cause, but this replay does NOT mark the check OWNED or ALREADY FILED, so it is re-filed here with the current replay key; close them together. Related open issues that do not cover this check: 20261219T084435Z-elasticbeanstalk-a-cloudformation-deploy-of-an-s3-source-5f202c.md and 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md (environments that never settle on the CloudFormation and EC2-backed paths; this check uses the plain CreateEnvironment/DeleteApplication API path).

Traces: elasticbeanstalk.delete-application-with-running-environment-must-fail.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), section `### elasticbeanstalk` (170/191 passed, 21 failed):
  [mismatch] elasticbeanstalk.delete-application-with-running-environment-must-fail
    "Error: the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS, as the check asserts):
  - DeleteApplication(ApplicationName=<app with no environment>) → DescribeApplications(ApplicationNames=[<app>]) stops returning it within seconds.
  - CreateEnvironment → response Status 'Launching'; DescribeEnvironments then reports Status 'Ready'.
  - DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=false) with that Ready environment → HTTP 400, Error.Code 'InvalidParameterValue', Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment."; the application is still described and the environment is still 'Ready'.
  - DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=True) → succeeds; the application is verifiably gone.

Actual: the process was killed at the 60 s budget with no response compared — no status, no error code and no message were produced to compare. The generated application and environment names, the VPC/subnet ids, the IAM role and instance-profile names and the solution-stack string are this run's values and are not part of any requirement; the requirements are the Launching → Ready transition, the prompt removal of a deleted environment-less application from DescribeApplications, and the InvalidParameterValue refusal with the message template above.

## Steps to Reproduce
1. git_clone the repo and let the behavioral suite build and boot the emulator.
2. Re-replay elasticbeanstalk.delete-application-with-running-environment-must-fail and observe where the 60 s budget is consumed.
3. By hand: CreateApplication(ApplicationName=A) with no environment, DeleteApplication(ApplicationName=A), then poll DescribeApplications(ApplicationNames=[A]) — it must stop returning A within a few seconds.
4. CreateApplication(ApplicationName=B); CreateEnvironment for B with OptionSettings aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro + IamInstanceProfile, aws:elasticbeanstalk:environment/ServiceRole, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced and aws:ec2:vpc VPCId/Subnets/AssociatePublicIpAddress for a caller-created public VPC. The response must carry Status 'Launching' and DescribeEnvironments must reach Status 'Ready'.
5. DeleteApplication(ApplicationName=B, TerminateEnvByForce=False) must be refused HTTP 400 InvalidParameterValue with Message "Unable to delete application B because it has a version that is deployed to a running environment."; B must still be described and the environment must still read 'Ready'.
6. DeleteApplication(ApplicationName=B, TerminateEnvByForce=True) must succeed and B must disappear from DescribeApplications.
