// SPDX-License-Identifier: CC0-1.0

//! The precondition every membership RELEASE in this service has, across both kinds of
//! membership it stores.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test: **a membership is a stored, single-valued fact on the wireless device
//! that holds it, and a release addresses exactly ONE of them, so a call naming a membership
//! the store does not hold — one never written, one a release already took, or one that joins
//! the device to a DIFFERENT parent — is refused 404 `ResourceNotFoundException`, worded around
//! the pair the call named and carrying neither optional member, while the membership the call
//! did not name is left exactly as it stands. Only a call that names the membership the device
//! really holds releases it, and it answers 204.**
//!
//! The rows are the two memberships the service stores — a device in a FUOTA task and a device
//! in a multicast group — crossed with the state the release arrives at: never associated,
//! associated and then released, and held by another parent of the same kind. One rule, two
//! operations, so neither is served by a special case.
//!
//! The wire harness and the seeding helpers are the ones the sibling suites already have:
//! `tests/all/*.rs` are modules of ONE test target, so they are shared from there rather than
//! copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};
use super::multicast_group_device_association::{seed_destination, seed_device};

/// The destination every device here is registered against.
const DESTINATION: &str = "ReleaseGuardDest";

/// The two required members of a FUOTA task, so the FUOTA rows have a task to join.
const IMAGE: &str = "s3://fuota-images/release-guard.bin";
const ROLE: &str = "arn:aws:iam::000000000000:role/iotwireless-fuota";

/// The two kinds of membership this service stores, as the ONE rule applies to each: how a
/// parent of that kind is created, how a device is joined to one and released from one, and how
/// the refusal of an absent membership names the pair.
///
/// The sentences are spelled out here rather than imported, so a changed wording fails this
/// suite.
#[derive(Debug, Clone, Copy)]
enum Membership {
    /// `AssociateWirelessDeviceWithFuotaTask` / `DisassociateWirelessDeviceFromFuotaTask`.
    FuotaTask,
    /// `AssociateWirelessDeviceWithMulticastGroup` /
    /// `DisassociateWirelessDeviceFromMulticastGroup`.
    MulticastGroup,
}

