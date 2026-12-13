// SPDX-License-Identifier: CC0-1.0

//! The pipeline-execution surface — `StartPipelineExecution`,
//! `DescribePipelineExecution`, `ListPipelineExecutions`, `CancelPipelineExecution`,
//! `RedrivePipelineExecution` and `DeletePipelineExecutionArtifacts` — is one this
//! service's DATA endpoint publishes no route for, so there is no end-to-end
//! behaviour to cover here: every request naming one of them is answered the
//! endpoint's unknown-operation document from the request line alone, and no call
//! can bring a pipeline execution into existence.
//!
//! What is covered instead:
//!
//! * `unpublished_data_operations` — the answer itself, over every operation of the
//!   census, and the published operations of the same routes that still answer;
//! * `pipeline_artifacts_retention` — the pipeline's own
//!   `artifactsPersistenceConfiguration`, which `DescribePipeline` reports;
//! * `pipeline_lifecycle` — the compute-node DAG a create takes and a read reports;
//! * `pipeline_delete` — what a stored execution does to a delete of its pipeline,
//!   over executions recorded straight in the store.
