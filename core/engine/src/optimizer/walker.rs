use super::PassAction;
use boa_ast::{
    Expression, Spanned,
    expression::{Parenthesized, access::PropertyAccessField},
    visitor::{VisitWith, VisitorMut},
};
use std::{convert::Infallible, ops::ControlFlow};

/// The utility structure that traverses the AST.
pub(crate) struct Walker<F>
where
    F: FnMut(&mut Expression) -> PassAction<Expression>,
{
    /// The function to be applied to the node.
    f: F,

    /// Did a change happen while traversing.
    changed: bool,
}

impl<F> Walker<F>
where
    F: FnMut(&mut Expression) -> PassAction<Expression>,
{
    pub(crate) const fn new(f: F) -> Self {
        Self { f, changed: false }
    }

    pub(crate) const fn changed(&self) -> bool {
        self.changed
    }

    /// Walk the AST in postorder.
    pub(crate) fn walk_expression_postorder(&mut self, expr: &mut Expression) {
        let _ = self.visit_expression_mut(expr);
    }
}

impl<'ast, F> VisitorMut<'ast> for Walker<F>
where
    F: FnMut(&mut Expression) -> PassAction<Expression>,
{
    type BreakTy = Infallible;

    /// Visits the tree in postorder.
    fn visit_expression_mut(&mut self, expr: &'ast mut Expression) -> ControlFlow<Self::BreakTy> {
        expr.visit_with_mut(self)?;

        match (self.f)(expr) {
            PassAction::Keep => {}
            PassAction::Modified => self.changed = true,
            PassAction::Replace(new) => {
                *expr = new;
                self.changed = true;
            }
        }

        ControlFlow::Continue(())
    }

    /// Leaves a key that has been worked out in brackets. The compiler tells it by them from one that is written out, which
    /// makes a difference to a host: see `HostHooks::call_member_that_is_no_function`.
    fn visit_property_access_field_mut(
        &mut self,
        field: &'ast mut PropertyAccessField,
    ) -> ControlFlow<Self::BreakTy> {
        let PropertyAccessField::Expr(key) = field else {
            return ControlFlow::Continue(());
        };
        let is_written_out = matches!(**key, Expression::Literal(_));
        self.visit_expression_mut(key)?;
        if !is_written_out && let Expression::Literal(literal) = &**key {
            let brackets = Parenthesized::new(literal.clone().into(), literal.span());
            **key = brackets.into();
        }
        ControlFlow::Continue(())
    }
}