impl Membership {
    fn case(self) -> &'static str {
        match self {
            Membership::FuotaTask => "a device in a FUOTA task",
            Membership::MulticastGroup => "a device in a multicast group",
        }
    }

    /// Create one parent of this kind and return its `Id`.
    async fn seed_parent(self, router: &MultiServiceRouter, name: &str) -> String {
        let (uri, body) = match self {
            Membership::FuotaTask => (
                "/fuota-tasks",
                json!({
                    "Name": name,
                    "FirmwareUpdateImage": IMAGE,
                    "FirmwareUpdateRole": ROLE,
                }),
            ),
            Membership::MulticastGroup => (
                "/multicast-groups",
                json!({ "Name": name, "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassC" } }),
            ),
        };
        let (status, created) = call(router, Method::POST, uri, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: seeding {name} expected 201, got {status} {created}",
            self.case()
        );
        created["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("seeding {name}: no Id in {created}"))
            .to_string()
    }

    /// Join `device` to `parent`.
    async fn associate(
        self,
        router: &MultiServiceRouter,
        parent: &str,
        device: &str,
    ) -> (StatusCode, Value) {
        let uri = match self {
            Membership::FuotaTask => format!("/fuota-tasks/{parent}/wireless-device"),
            Membership::MulticastGroup => format!("/multicast-groups/{parent}/wireless-device"),
        };
        call(
            router,
            Method::PUT,
            &uri,
            Some(json!({ "WirelessDeviceId": device })),
        )
        .await
    }

    /// Release `device` from `parent`.
    async fn disassociate(
        self,
        router: &MultiServiceRouter,
        parent: &str,
        device: &str,
    ) -> (StatusCode, Value) {
        let uri = match self {
            Membership::FuotaTask => {
                format!("/fuota-tasks/{parent}/wireless-devices/{device}")
            }
            Membership::MulticastGroup => {
                format!("/multicast-groups/{parent}/wireless-devices/{device}")
            }
        };
        call(router, Method::DELETE, &uri, None).await
    }

    /// The sentence a release of a membership the store does not hold is refused with.
    fn not_associated(self, parent: &str, device: &str) -> String {
        let holder = match self {
            Membership::FuotaTask => format!("fuotaTask {parent}"),
            Membership::MulticastGroup => format!("multicastGroup {parent}"),
        };
        format!("Cannot complete the step because wirelessDevice {device} is not associated with {holder}")
    }

    /// Whether `device` is selected by the list filtered on `parent` — the reader that answers
    /// from the membership itself.
    async fn holds(self, router: &MultiServiceRouter, parent: &str, device: &str) -> bool {
        let filter = match self {
            Membership::FuotaTask => format!("fuotaTaskId={parent}"),
            Membership::MulticastGroup => format!("multicastGroupId={parent}"),
        };
        let (status, body) = call(
            router,
            Method::GET,
            &format!("/wireless-devices?{filter}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "listing the members of {parent} expected 200, got {status} {body}"
        );
        body["WirelessDeviceList"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .any(|entry| entry["Id"].as_str() == Some(device))
    }
}

/// The state a release arrives at, for each kind of membership.
#[derive(Debug, Clone, Copy)]
enum Arrival {
    /// The device never joined the parent the release names.
    NeverAssociated,
    /// The device joined it, and a first release already took that membership.
    AlreadyReleased,
    /// The device holds a membership with ANOTHER parent of the same kind.
    HeldByAnother,
}

/// Every release that does not name a stored membership is refused 404, for both kinds of
/// membership and from each state a release can arrive at — and the membership the call did not
/// name survives every refusal.
#[tokio::test]
async fn releasing_a_membership_the_store_does_not_hold_is_not_found() {
    for membership in [Membership::FuotaTask, Membership::MulticastGroup] {
        for arrival in [
            Arrival::NeverAssociated,
            Arrival::AlreadyReleased,
            Arrival::HeldByAnother,
        ] {
            // One store per row, so what a row asserts about a membership is its own.
            let router = router();
            seed_destination(&router, DESTINATION).await;
            let named = membership.seed_parent(&router, "ReleaseNamed").await;
            let device = seed_device(
                &router,
                json!({ "Type": "LoRaWAN", "DestinationName": DESTINATION }),
            )
            .await;
            let case = format!("{} {arrival:?}", membership.case());

            // The state the release arrives at, and the membership (if any) it must not touch.
            let untouched: Option<String> = match arrival {
                Arrival::NeverAssociated => None,
                Arrival::AlreadyReleased => {
                    let (status, body) = membership.associate(&router, &named, &device).await;
                    assert_eq!(
                        status,
                        StatusCode::NO_CONTENT,
                        "case {case:?}: seeding the membership expected 204, got {status} {body}"
                    );
                    let (status, body) = membership.disassociate(&router, &named, &device).await;
                    assert_eq!(
                        status,
                        StatusCode::NO_CONTENT,
                        "case {case:?}: the held membership must be released, got {status} {body}"
                    );
                    None
                }
                Arrival::HeldByAnother => {
                    let other = membership.seed_parent(&router, "ReleaseOther").await;
                    let (status, body) = membership.associate(&router, &other, &device).await;
                    assert_eq!(
                        status,
                        StatusCode::NO_CONTENT,
                        "case {case:?}: seeding the other membership expected 204, got {status} \
                         {body}"
                    );
                    Some(other)
                }
            };

            // Repeated, because a refusal is not a state change: the same call is refused the
            // same way however many times it is made.
            for attempt in 1..=3 {
                let (status, answered) = membership.disassociate(&router, &named, &device).await;
                assert_eq!(
                    status,
                    StatusCode::NOT_FOUND,
                    "case {case:?} attempt {attempt}: expected 404, got {status} {answered}"
                );
                assert_eq!(
                    error_code(&answered),
                    "ResourceNotFoundException",
                    "case {case:?} attempt {attempt}: expected ResourceNotFoundException, got \
                     {answered}"
                );
                let expected = membership.not_associated(&named, &device);
                assert_eq!(
                    answered["Message"],
                    json!(expected),
                    "case {case:?} attempt {attempt}: expected {expected:?}, got {:?}",
                    answered["Message"]
                );
                assert!(
                    answered.get("ResourceId").is_none() && answered.get("ResourceType").is_none(),
                    "case {case:?} attempt {attempt}: the refusal names the link, not one \
                     resource, got {answered}"
                );
            }

            assert!(
                !membership.holds(&router, &named, &device).await,
                "case {case:?}: the parent the refusals named must hold nothing"
            );
            if let Some(other) = &untouched {
                assert!(
                    membership.holds(&router, other, &device).await,
                    "case {case:?}: the membership the call did not name must survive"
                );
                // And naming THAT parent releases it: the guard is about the pair, not about
                // the device.
                let (status, body) = membership.disassociate(&router, other, &device).await;
                assert_eq!(
                    status,
                    StatusCode::NO_CONTENT,
                    "case {case:?}: releasing the membership the device holds expected 204, got \
                     {status} {body}"
                );
                assert!(
                    !membership.holds(&router, other, &device).await,
                    "case {case:?}: the released membership must be gone"
                );
            }

            // A release that names the membership the device really holds is served, which is
            // the other half of the same rule.
            let (status, body) = membership.associate(&router, &named, &device).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: joining the named parent expected 204, got {status} {body}"
            );
            let (status, body) = membership.disassociate(&router, &named, &device).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: releasing the held membership expected 204, got {status} {body}"
            );
            assert!(
                body.as_object().is_none_or(|members| members.is_empty()),
                "case {case:?}: a 204 carries no response members, got {body}"
            );
        }
    }
}
