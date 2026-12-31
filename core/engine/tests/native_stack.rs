//! `HostHooks::is_native_stack_low`: a host can end a recursion before it overflows the native stack,
//! with an error that ECMAScript code can catch or not (`HostHooks::is_runtime_limit_catchable`).

use boa_engine::{
    Context, JsResult, JsValue, Module, NativeFunction, Script, Source,
    builtins::promise::PromiseState,
    context::{ContextBuilder, HostHooks},
    error::{EngineError, RuntimeLimitError},
    js_string,
    module::{MapModuleLoader, SimpleModuleLoader},
    object::builtins::JsPromise,
};
use std::{cell::Cell, rc::Rc, thread};

/// A host whose native stack is low when a test says so.
#[derive(Default)]
struct Switch {
    low: Cell<bool>,
    catchable: bool,
}

impl HostHooks for Switch {
    fn is_native_stack_low(&self) -> bool {
        self.low.get()
    }

    fn is_runtime_limit_catchable(&self, limit: RuntimeLimitError, _: &mut Context) -> bool {
        assert_eq!(limit, RuntimeLimitError::StackSize);
        self.catchable
    }
}

/// Creates a context, in which `fill()` makes the native stack low, and its host.
fn switched(catchable: bool) -> (Context, Rc<Switch>) {
    let (context, host, _) = switched_with_loader(catchable);
    (context, host)
}

