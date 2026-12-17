Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-assert-false-condition-fails-execution-rejected stepfunctions.jsonata-error-function-fails-execution-with-its-message-rejected stepfunctions.jsonata-merge-of-a-string-or-a-mixed-array-fails-the-execution-rejected stepfunctions.jsonata-reduce-hands-the-array-and-folds-objects-and-scalars stepfunctions.jsonata-reduce-one-parameter-function-fails-execution-rejected stepfunctions.jsonata-sort-of-boolean-or-object-array-without-comparator-rejected stepfunctions.jsonata-split-non-string-separator-fails-execution-rejected stepfunctions.jsonata-keys-of-boolean-or-number-array-fails-output-rejected stepfunctions.jsonata-map-item-selector-evaluation-error-caught-by-map-catch stepfunctions.jsonata-map-item-selector-evaluation-error-escapes-task-failed-catcher-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-assert-false-condition-fails-execution-rejected|_raised#13|AssertionError|assert found, f"cause does not have the JSONata evaluation shape: {desc.get('cause')!r}"
Issue-Key: stepfunctions.jsonata-error-function-fails-execution-with-its-message-rejected|_raised#8|AssertionError|assert found, f"cause does not have the JSONata evaluation shape: {desc.get('cause')!r}"
Issue-Key: stepfunctions.jsonata-merge-of-a-string-or-a-mixed-array-fails-the-execution-rejected|_refused#5|AssertionError|assert got == ("FAILED", "States.QueryEvaluationError", cause), (
Issue-Key: stepfunctions.jsonata-reduce-hands-the-array-and-folds-objects-and-scalars|run#13|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-reduce-one-parameter-function-fails-execution-rejected|run#14|AssertionError|assert got == want, f"a one-parameter fold ended {got!r}, expected {want!r}"
Issue-Key: stepfunctions.jsonata-sort-of-boolean-or-object-array-without-comparator-rejected|run#6|AssertionError|assert got == want, f"array of {label}: error/cause were {got!r}, expected {want!r}"
Issue-Key: stepfunctions.jsonata-split-non-string-separator-fails-execution-rejected|run#12|AssertionError|assert got == want, f"non-string separators ended {got!r}, expected {want!r}"
Issue-Key: stepfunctions.jsonata-keys-of-boolean-or-number-array-fails-output-rejected|run#9|AssertionError|assert mixed["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-map-item-selector-evaluation-error-caught-by-map-catch|run#18|AssertionError|assert json.loads(bad["output"]) == {"fault": {"Error": _ERROR, "Cause": _CAUSE}}, (
Issue-Key: stepfunctions.jsonata-map-item-selector-evaluation-error-escapes-task-failed-catcher-rejected|run#16|AssertionError|assert (failed["status"], failed.get("error"), failed.get("cause")) == ("FAILED", _ERROR, _CAUSE), (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# stepfunctions: 8 causes in JSONata evaluation semantics and QueryEvaluationError wording — $assert/$error cause shape, $merge/$split/$keys signature handling, $reduce arity unchecked, $sort message spacing, and ItemSelector error classification

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Eight root causes in how the JSONata evaluator classifies and words evaluation failures. These are net-new: the open 20261127T221043Z-stepfunctions-10-causes-the-jsonata-evaluator-is-missing.md and the resolved 20261127T221043Z-stepfunctions-10-causes-in-jsonata-evaluation-semantics-and.md carry other replay keys, and neither names the check ids below.

Cause 1 of 8: the cause produced when $assert fails does not have AWS's query-evaluation shape.
AWS: a failed $assert fails the execution with error States.QueryEvaluationError and a cause built from the fixed frame `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). The JSONata expression '<expression>' specified for the field '<field>' threw an error during evaluation.` followed by AWS's rendering of the JSONata error — the assertion message, not a bare `D3141 @ <message>` trailer. recorded behavior only.
Emulator: the cause ends with `D3141 @ quantity must be positive`, i.e. the raw jsonata-js error code and an `@` separator are pasted on where AWS words the failure.
Why: a Catch handler or operator reading the cause cannot recover the assertion text AWS reports.
Fix: the JSONata evaluator's error-to-cause renderer.
Traces: stepfunctions.jsonata-assert-false-condition-fails-execution-rejected.

