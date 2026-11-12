//! FR-020 approval workflow: role permissions (FRD section 4) and the document state machine
//! (FRD section 9). Pure functions, no I/O.

use crate::models::qa_workflow::{DocStatus, WorkflowSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    QaEngineer,
    QaLead,
    ProjectManager,
    BusinessOwner,
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perm {
    View,
    Generate,
    Edit,
    Review,
    Approve,
    Publish,
    ManageSettings,
}

impl Role {
    /// Maps the role stored at login (users.role) or an FRD role name to an FRD role.
    /// Unknown text maps to `None`, which has no permission at all (fail closed).
    /// Assumption: "Team Leader" and "Tester Leader" act as QA Lead, "Product Tester" and
    /// "Technical Writer" as QA Engineer. Change this one table if the org maps them otherwise.
    pub fn from_app_role(s: &str) -> Option<Role> {
        match s.trim().to_lowercase().as_str() {
            "qa engineer" | "product tester" | "technical writer" => Some(Role::QaEngineer),
            "qa lead" | "tester leader" | "team leader" => Some(Role::QaLead),
            "project manager" => Some(Role::ProjectManager),
            "business owner" | "product owner" | "business atau product owner" => Some(Role::BusinessOwner),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Role::QaEngineer => "QA Engineer",
            Role::QaLead => "QA Lead",
            Role::ProjectManager => "Project Manager",
            Role::BusinessOwner => "Business Owner",
            Role::Admin => "Admin",
        }
    }
}

/// Who is acting. `role: None` is the system / AI or an unverified user: it holds no permission,
/// so the AI can never approve or publish (FR-020).
#[derive(Debug, Clone)]
pub struct Actor {
    pub user: String,
    pub role: Option<Role>,
}

impl Actor {
    pub fn role_label(&self) -> &'static str {
        self.role.map_or("none", Role::label)
    }
}

/// FRD section 4 matrix. "Sesuai permission" (QA Engineer publish) is NOT granted: it needs an
/// explicit grant that the system does not model yet, so it is denied.
/// Project Manager approves only when `settings.project_manager_approvers` lists the user.
pub fn allowed(actor: &Actor, perm: Perm, settings: &WorkflowSettings) -> bool {
    let Some(role) = actor.role else { return false };
    if actor.user.trim().is_empty() {
        return false;
    }
    match role {
        Role::Admin => true,
        Role::QaLead => !matches!(perm, Perm::ManageSettings),
        Role::QaEngineer => matches!(perm, Perm::View | Perm::Generate | Perm::Edit | Perm::Review),
        Role::ProjectManager => match perm {
            Perm::View | Perm::Review => true,
            Perm::Approve => settings.project_manager_approvers.iter().any(|u| u == &actor.user),
            _ => false,
        },
        Role::BusinessOwner => matches!(perm, Perm::View),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    SubmitForReview,
    RequestRevision,
    Approve,
    ConfirmForPublication,
    Reject,
    Archive,
}

impl Transition {
    pub fn name(self) -> &'static str {
        match self {
            Transition::SubmitForReview => "submit_for_review",
            Transition::RequestRevision => "request_revision",
            Transition::Approve => "approve",
            Transition::ConfirmForPublication => "confirm_for_publication",
            Transition::Reject => "reject",
            Transition::Archive => "archive",
        }
    }

    pub fn perm(self) -> Perm {
        match self {
            Transition::SubmitForReview => Perm::Edit,
            Transition::RequestRevision | Transition::Approve | Transition::Reject | Transition::Archive => {
                Perm::Approve
            }
            Transition::ConfirmForPublication => Perm::Publish,
        }
    }

    /// FRD section 9. `None` = not allowed from `from`.
    pub fn next(self, from: DocStatus) -> Option<DocStatus> {
        use DocStatus::*;
        match (self, from) {
            (Transition::SubmitForReview, Draft | AiGenerated | RevisionRequired) => Some(UnderReview),
            (Transition::RequestRevision, UnderReview) => Some(RevisionRequired),
            (Transition::Approve, UnderReview) => Some(Approved),
            (Transition::ConfirmForPublication, Approved) => Some(ApprovedForPublication),
            (Transition::Reject, UnderReview) => Some(Rejected),
            (Transition::Archive, Draft | AiGenerated | Rejected | Published) => Some(Archived),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(user: &str, role: Option<Role>) -> Actor {
        Actor { user: user.into(), role }
    }

    #[test]
    fn matrix_matches_frd_section_4() {
        let s = WorkflowSettings::default();
        let eng = actor("e", Some(Role::QaEngineer));
        assert!(allowed(&eng, Perm::Edit, &s) && allowed(&eng, Perm::Review, &s));
        assert!(!allowed(&eng, Perm::Approve, &s) && !allowed(&eng, Perm::Publish, &s));
        let lead = actor("l", Some(Role::QaLead));
        assert!(allowed(&lead, Perm::Approve, &s) && allowed(&lead, Perm::Publish, &s));
        assert!(!allowed(&lead, Perm::ManageSettings, &s));
        let biz = actor("b", Some(Role::BusinessOwner));
        assert!(allowed(&biz, Perm::View, &s) && !allowed(&biz, Perm::Edit, &s) && !allowed(&biz, Perm::Generate, &s));
        assert!(allowed(&actor("a", Some(Role::Admin)), Perm::ManageSettings, &s));
    }

    #[test]
    fn project_manager_approves_only_when_listed() {
        let mut s = WorkflowSettings::default();
        let pm = actor("pm1", Some(Role::ProjectManager));
        assert!(!allowed(&pm, Perm::Approve, &s));
        s.project_manager_approvers.push("pm1".into());
        assert!(allowed(&pm, Perm::Approve, &s));
        assert!(!allowed(&actor("pm2", Some(Role::ProjectManager)), Perm::Approve, &s));
        assert!(!allowed(&pm, Perm::Publish, &s));
    }

    #[test]
    fn ai_unknown_role_and_blank_user_hold_nothing() {
        let s = WorkflowSettings::default();
        for p in [Perm::View, Perm::Approve, Perm::Publish] {
            assert!(!allowed(&actor("ai", None), p, &s));
            assert!(!allowed(&actor("  ", Some(Role::Admin)), p, &s));
        }
        assert_eq!(Role::from_app_role("Superuser"), None);
        assert_eq!(Role::from_app_role(""), None);
        assert_eq!(Role::from_app_role("tester leader"), Some(Role::QaLead));
    }

    #[test]
    fn transitions_follow_section_9() {
        use DocStatus::*;
        assert_eq!(Transition::SubmitForReview.next(AiGenerated), Some(UnderReview));
        assert_eq!(Transition::Approve.next(UnderReview), Some(Approved));
        assert_eq!(Transition::ConfirmForPublication.next(Approved), Some(ApprovedForPublication));
        // No shortcuts: cannot approve a draft or confirm publication of an unapproved document.
        assert_eq!(Transition::Approve.next(Draft), None);
        assert_eq!(Transition::Approve.next(AiGenerated), None);
        assert_eq!(Transition::ConfirmForPublication.next(UnderReview), None);
        assert_eq!(Transition::ConfirmForPublication.next(Published), None);
        assert_eq!(Transition::RequestRevision.next(Approved), None);
    }
}
