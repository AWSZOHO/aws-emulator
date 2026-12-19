Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order
Issue-Key: dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order|run#14|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 264aab65c582d0e3d8f420ce4cad2c075876eb5a

# dynamodb__stepfunctions: an aws-sdk dynamodb:query Task result carries no Items, so the paging execution now ends FAILED with States.QueryEvaluationError

> _Note: this issue was identified against the code base at commit `264aab65c582d0e3d8f420ce4cad2c075876eb5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Query

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a Step Functions Task with Resource arn:aws:states:::aws-sdk:dynamodb:query places a result in $states.result that has no addressable Items member, and the JSONata assign that reads it now fails the whole execution with States.QueryEvaluationError instead of accumulating the queried sort keys.
Failing check ids: dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order.
AWS: recorded behavior only: an aws-sdk service-integration Task for dynamodb:query performs the Query under the state machine's role and puts the service response into $states.result with its member casing preserved, so $states.result.Items, $states.result.Count and $states.result.LastEvaluatedKey are addressable from JSONata. With Limit 2 over five items under one partition key, feeding LastEvaluatedKey back as ExclusiveStartKey reads each item exactly once in ascending sort-key order (per-page Count [2, 2, 1]) and the execution reaches status SUCCEEDED. $append($keys, $states.result.Items.sk.S) therefore evaluates to the page's sort keys; States.QueryEvaluationError is only raised where a JSONata expression genuinely yields a non-document value.
Emulator: the execution ends status FAILED with error States.QueryEvaluationError and cause "'$append($keys, $states.result.Items.sk.S)' produces a value that is not a JSON document" — $states.result.Items.sk.S resolves to nothing, which is what a task result with an absent or empty Items member produces. The Query itself is accepted; only the result handed to the state machine is empty.
Why: the most common DynamoDB integration in Step Functions returns no data and now kills the execution. A workflow that reads a table through an SDK integration either processes zero records or fails outright with an error that points the tenant at their own JSONata expression rather than at the missing task result, so the defect is misattributed to the state-machine definition.
Fix: the aws-sdk service-integration Task path for dynamodb:query in the Step Functions execution engine — the service response (Items, Count, LastEvaluatedKey) must be placed in the task result with its member casing preserved. The open issue 20261217T073802Z-dynamodb-stepfunctions-an-aws-sdk-dynamodb-query-task.md names this same check id but is keyed to the earlier symptom (a SUCCEEDED execution with an empty key accumulation, asserted at a different point in the check); the check now fails earlier and differently, with the execution FAILED, so that issue's replay key does not cover this failure and it is filed here.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb__stepfunctions: 10/11 (91%), 1 failed.
[mismatch] dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order:
AssertionError: paging run ended 'FAILED': 'States.QueryEvaluationError' "'$append($keys, $states.result.Items.sk.S)' produces a value that is not a JSON document"
Expected: DescribeExecution status SUCCEEDED, with the accumulated sort keys equal to the five seeded keys in ascending order and per-page Count [2, 2, 1] at Limit 2. The five sort-key values and the table/role names are per-run values seeded by the check; the requirement is that each seeded key is returned exactly once in ascending order.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a table keyed (pk HASH, sk RANGE) and seed five items under one partition key.
3. Create an IAM role Step Functions can assume (trust states.amazonaws.com) with dynamodb:Query on that table's ARN.
4. Create a JSONata state machine whose Task uses Resource arn:aws:states:::aws-sdk:dynamodb:query with Limit 2, assigns $append($keys, $states.result.Items.sk.S), and feeds $states.result.LastEvaluatedKey back as ExclusiveStartKey until it is absent.
5. StartExecution for that partition key and poll DescribeExecution.
6. Observe status FAILED with error States.QueryEvaluationError naming the $append expression; expected SUCCEEDED with the five sort keys ascending and counts [2, 2, 1].
7. Or replay the check id in trace_ids.
