use std::collections::HashMap;

use crate::journal::{JournalEntry, JournalError, RollbackJournal};
use crate::types::{FaultCommand, FaultCommandError, FaultId, FaultStatus};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot};

const COMMAND_BUFFER: usize = 64;

#[derive(Debug, Error)]
pub enum OrchestratorError {
    #[error("orchestrator task is no longer available")]
    Closed,
    #[error("target {target_id} already has an unresolved fault {fault_id}")]
    Conflict {
        target_id: String,
        fault_id: FaultId,
    },
    #[error("fault {0} does not exist")]
    UnknownFault(FaultId),
    #[error("invalid state transition for fault {fault_id}: {status:?} -> {requested:?}")]
    InvalidTransition {
        fault_id: FaultId,
        status: FaultStatus,
        requested: FaultStatus,
    },
    #[error(transparent)]
    Command(#[from] FaultCommandError),
    #[error(transparent)]
    Journal(#[from] JournalError),
}

#[derive(Clone)]
pub struct ChaosOrchestrator {
    sender: mpsc::Sender<Request>,
}

#[derive(Debug, Clone)]
struct FaultRecord {
    target_id: String,
    status: FaultStatus,
}

enum Request {
    Begin {
        command: FaultCommand,
        reply: oneshot::Sender<Result<FaultStatus, OrchestratorError>>,
    },
    Transition {
        fault_id: FaultId,
        status: FaultStatus,
        reply: oneshot::Sender<Result<FaultStatus, OrchestratorError>>,
    },
    Status {
        fault_id: FaultId,
        reply: oneshot::Sender<Result<FaultStatus, OrchestratorError>>,
    },
}

impl ChaosOrchestrator {
    pub fn new(journal: RollbackJournal) -> Result<Self, OrchestratorError> {
        let restored_entries = journal.entries()?;
        let records = restored_entries
            .into_iter()
            .map(|entry| {
                (
                    entry.fault_id,
                    FaultRecord {
                        target_id: entry.target_id,
                        status: FaultStatus::Pending,
                    },
                )
            })
            .collect();
        let (sender, receiver) = mpsc::channel(COMMAND_BUFFER);

        tokio::spawn(run_actor(receiver, journal, records));
        Ok(Self { sender })
    }

    /// Persists the rollback entry before accepting the fault command.
    pub async fn begin(&self, command: FaultCommand) -> Result<FaultStatus, OrchestratorError> {
        self.request(|reply| Request::Begin { command, reply })
            .await
    }

    pub async fn mark_active(&self, fault_id: FaultId) -> Result<FaultStatus, OrchestratorError> {
        self.transition(fault_id, FaultStatus::Active).await
    }

    /// Marks an application failure without discarding its rollback entry.
    pub async fn mark_failed(&self, fault_id: FaultId) -> Result<FaultStatus, OrchestratorError> {
        self.transition(fault_id, FaultStatus::Failed).await
    }

    /// Call only after rollback has been confirmed successful.
    pub async fn confirm_rollback(
        &self,
        fault_id: FaultId,
    ) -> Result<FaultStatus, OrchestratorError> {
        self.transition(fault_id, FaultStatus::Restored).await
    }

    pub async fn status(&self, fault_id: FaultId) -> Result<FaultStatus, OrchestratorError> {
        self.request(|reply| Request::Status { fault_id, reply })
            .await
    }

    async fn transition(
        &self,
        fault_id: FaultId,
        status: FaultStatus,
    ) -> Result<FaultStatus, OrchestratorError> {
        self.request(|reply| Request::Transition {
            fault_id,
            status,
            reply,
        })
        .await
    }

    async fn request(
        &self,
        make_request: impl FnOnce(oneshot::Sender<Result<FaultStatus, OrchestratorError>>) -> Request,
    ) -> Result<FaultStatus, OrchestratorError> {
        let (reply, response) = oneshot::channel();
        self.sender
            .send(make_request(reply))
            .await
            .map_err(|_| OrchestratorError::Closed)?;
        response.await.map_err(|_| OrchestratorError::Closed)?
    }
}

async fn run_actor(
    mut receiver: mpsc::Receiver<Request>,
    journal: RollbackJournal,
    mut records: HashMap<FaultId, FaultRecord>,
) {
    while let Some(request) = receiver.recv().await {
        match request {
            Request::Begin { command, reply } => {
                let result = begin_fault(command, &journal, &mut records);
                let _ = reply.send(result);
            }
            Request::Transition {
                fault_id,
                status,
                reply,
            } => {
                let result = transition_fault(fault_id, status, &journal, &mut records);
                let _ = reply.send(result);
            }
            Request::Status { fault_id, reply } => {
                let result = records
                    .get(&fault_id)
                    .map(|record| record.status)
                    .ok_or(OrchestratorError::UnknownFault(fault_id));
                let _ = reply.send(result);
            }
        }
    }
}

fn begin_fault(
    command: FaultCommand,
    journal: &RollbackJournal,
    records: &mut HashMap<FaultId, FaultRecord>,
) -> Result<FaultStatus, OrchestratorError> {
    command.validate()?;

    if let Some((fault_id, _)) = records.iter().find(|(_, record)| {
        record.target_id == command.target_id && record.status != FaultStatus::Restored
    }) {
        return Err(OrchestratorError::Conflict {
            target_id: command.target_id,
            fault_id: fault_id.clone(),
        });
    }

    let entry = JournalEntry::new(
        command.target_id.clone(),
        command.fault_id.clone(),
        command.rollback_commands,
    )?;
    journal.append(entry)?;

    records.insert(
        command.fault_id,
        FaultRecord {
            target_id: command.target_id,
            status: FaultStatus::Pending,
        },
    );
    Ok(FaultStatus::Pending)
}

fn transition_fault(
    fault_id: FaultId,
    requested: FaultStatus,
    journal: &RollbackJournal,
    records: &mut HashMap<FaultId, FaultRecord>,
) -> Result<FaultStatus, OrchestratorError> {
    let record = records
        .get(&fault_id)
        .ok_or_else(|| OrchestratorError::UnknownFault(fault_id.clone()))?;
    let current = record.status;

    let valid = matches!(
        (current, requested),
        (FaultStatus::Pending, FaultStatus::Active)
            | (FaultStatus::Pending, FaultStatus::Failed)
            | (FaultStatus::Active, FaultStatus::Failed)
            | (FaultStatus::Pending, FaultStatus::Restored)
            | (FaultStatus::Active, FaultStatus::Restored)
            | (FaultStatus::Failed, FaultStatus::Restored)
    );
    if !valid {
        return Err(OrchestratorError::InvalidTransition {
            fault_id,
            status: current,
            requested,
        });
    }

    if requested == FaultStatus::Restored {
        journal.remove(&fault_id)?;
    }

    let record = records
        .get_mut(&fault_id)
        .expect("record existence was checked above");
    record.status = requested;
    Ok(requested)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::FaultType;
    use tempfile::tempdir;

    fn command(fault_id: &str, target_id: &str) -> FaultCommand {
        FaultCommand {
            target_id: target_id.to_owned(),
            fault_id: FaultId::new(fault_id),
            fault: FaultType::NetworkLatency {
                delay_ms: 100,
                jitter_ms: 0,
            },
            rollback_commands: vec!["tc qdisc del dev eth0 root".to_owned()],
        }
    }

    #[tokio::test]
    async fn serializes_conflicting_faults_for_one_target() {
        let directory = tempdir().expect("tempdir");
        let journal = RollbackJournal::new(directory.path().join("journal.json"));
        let orchestrator = ChaosOrchestrator::new(journal.clone()).expect("orchestrator");

        let (first, second) = tokio::join!(
            orchestrator.begin(command("fault-1", "target-1")),
            orchestrator.begin(command("fault-2", "target-1"))
        );
        assert_ne!(first.is_ok(), second.is_ok());
        assert!(
            matches!(first, Err(OrchestratorError::Conflict { .. }))
                || matches!(second, Err(OrchestratorError::Conflict { .. }))
        );
        assert_eq!(journal.entries().expect("journal entries").len(), 1);
    }

    #[tokio::test]
    async fn retains_journal_until_rollback_confirmation() {
        let directory = tempdir().expect("tempdir");
        let journal = RollbackJournal::new(directory.path().join("journal.json"));
        let orchestrator = ChaosOrchestrator::new(journal.clone()).expect("orchestrator");
        let fault_id = FaultId::new("fault-1");

        orchestrator
            .begin(command("fault-1", "target-1"))
            .await
            .expect("begin");
        orchestrator
            .mark_active(fault_id.clone())
            .await
            .expect("activate");
        orchestrator
            .mark_failed(fault_id.clone())
            .await
            .expect("mark failed");
        assert_eq!(journal.entries().expect("journal entries").len(), 1);

        orchestrator
            .confirm_rollback(fault_id.clone())
            .await
            .expect("confirm rollback");
        assert!(journal.entries().expect("journal entries").is_empty());
        assert_eq!(
            orchestrator.status(fault_id).await.expect("status"),
            FaultStatus::Restored
        );
    }

    #[tokio::test]
    async fn loads_unresolved_journal_entries_as_conflicts() {
        let directory = tempdir().expect("tempdir");
        let journal = RollbackJournal::new(directory.path().join("journal.json"));
        journal
            .append(
                JournalEntry::new(
                    "target-1",
                    FaultId::new("orphaned-fault"),
                    vec!["rollback".to_owned()],
                )
                .expect("entry"),
            )
            .expect("append");

        let orchestrator = ChaosOrchestrator::new(journal).expect("orchestrator");
        assert!(matches!(
            orchestrator.begin(command("fault-2", "target-1")).await,
            Err(OrchestratorError::Conflict { .. })
        ));
        assert_eq!(
            orchestrator
                .status(FaultId::new("orphaned-fault"))
                .await
                .expect("orphan status"),
            FaultStatus::Pending
        );
    }
}