Cause 2 of 8: the same defect for $error.
AWS: $error('<message>') fails the execution with States.QueryEvaluationError and AWS's rendering of the message in the standard frame. recorded behavior only.
Emulator: the cause ends `... threw an error during evaluation. D3137 @ ledger totals disagree` — raw code plus `@`.
Why: the operator-facing reason for a deliberate failure is mangled.
Fix: the JSONata evaluator's error-to-cause renderer (same component as cause 1, distinct error class).
Traces: stepfunctions.jsonata-error-function-fails-execution-with-its-message-rejected.

Cause 3 of 8: $merge rejects argument shapes AWS accepts, including an object built inside $reduce.
AWS: $merge over an array of objects evaluates; a string or a mixed array is the documented failure, and $reduce(array, function($acc,$p){ $merge([$acc, {$p.k: $p.v}]) }, {}) folds to a merged object. recorded behavior only.
Emulator: both the mixed-array case and the valid fold fail with `States.QueryEvaluationError` and `... threw an error during evaluation. T0410: Argument 1 of function "merge" does not match function signature`, so the legitimate fold never produces a value and the negative case carries the wrong error text.
Why: object accumulation in a fold — the standard way to build a map in JSONata — fails the execution.
Fix: the JSONata evaluator's $merge argument coercion / signature check.
Traces: stepfunctions.jsonata-merge-of-a-string-or-a-mixed-array-fails-the-execution-rejected, stepfunctions.jsonata-reduce-hands-the-array-and-folds-objects-and-scalars.

Cause 4 of 8: $reduce does not check its function's arity.
AWS: the second argument of $reduce must be a function of at least two arguments; a one-parameter function fails the execution with States.QueryEvaluationError and a cause ending `D3050: The second argument of reduce function must be a function with at least two arguments`. recorded behavior only.
Emulator: the execution SUCCEEDS with no error and no cause.
Why: a malformed fold silently produces a wrong result instead of failing, so bad data propagates.
Fix: the JSONata evaluator's $reduce implementation.
Traces: stepfunctions.jsonata-reduce-one-parameter-function-fails-execution-rejected.

Cause 5 of 8: the D3070 message for single-argument $sort has the wrong internal spacing.
AWS: the cause ends `D3070: The single argument form of the sort function can only be applied to an array of strings or an array of numbers.  Use the second argument to specify a comparison function` — TWO spaces after the full stop before `Use`. That double space is fixed text of the message.
Emulator: emits a single space.
Why: any client matching the message exactly (log assertions, alarm filters) mismatches.
Fix: the JSONata evaluator's error-message table.
Traces: stepfunctions.jsonata-sort-of-boolean-or-object-array-without-comparator-rejected.

Cause 6 of 8: $split with a numeric separator is classified as a signature error instead of returning nothing.
AWS: $split(string, <number>) returns nothing, so the field fails with States.QueryEvaluationError and the cause ending `specified for the field '<field>' returned nothing (undefined).`; only an OBJECT separator produces `T0410: Argument 2 of function "split" does not match function signature`.
Emulator: emits the T0410 signature cause for the numeric separator too.
Why: the two documented failure modes are indistinguishable to a Catch handler that branches on the cause.
Fix: the JSONata evaluator's $split argument handling.
Traces: stepfunctions.jsonata-split-non-string-separator-fails-execution-rejected.

