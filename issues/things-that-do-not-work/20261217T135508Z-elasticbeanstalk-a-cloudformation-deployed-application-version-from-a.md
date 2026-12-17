Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 416aeee9c2d579319757d5262cc5b931365ecf91

# elasticbeanstalk: a CloudFormation-deployed application version from a real S3 source bundle never reaches a running, healthy environment — the check exhausts its budget with no verdict

> _Note: this issue was identified against the code base at commit `416aeee9c2d579319757d5262cc5b931365ecf91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironmentHealth

## Description
One net-new cause (Cause 1 of 1).

Cause 1 of 1: the deploy-from-source-bundle scenario makes no observable progress. A CloudFormation stack that creates an AWS::ElasticBeanstalk::Application, an AWS::ElasticBeanstalk::ApplicationVersion whose SourceBundle is a real object in the Elastic Beanstalk storage-location bucket, an IAM service role plus instance profile, and an AWS::ElasticBeanstalk::Environment that references that version (SingleInstance, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced) never gets far enough for the check to assert anything: the process is killed at its 60 s budget while still polling.

AWS: Elastic Beanstalk processes the uploaded source bundle so the created application version becomes deployable, the environment launches with that VersionLabel, and DescribeEnvironmentHealth then reports the settled environment. Smithy: DescribeEnvironmentHealth output member Status is documented as "The environment's operational status. Ready, Launching, Updating, Terminating, or Terminated"; HealthStatus comes from EnvironmentHealthStatus (NoData, Unknown, Pending, Ok, Info, Warning, Degraded, Severe, Suspended). On AWS a healthy enhanced-health SingleInstance environment that has finished deploying a processed application version answers Status=Ready with HealthStatus=Ok (Info while a deployment is in flight), DescribeApplicationVersions lists exactly the one version the stack created (its label is NOT "Sample Application"), and DescribeEnvironments reports that same VersionLabel on the environment. The stack itself reaches a terminal CREATE_COMPLETE.

Emulator: the check reaches no verdict at all — "the check timed out: its process outlived its 60s budget and was killed". It is blocked in one of its two polls (the stack-terminal poll, 2 s interval, or the DescribeEnvironmentHealth poll for Status=Ready and HealthStatus in (Ok, Info), 20 s interval), so either the stack carrying the ApplicationVersion/enhanced-health environment never reaches a terminal status, or the environment it creates never reports Status=Ready with HealthStatus Ok/Info. The nearest-neighbour check in the same suite run, elasticbeanstalk.deploy-environment-via-cloudformation-then-active-and-reachable, builds the same App + IAM role + instance profile + Environment stack WITHOUT an ApplicationVersion and without enhanced health, and it does settle to CREATE_COMPLETE with DescribeEnvironments reporting Status=Ready inside the same budget (it fails later, on the CNAME it publishes, and is owned by 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md). So the stall is specific to this path — the S3-source-bundle ApplicationVersion resource and/or the enhanced-health environment health report — not to CloudFormation-created Beanstalk estates in general. No open issue covers it: 20261111T111216Z-cloudformation-elasticbeanstalk-2-net-new-causes-elastic-beanstalk-in-place.md is about in-place/replacing updates, 20261216T025006Z-elasticbeanstalk-composeenvironments-never-settles-...md is about ComposeEnvironments, and 20261130T144701Z-cloudformation-elasticbeanstalk-the-invalid-solutionstackname-rejection-can-never...md is about a role failing fast (a fast rollback, not a hang).

Why: a client that deploys an application version from its own S3 bundle through CloudFormation and then waits for the environment to report healthy — the standard Beanstalk deploy loop — never gets an answer. Its waiter neither succeeds nor fails: the stack never goes terminal, or DescribeEnvironmentHealth never leaves a non-Ready/non-Ok reading, so the deploy hangs until the client's own timeout instead of completing.

Fix: the ElasticBeanstalk application-version state machine (processing an S3 source bundle to a deployable version), the environment launch that consumes a VersionLabel, and the DescribeEnvironmentHealth handler/state that derives Status and HealthStatus; plus the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active (timed out at the 60 s budget, no assertion reached).

## Evidence
Suite report, ### elasticbeanstalk:

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): create_stack(App + ApplicationVersion{SourceBundle=s3://<eb storage bucket>/<app>/bundle.zip} + ServiceRole + InstanceRole + InstanceProfile + Environment{VersionLabel=Ref AppVersion, SystemType=enhanced}) reaches CREATE_COMPLETE; describe_application_versions returns exactly one version whose VersionLabel is not "Sample Application"; describe_environments reports that VersionLabel; describe_environment_health(AttributeNames=["All"]) reports Status="Ready" and HealthStatus in ("Ok", "Info") (Smithy: DescribeEnvironmentHealthResult.Status doc "The environment's operational status. Ready, Launching, Updating, Terminating, or Terminated"; HealthStatus from enum EnvironmentHealthStatus).

Actual (emulator): no assertion in the check body is ever reached; the process is killed at 60 s while polling (_wait_stack_terminal at 2 s intervals and/or _wait_until on describe_environment_health at 20 s intervals). Same-run control: elasticbeanstalk.deploy-environment-via-cloudformation-then-active-and-reachable, the same stack shape without ApplicationVersion/enhanced health, settles well inside the budget and fails on an assertion (CNAME '127.0.0.1:38171'), proving stacks and environments do settle on the plain path.

## Steps to Reproduce
1. eb.create_storage_location(); s3.put_object(Bucket=<that bucket>, Key="<app>/bundle.zip", Body=<zip with package.json + app.js>).
2. Pick a non-Docker Node.js solution stack from eb.list_available_solution_stacks().
3. cfn.create_stack(Capabilities=["CAPABILITY_IAM"]) with resources: AWS::ElasticBeanstalk::Application; AWS::ElasticBeanstalk::ApplicationVersion{ApplicationName: Ref App, SourceBundle:{S3Bucket, S3Key}}; AWS::IAM::Role for elasticbeanstalk.amazonaws.com with AWSElasticBeanstalkEnhancedHealth + AWSElasticBeanstalkManagedUpdatesCustomerRolePolicy; AWS::IAM::Role for ec2.amazonaws.com with AWSElasticBeanstalkWebTier; AWS::IAM::InstanceProfile; AWS::ElasticBeanstalk::Environment{ApplicationName: Ref App, VersionLabel: Ref AppVersion, SolutionStackName, OptionSettings EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced}.
4. Poll cfn.describe_stacks until the stack status is terminal — observe whether CREATE_COMPLETE is ever reached.
5. Then poll eb.describe_environment_health(EnvironmentName=<the stack's environment>, AttributeNames=["All"]) and observe that Status never becomes "Ready" with HealthStatus in ("Ok","Info"); the check is killed at its 60 s budget before any assertion runs.
