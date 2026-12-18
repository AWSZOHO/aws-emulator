Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type
Issue-Key: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type|run#31|KeyError|assert params["hashKey"] == "pk", f"hashKey parameter was {params.get('hashKey')!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: ab82895368450699864b313243502a1339d43f2d

# dynamodb__glue__iam: a DynamoDB-target crawl writes a catalog table without the crawler's DynamoDB table Parameters (hashKey absent)

> _Note: this issue was identified against the code base at commit `ab82895368450699864b313243502a1339d43f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
Cause 1 of 1: the catalog table a DynamoDB-target crawl creates carries only a partial Parameters map — the DynamoDB-specific keys the AWS Glue crawler records are missing, concretely `hashKey`.

AWS: recorded behavior only. The Smithy model is silent on the contents of this map — `Table.Parameters` is documented merely as "These key-value pairs define properties associated with the table." (Glue model: Table$Parameters, map of string to string), so the requirement comes from the recording and from AWS's documented crawler behavior: a crawl whose target is a `DynamoDBTargets` path writes, onto the catalog table it creates in the crawler's DatabaseName, a Parameters map that identifies the table as a DynamoDB table and describes the scanned table. The recording shows `classification` = "dynamodb", `hashKey` = the crawled table's HASH key attribute name, `recordCount` = the number of items the crawl scanned (as a decimal string), and `UPDATED_BY_CRAWLER` = the name of the crawler that wrote it; `StorageDescriptor.Location` is the DynamoDB table's ARN. These are all values derived from the request and from state: `hashKey` is whichever attribute the crawled table's KeySchema marks HASH, `recordCount` is the item count at crawl time, `UPDATED_BY_CRAWLER` is the Name passed to CreateCrawler/StartCrawler — none of them are fixed strings except the key names themselves and `classification`'s value "dynamodb".

Emulator: the crawl reaches `LastCrawl.Status` = SUCCEEDED and publishes exactly one catalog table whose column set and column types are correct and whose `Parameters["classification"]` is "dynamodb" (those assertions passed), but the Parameters map has no `hashKey` entry at all. Reading it raises `KeyError: 'hashKey'` in the check at the line `assert params["hashKey"] == "pk"`. Because the check aborts there, the emulator's values for `recordCount`, `UPDATED_BY_CRAWLER` and `StorageDescriptor.Location` are unverified and may be missing for the same reason — the fix should populate the whole DynamoDB crawler parameter set, not just the one key the assertion named.

Why: a client that reads the catalog table a DynamoDB crawl produced cannot recover which attribute is the table's partition key, how many items were seen, or which crawler owns the definition. Query engines and ETL code that key off `hashKey` (to drive a DynamoDB read with the right key attribute) and tooling that keys off `UPDATED_BY_CRAWLER` (to decide whether a hand-authored table may be overwritten) see an absent key rather than a value, so they either fault on a missing map entry or silently treat the table as not crawler-managed.

Fix: the Glue crawler's DynamoDB-target crawl implementation — the component that materializes a catalog table from a scanned DynamoDB table. It already derives the column list and sets `classification`; it must additionally record the crawled table's HASH key attribute name under `hashKey`, the scanned item count under `recordCount`, the crawler's own name under `UPDATED_BY_CRAWLER`, and set `StorageDescriptor.Location` to the DynamoDB table ARN, before the table is stored.

Note: the other open dynamodb__glue__iam issue, 20261208T182706Z-dynamodb-glue-iam-the-dynamodb-target-createcrawler-permission.md, covers the CreateCrawler permission-rejection flow timing out and does not cover these catalog-table parameters.

Traces: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type

## Evidence
Failing check: dynamodb__glue__iam.dynamodb-crawler-maps-each-attribute-type-to-a-catalog-column-type [error]

Emulator (replay output):
  File "check_dynamodb__glue__iam_dynamodb_crawler_maps_each_attribute_type_to_a_catalog_column_type.py", line 157, in run
    assert params["hashKey"] == "pk", f"hashKey parameter was {params.get('hashKey')!r}"
  KeyError: 'hashKey'

Expected (recording): after StartCrawler over Targets={"DynamoDBTargets":[{"Path": <table>}]} completes with LastCrawl.Status == "SUCCEEDED", the single catalog table in the crawler's database has Parameters containing, at minimum:
  classification     = "dynamodb"
  hashKey            = <the crawled table's HASH key attribute name>
  recordCount        = "<number of items scanned>"
  UPDATED_BY_CRAWLER = "<the crawler's Name>"
and StorageDescriptor.Location == <the DynamoDB table's ARN>.

Actual: Parameters["classification"] == "dynamodb" (asserted immediately before and passed), but Parameters has no "hashKey" key — the lookup raises KeyError rather than returning a wrong value, i.e. the entry is absent, not mistyped. Column names and types (pk:string, count:bigint, ratio:double, flag:boolean, labels:set<string>, history:array<string>, dims:struct<depth:bigint,unit:string>) all matched, so the divergence is confined to the Parameters map (and, untested past the abort, recordCount / UPDATED_BY_CRAWLER / Location).

## Steps to Reproduce
1. dynamodb.CreateTable with AttributeDefinitions=[{pk,S}], KeySchema=[{pk,HASH}], BillingMode=PAY_PER_REQUEST; wait for the table_exists waiter.
2. PutItem two items carrying S, N, BOOL, SS, L and M attributes (e.g. pk, count, ratio, flag, labels, history, dims).
3. glue.CreateDatabase with a fresh DatabaseInput.Name.
4. iam.CreateRole trusting glue.amazonaws.com, with an inline policy allowing dynamodb:DescribeTable and dynamodb:Scan on the table ARN plus glue catalog/database/table writes.
5. glue.CreateCrawler with that Role, that DatabaseName and Targets={"DynamoDBTargets":[{"Path": <table name>}]}.
6. glue.StartCrawler, then poll glue.GetCrawler until State == "READY" with a LastCrawl present; assert LastCrawl.Status == "SUCCEEDED".
7. glue.GetTables(DatabaseName=<database>) and read the single returned table's Parameters.
8. Observe that Parameters["classification"] == "dynamodb" but "hashKey" is absent from the map (expected "pk", the table's HASH key attribute); also check "recordCount" (expected "2"), "UPDATED_BY_CRAWLER" (expected the crawler's name) and StorageDescriptor.Location (expected the DynamoDB table ARN).
