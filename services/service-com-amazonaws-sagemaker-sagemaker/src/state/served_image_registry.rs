// SPDX-License-Identifier: CC0-1.0

//! WHICH REGISTRY a resolved container image path this service PUBLISHES points at.
//!
//! `DeployedImage` "Gets the Amazon EC2 Container Registry path of the docker image of the
//! model that is hosted in this `ProductionVariant`", and `DeployedImage$ResolvedImage` is
//! "The specific digest path of the image hosted in this `ProductionVariant`", in "a path of
//! the form `registry/repository[@digest]`"
//! (`smithy_query(query="shape",shape="DeployedImage")`). A client reads such a path the way
//! every registry client reads an image reference: it splits the value on its first `/`,
//! OPENS A CONNECTION to what is ahead of that `/` and asks it for the repository behind it
//! at that digest. So the registry component is an ADDRESS, and the address a hosted image's
//! path has to carry is the one the registry HOSTING that image answers at.
//!
//! Here that registry is Amazon ECR of this emulator — the same shared engine serves its
//! Docker Registry v2 plane — so what this module does, and the only thing it does, is write
//! a published path's registry on the address THAT service announces repositories of the
//! referenced registry at ([`image_on_the_served_registry`],
//! `state::registry_socket::published_registry_authority` of the Amazon ECR crate: the
//! `host:port` of the socket this emulator answers that registry at, the very value
//! `Repository$repositoryUri` carries). A name in a zone AWS serves its own endpoints in is
//! the one authority that cannot stay: it resolves nowhere near this process or, worse, at
//! genuine Amazon ECR, so a path carrying one sends a client that follows it out of the
//! emulated environment, with no digest this emulator serves ever discoverable.
//!
//! Nothing else about the path moves: the repository components and the digest are the
//! image's own, and a path whose registry is ALREADY an address this emulator answers at —
//! the URI Amazon ECR published for a repository among them — is published exactly as the
//! caller wrote it, so a client that composed its reference on the address it was handed
//! reads that address back. Neither does the path the caller SPECIFIED move:
//! `DeployedImage$SpecifiedImage` is "The image path you specified when you created the
//! model" and is reported verbatim ([`super::deployed_image`]).

use ::std::borrow::Cow;

use ::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state as ecr_store;
use ::service_common::data_plane_addressing as addressing;

/// The path `image` is PUBLISHED as: the same image, with its registry written on the address
/// Amazon ECR of this emulator answers that registry at.
///
/// What every value this service publishes as the resolvable path of a hosted image goes
/// through, so one reading decides where such a path points.
///
/// The address is read from the registry's own service ([`served_registry_authority`]) rather
/// than composed here, so the authority a path published for an image carries is the same one
/// that registry publishes its repositories at, and a client that dials it reaches the plane
/// holding the image.
pub async fn served_image_path<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    image: &str,
) -> String {
    // An address is only needed for a path whose registry has to be re-pointed, so nothing is
    // provisioned for a reference that keeps the authority it wrote.
    let Some((authority, _path)) = registry_to_re_point(image) else {
        return image.to_string();
    };
    let served_at = served_registry_authority(engine, ctx, authority).await;
    image_on_the_served_registry(served_at.as_deref(), image).into_owned()
}

/// `image` with its registry written on `served_at`, the address this emulator answers that
/// registry at, and `image` itself where there is nothing to re-point — which is also what
/// `None` answers, for a caller that has no address to write.
///
/// Three cases a path keeps the authority it wrote, before any address is read:
///
/// 1. it names NO registry (a bare repository, which addresses a registry client's own default
///    registry) — there is no authority in the value to replace;
/// 2. its registry is already an address this emulator answers at — the loopback interface the
///    core binds its listeners on, by the tree's own reading of that question
///    (`addressing::names_the_loopback_interface`, which admits every name RFC 6761 reserves
///    under the loopback zone). The URI Amazon ECR of this emulator publishes a repository at
///    is such an address, so a reference a client composed on what it was handed is published
///    back byte for byte;
/// 3. its registry is a registry of the caller's OWN — any other host — which this emulator
///    neither serves nor stands in for, and whose name is the caller's to resolve.
///
/// What is left is an authority in a zone AWS serves its own endpoints in
/// (`addressing::addresses_an_aws_endpoint`, the tree's one reading of that question): the one
/// kind of registry this emulator stands in for and answers at an address of its own. Such a
/// path is published at that address, carrying the repository and digest it already names.
pub fn image_on_the_served_registry<'image>(
    served_at: Option<&str>,
    image: &'image str,
) -> Cow<'image, str> {
    match served_at.zip(registry_to_re_point(image)) {
        Some((served_at, (_authority, path))) => Cow::Owned(format!("{served_at}/{path}")),
        None => Cow::Borrowed(image),
    }
}

/// The authority and the repository path of a reference whose registry has to be RE-POINTED at
/// an address this emulator answers, and `None` for every reference that keeps the authority it
/// wrote (the three cases above).
fn registry_to_re_point(image: &str) -> Option<(&str, &str)> {
    let (authority, path) = image.split_once('/')?;
    let re_point = !addressing::names_the_loopback_interface(authority)
        && addressing::addresses_an_aws_endpoint(authority);
    re_point.then_some((authority, path))
}

