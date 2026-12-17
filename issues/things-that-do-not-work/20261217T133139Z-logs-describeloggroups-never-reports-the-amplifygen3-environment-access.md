Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-default-environments-and-tags
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-default-environments-and-tags amplifygen3-frontend-app-default-environments-read-and-delete amplifygen3-deployment-reads-and-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: logs|DescribeLogGroups|2xx->2xx|$.logGroups[*]
Issue-Key: logs|DescribeLogGroups|2xx->2xx|$.logGroups[*].logGroupName
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# logs DescribeLogGroups never reports the amplifygen3 environment access-log group

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLogGroups

## Description
CloudWatch Logs DescribeLogGroups answers 200 but never surfaces the log group that an amplifygen3 environment's access-log delivery is configured against, so a poll for it never converges. The emulator serves the DescribeLogGroups read; the group it must report is the one created when an amplifygen3 app's default environments are created with CloudWatch access-log delivery enabled.

Cause 1 of 2 - DescribeLogGroups does not list the environment access-log group after the app's environments exist (fixture amplifygen3-app-default-environments-and-tags, step task#4).
AWS: recorded behavior only - creating an amplifygen3 app whose default environments enable CloudWatch access-log delivery causes a log group to exist for each such environment, named for the service, the app, the environment and the access-log stream; DescribeLogGroups then returns it with its arn, logGroupArn, logGroupName, logGroupClass STANDARD, retentionInDays as configured, metricFilterCount 0, storedBytes 0 and the deletion-protection / bearer-token flags false. The recorded response for this step carries exactly such a logGroups[0]; the creationTime is a clock reading and is not asserted, and the concrete group name, region and account are per-run values that only fill the name and ARN templates.
Emulator: logGroups is empty - the step polls 24 times and logGroups[0] is still absent, so the group is never created by the amplifygen3 environment-creation path (or never indexed by the logs state DescribeLogGroups reads).

Cause 2 of 2 - the same poll fails in the deployment fixture's teardown (fixture amplifygen3-deployment-reads-and-refusals, step teardown#13). The step polls DescribeLogGroups 30 times for logGroups[0] and it is never present, so teardown cannot observe the group at all.

Why: a client that provisions an amplifygen3 environment and then waits on DescribeLogGroups for its access-log group - the documented way to confirm log delivery is live, and the prerequisite for setting retention, a metric filter or a subscription on it - waits forever. Downstream teardown that deletes the group by name cannot find it, so cleanup silently does nothing.

Fix: the amplifygen3 environment-creation path that provisions the access-log group in the shared CloudWatch Logs state, and/or the logs state that DescribeLogGroups projects from - the group must be created when an environment with CloudWatch access-log delivery is created, and must then be returned by DescribeLogGroups with the member set above. Note the related GetEnvironment divergence filed separately: the emulator also omits the environment's Web.AccessLogConfig that names this group, which is consistent with the group never being provisioned.

Traces: amplifygen3-app-default-environments-and-tags#task#4 (cluster also covers amplifygen3-frontend-app-default-environments-read-and-delete#task#8); amplifygen3-deployment-reads-and-refusals#teardown#13.

## Evidence
Replay verdict: mismatch on both clusters; expected_status == actual_status == 200, so DescribeLogGroups answers, it just answers with nothing.

Cause 1 (amplifygen3-app-default-environments-and-tags#task#4, 2 affected steps):
  $.logGroups[0]: missing - expected {'arn': 'arn:aws:logs:<region>:<account>:log-group:/aws/amplifygen3/<app>/<environment>/access-logs:*', 'bearerTokenAuthenticationEnabled': False, 'creationTime': '<shaped-not-asserted>', 'deletionProtectionEnabled': False, 'logGroupArn': 'arn:aws:logs:<region>:<account>:log-group:/aws/amplifygen3/<app>/<environment>/access-logs', 'logGroupClass': 'STANDARD', 'logGroupName': '/aws/amplifygen3/<app>/<environment>/access-logs', 'metricFilterCount': 0, 'retentionInDays': 7, 'storedBytes': 0}, got None
  $.logGroups[0].logGroupName: poll: still absent after 24 attempt(s) (expected the access-logs group name, got None)

Cause 2 (amplifygen3-deployment-reads-and-refusals#teardown#13):
  $.logGroups[0]: poll: still absent after 30 attempt(s)

The region, 12-digit account and generated app/environment names in the ARN and name are per-run and are not the requirement; the requirement is that a log group for the environment's access-log delivery exists and is returned by DescribeLogGroups with logGroupClass STANDARD, metricFilterCount 0, storedBytes 0, the configured retentionInDays, and both deletionProtectionEnabled and bearerTokenAuthenticationEnabled false.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: CreateApp with two DefaultEnvironmentsConfiguration entries so the default environments (with CloudWatch access-log delivery) are created, then poll logs DescribeLogGroups with the logGroupNamePrefix for '/aws/amplifygen3/<app>/' (fixture amplifygen3-app-default-environments-and-tags, step task#4). The call returns 200 with an empty logGroups on every one of the 24 attempts.
3. Cause 2: run the deployment fixture to its teardown and poll DescribeLogGroups for the same group (fixture amplifygen3-deployment-reads-and-refusals, step teardown#13). Absent after 30 attempts.
4. Cross-check: GetEnvironment for the same environment also omits Web.AccessLogConfig, which names the expected log group ARN.
