Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-declarative-policies-reports-max-results-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-declarative-policies-reports-max-results-range ec2-describe-capacity-manager-data-exports-max-results-range ec2-describe-replace-root-volume-tasks-max-results-bounds ec2-describe-vpc-endpoint-associations-max-results-bounds ec2-image-findings-page-size-bounds ec2-image-usage-report-entries-max-results-minimum ec2-image-usage-reports-max-results-floor
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeDeclarativePoliciesReports|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeDeclarativePoliciesReports|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeCapacityManagerDataExports|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeCapacityManagerDataExports|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeReplaceRootVolumeTasks|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeReplaceRootVolumeTasks|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeVpcEndpointAssociations|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeVpcEndpointAssociations|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetImageFindings|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeImageUsageReportEntries|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeImageUsageReportEntries|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeImageUsageReports|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeImageUsageReports|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 maxResults floor refusals answer InvalidParameter with an emulator-authored sentence

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDeclarativePoliciesReports

## Description
7 causes. When MaxResults is below an operation's floor (0 or negative), the emulator answers Error.Code 'InvalidParameter' with its own sentence 'value <n> for MaxResults is less than required minimum <m>'. AWS answers with the operation's own code and its own text. Status 400 is correct in all seven. The number in each AWS message is taken from the request; the rest of the sentence is fixed text. Related open issue that does not carry these replay keys: 20261217T064940Z-ec2-maxresults-floor-and-page-size-refusals-answer.md.

Cause 1 of 7: DescribeDeclarativePoliciesReports.
  AWS: 400 InvalidMaxResults, 'Invalid value for parameter MaxResults, value: <value>, valid min value: 1'.
  Emulator: 400 InvalidParameter, 'value 0 for MaxResults is less than required minimum 1'.
  Why: a client cannot distinguish a page-size refusal from a generic parameter refusal.
  Fix: DescribeDeclarativePoliciesReports input validation.
  Traces: ec2-declarative-policies-reports-max-results-range#task#3

Cause 2 of 7: DescribeCapacityManagerDataExports.
  AWS: 400 InvalidParameterValue, "The MaxResults isn't valid."
  Emulator: 400 InvalidParameter with the emulator sentence.
  Fix: DescribeCapacityManagerDataExports validation.
  Traces: ec2-describe-capacity-manager-data-exports-max-results-range#task#3

Cause 3 of 7: DescribeReplaceRootVolumeTasks.
  AWS: 400 InvalidParameterValue, 'Expected to be provided a positive MaxResults parameter.'
  Emulator: 400 InvalidParameter, 'value -1 for MaxResults is less than required minimum 1'.
  Fix: DescribeReplaceRootVolumeTasks validation.
  Traces: ec2-describe-replace-root-volume-tasks-max-results-bounds#task#4

Cause 4 of 7: DescribeVpcEndpointAssociations.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter maxResults is invalid. Expecting a value greater than 0'.
  Emulator: 400 InvalidParameter with the emulator sentence.
  Fix: DescribeVpcEndpointAssociations validation.
  Traces: ec2-describe-vpc-endpoint-associations-max-results-bounds#task#4

Cause 5 of 7: GetImageFindings.
  AWS: 400 with message "The specified maxResults value isn't valid. The value must be 1 or greater."
  Emulator: 'value 0 for MaxResults is less than required minimum 1'.
  Fix: GetImageFindings validation.
  Traces: ec2-image-findings-page-size-bounds#task#6

Cause 6 of 7: DescribeImageUsageReportEntries.
  AWS: 400 InvalidParameterValue, "The specified maxResults value isn't valid. The value must be 1 or greater."
  Emulator: 400 InvalidParameter with the emulator sentence.
  Fix: DescribeImageUsageReportEntries validation.
  Traces: ec2-image-usage-report-entries-max-results-minimum#task#2

Cause 7 of 7: DescribeImageUsageReports. Same divergence as cause 6 on its own handler.
  AWS: 400 InvalidParameterValue, "The specified maxResults value isn't valid. The value must be 1 or greater."
  Emulator: 400 InvalidParameter with the emulator sentence.
  Fix: DescribeImageUsageReports validation.
  Traces: ec2-image-usage-reports-max-results-floor#task#2

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 7 mismatch clusters). Representative: fixture ec2-declarative-policies-reports-max-results-range step task#3 — expected Code 'InvalidMaxResults' Message 'Invalid value for parameter MaxResults, value: 0, valid min value: 1'; actual Code 'InvalidParameter' Message 'value 0 for MaxResults is less than required minimum 1'.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Call each named operation with MaxResults=0 (or -1 for DescribeReplaceRootVolumeTasks) and read the error code and message.
