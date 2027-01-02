use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use bollard::Docker;
use bollard::errors::Error as BollardError;
use bollard::models::{
    ContainerInspectResponse, ContainerStateStatusEnum, ContainerSummary,
    ContainerSummaryStateEnum, EndpointSettings,
};
use bollard::query_parameters::ListContainersOptions;
use thiserror::Error;

pub type DiscoveryFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<ContainerTarget>, DiscoveryError>> + Send + 'a>>;

/// Async boundary for discovering running container targets.
pub trait ContainerDiscovery: Send + Sync {
    fn discover(&self) -> DiscoveryFuture<'_>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerTarget {
    pub id: String,
    pub name: Option<String>,
    pub image: Option<String>,
    pub status: String,
    pub network: ContainerNetworkMetadata,
    pub metadata: ContainerMetadata,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerNetworkMetadata {
    /// Network name mapped to the container's IPv4 and global IPv6 addresses.
    pub ip_addresses: BTreeMap<String, Vec<String>>,
    pub network_mode: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerMetadata {
    pub labels: BTreeMap<String, String>,
}

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error(
        "could not configure the Docker client: {source}; verify Docker is installed and its connection settings are valid"
    )]
    Connection {
        #[source]
        source: BollardError,
    },
    #[error(
        "could not list running Docker containers: {source}; verify the daemon is running and accessible to this user"
    )]
    ListContainers {
        #[source]
        source: BollardError,
    },
    #[error(
        "could not inspect Docker container {container_id}: {source}; verify the container still exists and the daemon is accessible"
    )]
    InspectContainer {
        container_id: String,
        #[source]
        source: BollardError,
    },
    #[error("Docker returned a running container without an ID")]
    MissingContainerId,
}

pub struct DockerDiscovery {
    docker: Docker,
}

impl DockerDiscovery {
    pub fn connect() -> Result<Self, DiscoveryError> {
        let docker = Docker::connect_with_local_defaults()
            .map_err(|source| DiscoveryError::Connection { source })?;
        Ok(Self { docker })
    }

    pub fn from_client(docker: Docker) -> Self {
        Self { docker }
    }
}

impl ContainerDiscovery for DockerDiscovery {
    fn discover(&self) -> DiscoveryFuture<'_> {
        Box::pin(async move {
            let summaries = self
                .docker
                .list_containers(Some(ListContainersOptions {
                    all: false,
                    ..Default::default()
                }))
                .await
                .map_err(|source| DiscoveryError::ListContainers { source })?;
            let mut targets = Vec::with_capacity(summaries.len());

            for summary in summaries {
                if summary.state != Some(ContainerSummaryStateEnum::RUNNING) {
                    continue;
                }

                let container_id = summary
                    .id
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .ok_or(DiscoveryError::MissingContainerId)?;
                let inspect = self
                    .docker
                    .inspect_container(container_id, None)
                    .await
                    .map_err(|source| DiscoveryError::InspectContainer {
                        container_id: container_id.to_owned(),
                        source,
                    })?;

                if inspect
                    .state
                    .as_ref()
                    .and_then(|state| state.status)
                    .is_some_and(|status| status != ContainerStateStatusEnum::RUNNING)
                {
                    continue;
                }

                targets.push(map_container(summary, inspect)?);
            }

            Ok(targets)
        })
    }
}

fn map_container(
    summary: ContainerSummary,
    inspect: ContainerInspectResponse,
) -> Result<ContainerTarget, DiscoveryError> {
    let id = inspect
        .id
        .filter(|id| !id.is_empty())
        .or(summary.id)
        .filter(|id| !id.is_empty())
        .ok_or(DiscoveryError::MissingContainerId)?;

    let name = inspect
        .name
        .map(|name| name.trim_start_matches('/').to_owned())
        .or_else(|| {
            summary
                .names
                .and_then(|names| names.into_iter().next())
                .map(|name| name.trim_start_matches('/').to_owned())
        });

    let config = inspect.config;
    let image = config
        .as_ref()
        .and_then(|config| config.image.clone())
        .or(summary.image);
    let labels = config
        .and_then(|config| config.labels)
        .or(summary.labels)
        .unwrap_or_default()
        .into_iter()
        .collect();

    let network_mode = inspect
        .host_config
        .as_ref()
        .and_then(|config| config.network_mode.clone())
        .or_else(|| summary.host_config.and_then(|config| config.network_mode));
    let ip_addresses = inspect
        .network_settings
        .and_then(|settings| settings.networks)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, endpoint)| {
            let addresses = endpoint_addresses(endpoint);
            (!addresses.is_empty()).then_some((name, addresses))
        })
        .collect();

    let status = inspect
        .state
        .and_then(|state| state.status)
        .map(|status| status.to_string())
        .or_else(|| {
            summary
                .state
                .map(|state| format!("{state:?}").to_lowercase())
        })
        .unwrap_or_else(|| "running".to_owned());

    Ok(ContainerTarget {
        id,
        name,
        image,
        status,
        network: ContainerNetworkMetadata {
            ip_addresses,
            network_mode,
        },
        metadata: ContainerMetadata { labels },
    })
}

