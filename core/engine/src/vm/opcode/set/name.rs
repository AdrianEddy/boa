use boa_ast::scope::{BindingLocator, BindingLocatorScope};

use crate::{
    Context, JsExpect, JsNativeError, JsResult, JsValue,
    environments::Environment,
    vm::opcode::{IndexOperand, Operation, RegisterOperand},
};

/// `SetConstantName` implements the Opcode Operation for `Opcode::SetConstantName`
///
/// Operation:
///  - Write to a name that is a constant, unless something else has the name at run time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SetConstantName;

impl SetConstantName {
    #[inline(always)]
    pub(crate) fn operation(
        (value, index, throws): (RegisterOperand, IndexOperand, IndexOperand),
        context: &mut Context,
    ) -> JsResult<()> {
        let code_block = context.vm.frame().code_block();
        let constant = code_block.bindings[usize::from(index)].clone();
        let strict = code_block.strict();
        let mut binding_locator = constant.clone();

        context.find_runtime_binding(&mut binding_locator)?;

        if binding_locator != constant {
            let value = context.vm.get_register(value.into()).clone();
            return assign(&binding_locator, value, strict, context);
        }
        if strict || u32::from(throws) != 0 {
            return Err(JsNativeError::typ()
                .with_message(format!(
                    "cannot mutate an immutable binding '{}'",
                    constant.name().to_std_string_escaped()
                ))
                .into());
        }
        Ok(())
    }
}

impl Operation for SetConstantName {
    const NAME: &'static str = "SetConstantName";
    const INSTRUCTION: &'static str = "INST - SetConstantName";
    const COST: u8 = 4;
}

/// `SetName` implements the Opcode Operation for `Opcode::SetName`
///
/// Operation:
///  - Find a binding on the environment chain and assign its value.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SetName;

impl SetName {
    #[inline(always)]
    pub(crate) fn operation(
        (value, index): (RegisterOperand, IndexOperand),
        context: &mut Context,
    ) -> JsResult<()> {
        let value = context.vm.get_register(value.into()).clone();
        let code_block = context.vm.frame().code_block();
        let mut binding_locator = code_block.bindings[usize::from(index)].clone();
        let strict = code_block.strict();

        context.find_runtime_binding(&mut binding_locator)?;

        assign(&binding_locator, value, strict, context)
    }
}

impl Operation for SetName {
    const NAME: &'static str = "SetName";
    const INSTRUCTION: &'static str = "INST - SetName";
    const COST: u8 = 4;
}

/// `SetNameByLocator` implements the Opcode Operation for `Opcode::SetNameByLocator`
///
/// Operation:
///  - Assigns a value to the binding pointed by the `current_binding` of the current frame.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SetNameByLocator;

impl SetNameByLocator {
    #[inline(always)]
    pub(crate) fn operation(value: RegisterOperand, context: &mut Context) -> JsResult<()> {
        let frame = context.vm.frame_mut();
        let strict = frame.code_block.strict();
        let mut binding_locator = frame
            .binding_stack
            .pop()
            .js_expect("locator should have been popped before")?;
        let value = context.vm.get_register(value.into()).clone();

        if context.is_deleted_binding(&binding_locator) {
            context.find_runtime_binding(&mut binding_locator)?;
        }

        assign(&binding_locator, value, strict, context)
    }
}

impl Operation for SetNameByLocator {
    const NAME: &'static str = "SetNameByLocator";
    const INSTRUCTION: &'static str = "INST - SetNameByLocator";
    const COST: u8 = 4;
}

/// `PopLocator` implements the Opcode Operation for `Opcode::PopLocator`
///
/// Operation:
///  - Removes the `current_binding` of the current frame without assigning a value to it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PopLocator;

impl PopLocator {
    #[inline(always)]
    pub(crate) fn operation((): (), context: &mut Context) {
        let locator = context.vm.frame_mut().binding_stack.pop();
        debug_assert!(locator.is_some(), "locator should have been pushed before");
    }
}

impl Operation for PopLocator {
    const NAME: &'static str = "PopLocator";
    const INSTRUCTION: &'static str = "INST - PopLocator";
    const COST: u8 = 1;
}

/// Assigns the value to the binding pointed by `locator`.
fn assign(
    locator: &BindingLocator,
    value: JsValue,
    strict: bool,
    context: &mut Context,
) -> JsResult<()> {
    if let BindingLocatorScope::Stack(index) = locator.scope() {
        match context.environment_expect(index) {
            Environment::Declarative(env) => {
                if env.get(locator.binding_index()).is_some() {
                    env.set(locator.binding_index(), value);
                    return Ok(());
                }
            }
            Environment::Object(object) => {
                if let Some(set_name) = object.vtable().__set_name__ {
                    let object = object.clone();
                    match set_name(&object, &locator.name().clone().into(), &value, context)? {
                        Some(false) if strict => {
                            let name = locator.name().to_std_string_escaped();
                            return Err(JsNativeError::typ()
                                .with_message(format!("cannot set non-writable property: {name}"))
                                .into());
                        }
                        Some(_) => return Ok(()),
                        None => {}
                    }
                }
            }
        }
    }

    verify_initialized(locator, context)?;
    context.set_binding(locator, value, strict)
}

/// Checks that the binding pointed by `locator` exists and is initialized.
fn verify_initialized(locator: &BindingLocator, context: &mut Context) -> JsResult<()> {
    if !context.is_initialized_binding(locator)? {
        let key = locator.name();
        let strict = context.vm.frame().code_block.strict();

        let message = match locator.scope() {
            BindingLocatorScope::GlobalObject if strict => Some(format!(
                "cannot assign to uninitialized global property `{}`",
                key.to_std_string_escaped()
            )),
            BindingLocatorScope::GlobalObject => None,
            BindingLocatorScope::GlobalDeclarative => Some(format!(
                "cannot assign to uninitialized binding `{}`",
                key.to_std_string_escaped()
            )),
            BindingLocatorScope::Stack(index) => match context.environment_expect(index) {
                Environment::Declarative(_) => Some(format!(
                    "cannot assign to uninitialized binding `{}`",
                    key.to_std_string_escaped()
                )),
                Environment::Object(_) if strict => Some(format!(
                    "cannot assign to uninitialized property `{}`",
                    key.to_std_string_escaped()
                )),
                Environment::Object(_) => None,
            },
        };

        if let Some(message) = message {
            return Err(JsNativeError::reference().with_message(message).into());
        }
    }

    Ok(())
}
