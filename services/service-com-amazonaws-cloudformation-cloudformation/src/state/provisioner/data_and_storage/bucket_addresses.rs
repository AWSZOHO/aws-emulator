// SPDX-License-Identifier: CC0-1.0

//! The ADDRESSES an `AWS::S3::Bucket` publishes as its return values: the four attributes a
//! client takes the deployed bucket's address from.
//!
//! `DomainName`, `DualStackDomainName` and `RegionalDomainName` are each "the IPv4/IPv6/Region
//! DNS name of the specified bucket" and `WebsiteURL` is "the Amazon S3 website endpoint for
//! the specified bucket" — every one of them an address a client DIALS next: it is fed to an
//! SDK as an endpoint, to a CLI as `--endpoint-url`, to a CloudFront origin's `DomainName`, or
//! to a plain HTTP client that composes `https://<it>/<key>`.
//!
//! So each has to be an address THIS emulator answers on for THAT bucket. The host Amazon S3
//! itself publishes (`<bucket>.s3.<Region>.amazonaws.com`) resolves nowhere near this process:
//! a client on the machine the emulator runs on resolves none of AWS's endpoint hosts, so every
//! request against the published value fails to connect instead of being served — or refused —
//! by Amazon S3. The address is therefore the endpoint this emulator is reached at, with the
//! bucket addressed beneath it the way that endpoint serves a bucket.
//!
//! Which is PATH-STYLE for the REST surface: "both the virtual-hosted-style requests and the
//! path-style requests are supported" (`GetObject`'s own documentation), and a bucket's name is
//! a LABEL of a published AWS hostname rather than of the one address this emulator answers on —
//! an endpoint reached at an IP address has no name a label can be prefixed to. The S3 crate
//! publishes the same form for the address it announces for a created bucket
//! (`CreateBucketOutput$Location`, its `service::announced_url`), so one address answers for the
//! bucket however a caller was handed it. The three REST attributes carry that one address:
//! they differ on AWS only in the IP stack and the Region their host names, and this emulator
//! answers the bucket at one address over whichever stack its listener is bound on.
//!
//! `WebsiteURL` is the other SURFACE, not another address of the same one, so it names the
//! address this emulator serves that surface at: the reserved data-plane path the S3 crate
//! answers a bucket's static-website requests under
//! (`service::website_endpoint::website_plane_prefix`, `/_aws/s3-website/<bucket>`), beneath the
//! same endpoint. Its value is a URL, as the attribute's own is.
//!
//! WHEN they are published: the create reports them, so the stack's resources and its `Outputs`
//! carry the address the bucket really has. Until the create answers, `Fn::GetAtt` resolves to
//! the stand-in the naming rules computed (`crate::state::template::return_values`) — AWS's own
//! published form — and the walk re-points every reference to it once this answer is in
//! (`crate::state::provisioning::repointing`), which is what gets the address into the origin of
//! a distribution declared beside the bucket.

use super::*;

/// The attributes an `AWS::S3::Bucket` publishes the address of its REST surface under — the
/// three "DNS name of the specified bucket" return values that type's *Return values* section
/// lists (`DomainName` the IPv4 name, `DualStackDomainName` the IPv6 one, `RegionalDomainName`
/// the Region's).
///
/// They name three hosts of one surface on AWS and one address here, for the reason the module
/// header gives.
const REST_ADDRESS_ATTRIBUTES: [&str; 3] =
    ["DomainName", "DualStackDomainName", "RegionalDomainName"];

/// The attribute that type publishes its static-website address under — "the Amazon S3 website
/// endpoint for the specified bucket", whose value is a URL.
const WEBSITE_URL_ATTRIBUTE: &str = "WebsiteURL";

/// The addresses the bucket `bucket` is published at, for the caller whose request `ctx` is
/// serving: the attributes [`REST_ADDRESS_ATTRIBUTES`] and [`WEBSITE_URL_ATTRIBUTE`] name.
pub(in crate::state) fn published_bucket_addresses(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
) -> BTreeMap<String, String> {
    let authority = announced_authority(ctx);
    let rest = format!("{authority}/{bucket}");
    let mut attributes = BTreeMap::new();
    for attribute in REST_ADDRESS_ATTRIBUTES {
        attributes.insert(attribute.to_string(), rest.clone());
    }
    attributes.insert(
        WEBSITE_URL_ATTRIBUTE.to_string(),
        format!(
            "{scheme}://{authority}{prefix}",
            scheme = ::service_common::data_plane_addressing::ANNOUNCED_SCHEME,
            prefix = ::service_com_amazonaws_s3_amazons3::service::website_endpoint::website_plane_prefix(
                bucket
            ),
        ),
    );
    attributes
}

/// The `host[:port]` of the endpoint this emulator is reached at, as a value STORED on the
/// resource and handed to LATER callers — the tree's one reading of that question
/// (`service_common::data_plane_addressing::announced_bound_emulator_authority`), so this
/// provider writes no second rule for which address the emulator answers on.
///
/// The narrowed reading rather than the plain one because a stack output outlives the request
/// that deployed it: it is read back by clients that did not create the stack, and an address
/// taken from a host this process does not answer on would send one of them somewhere this
/// emulator is not.
fn announced_authority(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::service_common::data_plane_addressing::announced_bound_emulator_authority(
        ctx.parts(),
        ctx.endpoint().as_str(),
    )
}
