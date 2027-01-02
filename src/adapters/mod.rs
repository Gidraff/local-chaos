//! Docker and host fault adapter boundaries.

pub mod discovery;

pub use discovery::{
    ContainerDiscovery, ContainerMetadata, ContainerNetworkMetadata, ContainerTarget,
    DiscoveryError, DockerDiscovery,
};
