//! The caller of a method.
//!
//! The caller is the human identity, an agent with the identity of its token, or a read
//! without an identity. Each write stores the identity of the caller in `transactions`. The
//! caller gives the flags of FR-19 for a read, and the gate and the origin of a new block for
//! a write.

use std::collections::BTreeSet;

use nazarick_core::config::Config;
use nazarick_core::model::{Identity, Origin};
use nazarick_store::repo::identities::HUMAN_ID;

/// The caller of a method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// The human identity (id 1): the caller with the admin token of the daemon. Its name is in the database; it has no branch and no gate.
    Human,
    /// An agent with the identity of its token.
    Agent(Identity),
    /// A read without an identity: the view of the human (no branch and no gate), and the
    /// items of the projects `hidden_projects` are not there for it.
    Anonymous {
        /// The names of the projects with `anonymous_reads: false`.
        hidden_projects: BTreeSet<String>,
    },
}

impl Caller {
    /// The human identity.
    pub const HUMAN: Caller = Caller::Human;

    /// An agent with the identity `identity`.
    pub fn agent(identity: Identity) -> Caller {
        Caller::Agent(identity)
    }

    /// The caller of a read without an identity, on the config `config`: the view of the
    /// human, and the projects that refuse the reads without an identity are hidden.
    pub fn anonymous(config: &Config) -> Caller {
        Caller::Anonymous {
            hidden_projects: config
                .projects
                .iter()
                .filter(|(_, project)| !project.anonymous_reads)
                .map(|(name, _)| name.clone())
                .collect(),
        }
    }

    /// The id of the identity for the row of `transactions`.
    ///
    /// The caller without an identity never writes: the API refuses its credential before
    /// each write (`nazarick-app/src/api/direct.rs`). Its view is the view of the human, thus
    /// its id is the id of the human.
    pub fn identity_id(&self) -> i64 {
        match self {
            Caller::Human | Caller::Anonymous { .. } => HUMAN_ID,
            Caller::Agent(identity) => identity.id,
        }
    }

    /// The identity of an agent, or `None` for the human identity and for a read without an
    /// identity.
    pub fn identity(&self) -> Option<&Identity> {
        match self {
            Caller::Human | Caller::Anonymous { .. } => None,
            Caller::Agent(identity) => Some(identity),
        }
    }

    /// The branch of the caller. The human identity and a read without an identity have no
    /// branch.
    pub fn branch(&self) -> Option<&str> {
        self.identity()
            .and_then(|identity| identity.branch.as_deref())
    }

    /// The label of the gate of the caller. The human identity and a read without an identity
    /// have no gate.
    pub fn gate(&self) -> Option<&str> {
        self.identity()
            .and_then(|identity| identity.gate.as_deref())
    }

    /// The projects that the caller does not see: the names of the projects that refuse the
    /// reads without an identity. The set is empty for the human and for an agent.
    pub fn hidden_projects(&self) -> &BTreeSet<String> {
        static NONE: BTreeSet<String> = BTreeSet::new();
        match self {
            Caller::Human | Caller::Agent(_) => &NONE,
            Caller::Anonymous { hidden_projects } => hidden_projects,
        }
    }

    /// `true` when the caller sees an item of the project `project` (`None` for an item with
    /// no project). The human and an agent see each item. A read without an identity does not
    /// see the items of its hidden projects; it sees the items with no project, because no
    /// project refuses them.
    pub fn sees(&self, project: Option<&str>) -> bool {
        match self {
            Caller::Human | Caller::Agent(_) => true,
            Caller::Anonymous { hidden_projects } => {
                project.is_none_or(|project| !hidden_projects.contains(project))
            }
        }
    }

    /// The origin of a block that the caller writes: `Human`, or the agent with its name,
    /// its workspace and its branch.
    pub fn origin(&self) -> Origin {
        match self {
            // A read without an identity never writes (see `identity_id`).
            Caller::Human | Caller::Anonymous { .. } => Origin::Human,
            Caller::Agent(identity) => Origin::Agent {
                name: identity.name.clone(),
                workspace: identity.workspace.clone(),
                // The method `identity` needs a branch; an agent of the database without a
                // branch writes with an empty branch.
                branch: identity.branch.clone().unwrap_or_default(),
            },
        }
    }

    /// The gate of a new block of the caller (FR-17). The argument `gate` of the write
    /// replaces the gate of the caller; `None` keeps the gate of the caller.
    pub fn block_gate<'a>(&'a self, gate: Option<&'a str>) -> Option<&'a str> {
        gate.or_else(|| self.gate())
    }

    /// `true` when the caller has the branch `branch` (FR-19). The human identity and a read
    /// without an identity have no branch.
    pub fn has_branch(&self, branch: &str) -> bool {
        self.branch() == Some(branch)
    }