fn switched_with_loader(catchable: bool) -> (Context, Rc<Switch>, Rc<MapModuleLoader>) {
    let host = Rc::new(Switch {
        low: Cell::new(false),
        catchable,
    });
    let loader = Rc::new(MapModuleLoader::new());
    let mut context = ContextBuilder::new()
        .host_hooks(host.clone())
        .module_loader(loader.clone())
        .build()
        .expect("a context");
    let fill = host.clone();
    // SAFETY: the closure captures nothing that the garbage collector traces.
    let fill = unsafe {
        NativeFunction::from_closure(move |_, _, _| {
            fill.low.set(true);
            Ok(JsValue::undefined())
        })
    };
    context
        .register_global_callable(js_string!("fill"), 0, fill)
        .expect("a fresh global");
    (context, host, loader)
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

/// The ways from native code into the VM: a name, what has to be there, and the code that enters.
const ENTRIES: [(&str, &str, &str); 8] = [
    ("a call", "", "[1].map(f)"),
    ("a construction", "", "Reflect.construct(f, [])"),
    ("an accessor", "", "getter.x"),
    ("a direct eval", "", "eval('ran++')"),
    ("an indirect eval", "", "(0, eval)('ran++')"),
    ("a generator", "var g = generator()", "g.next()"),
    ("an async generator", "var g = asyncGenerator()", "g.next()"),
    ("a JSON text", "", "JSON.parse('1')"),
];

/// A context in which the code of each of [`ENTRIES`] counts its runs, and its host.
fn with_entries(catchable: bool) -> (Context, Rc<Switch>) {
    let (mut context, host) = switched(catchable);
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
    (context, host)
}

/// Each way from native code into the VM asks the host. A refusal runs none of the code, can't be
/// caught if the host says so, and leaves nothing on the stacks of the VM.
#[test]
fn a_run_from_native_code_is_refused_on_a_low_stack() {
    let (context, host) = &mut with_entries(false);
    for (name, prepare, enter) in ENTRIES {
        let source = format!(
            "{prepare}; fill(); try {{ {enter}; ran++; }} catch {{ ran++; }} finally {{ ran++; }}"
        );
        for _ in 0..100 {
            assert_refused(context.eval(Source::from_bytes(&source)), name);
            host.low.set(false);
        }
        let ran = context.eval(Source::from_bytes("[1, 2].map(x => x + ran).join()"));
        assert_eq!(ran.expect(name), js_string!("1,2").into(), "{name}");
    }

    let script = Script::parse(Source::from_bytes("ran++"), None, context).expect("a script");
    host.low.set(true);
    for _ in 0..100 {
        assert_refused(script.evaluate(context), "a script");
    }
    host.low.set(false);
    assert_eq!(script.evaluate(context).expect("a script"), 0.into());
}

/// If the host says that it can be caught, it is an exception of the code that enters, and still none
/// of the code that was refused, which could have a handler of its own.
#[test]
fn a_refusal_can_be_caught() {
    let (context, host) = &mut with_entries(true);
    let source = "function* generator() { try { yield; } catch { ran++; } finally { ran++; } }
        async function* asyncGenerator() { try { ran++; } catch { ran++; } }
        function f() { try { ran++; } catch { ran++; } finally { ran++; } }";
    context
        .eval(Source::from_bytes(source))
        .expect("the functions");
    for (name, prepare, enter) in ENTRIES {
        let source = format!(
            "var caught = [], ran = 0; {prepare}; fill();
             try {{
                 var result = {enter};
                 // An async generator has a promise for it.
                 if (result instanceof Promise) result.catch(e => {{ caught.push(e.name); }});
             }} catch (e) {{ caught.push(e.name); }}
             finally {{ caught.push('finally'); }}"
        );
        for _ in 0..100 {
            context.eval(Source::from_bytes(&source)).expect(name);
            host.low.set(false);
            context.run_jobs().expect(name);
            let caught = context.eval(Source::from_bytes("caught.sort().join() + ran"));
            let expected = js_string!("RangeError,finally0");
            assert_eq!(caught.expect(name), expected.into(), "{name}");
        }
    }

    // A generator that has begun is closed, without its `finally` block.
    let source = "var g = generator(); g.next(); fill();
        try { g.next(); } catch (e) { [e.name, g.next().done, ran].join(); }";
    let closed = context.eval(Source::from_bytes(source));
    assert_eq!(
        closed.expect("a closed generator"),
        js_string!("RangeError,true,0").into()
    );
}

/// The reason why the promise that `result` holds was rejected, as a text.
#[track_caller]
fn rejection(result: JsResult<JsPromise>, name: &str, context: &mut Context) -> String {
    let PromiseState::Rejected(reason) = result.expect(name).state() else {
        panic!("{name}: not rejected");
    };
    let reason = reason.to_string(context).expect(name);
    reason.to_std_string_escaped()
}

const RANGE_ERROR: &str = "RangeError: Maximum call stack size exceeded.";

/// The evaluation of a module asks the host too, whether the module waits for a promise or not.
#[test]
fn a_module_is_refused_on_a_low_stack() {
    let (context, host) = &mut switched(false);
    for source in ["globalThis.ran = 1", "globalThis.ran = 1; await null"] {
        let module = Module::parse(Source::from_bytes(source), None, context);
        let module = module.expect("a module");
        module.load(context);
        context.run_jobs().expect("the module's jobs");
        module.link(context).expect("a linked module");
        host.low.set(true);
        assert_refused(module.evaluate(context).map(Into::into), source);
        host.low.set(false);
        let ran = context.eval(Source::from_bytes("typeof ran"));
        assert_eq!(ran.expect("a type"), js_string!("undefined").into());
    }
}

/// Where the error is an exception, the module that is refused rejects its promise, and so does the
/// one that imports it. The module can also be refused in a job, after a dependency that has waited.
#[test]
fn a_refused_module_rejects_its_promise() {
    for source in ["globalThis.ran = 1", "globalThis.ran = 1; await null"] {
        for waits in [false, true] {
            let (context, host, loader) = &mut switched_with_loader(true);
            let first = if waits { "await null; fill();" } else { "" };
            let mut importer = None;
            for (name, source) in [
                ("first", first.to_owned()),
                ("refused", format!("import 'first'; {source}")),
                (
                    "importer",
                    "import 'refused'; globalThis.ran = 1".to_owned(),
                ),
            ] {
                let module = Module::parse(Source::from_bytes(&source), None, context);
                let module = module.expect("a module");
                loader.insert(name, module.clone());
                importer = Some(module);
            }
            let importer = importer.expect("the last one");
            importer.load(context);
            context.run_jobs().expect("the module's jobs");
            importer.link(context).expect("a linked module");
            host.low.set(!waits);
            let promise = importer.evaluate(context);
            context.run_jobs().expect("the module's jobs");
            host.low.set(false);
            assert_eq!(rejection(promise, source, context), RANGE_ERROR);
            let ran = context.eval(Source::from_bytes("typeof ran"));
            assert_eq!(ran.expect("a type"), js_string!("undefined").into());
        }
    }
}

/// The loader of a JSON module runs its text. The refusal isn't the cause of a `SyntaxError`.
#[test]
fn a_json_module_is_refused_on_a_low_stack() {
    for catchable in [false, true] {
        let assets = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets");
        let host = Rc::new(Switch {
            low: Cell::new(false),
            catchable,
        });
        let context = &mut ContextBuilder::new()
            .host_hooks(host.clone())
            .module_loader(Rc::new(
                SimpleModuleLoader::new(assets).expect("the folder"),
            ))
            .build()
            .expect("a context");
        let source = "import data from 'data.json' with { type: 'json' };";
        let module = Module::parse(Source::from_bytes(source), None, context);
        let loading = module.expect("a module").load(context);
        host.low.set(true);
        let result = context.run_jobs();
        host.low.set(false);
        if catchable {
            result.expect("the jobs");
            assert_eq!(rejection(Ok(loading), source, context), RANGE_ERROR);
        } else {
            assert_refused(result.map(Into::into), source);
        }
    }
}

/// The stack can get low between an `await` and the job that goes on after it. The body ends there,
/// and the other jobs wait for the next run.
#[test]
fn a_job_is_refused_on_a_low_stack() {
    let (context, host) = &mut switched(false);
    let source = "var ran = 0; async function f() { await null; ran++; } f(); f(); f();";
    context.eval(Source::from_bytes(source)).expect("a script");
    host.low.set(true);
    assert_refused(context.run_jobs().map(Into::into), source);
    host.low.set(false);
    context.run_jobs().expect("the other two");
    let ran = context.eval(Source::from_bytes("ran"));
    assert_eq!(ran.expect("a number"), 2.into());
}

/// Where the error is an exception, it rejects the promise of the body that was to go on, and the
/// requests of an async generator are answered. None of the body's own handlers run.
#[test]
fn a_refused_job_rejects_the_promise_of_its_body() {
    let (context, host) = &mut switched(true);
    let source = "var ran = 0;
        async function f() { try { await null; ran++; } catch { ran++; } finally { ran++; } }
        async function* g() { try { await null; ran++; } catch { ran++; } finally { ran++; } }
        var i = g(), promises = [f(), i.next(), i.next(), f()];";
    context
        .eval(Source::from_bytes(source))
        .expect("the promises");
    host.low.set(true);
    context.run_jobs().expect("the bodies");
    host.low.set(false);
    let source = "var log = [];
        for (const promise of [...promises, i.next()])
            promise.then(result => log.push(result.done), e => log.push(e.name));";
    context.eval(Source::from_bytes(source)).expect("a loop");
    context.run_jobs().expect("the answers");
    let log = context.eval(Source::from_bytes("log.concat(ran).join()"));
    let expected = js_string!("RangeError,RangeError,true,RangeError,true,0");
    assert_eq!(log.expect("a text"), expected.into());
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
        (
            "a native accessor",
            "var o = {}; Object.defineProperty(o, 'x', { get: Reflect.get.bind(null, o, 'x') }); o.x",
        ),
        (
            "a proxy's handler",
            "var h = {}, p = new Proxy({}, h); Object.setPrototypeOf(h, p); p.x",
        ),
        (
            "JSON",
            "function more() { return { get a() { return more(); } }; } JSON.stringify(more())",
        ),
    ] {
        let recursion = move || {
            let base = stack_address();
            let context = &mut ContextBuilder::new()
                .host_hooks(Rc::new(Measured { base }))
                .build()
                .expect("a context");
            let limits = context.runtime_limits_mut();
            limits.set_recursion_limit(usize::MAX);
            limits.set_native_recursion_limit(usize::MAX);
            limits.set_stack_size_limit(usize::MAX);
            let error = context.eval(Source::from_bytes(source)).expect_err(name);
            assert_eq!(error.runtime_limit(), Some(RuntimeLimitError::StackSize));
            let caught = format!("try {{ {source} }} catch (e) {{ e.name; }}");
            let caught = context.eval(Source::from_bytes(&caught));
            assert_eq!(caught.expect(name), js_string!("RangeError").into());
            let sum = context.eval(Source::from_bytes("[1, 2].map(x => x + 1).join()"));
            assert_eq!(sum.expect(name), js_string!("2,3").into(), "{name}");
        };
        let thread = thread::Builder::new().stack_size(STACK).spawn(recursion);
        thread.expect("a thread").join().expect(name);
    }
}
