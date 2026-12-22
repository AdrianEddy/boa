use crate::{
    bytecompiler::{ByteCompiler, Register, ToJsString, jump_control::JumpControlInfoFlags},
    vm::{CallFrame, opcode::BindingOpcode},
};
use boa_ast::{
    declaration::Binding,
    statement::{Catch, Finally, Try},
};

enum TryVariant<'a> {
    Catch(&'a Catch),
    Finally((&'a Finally, Register, Register)),
    CatchFinally((&'a Catch, &'a Finally, Register, Register)),
}

impl TryVariant<'_> {
    fn finally_re_throw_register(&self) -> Option<(&Register, &Register)> {
        match self {
            TryVariant::Catch(_) => None,
            TryVariant::Finally((_, f, i)) | TryVariant::CatchFinally((_, _, f, i)) => Some((f, i)),
        }
    }
}

impl ByteCompiler<'_> {
    /// Compile try statement.
    pub(crate) fn compile_try(&mut self, t: &Try) {
        self.reset_completion_value();
        let variant = match (t.catch(), t.finally()) {
            (Some(catch), Some(finally)) => {
                let finally_re_throw = self.register_allocator.alloc();
                let finally_jump_index = self.register_allocator.alloc();

                self.bytecode.emit_store_true(finally_re_throw.variable());
                self.bytecode.emit_store_zero(finally_jump_index.variable());

                self.push_try_with_finally_control_info(&finally_re_throw, &finally_jump_index);
                TryVariant::CatchFinally((catch, finally, finally_re_throw, finally_jump_index))
            }
            (Some(catch), None) => TryVariant::Catch(catch),
            (None, Some(finally)) => {
                let finally_re_throw = self.register_allocator.alloc();
                let finally_jump_index = self.register_allocator.alloc();

                self.bytecode.emit_store_true(finally_re_throw.variable());
                self.bytecode.emit_store_zero(finally_jump_index.variable());

                self.push_try_with_finally_control_info(&finally_re_throw, &finally_jump_index);
                TryVariant::Finally((finally, finally_re_throw, finally_jump_index))
            }
            (None, None) => unreachable!("try statement must have either catch or finally"),
        };

        let try_handler = self.push_handler();

        // Compile try block
        self.compile_block(t.block());

        if let Some((finally_re_throw, _)) = variant.finally_re_throw_register() {
            self.bytecode.emit_store_false(finally_re_throw.variable());
        }

        let finally = self.jump();

        self.patch_handler(try_handler);

        match variant {
            TryVariant::Catch(c) => {
                let error = self.register_allocator.alloc();
                self.bytecode.emit_exception(error.variable());
                self.compile_catch_stmt(c, &error);
                self.register_allocator.dealloc(error);
                self.patch_jump(finally);
            }
            TryVariant::CatchFinally((c, f, finally_re_throw, finally_jump_index)) => {
                let catch_handler = self.push_handler();
                let error = self.register_allocator.alloc();
                self.bytecode.emit_exception(error.variable());
                self.compile_catch_stmt(c, &error);
                self.bytecode.emit_store_false(finally_re_throw.variable());

                let no_throw = self.jump();
                self.patch_handler(catch_handler);

                // What the `catch` block throws waits in a register: the `finally` block, or a function that it calls, may
                // throw and catch an error of its own meanwhile.
                let returned = self.take_exception(&error);
                self.bytecode.emit_store_true(finally_re_throw.variable());

                self.patch_jump(no_throw);
                self.patch_jump(finally);

                let finally_start = self.next_opcode_location();
                self.jump_info
                    .last_mut()
                    .expect("there should be a try block")
                    .flags |= JumpControlInfoFlags::IN_FINALLY;
                self.compile_finally_stmt(f);
                let do_not_throw_exit = self.jump_if_false(&finally_re_throw);
                self.throw_taken_exception(error, returned);
                self.patch_jump(do_not_throw_exit);
                self.pop_try_with_finally_control_info(finally_start);
                self.register_allocator.dealloc(finally_re_throw);
                self.register_allocator.dealloc(finally_jump_index);
            }
            TryVariant::Finally((f, finally_re_throw, finally_jump_index))
                if self.is_generator() =>
            {
                let error = self.register_allocator.alloc();
                let returned = self.take_exception(&error);

                // Should we rethrow the exception?
                self.bytecode.emit_store_true(finally_re_throw.variable());

                self.patch_jump(finally);

                let finally_start = self.next_opcode_location();
                self.jump_info
                    .last_mut()
                    .expect("there should be a try block")
                    .flags |= JumpControlInfoFlags::IN_FINALLY;
                self.compile_finally_stmt(f);
                let do_not_throw_exit = self.jump_if_false(&finally_re_throw);
                self.throw_taken_exception(error, returned);
                self.patch_jump(do_not_throw_exit);
                self.pop_try_with_finally_control_info(finally_start);
                self.register_allocator.dealloc(finally_re_throw);
                self.register_allocator.dealloc(finally_jump_index);
            }
            TryVariant::Finally((f, finally_re_throw, finally_jump_index)) => {
                let catch_handler = self.push_handler();
                let error = self.register_allocator.alloc();
                self.bytecode.emit_exception(error.variable());
                self.bytecode.emit_store_true(finally_re_throw.variable());

                let no_throw = self.jump();
                self.patch_handler(catch_handler);

                self.patch_jump(no_throw);
                self.patch_jump(finally);

                let finally_start = self.next_opcode_location();
                self.jump_info
                    .last_mut()
                    .expect("there should be a try block")
                    .flags |= JumpControlInfoFlags::IN_FINALLY;
                self.compile_finally_stmt(f);
                let do_not_throw_exit = self.jump_if_false(&finally_re_throw);
                self.bytecode.emit_throw(error.variable());
                self.register_allocator.dealloc(error);
                self.patch_jump(do_not_throw_exit);
                self.pop_try_with_finally_control_info(finally_start);
                self.register_allocator.dealloc(finally_re_throw);
                self.register_allocator.dealloc(finally_jump_index);
            }
        }
    }

    /// Takes the exception that led here into `error`.
    ///
    /// A generator can also be here because its `return()` was called, which has no exception: the register returned
    /// tells.
    pub(crate) fn take_exception(&mut self, error: &Register) -> Option<Register> {
        if !self.is_generator() {
            self.bytecode.emit_exception(error.variable());
            return None;
        }

        // Without an exception the `Exception` opcode goes on to the next handler, this one.
        let returned = self.register_allocator.alloc();
        let no_exception = self.push_handler();
        self.bytecode.emit_exception(error.variable());
        self.bytecode.emit_store_false(returned.variable());
        let taken = self.jump();
        self.patch_handler(no_exception);
        self.bytecode.emit_store_true(returned.variable());
        self.patch_jump(taken);
        Some(returned)
    }

    /// Throws the exception that [`Self::take_exception`] took, or goes on with the generator's `return()`.
    fn throw_taken_exception(&mut self, error: Register, returned: Option<Register>) {
        if let Some(returned) = returned {
            let goes_on = self.jump_if_true(&returned);
            self.bytecode.emit_throw(error.variable());
            self.patch_jump(goes_on);
            self.bytecode.emit_re_throw();
            self.register_allocator.dealloc(returned);
        } else {
            self.bytecode.emit_throw(error.variable());
        }
        self.register_allocator.dealloc(error);
    }

    pub(crate) fn compile_catch_stmt(&mut self, catch: &Catch, error: &Register) {
        let outer_scope = self.push_declarative_scope(Some(catch.scope()));

        if let Some(binding) = catch.parameter() {
            match binding {
                Binding::Identifier(ident) => {
                    let ident = ident.to_js_string(self.interner());
                    self.emit_binding(BindingOpcode::InitLexical, ident, error);
                }
                Binding::Pattern(pattern) => {
                    self.compile_declaration_pattern(pattern, BindingOpcode::InitLexical, error);
                }
            }
        }

        // What the `try` block's statements were worth is lost with its exception.
        self.reset_completion_value();
        self.compile_block(catch.block());

        self.pop_declarative_scope(outer_scope);
    }

    pub(crate) fn compile_finally_stmt(&mut self, finally: &Finally) {
        // The value of a generator's `return(value)` waits for the block in the return value slot, which every call,
        // `yield` and `await` of the block uses; a jump out of the block drops it.
        let returned = if self.is_generator() {
            let returned = self.register_allocator.alloc();
            self.bytecode
                .emit_set_register_from_accumulator(returned.variable());
            self.bytecode
                .emit_set_accumulator(CallFrame::undefined_register().variable());
            Some(returned)
        } else {
            None
        };

        // So does the value of a `return` that led here, unless the block has an ending of its own.
        let waiting = self.returned_value.take().map(|value| {
            let waiting = self.register_allocator.alloc();
            self.bytecode
                .emit_move(waiting.variable(), value.variable());
            self.returned_value = Some(value);
            waiting
        });

        if let Some(value) = self.completion_value.take() {
            // The block's own completion value counts only where a jump leaves the block.
            let before = self.register_allocator.alloc();
            self.bytecode.emit_move(before.variable(), value.variable());
            self.bytecode.emit_store_undefined(value.variable());
            self.completion_value = Some(value);

            self.compile_block(finally.block());

            if let Some(value) = &self.completion_value {
                self.bytecode.emit_move(value.variable(), before.variable());
            }
            self.register_allocator.dealloc(before);
        } else {
            self.compile_block(finally.block());
        }

        if let Some(waiting) = waiting {
            if let Some(value) = &self.returned_value {
                self.bytecode
                    .emit_move(value.variable(), waiting.variable());
            }
            self.register_allocator.dealloc(waiting);
        }

        if let Some(returned) = returned {
            self.bytecode.emit_set_accumulator(returned.variable());
            self.register_allocator.dealloc(returned);
        }
    }
}
