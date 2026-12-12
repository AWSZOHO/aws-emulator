// SPDX-License-Identifier: CC0-1.0

//! Amazon EKS MCP's published default-quota catalog.

use super::*;

/// Amazon EKS MCP's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `eks-mcp` service code, which states
/// the `QuotaCode` each of the two request planes is published under, the name AWS words it
/// with, its limit, its adjustability and the sentence published under that code.
///
/// This service publishes its request rate as a pair: the rate a caller may keep up, and
/// the burst that may arrive at once beside it. Both are published as quotas that cannot be
/// raised, and each carries the sentence that names which of the two planes it is. The
/// window each is measured over and the `AWS/Usage` series their usage is read from are not
/// among the data available here, so the rows carry neither rather than members chosen here
/// (see the module header).
pub(in crate::state) fn eks_mcp_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Rate of EKS MCP requests", 2.0)
            .code("L-87AD797A")
            .fixed()
            .describe(
                "The maximum number of requests per second (sustained rate) that can be \
                 made to the EKS MCP service APIs.",
            ),
        quota("Burst rate of EKS MCP requests", 10.0)
            .code("L-C59CF311")
            .fixed()
            .describe(
                "The maximum number of requests per second (burst rate) that can be made \
                 to EKS MCP service.",
            ),
    ]
}
