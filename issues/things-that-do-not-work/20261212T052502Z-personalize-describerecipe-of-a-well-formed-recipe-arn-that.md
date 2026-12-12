Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.describe-unsupported-recipe-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.describe-unsupported-recipe-rejected|run#12|AssertionError|assert message.replace(unknown, "{arn}") == _UNSUPPORTED_TEMPLATE, (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: ddde07d42602ce6130d821dd660caa5fc127c1a4

# DescribeRecipe of a well-formed recipe ARN that names no catalog recipe is refused with a "does not exist" sentence instead of AWS's "This recipe with ARN ... is unsupported" message

> _Note: this issue was identified against the code base at commit `ddde07d42602ce6130d821dd660caa5fc127c1a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRecipe

## Description
Cause 1 of 1: the message Personalize's DescribeRecipe emits when `recipeArn` is syntactically valid but names no recipe of the published recipe catalog.

AWS: Smithy DescribeRecipe takes `recipeArn` (Arn, required, @length 0..256, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$) and declares InvalidInputException (httpError 400, doc "Provide a valid value for the field or parameter.") and ResourceNotFoundException (httpError 404). The model does not state the message text, so this is recorded behavior only: for an ARN under the recipe prefix that is not a published recipe, AWS answers InvalidInputException with the message "This recipe with ARN {arn} is unsupported. Please use the supported recipes listed at https://docs.aws.amazon.com/personalize/latest/dg/working-with-predefined-recipes.html". The fixed text is the whole sentence pair, including the docs URL; the only variable part is {arn}, the `recipeArn` copied verbatim from the request. AWS classifies this as an UNSUPPORTED recipe (a recipe is a service-published catalog entry, not an account resource), which is why the refusal is an invalid-input, not an absent-resource, sentence.

Emulator: the status (400) and the error code (InvalidInputException) are right, but the message is the absent-resource template used for account resources: "The given recipe does not exist: <recipeArn>" (replay: 'The given recipe does not exist: arn:aws:personalize:::recipe/sim2real-behav-recipe-68fa7f96c78c', where the ARN part is the request value and the rest is fixed text). AWS's "This recipe with ARN " / " is unsupported. Please use the supported recipes listed at https://docs.aws.amazon.com/personalize/latest/dg/working-with-predefined-recipes.html" fixed text never appears. The control half of the check passes: ListRecipes and DescribeRecipe of a listed recipe agree, and the fabricated ARN does not appear in ListRecipes — only the refusal wording diverges.

Why: a client that matches the refusal text (or surfaces it to an operator) sees a sentence AWS never emits, and is told the recipe is "missing" rather than unsupported — losing the pointer to the supported-recipe list that is the only actionable part of AWS's message, and conflating a service-catalog mismatch with an account resource that was deleted or never created.

Fix: the unknown-recipe refusal message shared by the operations that resolve a `recipeArn` — `invalid_recipe_arn_message` in the Personalize state's pipeline module, as called by the DescribeRecipe handler's catalog lookup. Note the open issue "Personalize error messages diverge from AWS wording on five refusals" (20261209T092121Z-personalize-error-messages-diverge-from-aws-wording-on.md) covers five OTHER refusals (CreateDatasetExportJob, ListDataDeletionJobs, DescribeDatasetImportJob, ListSchemas, CreateSolutionVersion) and does not carry this recipe-ARN cause; this one is net-new.

Traces: behavioral check personalize.describe-unsupported-recipe-rejected.

## Evidence
Check personalize.describe-unsupported-recipe-rejected, assertion at check_personalize_describe_unsupported_recipe_rejected.py:62 (message compared with the refused ARN masked to {arn}).

Expected (AWS): code InvalidInputException, HTTP 400, message "This recipe with ARN {arn} is unsupported. Please use the supported recipes listed at https://docs.aws.amazon.com/personalize/latest/dg/working-with-predefined-recipes.html".
Actual (emulator): code InvalidInputException, HTTP 400, message "The given recipe does not exist: {arn}" — replayed as 'The given recipe does not exist: arn:aws:personalize:::recipe/sim2real-behav-recipe-68fa7f96c78c'.

Fixed vs variable text: in AWS's message everything except {arn} is fixed, including the trailing docs URL; in the emulator's message everything except the ARN is fixed. The ARN itself is a per-run generated value and is not part of the requirement.

Source: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/describe_recipe.rs:158-165 constructs InvalidInputException with `invalid_recipe_arn_message(&input.recipe_arn)` from services/service-com-amazonaws-personalize-amazonpersonalize/src/state/pipeline.rs.

## Steps to Reproduce
1. Call ListRecipes (paging through nextToken) against the emulator and take the lexicographically first recipeArn as a control; DescribeRecipe of it succeeds and echoes recipeArn (this part passes).
2. Build a well-formed ARN under the same prefix that names no catalog recipe, e.g. arn:aws:personalize:::recipe/<unique-name>, and confirm it is not in the ListRecipes result.
3. Call DescribeRecipe(recipeArn=<that ARN>) and read Error.Code, the HTTP status and Error.Message.
4. Observed: 400 / InvalidInputException / "The given recipe does not exist: <arn>". Expected: 400 / InvalidInputException / "This recipe with ARN <arn> is unsupported. Please use the supported recipes listed at https://docs.aws.amazon.com/personalize/latest/dg/working-with-predefined-recipes.html".
5. Re-replay behavioral check personalize.describe-unsupported-recipe-rejected to confirm.
