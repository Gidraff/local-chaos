use std::fmt;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct FaultId(String);

impl FaultId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FaultId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultStatus {
    Pending,
    Active,
    Restored,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FaultType {
    NetworkLatency { delay_ms: u64, jitter_ms: u64 },
    PacketLoss { percentage: u8 },
    CpuThrottle { quota_percent: u8 },
    IoThrottle { bytes_per_second: u64 },
    Lifecycle { action: LifecycleAction },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleAction {
    Pause,
    Unpause,
    Stop,
    Restart,
    Kill,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FaultCommand {
    pub target_id: String,
    pub fault_id: FaultId,
    pub fault: FaultType,
    pub rollback_commands: Vec<String>,
}

impl FaultCommand {
    pub fn validate(&self) -> Result<(), FaultCommandError> {
        if self.target_id.trim().is_empty() {
            return Err(FaultCommandError::EmptyTargetId);
        }
        if self.fault_id.as_str().trim().is_empty() {
            return Err(FaultCommandError::EmptyFaultId);
        }
        if self.rollback_commands.is_empty()
            || self
                .rollback_commands
                .iter()
                .any(|command| command.trim().is_empty())
        {
            return Err(FaultCommandError::MissingRollbackCommands);
        }
        match &self.fault {
            FaultType::PacketLoss { percentage } if *percentage > 100 => {
                Err(FaultCommandError::InvalidPercentage(*percentage))
            }
            FaultType::CpuThrottle { quota_percent } if *quota_percent > 100 => {
                Err(FaultCommandError::InvalidPercentage(*quota_percent))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FaultCommandError {
    #[error("target ID cannot be empty")]
    EmptyTargetId,
    #[error("fault ID cannot be empty")]
    EmptyFaultId,
    #[error("at least one non-empty rollback command is required")]
    MissingRollbackCommands,
    #[error("percentage must be between 0 and 100, got {0}")]
    InvalidPercentage(u8),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(fault: FaultType) -> FaultCommand {
        FaultCommand {
            target_id: "target-1".to_owned(),
            fault_id: FaultId::new("fault-1"),
            fault,
            rollback_commands: vec!["rollback".to_owned()],
        }
    }

    #[test]
    fn fault_id_is_json_string() {
        assert_eq!(
            serde_json::to_string(&FaultId::new("fault-1")).expect("serialize"),
            "\"fault-1\""
        );
    }

    #[test]
    fn validates_rollback_commands_and_percentages() {
        let mut command = command(FaultType::PacketLoss { percentage: 30 });
        assert_eq!(command.validate(), Ok(()));

        command.fault = FaultType::PacketLoss { percentage: 101 };
        assert_eq!(
            command.validate(),
            Err(FaultCommandError::InvalidPercentage(101))
        );

        command.fault = FaultType::PacketLoss { percentage: 30 };
        command.rollback_commands.clear();
        assert_eq!(
            command.validate(),
            Err(FaultCommandError::MissingRollbackCommands)
        );
    }
}