fn endpoint_addresses(endpoint: EndpointSettings) -> Vec<String> {
    [endpoint.ip_address, endpoint.global_ipv6_address]
        .into_iter()
        .flatten()
        .filter(|address| !address.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use bollard::models::{ContainerConfig, ContainerState, HostConfig, NetworkSettings};

    struct MockDiscovery {
        targets: Vec<ContainerTarget>,
    }

    impl ContainerDiscovery for MockDiscovery {
        fn discover(&self) -> DiscoveryFuture<'_> {
            let targets = self.targets.clone();
            Box::pin(async move { Ok(targets) })
        }
    }

    #[tokio::test]
    async fn discovery_trait_can_be_mocked_without_a_docker_daemon() {
        let expected = ContainerTarget {
            id: "container-1".to_owned(),
            name: Some("web".to_owned()),
            image: Some("example/web:latest".to_owned()),
            status: "running".to_owned(),
            network: ContainerNetworkMetadata {
                ip_addresses: BTreeMap::from([(
                    "app-net".to_owned(),
                    vec!["172.20.0.4".to_owned()],
                )]),
                network_mode: Some("bridge".to_owned()),
            },
            metadata: ContainerMetadata {
                labels: BTreeMap::from([("service".to_owned(), "web".to_owned())]),
            },
        };
        let discovery = MockDiscovery {
            targets: vec![expected.clone()],
        };
        let discovery: &dyn ContainerDiscovery = &discovery;

        assert_eq!(
            discovery.discover().await.expect("mock discovery"),
            vec![expected]
        );
    }

    #[test]
    fn maps_inspect_metadata_and_all_network_addresses() {
        let summary = ContainerSummary {
            id: Some("container-1".to_owned()),
            names: Some(vec!["/web".to_owned()]),
            image: Some("example/web:latest".to_owned()),
            state: Some(ContainerSummaryStateEnum::RUNNING),
            ..Default::default()
        };
        let inspect = ContainerInspectResponse {
            id: Some("container-1".to_owned()),
            name: Some("/web".to_owned()),
            state: Some(ContainerState {
                status: Some(ContainerStateStatusEnum::RUNNING),
                ..Default::default()
            }),
            host_config: Some(HostConfig {
                network_mode: Some("bridge".to_owned()),
                ..Default::default()
            }),
            config: Some(ContainerConfig {
                image: Some("example/web:latest".to_owned()),
                labels: Some(HashMap::from([("service".to_owned(), "web".to_owned())])),
                ..Default::default()
            }),
            network_settings: Some(NetworkSettings {
                networks: Some(HashMap::from([(
                    "app-net".to_owned(),
                    EndpointSettings {
                        ip_address: Some("172.20.0.4".to_owned()),
                        global_ipv6_address: Some("fd00::4".to_owned()),
                        ..Default::default()
                    },
                )])),
                ..Default::default()
            }),
            ..Default::default()
        };

        let target = map_container(summary, inspect).expect("mapped target");
        assert_eq!(target.id, "container-1");
        assert_eq!(target.name.as_deref(), Some("web"));
        assert_eq!(target.image.as_deref(), Some("example/web:latest"));
        assert_eq!(target.status, "running");
        assert_eq!(
            target.network.ip_addresses["app-net"],
            vec!["172.20.0.4", "fd00::4"]
        );
        assert_eq!(target.network.network_mode.as_deref(), Some("bridge"));
        assert_eq!(target.metadata.labels["service"], "web");
    }
}
