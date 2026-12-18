Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-compilation-job-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-compilation-job-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeCompilationJob|2xx->2xx|$.FailureReason
Issue-Key: sagemaker|DescribeCompilationJob|2xx->2xx|$.InferenceImage
Issue-Key: sagemaker|DescribeCompilationJob|2xx->2xx|$.InputConfig.DataInputConfig
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

# SageMaker DescribeCompilationJob drops InferenceImage and DataInputConfig and rewords the AssumeRole failure

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCompilationJob

## Description
Cause 1 of 1: DescribeCompilationJob omits two output members and reports a role-assumption failure in emulator wording.
AWS: Smithy: DescribeCompilationJob output carries required FailureReason (max 1024) and required InputConfig (whose members are required S3Uri, optional DataInputConfig with length 1-16384, required Framework, optional FrameworkVersion), plus optional InferenceImage (max 256). Recorded behavior: InputConfig echoes the DataInputConfig string exactly as it was submitted to CreateCompilationJob, InferenceImage is present on the describe, and when SageMaker Neo cannot assume the supplied role the FailureReason is the fixed text 'AssumeRoleException: <InvalidInputException(message="SageMaker is not authorized to perform: sts:AssumeRole on resource: <roleArn>. Check if you have a trust relationship for ''sagemaker.amazonaws.com'' to assume the role.")>  For further troubleshooting common failures please visit: https://docs.aws.amazon.com/sagemaker/latest/dg/neo-troubleshooting-compilation.html', whose only variable part is the role ARN taken from the request (note the two spaces before 'For further troubleshooting').
Emulator: returns HTTP 200 but with FailureReason 'AssumeRoleException: Role <roleArn> does not exist.', no InferenceImage member at all, and InputConfig.DataInputConfig absent even though it was supplied at create time.
Why: a client that surfaces FailureReason to a user gets a message that neither names the missing trust relationship nor links the troubleshooting guide AWS points at, so the actionable part of the diagnosis is lost; a client that reads back InputConfig.DataInputConfig to re-submit or compare a compilation job sees the member vanish, and one that reads InferenceImage to locate the compiled inference container gets nothing.
Fix: the DescribeCompilationJob serializer (InferenceImage and InputConfig.DataInputConfig must be projected from the compilation-job record) and the compilation-job state machine's failure-reason construction for the role-assumption failure.
Traces: fixture sagemaker-compilation-job-lifecycle step task#3.

## Evidence
sagemaker-compilation-job-lifecycle#task#3, DescribeCompilationJob, status 200 on both sides:
- $.FailureReason: expected 'AssumeRoleException: <InvalidInputException(message="SageMaker is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-probe-sagemaker-compile-role-aeb0aafd. Check if you have a trust relationship for ''sagemaker.amazonaws.com'' to assume the role.")>  For further troubleshooting common failures please visit: https://docs.aws.amazon.com/sagemaker/latest/dg/neo-troubleshooting-compilation.html', got 'AssumeRoleException: Role arn:aws:iam::000000000000:role/sim2real-probe-sagemaker-compile-role-aeb0aafd does not exist.'
- $.InferenceImage: expected present (value not asserted), got absent.
- $.InputConfig.DataInputConfig: expected '{}' (the value submitted at create time), got absent.
The role ARN above is this recording's value filling the message template; the fixed text and the troubleshooting URL are the requirement.

## Steps to Reproduce
1. Replay fixture sagemaker-compilation-job-lifecycle. CreateCompilationJob is called with a RoleArn that SageMaker cannot assume and an InputConfig carrying DataInputConfig.
2. Step task#3 calls DescribeCompilationJob for that job and compares the 200 response: InferenceImage must be present, InputConfig.DataInputConfig must echo the submitted value, and FailureReason must be the AssumeRoleException text above with the troubleshooting URL.
