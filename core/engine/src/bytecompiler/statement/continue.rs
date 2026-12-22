use crate::bytecompiler::{
    ByteCompiler,
    jump_control::{JumpRecord, JumpRecordAction, JumpRecordKind},
};
use boa_ast::statement::Continue;
use boa_interner::Sym;

impl ByteCompiler<'_> {
    #[allow(clippy::unnecessary_wraps)]
    pub(crate) fn compile_continue(&mut self, node: Continue) {
        let actions = self.continue_jump_record_actions(node);

        JumpRecord::new(JumpRecordKind::Continue, actions)
            .perform_actions(Self::DUMMY_ADDRESS, self);
    }

    fn continue_jump_record_actions(&self, node: Continue) -> Vec<JumpRecordAction> {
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

            if info.is_loop()
                && node
                    .label()
                    .is_none_or(|label| self.loop_has_label(i, label))
            {
                actions.push(JumpRecordAction::Transfer { index: i as u32 });
                break;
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

    /// Whether `label` is in the [label set] of the loop at `index` in the jump control infos: a statement can have several
    /// labels, `a: b: while (…) continue a;`.
    ///
    /// [label set]: https://tc39.es/ecma262/#sec-runtime-semantics-labelledevaluation
    fn loop_has_label(&self, index: usize, label: Sym) -> bool {
        let label = Some(label);
        self.jump_info[index].label() == label
            || self.jump_info[..index]
                .iter()
                .rev()
                .take_while(|info| info.is_labelled())
                .any(|info| info.label() == label)
    }
}
