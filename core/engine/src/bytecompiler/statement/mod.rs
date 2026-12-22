use super::jump_control::{JumpRecord, JumpRecordAction, JumpRecordKind, ReturnedValue};
use crate::{bytecompiler::ByteCompiler, vm::CallFrame};
use boa_ast::{Statement, StatementListItem, statement::LabelledItem};

mod block;
mod r#break;
mod r#continue;
mod r#if;
mod labelled;
mod r#loop;
mod switch;
mod r#try;
mod with;

/// Is it a statement whose completion value is `undefined` where it would be empty?
///
/// Each of them starts with [`ByteCompiler::reset_completion_value`].
const fn ends_with_a_value(statement: &Statement) -> bool {
    matches!(
        statement,
        Statement::If(_)
            | Statement::ForLoop(_)
            | Statement::ForInLoop(_)
            | Statement::ForOfLoop(_)
            | Statement::WhileLoop(_)
            | Statement::DoWhileLoop(_)
            | Statement::Switch(_)
            | Statement::Try(_)
            | Statement::With(_)
    )
}

/// Does the statement, run to its end, always replace the completion value before it?
///
/// A labelled block may be left before its first value.
pub(super) fn replaces_completion_value(statement: &Statement) -> bool {
    match statement {
        Statement::Expression(_) => true,
        Statement::Block(block) => block.statement_list().statements().iter().any(|item| {
            matches!(item, StatementListItem::Statement(statement) if replaces_completion_value(statement))
        }),
        Statement::Labelled(labelled) => match labelled.item() {
            LabelledItem::Statement(Statement::Block(_)) | LabelledItem::FunctionDeclaration(_) => {
                false
            }
            LabelledItem::Statement(statement) => replaces_completion_value(statement),
        },
        statement => ends_with_a_value(statement),
    }
}

impl ByteCompiler<'_> {
    /// Compiles a [`Statement`] `boa_ast` node.
    pub fn compile_stmt(&mut self, node: &Statement) {
        match node {
            Statement::Var(var) => self.compile_var_decl(var),
            Statement::If(node) => self.compile_if(node),
            Statement::ForLoop(for_loop) => {
                self.compile_for_loop(for_loop, None);
            }
            Statement::ForInLoop(for_in_loop) => {
                self.compile_for_in_loop(for_in_loop, None);
            }
            Statement::ForOfLoop(for_of_loop) => {
                self.compile_for_of_loop(for_of_loop, None);
            }
            Statement::WhileLoop(while_loop) => {
                self.compile_while_loop(while_loop, None);
            }
            Statement::DoWhileLoop(do_while_loop) => {
                self.compile_do_while_loop(do_while_loop, None);
            }
            Statement::Block(block) => {
                self.compile_block(block);
            }
            Statement::Labelled(labelled) => {
                self.compile_labelled(labelled);
            }
            Statement::Continue(node) => {
                self.compile_continue(*node);
            }
            Statement::Break(node) => {
                self.compile_break(*node);
            }
            Statement::Throw(throw) => {
                let mut compiler = self.position_guard(throw.target());

                let error = compiler.register_allocator.alloc();
                compiler.compile_expr(throw.target(), &error);
                compiler.bytecode.emit_throw(error.variable());
                compiler.register_allocator.dealloc(error);
            }
            Statement::Switch(switch) => {
                self.compile_switch(switch);
            }
            Statement::Return(ret) => {
                if let Some(expr) = ret.target() {
                    if self.is_async_generator() {
                        let value = self.register_allocator.alloc();
                        self.compile_expr(expr, &value);
                        self.bytecode.emit_await(value.variable());
                        let resume_kind = self.register_allocator.alloc();
                        self.pop_into_register(&resume_kind);
                        self.pop_into_register(&value);
                        self.generator_next(&value, &resume_kind);
                        self.register_allocator.dealloc(resume_kind);
                        self.push_from_register(&value);
                        self.register_allocator.dealloc(value);
                    } else {
                        self.compile_expr_to_stack(expr);
                    }
                } else {
                    self.push_from_register(&CallFrame::undefined_register());
                }

                self.r#return(true);
            }
            Statement::Try(t) => self.compile_try(t),
            Statement::Expression(expr) => {
                if let Some(value) = self.completion_value.take() {
                    self.compile_expr(expr, &value);
                    self.completion_value = Some(value);
                } else {
                    self.compile_expr_for_side_effects(expr);
                }
            }
            Statement::With(with) => self.compile_with(with),
            Statement::Empty | Statement::Debugger => {}
        }
    }

    pub(crate) fn r#return(&mut self, return_value_on_stack: bool) {
        let actions = self.return_jump_record_actions();

        let value = if !return_value_on_stack {
            ReturnedValue::Accumulator
        } else if actions
            .iter()
            .any(|action| !matches!(action, JumpRecordAction::PopEnvironments { .. }))
        {
            let value = match self.returned_value.take() {
                Some(value) => value,
                None => self.register_allocator.alloc_persistent(),
            };
            self.pop_into_register(&value);
            self.returned_value = Some(value);
            ReturnedValue::Register
        } else {
            ReturnedValue::Stack
        };

        JumpRecord::new(JumpRecordKind::Return(value), actions)
            .perform_actions(Self::DUMMY_ADDRESS, self);
    }

    fn return_jump_record_actions(&self) -> Vec<JumpRecordAction> {
        let mut actions = Vec::default();
        for (i, info) in self.jump_info.iter().enumerate().rev() {
            let count = self.jump_info_open_environment_count(i);
            actions.push(JumpRecordAction::PopEnvironments { count });

            if !info.in_finally()
                && let Some((finally_throw_flag, finally_throw_index)) = info.finally_throw
            {
                actions.push(JumpRecordAction::HandleFinally {
                    control: i as u32,
                    finally_throw_flag,
                    finally_throw_index,
                });
                actions.push(JumpRecordAction::Transfer { index: i as u32 });
            }

            if info.iterator_loop() {
                actions.push(JumpRecordAction::Transfer { index: i as u32 });
                actions.push(JumpRecordAction::CloseIterator {
                    r#async: info.for_await_of_loop(),
                });
            }
        }

        actions.reverse();
        actions
    }
}
