use crate::bytecompiler::ByteCompiler;
use boa_ast::statement::If;

impl ByteCompiler<'_> {
    pub(crate) fn compile_if(&mut self, node: &If) {
        self.reset_completion_value();
        self.compile_if_else(
            node.cond(),
            |compiler| {
                compiler.compile_stmt(node.body());
            },
            |compiler| {
                if let Some(else_body) = node.else_node() {
                    compiler.compile_stmt(else_body);
                }
            },
        );
    }
}
