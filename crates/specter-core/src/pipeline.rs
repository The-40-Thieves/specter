use crate::domain::{Role, Stage};
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct StageRule {
    pub stage: Stage,
    /// At least one group must have all stages approved (OR of ANDs).
    pub prerequisite_groups: &'static [&'static [Stage]],
    pub approver_roles: &'static [Role],
    pub requires_option_selection: bool,
    pub requires_policy_pass: bool,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PipelineError {
    #[error("role '{actor_role}' is not authorized to approve stage '{stage}'")]
    UnauthorizedRole {
        actor_role: &'static str,
        stage: &'static str,
    },
    #[error("stage '{stage}' prerequisites not satisfied: missing approved {missing}")]
    MissingPrerequisites {
        stage: &'static str,
        missing: String,
    },
    #[error("stage '{stage}' requires a selected architecture option before approval")]
    MissingOptionSelection { stage: &'static str },
    #[error("stage '{stage}' cannot be approved while policy gate has violations")]
    PolicyGateFailed { stage: &'static str },
}

#[must_use]
pub fn stage_rule(stage: Stage) -> StageRule {
    match stage {
        Stage::Assessment => StageRule {
            stage,
            prerequisite_groups: &[],
            approver_roles: &[
                Role::Owner,
                Role::ProductOwner,
                Role::Architect,
                Role::Security,
                Role::Engineer,
            ],
            requires_option_selection: false,
            requires_policy_pass: false,
        },
        Stage::Intent => StageRule {
            stage,
            prerequisite_groups: &[],
            approver_roles: &[Role::Owner, Role::ProductOwner],
            requires_option_selection: false,
            requires_policy_pass: true,
        },
        Stage::Brd => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::Intent]],
            approver_roles: &[Role::Owner, Role::ProductOwner],
            requires_option_selection: false,
            requires_policy_pass: true,
        },
        Stage::Prd | Stage::PrdSpec => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::Intent]],
            approver_roles: &[Role::Owner, Role::ProductOwner, Role::Architect],
            requires_option_selection: false,
            requires_policy_pass: true,
        },
        Stage::Architecture => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::PrdSpec], &[Stage::Prd]],
            approver_roles: &[Role::Owner, Role::Architect, Role::Security],
            requires_option_selection: true,
            requires_policy_pass: true,
        },
        Stage::UiDesign => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::PrdSpec], &[Stage::Prd]],
            approver_roles: &[Role::Owner, Role::ProductOwner, Role::Architect],
            requires_option_selection: false,
            requires_policy_pass: false,
        },
        Stage::UserStories => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::Architecture]],
            approver_roles: &[Role::Owner, Role::ProductOwner, Role::Engineer],
            requires_option_selection: false,
            requires_policy_pass: true,
        },
        Stage::QaTests => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::UserStories]],
            approver_roles: &[Role::Owner, Role::Engineer, Role::Security],
            requires_option_selection: false,
            requires_policy_pass: false,
        },
        Stage::AppContext => StageRule {
            stage,
            prerequisite_groups: &[&[Stage::UserStories]],
            approver_roles: &[Role::Owner, Role::Architect, Role::Security, Role::Platform],
            requires_option_selection: false,
            requires_policy_pass: true,
        },
    }
}

/// Owner role may sign any stage gate (enabling personal solo mode while preserving full auditability).
pub fn check_role_permission(role: Role, stage: Stage) -> Result<(), PipelineError> {
    if role == Role::Owner {
        return Ok(());
    }
    let rule = stage_rule(stage);
    if rule.approver_roles.contains(&role) {
        Ok(())
    } else {
        Err(PipelineError::UnauthorizedRole {
            actor_role: role.as_str(),
            stage: stage.as_str(),
        })
    }
}

pub fn check_stage_prerequisites(
    stage: Stage,
    approved_stages: &HashSet<Stage>,
    selected_option_id: Option<&str>,
    policy_passed: Option<bool>,
) -> Result<(), PipelineError> {
    let rule = stage_rule(stage);
    if !rule.prerequisite_groups.is_empty() {
        let satisfied = rule
            .prerequisite_groups
            .iter()
            .any(|group| group.iter().all(|req| approved_stages.contains(req)));
        if !satisfied {
            let expected = rule
                .prerequisite_groups
                .iter()
                .map(|g| g.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("+"))
                .collect::<Vec<_>>()
                .join(" OR ");
            return Err(PipelineError::MissingPrerequisites {
                stage: stage.as_str(),
                missing: expected,
            });
        }
    }
    if rule.requires_option_selection
        && selected_option_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
    {
        return Err(PipelineError::MissingOptionSelection {
            stage: stage.as_str(),
        });
    }
    // An unknown outcome is not a pass.
    if rule.requires_policy_pass && policy_passed != Some(true) {
        return Err(PipelineError::PolicyGateFailed {
            stage: stage.as_str(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn architecture_requires_prd_and_option_selection() {
        let empty = HashSet::new();
        assert!(matches!(
            check_stage_prerequisites(Stage::Architecture, &empty, Some("opt-1"), Some(true)),
            Err(PipelineError::MissingPrerequisites { .. })
        ));
        let mut approved = HashSet::new();
        approved.insert(Stage::PrdSpec);
        assert!(matches!(
            check_stage_prerequisites(Stage::Architecture, &approved, None, Some(true)),
            Err(PipelineError::MissingOptionSelection { .. })
        ));
        assert!(
            check_stage_prerequisites(Stage::Architecture, &approved, Some("opt-1"), Some(true))
                .is_ok()
        );
    }

    #[test]
    fn unknown_policy_outcome_blocks_like_a_failure() {
        let none = HashSet::new();
        for outcome in [None, Some(false)] {
            assert_eq!(
                check_stage_prerequisites(Stage::Intent, &none, None, outcome),
                Err(PipelineError::PolicyGateFailed { stage: "intent" })
            );
        }
        assert!(check_stage_prerequisites(Stage::Intent, &none, None, Some(true)).is_ok());
    }

    #[test]
    fn rbac_enforces_stage_owners_and_allows_solo_owner() {
        assert!(check_role_permission(Role::Viewer, Stage::Architecture).is_err());
        assert!(check_role_permission(Role::Architect, Stage::Architecture).is_ok());
        assert!(check_role_permission(Role::Owner, Stage::Architecture).is_ok());
    }
}