    /// `true` when the caller has the gate `gate` (FR-19). The human identity and a read
    /// without an identity have no gate.
    pub fn has_gate(&self, gate: Option<&str>) -> bool {
        match gate {
            Some(gate) => self.gate() == Some(gate),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(branch: Option<&str>, gate: Option<&str>) -> Caller {
        Caller::agent(Identity {
            id: 7,
            name: "nova".to_string(),
            workspace: "ws".to_string(),
            project: None,
            branch: branch.map(str::to_string),
            gate: gate.map(str::to_string),
        })
    }

    fn anonymous(hidden: &[&str]) -> Caller {
        Caller::Anonymous {
            hidden_projects: hidden.iter().map(|name| name.to_string()).collect(),
        }
    }

    #[test]
    fn the_human_has_the_id_1_no_branch_and_no_gate() {
        let human = Caller::Human;
        assert_eq!(human.identity_id(), 1);
        assert_eq!(human.identity(), None);
        assert_eq!(human.branch(), None);
        assert_eq!(human.gate(), None);
        assert_eq!(human.origin(), Origin::Human);
        assert!(!human.has_branch("main"));
        assert!(!human.has_gate(None));
        assert_eq!(human.block_gate(None), None);
    }

    #[test]
    fn an_agent_has_the_branch_and_the_gate_of_its_identity() {
        let caller = agent(Some("feature/x"), Some("g1"));
        assert_eq!(caller.identity_id(), 7);
        assert_eq!(caller.branch(), Some("feature/x"));
        assert_eq!(caller.gate(), Some("g1"));
        assert_eq!(
            caller.origin(),
            Origin::Agent {
                name: "nova".to_string(),
                workspace: "ws".to_string(),
                branch: "feature/x".to_string(),
            }
        );
        assert!(caller.has_branch("feature/x"));
        assert!(!caller.has_branch("feature/y"));
        assert!(caller.has_gate(Some("g1")));
        assert!(!caller.has_gate(Some("g2")));
    }

    #[test]
    fn the_gate_of_a_new_block_is_the_argument_or_the_gate_of_the_caller() {
        let caller = agent(Some("feature/x"), Some("g1"));
        assert_eq!(caller.block_gate(None), Some("g1"));
        assert_eq!(caller.block_gate(Some("g2")), Some("g2"));
        let trunk = agent(Some("main"), None);
        assert_eq!(trunk.block_gate(None), None);
        assert_eq!(trunk.block_gate(Some("g2")), Some("g2"));
    }

    #[test]
    fn a_read_without_an_identity_has_the_view_of_the_human() {
        let caller = anonymous(&["secret"]);
        // The flags of the human: no branch, no gate.
        assert_eq!(caller.identity(), None);
        assert_eq!(caller.branch(), None);
        assert_eq!(caller.gate(), None);
        assert_eq!(caller.block_gate(None), None);
        assert!(!caller.has_branch("main"));
        assert!(!caller.has_gate(Some("g1")));
        assert!(!caller.has_gate(None));
        assert_eq!(caller.origin(), Origin::Human);
        // The id of the human: the caller never writes.
        assert_eq!(caller.identity_id(), HUMAN_ID);
        assert_eq!(
            caller.hidden_projects().iter().collect::<Vec<_>>(),
            vec!["secret"]
        );
    }

    #[test]
    fn the_human_and_an_agent_see_each_item_and_a_read_without_an_identity_sees_no_hidden_item() {
        assert!(Caller::Human.sees(Some("secret")));
        assert!(Caller::Human.sees(None));
        assert!(agent(Some("main"), None).sees(Some("secret")));
        assert!(agent(Some("main"), None).sees(None));
        assert!(Caller::Human.hidden_projects().is_empty());

        let caller = anonymous(&["secret"]);
        assert!(!caller.sees(Some("secret")));
        assert!(caller.sees(Some("open")));
        // No project refuses the items with no project.
        assert!(caller.sees(None));
        assert!(anonymous(&[]).sees(Some("secret")));
    }

    #[test]
    fn the_caller_of_the_config_hides_the_projects_that_refuse_the_reads_without_an_identity() {
        let mut config = Config::default();
        for name in ["open", "secret", "closed"] {
            config.projects.insert(
                name.to_string(),
                nazarick_core::config::ProjectConfig {
                    anonymous_reads: name != "secret" && name != "closed",
                    ..Default::default()
                },
            );
        }
        let caller = Caller::anonymous(&config);
        assert_eq!(
            caller.hidden_projects().iter().collect::<Vec<_>>(),
            vec!["closed", "secret"]
        );
        // With no project, the caller hides nothing.
        assert!(
            Caller::anonymous(&Config::default())
                .hidden_projects()
                .is_empty()
        );
    }
}
