Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group
Issue-Key: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group|_http_until#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# elasticbeanstalk__logs: a Ready environment's application stdout never reaches the derived log group, so the stream-logs check reaches no verdict

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
Cause 1 of 1 — the Elastic Beanstalk log-streaming scenario never reaches an observable: the environment's own application is never served at the address the environment publishes, so the stdout line the check triggers is never produced and never delivered to the derived /aws/elasticbeanstalk/<environment>/... log group, and the check is killed at its budget with no assertion result. Failing check: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group.

AWS: recorded behavior only — on AWS the recording completes: CreateEnvironment settles Ready/Green, the published CNAME/EndpointURL answers the bundled stdlib application (GET / returns "sim2real-nonce=<NONCE>"), enabling the aws:elasticbeanstalk:cloudwatch:logs StreamLogs option creates the log group derived from the environment name, and a GET of /sim2real/log makes the instance write "SIM2REAL-LOG-LINE <NONCE>" to the application's stdout, which then appears as an event in that log group. The fixed requirements are that the environment's published address is one the service actually answers, that the log group name is derived from the environment, and that the application's stdout lines arrive as events; the nonce and generated names are per-run values.

Emulator: the check is killed at its 60 s budget with no assertion evaluated. The check itself carries a DATAPLANE_UNIMPLEMENTED marker for "the environment is Ready but nothing answers on its CNAME", which is the state the emulator leaves it in: the control plane accepts the environment (no refusal, no error code) but the application is never served, so no stdout exists to stream and the log-group delivery leg can never be reached.

Why: streaming application logs to CloudWatch Logs is the only way a client sees inside a Beanstalk environment. With nothing served and nothing delivered, deployments look successful while being entirely unobservable, and any alarm, metric filter or subscription built on the environment's log group receives no events.

Fix: the Elastic Beanstalk environment data plane (the component that must answer HTTP for a Ready environment at the CNAME/EndpointURL it publishes, running the uploaded source bundle's Procfile web command) and the StreamLogs option handler that must create the derived log group and forward the application process's stdout to it.

Related already-open issues on this heading and service, which the replay report does not record as carrying this check's replay key: 20261212T032706Z-elasticbeanstalk-logs-reopens-a-ready-environment-s-published.md, 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md and 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md.

Traces: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group.

## Evidence
[mismatch] elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group
Error: Check timed out after 60.0s

The check uploads a stdlib-only source bundle whose Procfile web command serves: GET / -> "sim2real-nonce=<NONCE>", GET /sim2real/log -> writes "SIM2REAL-LOG-LINE <NONCE>" to stdout and echoes it. It defines DATAPLANE_MARKER = "DATAPLANE_UNIMPLEMENTED" to prefix the failure raised when "an environment is Ready but nothing answers on its CNAME", then enables log streaming and looks for the stdout line in the log group derived from the environment name.

Expected (AWS): the environment reaches Ready, its published CNAME/EndpointURL answers the bundle's HTTP routes, the derived log group exists once StreamLogs is enabled, and the triggered "SIM2REAL-LOG-LINE <NONCE>" appears as an event in it.
Actual (emulator): the check is killed at its budget with no assertion result — nothing answers at the environment's published address, so no application stdout exists and nothing is delivered to a log group.

The nonce, environment name, host and port in the recording are per-run values and are not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateApplication and CreateApplicationVersion from a source bundle with a Procfile web command serving GET / and GET /sim2real/log (the latter writing a line to stdout).
3. CreateEnvironment on that version and poll DescribeEnvironments until Status Ready.
4. GET the environment's published CNAME/EndpointURL.
   -> AWS: the application answers 200 with its nonce body.
   -> Emulator: nothing answers at the published address.
5. Set the aws:elasticbeanstalk:cloudwatch:logs StreamLogs option, GET /sim2real/log, then DescribeLogGroups / FilterLogEvents on the log group derived from the environment name.
   -> AWS: the group exists and carries the "SIM2REAL-LOG-LINE <nonce>" event.
   -> Emulator: no application stdout is ever delivered.
6. Re-replay elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group.