Cause 7 of 8: $keys over an array containing an object returns nothing.
AWS: $keys over an array holding one object among scalars evaluates to that object's key names, so the state SUCCEEDS. recorded behavior only.
Emulator: the execution fails with States.QueryEvaluationError and `... specified for the field 'Output/names' returned nothing (undefined).`
Why: key extraction over a heterogeneous list fails the workflow.
Fix: the JSONata evaluator's $keys implementation.
Traces: stepfunctions.jsonata-keys-of-boolean-or-number-array-fails-output-rejected.

Cause 8 of 8: an ItemSelector JSONata evaluation failure is routed to the wrong catcher.
AWS: a JSONata error raised while evaluating a Map state's ItemSelector is a States.QueryEvaluationError of the MAP state: a Catch naming States.QueryEvaluationError takes it and hands on its error output, and a Catch naming only States.TaskFailed does NOT take it (the execution fails). recorded behavior only.
Emulator: gets both halves wrong — the States.QueryEvaluationError catcher does not hand on the error output it should, and a States.TaskFailed-only catcher swallows the failure so the execution ends SUCCEEDED with no error and no cause.
Why: error routing around Map states is inverted; a workflow that relies on an ItemSelector failure escaping its task catcher silently succeeds with no items processed.
Fix: the Map state's ItemSelector evaluation and the retry/catch error classification for Map states.
Traces: stepfunctions.jsonata-map-item-selector-evaluation-error-caught-by-map-catch, stepfunctions.jsonata-map-item-selector-evaluation-error-escapes-task-failed-catcher-rejected.

## Evidence
Cause 1 — got cause "An error occurred while executing the state 'Double' (entered at the event id #2). The JSONata expression '($assert($states.input.qty > 0, 'quantity must be positive'); $states.input.qty * 2)' specified for the field 'Output/doubled' threw an error during evaluation. D3141 @ quantity must be positive"; expected AWS's query-evaluation shape without the raw `D3141 @` trailer.
Cause 2 — got "... threw an error during evaluation. D3137 @ ledger totals disagree".
Cause 3 — got FAILED / States.QueryEvaluationError / '... The JSONata expression \'$reduce($states.input.pairs, function($acc, $p) { $merge([$acc, {$p.k: $p.v}]) }, {})\' specified for the field \'Output/merged\' threw an error during evaluation. T0410: Argument 1 of function "merge" does not match function signature'; expected the fold to evaluate.
Cause 4 — got ('SUCCEEDED', None, None); expected ('FAILED', 'States.QueryEvaluationError', "... D3050: The second argument of reduce function must be a function with at least two arguments").
Cause 5 — got "...an array of numbers. Use the second argument..."; expected "...an array of numbers.  Use the second argument..." (two spaces).
Cause 6 — numeric separator got 'T0410: Argument 2 of function "split" does not match function signature'; expected "... specified for the field 'Output' returned nothing (undefined)."
Cause 7 — got FAILED / States.QueryEvaluationError / "... '$keys($states.input.subject)' specified for the field 'Output/names' returned nothing (undefined)."; expected SUCCEEDED.
Cause 8 — States.QueryEvaluationError catcher produced '{"fault":{"Error":"States.QueryEvaluationError","Cause":"An error occurred while executing the state \'Halve\' (entered at the event id #5). ... T2001: The left side of the \\"/\\" operator must evaluate to a number"}}' instead of AWS's error output; the States.TaskFailed-only machine ended 'SUCCEEDED' with None/None instead of FAILED.

## Steps to Reproduce
1. CreateStateMachine with QueryLanguage JSONata.
2. For causes 1-7 put the expression under test in a Pass/Task Output field ($assert, $error, $merge of a mixed array, $reduce with a one-parameter function, single-argument $sort over booleans, $split with a numeric separator, $keys over ['a', {'k':1}, 2]) and StartExecution.
3. For cause 8 build a Map whose ItemSelector divides a string item by 2, once with a Catch on States.QueryEvaluationError and once with a Catch on States.TaskFailed only; StartExecution over a mixed-type item list.
4. Read DescribeExecution status/error/cause and compare with the expectations above.