/// The address Amazon ECR of this emulator announces repositories of the registry `authority`
/// names at, and `None` for an engine carrying no such registry at all.
///
/// WHICH registry that is comes off the reference: an Amazon ECR registry host names one
/// account's registry in ONE Region (`ecr_store::registry_host_parts`, that service's own
/// reading of such a host), so a reference carrying one is published at the address that
/// REGION's registry is served at; a reference naming any other host carries no Region of its
/// own and is published at the one the request was signed for.
///
/// The value is that service's own (`ecr_store::published_registry_authority`), which opens the
/// socket for a registry that has none yet and keeps the address recorded for one that has —
/// so an already-published authority never changes under a client holding a path composed on
/// it.
async fn served_registry_authority<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    authority: &str,
) -> Option<String> {
    let region = ecr_store::registry_host_parts(authority)
        .map_or_else(|| super::request_region(ctx), |host| host.region.to_string());
    let state = ecr_store::service_state(engine)?;
    Some(ecr_store::published_registry_authority(engine, &state, ctx, &region).await)
}

#[cfg(test)]
mod tests {
    use super::image_on_the_served_registry;

    /// RULE: a published path's registry is the address this emulator answers that registry at
    /// where the reference named a registry in a zone AWS serves its own endpoints in, and the
    /// authority the reference wrote in every other case — while the repository components and
    /// the digest are untouched.
    ///
    /// The rows span what the rule generalises over: which AWS zone the reference's registry
    /// sits in (the commercial `dnsSuffix`, China's, a dual-stack suffix), whose registry it is
    /// (the caller's own account and an account AWS publishes containers from), whether the
    /// repository is namespaced, the form of the address the registry is served at (a loopback
    /// literal with a port, a bracketed IPv6 literal, a loopback name), and the authorities
    /// nothing re-points (an address this emulator already answers at, the name Amazon ECR of
    /// this emulator publishes a registry under, a registry of the caller's own carrying a
    /// port, a reference naming no registry at all, and an AWS-zone reference with no served
    /// address to write).
    #[test]
    fn a_published_path_names_the_registry_at_the_address_this_emulator_answers() {
        let digest = format!("sha256:{}", "8ebddbc1".repeat(8));
        // (case, the address this emulator answers the registry at, the resolved path, what is
        // published)
        let rows: Vec<(&str, Option<&str>, String, String)> = vec![
            (
                "the commercial zone, served on a loopback literal",
                Some("127.0.0.1:41235"),
                format!("000000000000.dkr.ecr.us-east-1.amazonaws.com/inference@{digest}"),
                format!("127.0.0.1:41235/inference@{digest}"),
            ),
            (
                "a registry AWS publishes its own containers from",
                Some("127.0.0.1:36157"),
                format!("433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost@{digest}"),
                format!("127.0.0.1:36157/xgboost@{digest}"),
            ),
            (
                "China's zone and a namespaced repository, served on an IPv6 literal",
                Some("[::1]:9297"),
                format!("000000000000.dkr.ecr.cn-north-1.amazonaws.com.cn/team/inference@{digest}"),
                format!("[::1]:9297/team/inference@{digest}"),
            ),
            (
                "a dual-stack endpoint zone, served at a loopback name",
                Some("localhost:9297"),
                format!("000000000000.dkr.ecr.us-east-1.api.aws/inference@{digest}"),
                format!("localhost:9297/inference@{digest}"),
            ),
            (
                "an address this emulator answers at already",
                Some("127.0.0.1:41235"),
                format!("127.0.0.1:36157/inference@{digest}"),
                format!("127.0.0.1:36157/inference@{digest}"),
            ),
            (
                "the name Amazon ECR of this emulator publishes a registry under",
                Some("127.0.0.1:41235"),
                format!("000000000000.dkr.ecr.us-east-1.localhost:40321/inference@{digest}"),
                format!("000000000000.dkr.ecr.us-east-1.localhost:40321/inference@{digest}"),
            ),
            (
                "a registry of the caller's own, carrying a port",
                Some("127.0.0.1:41235"),
                format!("registry.example.com:5000/team/inference@{digest}"),
                format!("registry.example.com:5000/team/inference@{digest}"),
            ),
            (
                "a reference naming no registry at all",
                Some("127.0.0.1:41235"),
                format!("inference@{digest}"),
                format!("inference@{digest}"),
            ),
            (
                "an AWS-zone reference with no served address to write",
                None,
                format!("000000000000.dkr.ecr.us-east-1.amazonaws.com/inference@{digest}"),
                format!("000000000000.dkr.ecr.us-east-1.amazonaws.com/inference@{digest}"),
            ),
        ];

        for (case, served_at, resolved, expected) in rows {
            let published = image_on_the_served_registry(served_at, &resolved);
            assert_eq!(
                published, expected,
                "case {case:?}: expected {expected:?} for {resolved:?} at the registry address \
                 {served_at:?}, got {published:?}"
            );
        }
    }
}
