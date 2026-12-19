// SPDX-License-Identifier: CC0-1.0

//! The container-definition members the TASK's own network namespace owns, and the refusal a
//! registration that states one under `awsvpc` earns.
//!
//! Under `awsvpc` "the task is allocated an elastic network interface"
//! (`RegisterTaskDefinition$networkMode`), and every container of the task shares that one
//! interface's namespace: the host entries, the resolvers and the hostname written into it
//! belong to the TASK, so a container cannot ask for its own. Amazon ECS refuses such a
//! registration as a client error rather than registering a revision whose container asks for
//! something the mode cannot give it — the same reading this operation gives a `links` entry,
//! which "is only supported if the network mode of a task definition is `bridge`".
//!
//! Each member below is one the model's own note brackets to a mode: `extraHosts` "isn't
//! supported for Windows containers or tasks that use the `awsvpc` network mode" and the
//! `hostname` parameter "is not supported if you're using the `awsvpc` network mode"
//! (`smithy_query(query="doc", shape="ContainerDefinition", member="extraHosts"|"hostname")`),
//! and the two resolver members are what the interface's own DNS configuration carries, which is
//! why a recorded registration naming `dnsServers` under that mode is refused with the same
//! sentence. A container declaring none of them is refused for none of them, whatever the mode.

use super::*;

/// ONE container-definition member the task's elastic network interface owns: the SUBJECT the
/// refusal names it by.
///
/// The refusal states the rule as a sentence about that subject — "<Subject> … not supported on
/// container when networkMode=<mode>." — so the fixed text is the rule and the only value it
/// carries is the network mode the registration asked for. RECORDED wording, subject by
/// subject: a member Amazon ECS names by the English of what it configures is named that way
/// ("Extra hosts", "DNS servers"), and `hostname` by the member's own spelling.
struct NamespaceMember {
    /// How the refusal names the member, as the sentence's subject.
    subject: &'static str,
    /// Whether that subject is PLURAL, which decides the verb the sentence takes.
    plural: bool,
}

/// The members, in the order a registration is weighed against them: a container that states
/// several is refused for the first of them, so the sentence a client is given is stable.
const NAMESPACE_MEMBERS: [NamespaceMember; 4] = [
    NamespaceMember {
        subject: "Extra hosts",
        plural: true,
    },
    NamespaceMember {
        subject: "DNS servers",
        plural: true,
    },
    NamespaceMember {
        subject: "DNS search domains",
        plural: true,
    },
    NamespaceMember {
        subject: "hostname",
        plural: false,
    },
];

impl NamespaceMember {
    /// `ClientException$message` for a registration that states this member under
    /// `network_mode`.
    fn message(&self, network_mode: &str) -> String {
        let verb = if self.plural { "are" } else { "is" };
        format!(
            "{} {verb} not supported on container when networkMode={network_mode}.",
            self.subject
        )
    }
}

/// The refusal a container of a revision running under `network_mode` earns for asking for its
/// own network namespace, or `None` for a container that asks for none of it and for every mode
/// that gives a container one of its own.
///
/// Weighed per CONTAINER, before any revision is allocated, so a registration Amazon ECS
/// refuses advances the family's revision counter by nothing.
pub fn awsvpc_container_member_violation(
    network_mode: &str,
    container: &ContainerDefinition,
) -> Option<String> {
    if network_mode != NETWORK_MODE_AWSVPC {
        return None;
    }
    // An EMPTY list asks for nothing, the same reading every other list a decision is derived
    // from is given here, and a blank hostname names no name.
    let stated = [
        list_is_stated(container.extra_hosts.as_deref()),
        list_is_stated(container.dns_servers.as_deref()),
        list_is_stated(container.dns_search_domains.as_deref()),
        container
            .hostname
            .as_deref()
            .map(str::trim)
            .is_some_and(|hostname| !hostname.is_empty()),
    ];
    NAMESPACE_MEMBERS
        .iter()
        .zip(stated)
        .find(|(_, stated)| *stated)
        .map(|(member, _)| member.message(network_mode))
}

/// Whether a container really states the list `stated` holds: a member a request left out and
/// one it carried empty each ask for nothing.
fn list_is_stated<T>(stated: Option<&[T]>) -> bool {
    stated.is_some_and(|values| !values.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One container stating `hostname`, with everything else left out.
    fn with_hostname(hostname: &str) -> ContainerDefinition {
        ContainerDefinition {
            hostname: Some(hostname.to_string()),
            ..ContainerDefinition::default()
        }
    }

    #[test]
    fn a_hostname_is_refused_only_under_awsvpc() {
        let container = with_hostname("web");
        assert_eq!(
            awsvpc_container_member_violation(NETWORK_MODE_AWSVPC, &container),
            Some("hostname is not supported on container when networkMode=awsvpc.".to_string()),
            "a container hostname under awsvpc states the sentence naming that member"
        );
        for mode in [NETWORK_MODE_BRIDGE, NETWORK_MODE_HOST, NETWORK_MODE_NONE] {
            assert_eq!(
                awsvpc_container_member_violation(mode, &container),
                None,
                "case {mode:?}: a container hostname is the container's own under every mode \
                 that gives it a namespace of its own"
            );
        }
    }

    #[test]
    fn a_container_asking_for_nothing_is_refused_nothing() {
        assert_eq!(
            awsvpc_container_member_violation(
                NETWORK_MODE_AWSVPC,
                &ContainerDefinition {
                    extra_hosts: Some(Vec::new()),
                    dns_servers: Some(Vec::new()),
                    hostname: Some(String::new()),
                    ..ContainerDefinition::default()
                },
            ),
            None,
            "an empty list and a blank hostname ask for nothing"
        );
    }
}
