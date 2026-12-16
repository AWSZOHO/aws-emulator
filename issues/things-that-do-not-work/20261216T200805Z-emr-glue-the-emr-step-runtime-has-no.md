Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__glue.batch-get-data-quality-result-v2-over-100-ids-rejected emr__glue.emr-data-quality-results-are-keyed-by-evaluation-context
Issue-Key: emr__glue.batch-get-data-quality-result-v2-over-100-ids-rejected|_run_step#11|AssertionError|assert status["State"] == "COMPLETED", f"step {name} ended {status!r}"
Issue-Key: emr__glue.emr-data-quality-results-are-keyed-by-evaluation-context|_run_step#13|AssertionError|assert status["State"] == "COMPLETED", f"step {name} ended {status!r}"
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.glue#AWSGlue
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# emr__glue: the EMR step runtime has no awsdataquality module, so every Glue Data Quality step fails with ModuleNotFoundError and no DQ result is ever published

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddJobFlowSteps

## Description
Cause 1 of 1: a spark-submit step that evaluates a Glue Data Quality ruleset from an EMR cluster dies on import, so no data-quality result is ever produced for Glue to read back.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) AddJobFlowSteps/DescribeStep report Step.Status with State (StepState) and FailureDetails. Recorded behavior only: on a cluster of the release these checks launch (emr-spark-8.1.0), a PySpark step that imports the EMR runtime's Glue Data Quality module (awsdataquality) and evaluates a ruleset such as 'Rules = [ RowCount = 3, IsComplete "name", IsUnique "id" ]' over a frame under an EvaluationContext runs to completion: DescribeStep settles State COMPLETED, and the evaluation's results are then readable through Glue (result ids of the form dqresult-<40 hex chars>, keyed by evaluation context, and retrievable in batches of at most 100 ids).
Emulator: the step settles State FAILED with StateChangeReason.Message "The application the step submitted exited with a non-zero status." and FailureDetails.Message "ModuleNotFoundError: No module named 'awsdataquality'" — the module the EMR release provides is absent from the step environment, so the ruleset is never evaluated and no result id is ever written.
Why: every caller that drives Glue Data Quality from an EMR cluster gets a failed step instead of results; downstream reads (the per-EvaluationContext keying of results, and the over-100-ids refusal of BatchGetDataQualityResult) can never be exercised because there is nothing to read. The failure is also opaque: a client sees a generic non-zero exit, not a missing runtime.
Fix: the EMR step execution environment in the EMR crate (the component that provisions the cluster's Spark/Python runtime for a release label) — the awsdataquality module must be importable in a spark-submit step on an emr-spark release, and its evaluation must publish results that the Glue data-quality reads resolve. Related fixed issues about absent step-runtime components (for example 20261121T155504Z and 20261206T064646Z) covered other binaries and do not cover this module.
Traces: emr__glue.batch-get-data-quality-result-v2-over-100-ids-rejected, emr__glue.emr-data-quality-results-are-keyed-by-evaluation-context.

## Evidence
Behavioral suite replay against the booted emulator (293/329 passed, bootstrap_signal false; emr__glue 2/4, 2 failed). Neither check is marked ALREADY FILED or OWNED.

1. emr__glue.batch-get-data-quality-result-v2-over-100-ids-rejected [mismatch]: AssertionError: step dq-publish ended {'State': 'FAILED', 'StateChangeReason': {'Message': 'The application the step submitted exited with a non-zero status.'}, 'FailureDetails': {'Reason': 'The application the step submitted exited with a non-zero status.', 'Message': "ModuleNotFoundError: No module named 'awsdataquality'"}, ...} — expected State COMPLETED.
2. emr__glue.emr-data-quality-results-are-keyed-by-evaluation-context [mismatch]: AssertionError: step dq-contexts ended with the identical FAILED status and the same ModuleNotFoundError for 'awsdataquality'.

The timestamps in both statuses are per-run values and are not part of the requirement.

## Steps to Reproduce
Boot the emulator and replay these behavioral checks; both must pass before this issue is closed:
1. emr__glue.emr-data-quality-results-are-keyed-by-evaluation-context — launch an emr-spark-8.1.0 cluster, submit the 'dq-contexts' spark-submit step that imports awsdataquality and evaluates one ruleset over one frame under two EvaluationContexts; assert DescribeStep settles State COMPLETED and that the results are keyed by evaluation context.
2. emr__glue.batch-get-data-quality-result-v2-over-100-ids-rejected — same bring-up with the 'dq-publish' step; assert the step reaches COMPLETED, result ids match ^dqresult-[0-9a-f]{40}$, and the Glue batch read of more than 100 ids is refused as recorded.
