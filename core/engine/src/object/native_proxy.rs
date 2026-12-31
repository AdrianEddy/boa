//! Proxies whose traps are functions of the host.
//!
//! The traps of a script's `Proxy` are properties of its handler. Each operation looks one up, calls it as a function, and gives
//! it the property's key as a value. For a host's own proxy no script can see or change any of this, so its traps are a table of
//! Rust functions, [`NativeProxyTraps`], which are called as they are. [`JsProxy::native`][super::builtins::JsProxy::native]
//! makes such a proxy.

use super::{
    JsObject, JsPrototype,
    internal_methods::{
        CallValue, InternalMethodCallContext, InternalMethodPropertyContext, InternalObjectMethods,
        ORDINARY_INTERNAL_METHODS,
    },
    read_for_change::ReadForChange,
    shape::slot::SlotAttributes,
};
use crate::{
    Context, JsExpect, JsResult, JsValue,
    builtins::proxy::{
        Proxy, check_define_own_property, check_delete, check_get, check_has_property,
        check_own_property, check_own_property_keys, check_prevent_extensions, check_set,
        check_set_prototype_of, nested,
    },
    js_string,
    property::{PropertyDescriptor, PropertyKey},
    vm::source_info::NativeSourceInfo,
};

/// The two objects of a native proxy, as its traps get them.
#[derive(Debug, Clone, Copy)]
pub struct ProxyParts<'a> {
    /// The proxy's target.
    pub target: &'a JsObject,

    /// The object that the host has given the proxy for its traps, or the target if it gave none.
    ///
    /// The internal methods of an object come from the type of its data, so a target that has to be an array, for example, can't
    /// carry data of the host. This object can. No script can reach it by the proxy.
    pub state: &'a JsObject,
}

