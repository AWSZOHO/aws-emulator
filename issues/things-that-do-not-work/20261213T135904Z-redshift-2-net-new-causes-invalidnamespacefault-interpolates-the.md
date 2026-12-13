Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted redshift.get-cluster-credentials-expiration-is-issuance-plus-duration-seconds redshift.get-cluster-credentials-with-iam-federation redshift.redshift-sql-connectivity redshift.deploy-redshift-cluster-cfn-behavioral-connectivity
Issue-Key: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted|run#27|AssertionError|assert as_producer == missing, (
Issue-Key: redshift.get-cluster-credentials-expiration-is-issuance-plus-duration-seconds|run#11|Timeout|time.sleep(2)
Issue-Key: redshift.get-cluster-credentials-with-iam-federation|_sql_roundtrip#11|Timeout|time.sleep(2)
Issue-Key: redshift.redshift-sql-connectivity|_redshift_sql_roundtrip#15|Timeout|time.sleep(2)
Issue-Key: redshift.deploy-redshift-cluster-cfn-behavioral-connectivity|_sql_roundtrip_with_retry#23|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: fef41881221e9e2bfe5df98df77d41aeb9ded033

# redshift: 2 net-new causes — InvalidNamespaceFault interpolates the requested namespace ARN into AWS's fixed message, and four more data-plane checks never get a PostgreSQL session on the endpoint the cluster publishes

> _Note: this issue was identified against the code base at commit `fef41881221e9e2bfe5df98df77d41aeb9ded033`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataSharesForProducer

## Description
Two root causes found replaying the behavioral suite against the redshift emulator. Both are net-new (neither check is marked ALREADY FILED or OWNED in the replay report). A fixer must close BOTH before submitting.

Cause 1 of 2: the InvalidNamespaceFault message carries the request's namespace ARN, which is not part of AWS's message.
AWS: DescribeDataSharesForProducer (and DescribeDataSharesForConsumer) model exactly one error, InvalidNamespaceFault — client error, HTTP 400, awsQueryError code 'InvalidNamespaceFault' (smithy_query operation=DescribeDataSharesForProducer,DescribeDataSharesForConsumer). The modeled documentation of that error shape is the message AWS returns verbatim: "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace." (smithy_query query=doc shape=InvalidNamespaceFault). Every word of that sentence is FIXED text; the message has NO variable part — in particular it does not name the ProducerArn/ConsumerArn from the request, the namespace guid, the account or the region.
Emulator: the status and the error code are right, but the message is "The namespace <ProducerArn from the request> isn't valid because the namespace doesn't exist. Provide a valid namespace." — the emulator splices the request's namespace ARN in after the fixed words "The namespace". In the replayed check the inserted value was the ARN the check had just synthesized for a namespace that was never created (shape arn:aws:redshift:<region>:<account>:namespace:<guid>); the inserted value is whatever ARN the caller sent, so it is a request value, not message text.
Why: a client that branches on the refusal text — error-message matching, log/alarm patterns, a test that asserts the documented sentence — sees a message AWS never produces and misclassifies a non-existent namespace; and the refusal echoes a caller-supplied ARN AWS does not echo.
Fix: the InvalidNamespaceFault construction used by the datashare read handlers of the redshift service crate (DescribeDataSharesForProducer and DescribeDataSharesForConsumer share it) must emit the modeled sentence with no interpolation. Only the producer path is proven by the replay — the consumer assertion was never reached, because the producer assertion failed first — so the consumer path must be checked for the same splice while fixing it.
Traces: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted (mismatch: "DescribeDataSharesForProducer for a namespace that was never created answered ('InvalidNamespaceFault', \"The namespace arn:aws:redshift:...:namespace:<guid> isn't valid because the namespace doesn't exist. Provide a valid namespace.\")").

