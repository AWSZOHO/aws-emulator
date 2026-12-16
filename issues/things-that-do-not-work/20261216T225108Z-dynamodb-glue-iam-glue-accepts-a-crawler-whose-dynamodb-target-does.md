Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__glue__iam.create-crawler-with-a-missing-dynamodb-table-target-rejected dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type
Issue-Key: dynamodb__glue__iam.create-crawler-with-a-missing-dynamodb-table-target-rejected|run#22|AssertionError|assert outcome is not None, "CreateCrawler accepted a DynamoDB target naming a table that does not exist"
Issue-Key: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type|run#25|AssertionError|assert columns == {
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Glue accepts a crawler whose DynamoDB target does not exist, and the DynamoDB crawler types a string set as array<string>

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCrawler

## Description
Two causes in the Glue DynamoDB-crawler path.

Cause 1 of 2 — CreateCrawler accepts a DynamoDB target naming a table that does not exist. AWS: the DynamoDB target's Path is resolved when the crawler is created, so a path naming a non-existent table is refused (the crawler is not created). Emulator: answers HTTP 200 and creates the crawler. Why: a typo in the target table is accepted and only surfaces as a failed crawl later, where AWS fails the create immediately; a client's validation test passes against the emulator and fails in AWS. Fix: resolve the DynamoDB target in the CreateCrawler handler's target validation. Traces: dynamodb__glue__iam.create-crawler-with-a-missing-dynamodb-table-target-rejected.

Cause 2 of 2 — a DynamoDB String Set attribute is typed as array<string>. AWS: the DynamoDB crawler maps each attribute type to a Hive catalog column type — S->string, N->bigint or double, BOOL->boolean, L (list)->array<string>, SS (string set)->`set<string>`, M (map)->struct<...>. Emulator: types the string-set attribute as array<string>, i.e. the same as a list, losing the set/list distinction. Why: a query engine reading the cataloged table sees the wrong column type for every set-valued attribute, and a client comparing the crawled schema with the expected one diffs on it. Fix: the attribute-type mapping in the DynamoDB crawler's schema inference. Traces: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type.

## Evidence
Cause 1: dynamodb__glue__iam.create-crawler-with-a-missing-dynamodb-table-target-rejected — "CreateCrawler accepted a DynamoDB target naming a table that does not exist".
Cause 2: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type — "crawled column types were {'pk': 'string', 'count': 'bigint', 'flag': 'boolean', 'history': 'array<string>', 'labels': 'array<string>', 'ratio': 'double'}" where 'labels' (a String Set) must be 'set<string>'.

## Steps to Reproduce
Replay the checks in trace_ids. Minimal repros: glue.create_crawler(Targets={'DynamoDBTargets': [{'Path': '<table that does not exist>'}]}, ...) — AWS refuses, the emulator answers 200. Put an item with an SS attribute in a DynamoDB table, crawl it, and read the catalog column type — it is array<string> instead of set<string>.