/// The traps of a native proxy: Rust functions that answer for it.
///
/// They stand for the traps of a handler, and what an operation of the proxy means to a script is the same with both:
///
/// - Without a trap the target answers. This is also so for the operations that have no field here.
/// - The answer of a trap has to agree with the target where the target is fixed, or the operation throws a `TypeError`: a
///   property that isn't configurable can't be left out, for instance.
/// - In the `stack` of an error a trap is a native function without a name.
///
/// A trap runs in the realm of the running code. Before each operation the engine looks whether there is room for native code
/// that is nested once more, as it does for a script's `Proxy`. So a chain of proxies that has no end can't overflow the native
/// stack.
///
/// # Examples
///
/// ```
/// use boa_engine::{
///     Context, JsObject, JsResult, JsValue, Source, js_string,
///     object::{NativeProxyTraps, ProxyParts, builtins::JsProxy},
///     property::{Attribute, PropertyKey},
/// };
///
/// /// The squares: `squares[5]` is 25.
/// static SQUARES: NativeProxyTraps = NativeProxyTraps {
///     get: Some(square),
///     ..NativeProxyTraps::NONE
/// };
///
/// fn square(proxy: ProxyParts<'_>, key: &PropertyKey, _: &JsValue, context: &mut Context) -> JsResult<JsValue> {
///     match key {
///         PropertyKey::Index(index) => Ok(f64::from(index.get()).powi(2).into()),
///         _ => proxy.target.get(key.clone(), context),
///     }
/// }
///
/// let context = &mut Context::default();
/// let target = JsObject::with_object_proto(context.intrinsics());
/// let squares = JsProxy::native(target, None, &SQUARES, context);
/// context.register_global_property(js_string!("squares"), squares, Attribute::all())?;
///
/// assert_eq!(context.eval(Source::from_bytes("squares[5]"))?, JsValue::new(25));
/// # Ok::<(), boa_engine::JsError>(())
/// ```
#[derive(Debug, Clone, Copy)]
#[allow(clippy::type_complexity)]
pub struct NativeProxyTraps {
    /// `[[Get]]`: the value of a property, for this receiver.
    pub get: Option<fn(ProxyParts<'_>, &PropertyKey, &JsValue, &mut Context) -> JsResult<JsValue>>,

    /// `[[Get]]` for a read [whose value is about to be changed][ReadForChange]. Without it `get` is asked.
    pub get_for_change: Option<
        fn(
            ProxyParts<'_>,
            &PropertyKey,
            &JsValue,
            ReadForChange,
            &mut Context,
        ) -> JsResult<JsValue>,
    >,

    /// `[[Set]]`: writes the value to a property, for this receiver, which comes last. `false` refuses the write.
    pub set: Option<
        fn(ProxyParts<'_>, &PropertyKey, &JsValue, &JsValue, &mut Context) -> JsResult<bool>,
    >,

    /// `[[HasProperty]]`: whether there is a property of this name, also an inherited one.
    pub has: Option<fn(ProxyParts<'_>, &PropertyKey, &mut Context) -> JsResult<bool>>,

    /// `[[Delete]]`: takes a property away. `false` refuses.
    pub delete: Option<fn(ProxyParts<'_>, &PropertyKey, &mut Context) -> JsResult<bool>>,

    /// `[[OwnPropertyKeys]]`: the keys of the own properties, each once. A key is made by [`PropertyKey`]'s conversions, which tell
    /// an array index from another name: `PropertyKey::String` with the text `0` isn't the key of `object[0]`.
    pub own_keys: Option<fn(ProxyParts<'_>, &mut Context) -> JsResult<Vec<PropertyKey>>>,

    /// `[[GetOwnProperty]]`: describes an own property. A field that the descriptor doesn't have gets its default. An accessor is a
    /// function or `undefined`.
    pub get_own_property: Option<
        fn(ProxyParts<'_>, &PropertyKey, &mut Context) -> JsResult<Option<PropertyDescriptor>>,
    >,

    /// `[[DefineOwnProperty]]`: makes or changes an own property. `false` refuses.
    pub define_own_property: Option<
        fn(ProxyParts<'_>, &PropertyKey, &PropertyDescriptor, &mut Context) -> JsResult<bool>,
    >,

    /// `[[PreventExtensions]]`: closes the object for new properties. `false` refuses.
    pub prevent_extensions: Option<fn(ProxyParts<'_>, &mut Context) -> JsResult<bool>>,

    /// `[[SetPrototypeOf]]`: gives the object another prototype. `false` refuses.
    pub set_prototype_of:
        Option<fn(ProxyParts<'_>, Option<&JsObject>, &mut Context) -> JsResult<bool>>,
}

impl NativeProxyTraps {
    /// No trap at all. A table that has only some starts from it.
    pub const NONE: Self = Self {
        get: None,
        get_for_change: None,
        set: None,
        has: None,
        delete: None,
        own_keys: None,
        get_own_property: None,
        define_own_property: None,
        prevent_extensions: None,
        set_prototype_of: None,
    };
}

/// The internal methods of a native proxy over this target.
pub(crate) fn native_proxy_methods(target: &JsObject) -> &'static InternalObjectMethods {
    static BASIC: InternalObjectMethods = InternalObjectMethods {
        __get_prototype_of__: Some(nested!(native_proxy_get_prototype_of())),
        __set_prototype_of__: nested!(native_proxy_set_prototype_of(prototype)),
        __is_extensible__: nested!(native_proxy_is_extensible()),
        __prevent_extensions__: nested!(native_proxy_prevent_extensions()),
        __get_own_property__: nested!(native_proxy_get_own_property(key)),
        __define_own_property__: nested!(native_proxy_define_own_property(key, descriptor)),
        __has_property__: nested!(native_proxy_has_property(key)),
        __try_get__: nested!(native_proxy_try_get(key, receiver)),
        __get__: nested!(native_proxy_get(key, receiver)),
        __set__: nested!(native_proxy_set(key, value, receiver)),
        __delete__: nested!(native_proxy_delete(key)),
        __own_property_keys__: nested!(native_proxy_own_property_keys()),
        ordinary_named_get: false,
        ordinary_named_set: false,
        answers_for_itself: true,
        ..ORDINARY_INTERNAL_METHODS
    };

    static CALLABLE: InternalObjectMethods = InternalObjectMethods {
        __call__: Some(native_proxy_call),
        ..BASIC
    };

    static CONSTRUCTOR: InternalObjectMethods = InternalObjectMethods {
        __call__: Some(native_proxy_call),
        __construct__: Some(native_proxy_construct),
        ..BASIC
    };

    if target.is_constructor() {
        &CONSTRUCTOR
    } else if target.is_callable() {
        &CALLABLE
    } else {
        &BASIC
    }
}

/// What a native proxy answers with: its target, its state and its traps.
struct Native {
    target: JsObject,
    state: JsObject,
    traps: &'static NativeProxyTraps,
}

impl Native {
    /// Takes them from the proxy. Nothing of it stays borrowed.
    fn of(obj: &JsObject) -> JsResult<Self> {
        let proxy = obj
            .downcast_ref::<Proxy>()
            .js_expect("the internal methods of a native proxy are those of a proxy")?;
        let (target, state) = proxy.try_data()?;
        let traps = proxy
            .native_traps()
            .js_expect("a proxy with these internal methods has native traps")?;
        Ok(Self {
            target,
            state,
            traps,
        })
    }

    fn parts(&self) -> ProxyParts<'_> {
        ProxyParts {
            target: &self.target,
            state: &self.state,
        }
    }
}

/// Calls a trap. The `stack` of an error that is made meanwhile shows it like the call of a handler's native function.
fn ask<T>(context: &mut Context, trap: impl FnOnce(&mut Context) -> JsResult<T>) -> JsResult<T> {
    let pc = context.vm.frame().pc;
    context
        .vm
        .shadow_stack
        .push_native(pc, js_string!(), NativeSourceInfo::caller());
    let answer = trap(context);
    context.vm.shadow_stack.pop();
    answer.map_err(|error| error.inject_realm(context.realm().clone()))
}

fn native_proxy_get_prototype_of(obj: &JsObject, context: &mut Context) -> JsResult<JsPrototype> {
    Native::of(obj)?.target.__get_prototype_of__(context)
}

fn native_proxy_set_prototype_of(
    obj: &JsObject,
    prototype: JsPrototype,
    context: &mut Context,
) -> JsResult<bool> {
    let native = Native::of(obj)?;
    let Some(trap) = native.traps.set_prototype_of else {
        return native.target.__set_prototype_of__(prototype, context);
    };
    if !ask(context, |context| {
        trap(native.parts(), prototype.as_ref(), context)
    })? {
        return Ok(false);
    }
    check_set_prototype_of(&native.target, &prototype, context)
}

fn native_proxy_is_extensible(obj: &JsObject, context: &mut Context) -> JsResult<bool> {
    Native::of(obj)?.target.is_extensible(context)
}

fn native_proxy_prevent_extensions(obj: &JsObject, context: &mut Context) -> JsResult<bool> {
    let native = Native::of(obj)?;
    let Some(trap) = native.traps.prevent_extensions else {
        return native.target.__prevent_extensions__(context);
    };
    let answer = ask(context, |context| trap(native.parts(), context))?;
    check_prevent_extensions(&native.target, answer, context)
}

fn native_proxy_get_own_property(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<Option<PropertyDescriptor>> {
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;

    let native = Native::of(obj)?;
    let Some(trap) = native.traps.get_own_property else {
        return native.target.__get_own_property__(key, context);
    };
    let answer = ask(context, |context| trap(native.parts(), key, context))?;
    debug_assert!(
        answer.iter().all(|descriptor| {
            [descriptor.get(), descriptor.set()]
                .into_iter()
                .flatten()
                .all(|accessor| accessor.is_undefined() || accessor.is_callable())
        }),
        "an accessor is a function or `undefined`"
    );
    check_own_property(
        &native.target,
        key,
        answer,
        |descriptor, _| Ok(descriptor),
        context,
    )
}

fn native_proxy_define_own_property(
    obj: &JsObject,
    key: &PropertyKey,
    descriptor: PropertyDescriptor,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;

    let native = Native::of(obj)?;
    let Some(trap) = native.traps.define_own_property else {
        return native
            .target
            .__define_own_property__(key, descriptor, context);
    };
    if !ask(context, |context| {
        trap(native.parts(), key, &descriptor, context)
    })? {
        return Ok(false);
    }
    check_define_own_property(&native.target, key, &descriptor, context)
}

fn native_proxy_has_property(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;

    let native = Native::of(obj)?;
    let Some(trap) = native.traps.has else {
        return native.target.__has_property__(key, context);
    };
    let answer = ask(context, |context| trap(native.parts(), key, context))?;
    check_has_property(&native.target, key, answer, context)
}

fn native_proxy_try_get(
    obj: &JsObject,
    key: &PropertyKey,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<Option<JsValue>> {
    if native_proxy_has_property(obj, key, context)? {
        native_proxy_get(obj, key, receiver, context).map(Some)
    } else {
        Ok(None)
    }
}

fn native_proxy_get(
    obj: &JsObject,
    key: &PropertyKey,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<JsValue> {
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;

    let native = Native::of(obj)?;
    let answer = if let Some(change) = context.change()
        && let Some(trap) = native.traps.get_for_change
    {
        ask(context, |context| {
            trap(native.parts(), key, &receiver, change, context)
        })?
    } else if let Some(trap) = native.traps.get {
        ask(context, |context| {
            trap(native.parts(), key, &receiver, context)
        })?
    } else {
        return native.target.__get__(key, receiver, context);
    };
    check_get(&native.target, key, answer, context)
}

fn native_proxy_set(
    obj: &JsObject,
    key: PropertyKey,
    value: JsValue,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;

    let native = Native::of(obj)?;
    let Some(trap) = native.traps.set else {
        return native.target.__set__(key, value, receiver, context);
    };
    if !ask(context, |context| {
        trap(native.parts(), &key, &value, &receiver, context)
    })? {
        return Ok(false);
    }
    check_set(&native.target, &key, &value, context)
}

fn native_proxy_delete(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    let native = Native::of(obj)?;
    let Some(trap) = native.traps.delete else {
        return native.target.__delete__(key, context);
    };
    if !ask(context, |context| trap(native.parts(), key, context))? {
        return Ok(false);
    }
    check_delete(&native.target, key, context)
}

fn native_proxy_own_property_keys(
    obj: &JsObject,
    context: &mut Context,
) -> JsResult<Vec<PropertyKey>> {
    let native = Native::of(obj)?;
    let Some(trap) = native.traps.own_keys else {
        return native.target.__own_property_keys__(context);
    };
    let answer = ask(context, |context| trap(native.parts(), context))?;
    debug_assert!(
        answer.iter().all(|key| match key {
            PropertyKey::String(name) => PropertyKey::from(name.clone()) == *key,
            _ => true,
        }),
        "a key that is an array index is a `PropertyKey::Index`"
    );
    check_own_property_keys(&native.target, answer, context)
}

fn native_proxy_call(
    obj: &JsObject,
    argument_count: usize,
    _: &mut InternalMethodCallContext<'_>,
) -> JsResult<CallValue> {
    Ok(Native::of(obj)?.target.__call__(argument_count))
}

fn native_proxy_construct(
    obj: &JsObject,
    argument_count: usize,
    _: &mut InternalMethodCallContext<'_>,
) -> JsResult<CallValue> {
    Ok(Native::of(obj)?.target.__construct__(argument_count))
}

#[cfg(test)]
mod tests;
