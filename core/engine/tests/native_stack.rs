//! `HostHooks::is_native_stack_low`: a host can end a recursion before it overflows the native stack.

use boa_engine::{
    Context, JsResult, JsValue, Module, NativeFunction, Script, Source,
    context::{ContextBuilder, HostHooks},
    error::{EngineError, RuntimeLimitError},
    js_string,
    module::SimpleModuleLoader,
};
use std::{cell::Cell, rc::Rc, thread};

/// A host whose native stack is low when a test says so.
#[derive(Default)]
struct Switch(Cell<bool>);

impl HostHooks for Switch {
    fn is_native_stack_low(&self) -> bool {
        self.0.get()
    }
}

/// Creates a context, in which `fill()` makes the native stack low, and its host.
fn switched() -> (Context, Rc<Switch>) {
    let host = Rc::new(Switch::default());
    let mut context = ContextBuilder::new()
        .host_hooks(host.clone())
        .build()
        .expect("a context");
    let fill = host.clone();
    // SAFETY: the closure captures nothing that the garbage collector traces.
    let fill = unsafe {
        NativeFunction::from_closure(move |_, _, _| {
            fill.0.set(true);
            Ok(JsValue::undefined())
        })
    };
    context
        .register_global_callable(js_string!("fill"), 0, fill)
        .expect("a fresh global");
    (context, host)
}

#[track_caller]
fn assert_refused(result: JsResult<JsValue>, name: &str) {
    let error = result.expect_err(name);
    assert!(
        matches!(
            error.as_engine(),
            Some(EngineError::RuntimeLimit(RuntimeLimitError::StackSize))
        ),
        "{name}: {error}"
    );
}

/// Each way from native code into the VM asks the host. A refusal runs none of the code, can't be
/// caught, and leaves nothing on the stacks of the VM.
#[test]
fn a_run_from_native_code_is_refused_on_a_low_stack() {
    let (context, host) = &mut switched();
    // A small value stack shows a leak of a few values per refusal.
    context.runtime_limits_mut().set_stack_size_limit(256);
    context
        .eval(Source::from_bytes(
            "var ran = 0;
             function f() { ran++; }
             function* generator() { ran++; }
             async function* asyncGenerator() { ran++; }
             var getter = { get x() { ran++; } };",
        ))
        .expect("the functions");

    for (name, prepare, enter) in [
        ("a call", "", "[1].map(f)"),
        ("a construction", "", "Reflect.construct(f, [])"),
        ("an accessor", "", "getter.x"),
        ("a direct eval", "", "eval('ran++')"),
        ("an indirect eval", "", "(0, eval)('ran++')"),
        ("a generator", "var g = generator()", "g.next()"),
        ("an async generator", "var g = asyncGenerator()", "g.next()"),
        ("a JSON text", "", "JSON.parse('1')"),
    ] {
        let source = format!(
            "{prepare}; fill(); try {{ {enter}; ran++; }} catch {{ ran++; }} finally {{ ran++; }}"
        );
        for _ in 0..100 {
            assert_refused(context.eval(Source::from_bytes(&source)), name);
            host.0.set(false);
        }
        let ran = context.eval(Source::from_bytes("[1, 2].map(x => x + ran).join()"));
        assert_eq!(ran.expect(name), js_string!("1,2").into(), "{name}");
    }

    let script = Script::parse(Source::from_bytes("ran++"), None, context).expect("a script");
    host.0.set(true);
    for _ in 0..100 {
        assert_refused(script.evaluate(context), "a script");
    }
    host.0.set(false);
    assert_eq!(script.evaluate(context).expect("a script"), 0.into());
}

