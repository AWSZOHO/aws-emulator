// SPDX-License-Identifier: CC0-1.0

//! Retired suite, reduced to the one reader its neighbours call.
//!
//! It dialled the `DomainName` a distribution published and showed that the CloudFront function
//! the matched cache behaviour associates rewrites a single-page application's routes there. The
//! rules it rests on are read by the suites that own them:
//! [`crate::cloudfront_dialled_edge_address_over_a_private_s3_origin`] pins that the published
//! value is an address a client on this machine dials and that the edge serves the
//! distribution's stored configuration there, and the CloudFront crate's own
//! `edge_function_associations` suite pins what an associated viewer-request function does to
//! the request the edge keys on. What this file held was those two driven together.
//!
//! [`read_domain_name`] stays because the suites beside this one ask the published address
//! question of the same operation through it.
//!
//! The rest of the file is left without items because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release.

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use super::cloudfront_oac_s3_origin_edge::{call, API_VERSION, CLOUDFRONT_HOST};

/// The `DomainName` `GetDistribution` reports for `id`.
///
/// `pub(crate)` so every suite that holds a published address to the one a READ reports asks
/// the same question of the same operation.
pub(crate) async fn read_domain_name(router: &MultiServiceRouter, id: &str) -> String {
    let read = call(
        router,
        "cloudfront",
        CLOUDFRONT_HOST,
        "GET",
        &format!("/{API_VERSION}/distribution/{id}"),
        &[],
        Bytes::new(),
    )
    .await;
    read.element("DomainName")
}