Cause 2 of 2: four further checks never obtain a PostgreSQL session on the Endpoint.Address/Endpoint.Port pair an available cluster publishes, so each one spends its whole budget inside its own connect-retry loop and ends with no session.
AWS: Endpoint$Address is "the DNS address of the cluster" and Endpoint$Port "the port that the database engine is listening on" (smithy_query query=shape shape=Endpoint); CreateClusterMessage$Port is "the port number on which the cluster accepts incoming connections. Default: 5439". The requirement is that whatever address/port DescribeClusters publishes is a pair on which the cluster accepts a PostgreSQL-wire session from any client, including one in another process.
Emulator: each of the four checks reaches its native connect and then returns nothing within its budget — the replay reports 'Check timed out after 60.0s' for all four, in every case with the check's own psycopg connect-retry loop (180 s/300 s warm-up loops) as the only remaining unbounded wait. redshift.get-cluster-credentials-expiration-is-issuance-plus-duration-seconds is the clearest: its Expiration assertion (issuance + DurationSeconds=900, 120 s tolerance) passed, and the check then stalled in the retry loop that logs in with the minted DbUser/DbPassword. redshift.get-cluster-credentials-with-iam-federation and redshift.redshift-sql-connectivity stall the same way at their _sql_roundtrip/_redshift_sql_roundtrip connect; redshift.deploy-redshift-cluster-cfn-behavioral-connectivity deploys the cluster by CloudFormation and then does the same native login.
This is the same root cause the OPEN report 20261128T090000Z-redshift-the-cluster-endpoint-publishes-a-port-the-core-does-not-bind.md diagnoses (the published Endpoint.Port is the configured port/5439, while the socket the core actually binds is a port from its own range, so an out-of-process client dialing the published pair is refused) — but that report carries only seven other replay keys (rsql-*, redshift-native-sql-*, get-cluster-credentials-temporary-scoped-access) and the four check ids below are not among them, so nothing re-replays them when it is fixed. They are filed here so the fix is gated on them too; see also the related open reports 20261129T095826Z-redshift-a-cluster-s-published-endpoint-address-port.md and 20261121T203056Z-cloudformation-iam-redshift-an-available-cluster-publishes-the.md.
Why: every client of a Redshift cluster — psql, psycopg, a JDBC/ODBC driver, an application reading DescribeClusters — dials the published Endpoint pair. If that pair refuses TCP, GetClusterCredentials' minted credentials, a CloudFormation-deployed cluster and the whole SQL data plane are unusable from outside the emulator process, however correct the control-plane responses look.
Fix: the cluster endpoint published by the redshift service crate's DescribeClusters/derived endpoint state must be an address the emulator actually accepts PostgreSQL connections on (per the cited report this needs the core listener to be openable at a requested port, so the published AWS values and the bound socket agree).
Traces: redshift.get-cluster-credentials-expiration-is-issuance-plus-duration-seconds, redshift.get-cluster-credentials-with-iam-federation, redshift.redshift-sql-connectivity, redshift.deploy-redshift-cluster-cfn-behavioral-connectivity.

## Evidence
Cause 1 — redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted (mismatch):
  expected (code, message) == ('InvalidNamespaceFault', "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace.")
  actual   ('InvalidNamespaceFault', "The namespace arn:aws:redshift:us-west-2:000000000000:namespace:1c3d4d0c-0bee-4250-a464-c15345cac391 isn't valid because the namespace doesn't exist. Provide a valid namespace.")
  Fixed text of the requirement: "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace." — there is no variable part. The ARN in the actual message is the ProducerArn the caller sent (the guid/account/region in it are per-run values of this one replay, not part of any template). Status 400 and code InvalidNamespaceFault already match.

Cause 2 — four checks, all 'Check timed out after 60.0s':
  redshift.get-cluster-credentials-expiration-is-issuance-plus-duration-seconds — GetClusterCredentials returned and its Expiration == issuance + 900 s assertion passed; the check then entered its 180 s loop retrying psycopg.connect(host=Endpoint.Address, port=Endpoint.Port, dbname='dev', user=DbUser, password=DbPassword, sslmode='require', connect_timeout=10) and never logged in.
  redshift.get-cluster-credentials-with-iam-federation — stalls in _sql_roundtrip on ctx.endpoint_host(cluster['host'], cluster['port']) with the minted DbUser/DbPassword.
  redshift.redshift-sql-connectivity — cluster reports available and publishes Endpoint.Address/Port, then _redshift_sql_roundtrip (budget 180 s, psycopg then psql) obtains no session.
  redshift.deploy-redshift-cluster-cfn-behavioral-connectivity — CloudFormation-deployed cluster, then the same native psycopg login.
  Expected in each: a PostgreSQL session opens on the published Endpoint.Address/Endpoint.Port and the SQL round-trip runs. Actual: no session; the connect is retried until the budget is gone. The sibling check redshift.get-cluster-credentials-temporary-scoped-access shows the underlying refusal verbatim in the report that owns it: OperationalError 'connection to server at "127.0.0.1", port 5439 failed: Connection refused' (that host/port pair is this environment's published value, not a requirement).

## Steps to Reproduce
Cause 1:
1. Boot the emulator and call DescribeDataSharesForProducer with ProducerArn=arn:aws:redshift:<region>:<account>:namespace:<a guid no cluster has> (any well-formed namespace ARN that names nothing).
2. The call is refused 400 InvalidNamespaceFault — read the Error.Message: it reads "The namespace <that ARN> isn't valid because the namespace doesn't exist. Provide a valid namespace." AWS returns "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace." with no ARN.
3. Repeat with DescribeDataSharesForConsumer and ConsumerArn set the same way; assert the same modeled sentence.
4. Re-replay redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted.

Cause 2:
1. CreateCluster a single-node cluster, wait until ClusterStatus == 'available', and read Endpoint.Address and Endpoint.Port from DescribeClusters.
2. From ANOTHER process (psql, or psycopg.connect with sslmode=require), dial exactly that address/port with the master credentials, and separately with a DbUser/DbPassword minted by GetClusterCredentials(AutoCreate=true, DurationSeconds=900): the TCP connect is refused, so the login never happens and a retry loop spends its whole budget.
3. Repeat with a cluster created through a CloudFormation AWS::Redshift::Cluster stack (same result once the stack reaches CREATE_COMPLETE).
4. Re-replay redshift.get-cluster-credentials-expiration-is-issuance-plus-duration-seconds, redshift.get-cluster-credentials-with-iam-federation, redshift.redshift-sql-connectivity and redshift.deploy-redshift-cluster-cfn-behavioral-connectivity.
