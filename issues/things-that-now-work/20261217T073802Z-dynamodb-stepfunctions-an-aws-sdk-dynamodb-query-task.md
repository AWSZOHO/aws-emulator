Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order
Issue-Key: dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order|run#16|AssertionError|assert out.get("keys") == sorted(wanted), (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# dynamodb__stepfunctions: an aws-sdk dynamodb:query Task returns no Items to the state machine, so LastEvaluatedKey paging yields nothing

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Query

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a Step Functions aws-sdk dynamodb:query Task yields no Items (and no usable LastEvaluatedKey) to the workflow, so a state machine that feeds LastEvaluatedKey back as ExclusiveStartKey collects nothing.
Failing check ids: dynamodb__stepfunctions.sdk-query-task-paged-through-last-evaluated-key-reads-each-item-once-in-order.
AWS: recorded behavior only: a Task with Resource arn:aws:states:::aws-sdk:dynamodb:query performs the Query under the state machine's role and puts the service response into $states.result, so $states.result.Items, $states.result.Count and $states.result.LastEvaluatedKey are addressable from JSONata. With Limit 2 over five items in one partition, feeding LastEvaluatedKey back as ExclusiveStartKey reads each item exactly once in ascending sort-key order: the appended sort keys are the five seeded keys sorted, and the per-page Count sequence is [2, 2, 1].
Emulator: the execution SUCCEEDS but its output carries an empty sort-key accumulation — the pages yielded sort keys '' instead of the five seeded keys, so either Items is absent/empty in $states.result or the projection of Items[].sk.S produces nothing, and the paging loop terminates immediately.
Why: the single most common DynamoDB integration in Step Functions (a paged aws-sdk query) returns no data, so any workflow that reads a table through an SDK integration silently processes zero records while reporting SUCCEEDED — a silent-success failure mode worse than an error.
Fix: the aws-sdk service-integration Task path for dynamodb:query in the Step Functions execution engine — the service response (Items, Count, LastEvaluatedKey) must be placed in the task result with its member casing preserved.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb__stepfunctions: 10/11 (91%), 1 failed. AssertionError: "pages yielded sort keys ''; expected each of ['line-01', 'line-02', 'line-03', 'line-04', 'line-05'] once, ascending". The execution itself reached status SUCCEEDED, and the five sort keys are the values the check seeds into one partition (the requirement is that every seeded key is returned once in ascending order, with per-page Count [2, 2, 1] at Limit 2).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a table keyed (pk, sk), seed five items under one partition key, and create an IAM role Step Functions can assume with dynamodb:Query on the table.
3. Create a JSONata state machine whose Task uses Resource arn:aws:states:::aws-sdk:dynamodb:query with Limit 2, appending $states.result.Items.sk.S and $states.result.Count and feeding $states.result.LastEvaluatedKey back as ExclusiveStartKey.
4. Start an execution for that partition key and read the output.
5. Observe an empty key accumulation; expected the five sort keys ascending and counts [2, 2, 1].
6. Or replay the check id in trace_ids.
