// SPDX-License-Identifier: CC0-1.0

//! A workload that MOUNTS a ConfigMap and is reached through a ClusterIP Service: the
//! whole path a client drives when it applies a ConfigMap, a Deployment mounting it and a
//! Service in front of it, and then fetches the served bytes from a second pod.
//!
//! The RULE under test: **every stage of that path settles for a polling client and each
//! reports what the cluster holds — the Deployment's pod reaches `Running` with its one
//! container ready and `restartCount` 0, the ConfigMap reads back byte-identical, the
//! Service is allocated a `clusterIP` out of the cluster's own service CIDR, the pod is
//! addressed out of a subnet of the cluster's VPC, the Service's EndpointSlice lists
//! exactly that pod's address as a ready endpoint, and a second pod that fetches the
//! Service by its cluster-local DNS name reads the ConfigMap's bytes and concludes
//! `Succeeded`.**
//!
//! The rows differ along what the rule generalises over: the bytes the ConfigMap carries
//! (one line, several lines, no line terminator at all, and a single byte) and the path
//! the client fetches (the directory, and the document itself).
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, over the
//! cluster whose node is a real Amazon EC2 instance ([`crate::kubernetes_pod_exec`]),
//! because a pod the cluster's networking plugin has not addressed publishes its server
//! nowhere. Every wait is for a CONDITION, re-read until it holds or a generous deadline
//! passes; nothing here measures elapsed time.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_pod_exec::cluster_with_an_addressed_node;
use crate::wire::{call, encode_label, Answer};

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own pod-start and container-run spans.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace every object of this suite is created in.
const NAMESPACE: &str = "web-ns";

/// The image every pod of this suite runs — the small multi-call image a client reaches
/// for when it wants a server and a downloader in one container.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The port the serving container listens on, which is also the Service's own port.
const PORT: u16 = 8080;

/// The media type a container log is answered as.
const LOG_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// One row: the ConfigMap's bytes and the path the client pod asks for.
struct Row {
    case: &'static str,
    /// The names this row's own objects carry, so the rows share one cluster.
    suffix: &'static str,
    /// The value the ConfigMap holds under its one key, which is the document served.
    body: &'static str,
    /// The path the client pod fetches: the directory, or the document itself.
    path: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "one line, fetched at the directory",
        suffix: "line",
        body: "hello from the config map\n",
        path: "/",
    },
    Row {
        case: "several lines, fetched at the document",
        suffix: "lines",
        body: "first\nsecond\nthird\n",
        path: "/index.html",
    },
    Row {
        case: "bytes carrying no line terminator at all",
        suffix: "bare",
        body: "no terminator here",
        path: "/index.html",
    },
    Row {
        case: "a single byte",
        suffix: "byte",
        body: "x",
        path: "/",
    },
];

fn config_map_name(row: &Row) -> String {
    format!("web-content-{}", row.suffix)
}

fn deployment_name(row: &Row) -> String {
    format!("web-{}", row.suffix)
}

fn client_name(row: &Row) -> String {
    format!("web-client-{}", row.suffix)
}

/// The ConfigMap manifest, holding the document under the name the server serves a
/// directory under.
fn config_map(row: &Row) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": { "name": config_map_name(row) },
        "data": { "index.html": row.body },
    })
}

/// The Deployment manifest: one replica whose container mounts the ConfigMap at the
/// directory its server serves, and runs that server in the foreground.
fn deployment(row: &Row) -> Value {
    let name = deployment_name(row);
    let labels = json!({ "app": name });
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": labels },
            "template": {
                "metadata": { "labels": labels },
                "spec": {
                    "containers": [{
                        "name": "web",
                        "image": IMAGE,
                        "command": ["httpd", "-f", "-p", PORT.to_string(), "-h", "/www"],
                        "ports": [{ "containerPort": PORT }],
                        "volumeMounts": [{ "name": "content", "mountPath": "/www" }],
                    }],
                    "volumes": [{
                        "name": "content",
                        "configMap": { "name": config_map_name(row) },
                    }],
                },
            },
        },
    })
}

