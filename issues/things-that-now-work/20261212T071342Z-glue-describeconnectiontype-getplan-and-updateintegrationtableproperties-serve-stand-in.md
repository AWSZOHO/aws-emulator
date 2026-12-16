Issue-Source: trace-sweep-divergence
Issue-Trace: glue-connection-type-catalog
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-connection-type-catalog glue-get-plan-script-generation glue-integration-table-properties-update-changes-named-fields glue-integration-table-properties-update-errors
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements
Issue-Key: glue|GetPlan|2xx->2xx|$.PythonScript
Issue-Key: glue|UpdateIntegrationTableProperties|2xx->2xx|$
Issue-Key: glue|UpdateIntegrationTableProperties|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 525c8a17b5a659a7b21320096c894bc1b36dde2e

# Glue DescribeConnectionType, GetPlan and UpdateIntegrationTableProperties serve stand-in bodies

> _Note: this issue was identified against the code base at commit `525c8a17b5a659a7b21320096c894bc1b36dde2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Four net-new causes, one shared fault: these three Glue operations answer 200/400 but the BODY they serve is the emulator's own stand-in rather than the document AWS serves — a synthesized connection-type catalogue, a differently generated ETL script, an empty update echo, and an emulator-authored refusal message. All four are glue; none is owned by an open issue's replay key (the replay reports owned_by: [] for each).

Cause 1 of 4: DescribeConnectionType serves a synthesized connection-type descriptor catalogue.
AWS: Smithy: DescribeConnectionType output declares ConnectionType, Description, Capabilities, ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements (PropertiesMap), AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations, RestConfiguration; errors InvalidInputException / ValidationException / AccessDeniedException / InternalServiceException. The CONTENT of those descriptor maps is recorded behavior only: the recording shows AWS's published per-connection-type catalogue — AuthenticationConfiguration carries an AuthConfiguration whose AuthenticationType descriptor states Name, DisplayName, Description, DataType STRING, PropertyType/PropertyTypes USER_INPUT, Phase CONNECTION_CREATION, Required, Validations and AllowedValues (here a single OAUTH2 value), and whose OAuth2Properties carry per-property descriptors (AuthorizationCodeUrl with the vendor's real default authorize URL, AuthorizationCode, Scope with the vendor's real default scope list, the user-managed client-application properties), alongside the ConnectionProperties, ConnectionOptions and PhysicalConnectionRequirements descriptor maps for that connection type.
Emulator: 200, but all four of $.AuthenticationConfiguration, $.ConnectionOptions, $.ConnectionProperties and $.PhysicalConnectionRequirements are value_mismatch — the handler answers from the emulator's own built-in stand-in table (crate::state::describe_connection_type, reached from the DescribeConnectionType handler) whose descriptors and prose are generated rather than AWS's. This is the same stand-in catalogue whose ListConnectionTypes rows are already filed as open issue 20261211T030119Z-glue-listconnectiontypes-catalogue-entries-and-the-getsystemlogsforsession-session.md; that issue does not carry this operation or this replay key, so this cause is filed here and named against it.
Why: a client that drives connection creation off this document — which properties are required, which authentication types are allowed, which OAuth2 authorize/scope defaults to use, which physical connection requirements to supply — builds requests from values AWS never published, and a UI rendered from the descriptors shows wrong fields and wrong defaults.
Fix: the connection-type catalogue the DescribeConnectionType handler reads, and the handler's assembly of the four descriptor members (not the serializer: the members are present, their content is wrong).
Traces: glue-connection-type-catalog#task#2.

Cause 2 of 4: GetPlan answers a generated PythonScript that is not the script AWS generates.
AWS: Smithy: GetPlan output declares PythonScript and ScalaCode; the TEXT of the generated script is recorded behavior only. The recording shows the Glue codegen script for a mapping with no catalog sink: the standard preamble (sys / awsglue.transforms / getResolvedOptions / SparkContext / GlueContext / Job imports, the '## @params: [JOB_NAME]' annotation over getResolvedOptions, the context and Job.init statements), then one annotated block per node — '## @type:', '## @args:', '## @return:', '## @inputs:' followed by the statement — for DataSource (glueContext.create_dynamic_frame.from_catalog naming the catalog's own database/table spelling), ApplyMapping (the mapping tuples the request states) and DataSink (glueContext.write_dynamic_frame.from_options with connection_type "s3", connection_options {"path": ...}, format "csv"), and closes on 'job.commit()' with no trailing newline.
Emulator: 200, but $.PythonScript is a value_mismatch against that script: the answered text shares the import preamble (the replay detail clips the actual value just after 'from pyspark.context import SparkCont'), so the divergence lies in the script BODY the emulator's codegen writes — the node skeleton/annotation/statement emission in the GetPlan handler, which it shares with CreateScript.
Why: a client that submits the returned script as a job's code, or that diffs the returned script against the one AWS generated for the same mapping, gets a script that is not byte-identical to AWS's and therefore does not round-trip; any tooling that parses the '## @type/@args/@return/@inputs' annotations to rebuild the node graph reads a graph AWS did not emit.
Fix: the GetPlan handler's script generation (its node, annotation and statement emission, and the skeleton it shares with CreateScript).
Traces: glue-get-plan-script-generation#task#3.

Cause 3 of 4: UpdateIntegrationTableProperties answers an empty 200 body instead of echoing the stored override.
AWS: recorded behavior only, and it contradicts the model: Smithy: UpdateIntegrationTablePropertiesResponse declares NO members at all, yet the recording shows a 200 whose body echoes ResourceArn, TableName and the TargetTableConfig as stored after the write (PartitionSpec entries of FieldName/FunctionSpec, TargetTableName, UnnestSpec).
Emulator: 200 with '{}' — the replay reports '$: empty_body'. The handler returns the model's empty output explicitly (services/service-com-amazonaws-glue-awsglue/src/ops/update_integration_table_properties.rs, the Ok(UpdateIntegrationTablePropertiesOutput {}) at the end of handle, commented on the grounds that the response models no member).
Why: a client that reads the update's response to confirm which override now applies — the partition spec, the target table name, the unnest mode — gets nothing back and must issue a second read, and a client that asserts on the echoed TargetTableConfig sees an empty document. The sibling CreateIntegrationTableProperties echo is already filed as open issue 20261209T190429Z-glue-connection-and-integration-table-properties-writes-answer.md (its Cause 4), and that issue's replay pointer covers glue-integration-table-properties-update-changes-named-fields#task#5 (the follow-up Get) but NOT #task#4, this update itself, which the replay reports as unowned.
Fix: the UpdateIntegrationTableProperties handler and its output serialization, which must emit the echoed members the recording shows even though the modeled output shape is empty.
Traces: glue-integration-table-properties-update-changes-named-fields#task#4.

Cause 4 of 4: UpdateIntegrationTableProperties rewrites the malformed-ResourceArn refusal message.
AWS: 400 ValidationException (the error code matched; only the message diverges) with Message 'Resource ARN <resourceArn> is not formatted correctly.' — the fixed text is 'Resource ARN ' ... ' is not formatted correctly.' and the only variable part is the ResourceArn value taken verbatim from the request (Smithy: UpdateIntegrationTableProperties input ResourceArn, required, String512 @length 1..512; error ValidationException, HTTP 400).
Emulator: 400 ValidationException with Message 'Encountered invalid resource arn <resourceArn>' — emulator-authored wording (lower-cased 'resource arn', no terminal period, different sentence shape), produced by the shared ARN reader crate::service::integration_properties::table_property_target that the create, read, update and delete all report through.
Why: a client or operator that matches on the refusal text to distinguish a malformed ARN from a missing record sees a message AWS never emits, and the shared reader spreads the same wrong wording to every table-properties operation. Related but not covering: open issues 20261030T000205Z-glue-delete-path-refusals-carry-emulator-authored-messages.md and 20261104T201414Z-glue-3-net-new-root-causes-createpartitionindex-key.md (TagResource invalid-ARN message) — neither carries this operation or this replay key.
Fix: the message the shared integration-table-properties ARN validation returns (crate::service::integration_properties), as surfaced by the UpdateIntegrationTableProperties handler's ValidationException path.
Traces: glue-integration-table-properties-update-errors#task#2.

## Evidence
Cause 1 (glue-connection-type-catalog#task#2, DescribeConnectionType, 200 -> 200): $.AuthenticationConfiguration value_mismatch — expected an AuthConfiguration whose AuthenticationType descriptor carries DisplayName/Description/DataType STRING/PropertyType USER_INPUT/Phase CONNECTION_CREATION/Required true/AllowedValues [OAUTH2] and whose OAuth2Properties carry AuthorizationCodeUrl (vendor default authorize URL), AuthorizationCode, Scope (vendor default scope list) and the user-managed client-application properties; got the emulator's synthesized descriptor set. $.ConnectionOptions, $.ConnectionProperties and $.PhysicalConnectionRequirements likewise value_mismatch. divergence_key: service=glue|DescribeConnectionType|status=200->200|keys=$.AuthenticationConfiguration,$.ConnectionOptions,$.ConnectionProperties,$.PhysicalConnectionRequirements.

Cause 2 (glue-get-plan-script-generation#task#3, GetPlan, 200 -> 200): $.PythonScript value_mismatch. Expected the generated script: preamble ('import sys', 'from awsglue.transforms import *', 'from awsglue.utils import getResolvedOptions', 'from pyspark.context import SparkContext', 'from awsglue.context import GlueContext', 'from awsglue.job import Job', '## @params: [JOB_NAME]', getResolvedOptions / SparkContext / GlueContext / Job.init), then '## @type: DataSource' + '## @args: [database = ..., table_name = ..., transformation_ctx = "datasource0"]' + '## @return: datasource0' + '## @inputs: []' + the create_dynamic_frame.from_catalog call, then the ApplyMapping block binding applymapping1 with mappings = [("id", "string", "id", "string")], then the DataSink block binding datasink2 via write_dynamic_frame.from_options(connection_type = "s3", connection_options = {"path": ...}, format = "csv"), closing on 'job.commit()'. Got a script that matches only up to 'from pyspark.context import SparkCont' before the replay detail is clipped. divergence_key: service=glue|GetPlan|status=200->200|keys=$.PythonScript.

Cause 3 (glue-integration-table-properties-update-changes-named-fields#task#4, UpdateIntegrationTableProperties, 200 -> 200): $ empty_body — expected {'ResourceArn': '<the integration leg ARN>', 'TableName': '<the table>', 'TargetTableConfig': {'PartitionSpec': [{'FieldName': '<field>', 'FunctionSpec': 'identity'}], 'TargetTableName': '<updated target name>', 'UnnestSpec': 'FULL'}}, got {}. divergence_key: service=glue|UpdateIntegrationTableProperties|status=200->200|keys=$.

Cause 4 (glue-integration-table-properties-update-errors#task#2, UpdateIntegrationTableProperties, 400 -> 400): $.Message value_mismatch — expected 'Resource ARN <resourceArn> is not formatted correctly.' (fixed text, with the request's ResourceArn interpolated), got 'Encountered invalid resource arn <resourceArn>'. The 400 status and the ValidationException code matched; only the message diverges. divergence_key: service=glue|UpdateIntegrationTableProperties|status=400->400|keys=$.Message.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect these steps: glue-connection-type-catalog#task#2 (DescribeConnectionType — compare the four descriptor members against the recording), glue-get-plan-script-generation#task#3 (GetPlan — diff $.PythonScript against the recorded script), glue-integration-table-properties-update-changes-named-fields#task#4 (UpdateIntegrationTableProperties — the response body is {} instead of the echoed override) and glue-integration-table-properties-update-errors#task#2 (UpdateIntegrationTableProperties with a non-ARN ResourceArn — compare the ValidationException Message). All four must be re-replayed and must pass before this issue is closed.
