Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected bedrock__lambda.prompt-optimization-lambda-evaluator-without-metric-label-rejected
Issue-Key: bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected|run#16|AssertionError|raise AssertionError("a job whose metric function was deleted was accepted")
Issue-Key: bedrock__lambda.prompt-optimization-lambda-evaluator-without-metric-label-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Prompt-optimization Lambda evaluator config is not validated (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAdvancedPromptOptimizationJob

## Description
Two net-new root causes in CreateAdvancedPromptOptimizationJob's handling of a Lambda evaluation metric. Both must be closed before submitting.

Cause 1 of 2: an unreachable evaluationMetricLambdaArn is accepted.
AWS: the create resolves the Lambda function named by evaluationMetricLambdaArn; when the function has been deleted the job is refused with ValidationException whose message begins "Entry <i> evaluationMetricLambdaArn is not accessible: Cannot access Lambda function " and continues with the Lambda service's own detail - fixed text with the entry index and function ARN taken from the request - and no job is listed under that name.
Emulator: the create is accepted and returns a jobArn, so a job is started against a function that does not exist.
Why: a client wiring a custom evaluator learns nothing about a bad or deleted ARN until the job runs (or never), instead of being refused at submit time.
Fix: CreateAdvancedPromptOptimizationJob validation of evaluationMetricLambdaArn (resolve the function before accepting).
Traces: bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected

Cause 2 of 2: an evaluator ARN without a metric label is accepted.
AWS: when an entry supplies customLLMJConfig or evaluationMetricLambdaArn it must also supply customEvaluationMetricLabel; otherwise the create is refused with ValidationException "Entry <i> customEvaluationMetricLabel cannot be null or empty when customLLMJConfig or evaluationMetricLambdaArn is provided" - fixed text with the entry index from the request - and the refused job is not listed.
Emulator: the job is created and returns a jobArn (e.g. an advanced-prompt-optimization-job ARN).
Why: the job's results are unlabelled, so a client cannot attribute scores to its metric, and the same request fails against AWS.
Fix: CreateAdvancedPromptOptimizationJob validation of the evaluation-method/label pairing per entry.
Traces: bedrock__lambda.prompt-optimization-lambda-evaluator-without-metric-label-rejected

## Evidence
Cause 1: "a job whose metric function was deleted was accepted"; expected ValidationException "Entry 0 evaluationMetricLambdaArn is not accessible: Cannot access Lambda function <arn> ...".
Cause 2: "expected a refusal, but the call succeeded: 'arn:aws:bedrock:us-west-2:<account>:advanced-prompt-optimization-job/0000019wvfmj'"; expected ('ValidationException', 'Entry 0 customEvaluationMetricLabel cannot be null or empty when customLLMJConfig or evaluationMetricLambdaArn is provided').

## Steps to Reproduce
Cause 1: create a Lambda function, grant Bedrock invoke, delete the function, then CreateAdvancedPromptOptimizationJob with an entry whose evaluationMetricLambdaArn names it.
Cause 2: CreateAdvancedPromptOptimizationJob with an entry supplying evaluationMetricLambdaArn and no customEvaluationMetricLabel.