/// The ClusterIP Service in front of that Deployment, as `kubectl expose` writes one: the
/// Deployment's own selector, and the port it asked for.
fn service(row: &Row) -> Value {
    let name = deployment_name(row);
    json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": name },
        "spec": {
            "type": "ClusterIP",
            "selector": { "app": name },
            "ports": [{ "port": PORT, "targetPort": PORT, "protocol": "TCP" }],
        },
    })
}

/// The client pod: a one-shot program that fetches the Service by its cluster-local DNS
/// name and writes what it read to its own standard output.
fn client_pod(row: &Row) -> Value {
    let url = format!(
        "http://{}.{NAMESPACE}.svc.cluster.local:{PORT}{}",
        deployment_name(row),
        row.path
    );
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": client_name(row) },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": "client",
                "image": "busybox:1.36",
                "args": ["sh", "-c", format!("wget -q -T 10 -O - {url}")],
            }],
        },
    })
}

/// Create one object of the namespace and answer what the server said.
async fn create(
    config: &Kubeconfig,
    case: &str,
    path: &str,
    manifest: &Value,
) -> ApiAnswer {
    let created = dial(config, case, "POST", path, Some(manifest)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: {path} must take the manifest, got {created:?}"
    );
    created
}

/// Poll `path` until `holds` is true of the answer, and answer that read.
async fn until(
    config: &Kubeconfig,
    case: &str,
    path: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(config, case, "GET", path, None).await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `address` is inside the CIDR `block`.
fn inside(block: &str, address: &str) -> bool {
    let Some((network, bits)) = block.split_once('/') else {
        return false;
    };
    let (Ok(network), Ok(address), Ok(bits)) = (
        network.parse::<Ipv4Addr>(),
        address.parse::<Ipv4Addr>(),
        bits.parse::<u32>(),
    ) else {
        return false;
    };
    if bits > 32 {
        return false;
    }
    let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
    u32::from(network) & mask == u32::from(address) & mask
}

#[tokio::test]
async fn a_mounted_config_map_is_served_through_the_service_in_front_of_it() {
    let (router, _engine, config) =
        cluster_with_an_addressed_node("config-map-service-cluster").await;
    // What the control plane advertises about the cluster's own networking, which is what
    // a client checks the Service's address against.
    let described: Answer = call(
        &router,
        REGION,
        "GET",
        &format!("/clusters/{}", encode_label("config-map-service-cluster")),
        "",
    )
    .await;
    let made = dial(
        &config,
        "setup",
        "POST",
        "/api/v1/namespaces",
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Namespace",
            "metadata": { "name": NAMESPACE },
        })),
    )
    .await;
    assert_eq!(
        made.status, 201,
        "setup: the namespace must be created, got {made:?}"
    );
    let service_cidr = described.cluster()["kubernetesNetworkConfig"]["serviceIpv4Cidr"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !service_cidr.is_empty(),
        "setup: the cluster must advertise its service CIDR, got {described:?}"
    );

    for row in ROWS {
        let case = row.case;
        let name = deployment_name(row);
        create(
            &config,
            case,
            &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
            &config_map(row),
        )
        .await;
        create(
            &config,
            case,
            &format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
            &deployment(row),
        )
        .await;

        // The replica the Deployment's controller created, once the node has run it.
        let listed = until(
            &config,
            case,
            &format!("/api/v1/namespaces/{NAMESPACE}/pods?labelSelector=app%3D{name}"),
            "the Deployment's replica to run with its container ready",
            |read| {
                let pod = &read.body["items"][0];
                pod["status"]["phase"] == json!("Running")
                    && pod["status"]["containerStatuses"][0]["ready"] == json!(true)
                    && pod["status"]["containerStatuses"][0]["restartCount"] == json!(0)
                    && pod["status"]["podIP"].is_string()
            },
        )
        .await;
        let pod_address = listed.body["items"][0]["status"]["podIP"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            ["10.0.1.0/24", "10.0.2.0/24"]
                .iter()
                .any(|block| inside(block, &pod_address)),
            "case {case:?}: the pod must be addressed out of a subnet of the cluster's \
             VPC, got {pod_address:?}"
        );

        // The Deployment's own status converges, which is what a client waiting on the
        // rollout reads.
        let rolled = until(
            &config,
            case,
            &format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments/{name}"),
            "the Deployment to report its rollout complete",
            |read| {
                let status = &read.body["status"];
                read.body["metadata"]["generation"] == status["observedGeneration"]
                    && ["replicas", "updatedReplicas", "readyReplicas", "availableReplicas"]
                        .iter()
                        .all(|counter| status[*counter] == json!(1))
            },
        )
        .await;
        assert_eq!(
            rolled.body["status"]["availableReplicas"],
            json!(1),
            "case {case:?}: the Deployment must report its replica available, got {rolled:?}"
        );

        // The ConfigMap reads back exactly as it was applied.
        let read = dial(
            &config,
            case,
            "GET",
            &format!(
                "/api/v1/namespaces/{NAMESPACE}/configmaps/{}",
                config_map_name(row)
            ),
            None,
        )
        .await;
        assert_eq!(
            read.body["data"],
            json!({ "index.html": row.body }),
            "case {case:?}: the ConfigMap must read back byte-identical, got {read:?}"
        );

        // The Service in front of it, allocated an address out of the cluster's own
        // service CIDR.
        let exposed = create(
            &config,
            case,
            &format!("/api/v1/namespaces/{NAMESPACE}/services"),
            &service(row),
        )
        .await;
        let cluster_ip = exposed.body["spec"]["clusterIP"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            inside(&service_cidr, &cluster_ip),
            "case {case:?}: expected a clusterIP inside {service_cidr}, got \
             {cluster_ip:?}"
        );

        // The EndpointSlice the controller publishes for it, naming exactly that pod.
        let slices = until(
            &config,
            case,
            &format!(
                "/apis/discovery.k8s.io/v1/namespaces/{NAMESPACE}/endpointslices\
                 ?labelSelector=kubernetes.io%2Fservice-name%3D{name}"
            ),
            "the Service's endpoint slice to carry the pod as a ready endpoint",
            |read| {
                read.body["items"][0]["endpoints"][0]["conditions"]["ready"] == json!(true)
            },
        )
        .await;
        let ready: Vec<String> = slices.body["items"][0]["endpoints"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|endpoint| endpoint["conditions"]["ready"] == json!(true))
            .filter_map(|endpoint| {
                endpoint["addresses"][0].as_str().map(str::to_string)
            })
            .collect();
        assert_eq!(
            ready,
            vec![pod_address.clone()],
            "case {case:?}: the ready endpoints must be exactly the pod's address, got \
             {slices:?}"
        );

        // A second pod reads the served bytes through the Service's DNS name.
        create(
            &config,
            case,
            &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
            &client_pod(row),
        )
        .await;
        let concluded = until(
            &config,
            case,
            &format!(
                "/api/v1/namespaces/{NAMESPACE}/pods/{}",
                client_name(row)
            ),
            "the client pod to conclude",
            |read| {
                let phase = read.body["status"]["phase"].clone();
                phase == json!("Succeeded") || phase == json!("Failed")
            },
        )
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!("Succeeded"),
            "case {case:?}: the fetch through the Service must succeed, got {concluded:?}"
        );
        let log = dial(
            &config,
            case,
            "GET",
            &format!(
                "/api/v1/namespaces/{NAMESPACE}/pods/{}/log",
                client_name(row)
            ),
            None,
        )
        .await;
        assert_eq!(
            log.content_type.as_deref(),
            Some(LOG_MEDIA_TYPE),
            "case {case:?}: a log is text rather than an object, got {log:?}"
        );
        assert_eq!(
            log.text, row.body,
            "case {case:?}: expected the ConfigMap's own bytes {:?}, got {:?}",
            row.body, log.text
        );
    }
}
