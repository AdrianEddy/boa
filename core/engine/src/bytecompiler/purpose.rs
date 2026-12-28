//! What the compiler knows about the use of a value while it compiles the expression that gives it.

use boa_ast::expression::{Optional, OptionalOperationKind};

use crate::object::ReadForChange;

/// What an expression is evaluated for, as far as it matters to the properties that are read in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Its value.
    Value,

    /// The object whose member is written or called: `a.b` in `a.b.c = 1`.
    Object(ReadForChange),

    /// The function of a call or the tag of a template: `a.b.c` in `a.b.c()`.
    Callee,

    /// The property is deleted: `a.b.c` in `delete a.b.c`.
    Delete,
}

impl Purpose {
    /// If the expression is a member, what its property is read for.
    pub(super) const fn change(self) -> Option<ReadForChange> {
        match self {
            Self::Object(change) => Some(change),
            Self::Value | Self::Callee | Self::Delete => None,
        }
    }

    /// If the expression is a member, what its object is evaluated for.
    pub(super) const fn of_object(self) -> Self {
        match self {
            Self::Value => Self::Value,
            Self::Object(change) => Self::Object(change),
            Self::Callee => Self::Object(ReadForChange::Call),
            Self::Delete => Self::Object(ReadForChange::Write),
        }
    }

    /// If the expression is an optional chain, what each value along it is evaluated for: that of the chain's target, then what
    /// each item makes of it.
    pub(super) fn along(self, chain: &Optional) -> Vec<Self> {
        let mut purposes = Vec::with_capacity(chain.chain().len() + 1);
        let mut purpose = self;
        purposes.push(purpose);
        for item in chain.chain().iter().rev() {
            purpose = match item.kind() {
                OptionalOperationKind::SimplePropertyAccess { .. } => purpose.of_object(),
                OptionalOperationKind::PrivatePropertyAccess { .. } => Self::Value,
                OptionalOperationKind::Call { .. } => Self::Callee,
            };
            purposes.push(purpose);
        }
        purposes.reverse();
        purposes
    }
}