/// The evaluation of a module asks the host too, whether the module waits for a promise or not.
#[test]
fn a_module_is_refused_on_a_low_stack() {
    let (context, host) = &mut switched();
    for source in ["globalThis.ran = 1", "globalThis.ran = 1; await null"] {
        let module = Module::parse(Source::from_bytes(source), None, context);
        let module = module.expect("a module");
        module.load(context);
        context.run_jobs().expect("the module's jobs");
        module.link(context).expect("a linked module");
        host.0.set(true);
        assert_refused(module.evaluate(context).map(Into::into), source);
        host.0.set(false);
        let ran = context.eval(Source::from_bytes("typeof ran"));
        assert_eq!(ran.expect("a type"), js_string!("undefined").into());
    }
}

/// The loader of a JSON module runs its text. The refusal isn't the cause of a `SyntaxError`.
#[test]
fn a_json_module_is_refused_on_a_low_stack() {
    let assets = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets");
    let host = Rc::new(Switch::default());
    let context = &mut ContextBuilder::new()
        .host_hooks(host.clone())
        .module_loader(Rc::new(
            SimpleModuleLoader::new(assets).expect("the folder"),
        ))
        .build()
        .expect("a context");
    let source = "import data from 'data.json' with { type: 'json' };";
    let module = Module::parse(Source::from_bytes(source), None, context);
    module.expect("a module").load(context);
    host.0.set(true);
    assert_refused(context.run_jobs().map(Into::into), source);
}

/// The stack can get low between an `await` and the job that goes on after it. The body ends there,
/// and the other jobs wait for the next run.
#[test]
fn a_job_is_refused_on_a_low_stack() {
    let (context, host) = &mut switched();
    let source = "var ran = 0; async function f() { await null; ran++; } f(); f(); f();";
    context.eval(Source::from_bytes(source)).expect("a script");
    host.0.set(true);
    assert_refused(context.run_jobs().map(Into::into), source);
    host.0.set(false);
    context.run_jobs().expect("the other two");
    let ran = context.eval(Source::from_bytes("ran"));
    assert_eq!(ran.expect("a number"), 2.into());
}

/// A host that measures the native stack of its thread.
struct Measured {
    base: usize,
}

const STACK: usize = 4 << 20;
const MARGIN: usize = 1 << 20;

/// The address of a value on the native stack.
fn stack_address() -> usize {
    let here = 0_u8;
    std::ptr::from_ref(std::hint::black_box(&here)).addr()
}

impl HostHooks for Measured {
    fn is_native_stack_low(&self) -> bool {
        self.base.abs_diff(stack_address()) > STACK - MARGIN
    }
}

/// Without the hook, each of these overflows the stack of its thread, which aborts the process:
/// no limit of the VM is in the way.
#[test]
fn a_recursion_through_native_code_ends_before_the_native_stack_does() {
    for (name, source) in [
        ("apply", "function f() { f.apply(); } f()"),
        ("a callback", "function f() { [1].map(f); } f()"),
        (
            "a construction",
            "function F() { Reflect.construct(F, []); } F()",
        ),
        ("an accessor", "var o = { get x() { return this.x; } }; o.x"),
        (
            "a proxy",
            "var p = new Proxy({}, { get() { return p.x; } }); p.x",
        ),
        ("eval", "function f() { eval('f()'); } f()"),
        (
            "a generator",
            "function* g() { for (const x of g()); } [...g()]",
        ),
        ("a reviver", "function f() { JSON.parse('1', f); } f()"),
    ] {
        let recursion = move || {
            let base = stack_address();
            let context = &mut ContextBuilder::new()
                .host_hooks(Rc::new(Measured { base }))
                .build()
                .expect("a context");
            let limits = context.runtime_limits_mut();
            limits.set_recursion_limit(usize::MAX);
            limits.set_stack_size_limit(usize::MAX);
            assert_refused(context.eval(Source::from_bytes(source)), name);
            let sum = context.eval(Source::from_bytes("[1, 2].map(x => x + 1).join()"));
            assert_eq!(sum.expect(name), js_string!("2,3").into(), "{name}");
        };
        let thread = thread::Builder::new().stack_size(STACK).spawn(recursion);
        thread.expect("a thread").join().expect(name);
    }
}
