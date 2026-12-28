//! Objects whose native data says at each question which properties there are.
//!
//! The names of [`NativeProperties`][super::NativeProperties] are fixed for all objects of a template, and the inline caches rely
//! on that. A row of a table has the names that its data has, which differ from the next row's and come and go, and the names of a
//! scope can't be listed at all. [`DynamicProperties`] is for such types: nothing is remembered, the type is asked each time.

use std::{fmt, marker::PhantomData};

use boa_gc::{Finalize, Trace};
use rustc_hash::FxHashSet;
use thin_vec::ThinVec;

use super::{
    IndexedProperties, JsObject, JsPrototype, NativeObject, Object, ObjectData, PropertyMap,
    ReadForChange,
    internal_methods::{
        InternalMethodPropertyContext, InternalObjectMethods, NameInScope,
        ORDINARY_INTERNAL_METHODS,
        immutable_prototype::immutable_prototype_exotic_set_prototype_of,
        is_compatible_property_descriptor, ordinary_define_own_property, ordinary_delete,
        ordinary_get, ordinary_get_own_property, ordinary_has_property, ordinary_own_property_keys,
        ordinary_set, ordinary_set_with_own_descriptor, ordinary_try_get,
    },
    native_properties::{asked_attributes, describe, typed},
    shape::{SharedShape, slot::SlotAttributes},
};
use crate::{
    Context, JsResult, JsString, JsValue,
    property::{Attribute, PropertyDescriptor, PropertyKey},
};

/// A native data type that answers for all properties of its object but the symbols.
///
/// To a script they are own data properties. The object stores none of them, so each question of a script is asked of the type:
/// first [`find`][Self::find], then what is wanted of the property that it has found. All that a script can see follows from these
/// functions, a descriptor and the answers of `Reflect` included. Symbols are ordinary properties of the object, and the type is
/// never asked about them.
///
/// An object that inherits from such an object writes through to it, as through an inherited setter. Nobody can promise that the
/// names of such an object stay as they are, so it can't be made non-extensible: `Object.preventExtensions`, `Object.seal` and
/// `Object.freeze` throw.
///
/// `found` is handed to one function and gone then. A value that is read, converted or found can run a script, after which the
/// property may be another one or none, or have other attributes. So whoever needs it again has to ask [`find`][Self::find] and
/// [`attributes`][Self::attributes] again. For the same reason nothing of the object may be borrowed while a context is used.
///
/// [`JsValue::to_json`] and [`JsValue::display`] look at what the object stores, so they leave these properties out. No host may
/// give such an object a property with a string for its key by [`JsObject::insert_property`].
///
/// Objects are made by a [`DynamicObjectTemplate`].
///
/// # Examples
///
/// ```
/// use std::collections::BTreeMap;
/// use boa_engine::{
///     Context, Finalize, JsData, JsObject, JsResult, JsString, JsValue, Source, Trace, js_string,
///     object::{DynamicObjectTemplate, DynamicProperties}, property::{Attribute, PropertyKey},
/// };
///
/// /// Counters with names. A script makes one by writing it. An array index isn't a name for a counter.
/// #[derive(Trace, Finalize, JsData)]
/// struct Counters(BTreeMap<JsString, u32>);
///
/// impl DynamicProperties for Counters {
///     type Found = JsString;
///
///     fn find(object: &JsObject<Self>, key: &PropertyKey, _: &mut Context) -> JsResult<Option<JsString>> {
///         let PropertyKey::String(name) = key else { return Ok(None) };
///         Ok(object.borrow().data().0.contains_key(name).then(|| name.clone()))
///     }
///
///     fn get(object: &JsObject<Self>, _: &PropertyKey, name: JsString, _: &mut Context) -> JsResult<JsValue> {
///         Ok(object.borrow().data().0[&name].into())
///     }
///
///     fn set(object: &JsObject<Self>, _: &PropertyKey, name: JsString, value: JsValue, context: &mut Context) -> JsResult<bool> {
///         // The conversion can run a script, so nothing is borrowed meanwhile, and the counter may be gone behind it.
///         let count = value.to_u32(context)?;
///         if let Some(counter) = object.borrow_mut().data_mut().0.get_mut(&name) {
///             *counter = count;
///         }
///         Ok(true)
///     }
///
///     fn add(object: &JsObject<Self>, key: &PropertyKey, value: JsValue, context: &mut Context) -> JsResult<bool> {
///         let PropertyKey::String(name) = key else { return Ok(false) };
///         let count = value.to_u32(context)?;
///         object.borrow_mut().data_mut().0.insert(name.clone(), count);
///         Ok(true)
///     }
///
///     fn delete(object: &JsObject<Self>, _: &PropertyKey, name: JsString, _: &mut Context) -> JsResult<bool> {
///         object.borrow_mut().data_mut().0.remove(&name);
///         Ok(true)
///     }
///
///     fn names(object: &JsObject<Self>, _: &mut Context) -> JsResult<Vec<JsString>> {
///         Ok(object.borrow().data().0.keys().cloned().collect())
///     }
/// }
///
/// let context = &mut Context::default();
/// let prototype = context.intrinsics().constructors().object().prototype();
/// let template = DynamicObjectTemplate::new(Some(prototype));
///
/// let counters = template.create(Counters(BTreeMap::new()));
/// context.register_global_property(js_string!("counters"), counters, Attribute::all())?;
///
/// let left = context.eval(Source::from_bytes(
///     "counters.a = '2'; counters.a++; counters.b = 1; delete counters.b; JSON.stringify(counters)",
/// ))?;
/// assert_eq!(left, js_string!(r#"{"a":3}"#).into());
/// # Ok::<(), boa_engine::JsError>(())
/// ```
pub trait DynamicProperties: NativeObject + Sized {
    /// Where [`find`][Self::find] has found a property.
    type Found;

    /// The own property with this name. `key` is never a symbol, and an array index can be a name too.
    ///
    /// The answer must be the same for a name as long as no script runs. The engine asks at least once each time that a script
    /// looks for the name, and never answers from an earlier time, but it leaves out a question whose answer it has. So a look-up
    /// must have no effect that counts.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script, by `in` as well as by a read.
    fn find(
        object: &JsObject<Self>,
        key: &PropertyKey,
        context: &mut Context,
    ) -> JsResult<Option<Self::Found>>;

    /// The value of a property.
    ///
    /// It may be worked out only now, and that may run a script. The answer must be the value that the property has when all of
    /// this is over, if it is still there: a definition that asks a read-only property for this value and for its present
    /// attributes has nothing to change. A definition whose reading takes the property away is refused, and creates no new one.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn get(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: Self::Found,
        context: &mut Context,
    ) -> JsResult<JsValue>;

    /// The value of a property for a script that is about to change it, so that a type can hand out something else than to
    /// a script that keeps the value. By default it is that of [`get`][Self::get], and for a property that is neither
    /// writable nor configurable it must be.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn get_for_change(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: Self::Found,
        _change: ReadForChange,
        context: &mut Context,
    ) -> JsResult<JsValue> {
        Self::get(object, key, found, context)
    }

    /// Writes a property that is [writable][Self::attributes]. `false` refuses the write, which is a `TypeError` in strict code.
    ///
    /// If the conversion of an object runs a script that takes the property away, there is nothing to write and the answer is
    /// `true`, as it is for an element of a typed array.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn set(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: Self::Found,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool>;

    /// Creates a property that [`find`][Self::find] doesn't know, with [all attributes][Attribute::all]. `false` refuses it, which
    /// is a `TypeError` in strict code and for `Object.defineProperty`.
    ///
    /// A script that the conversion of the value runs can have created it meanwhile.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn add(
        object: &JsObject<Self>,
        key: &PropertyKey,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool>;

    /// Deletes a property that is [configurable][Self::attributes]. The answer is that of the script's `delete`, where `false` is a
    /// `TypeError` in strict code. `true` doesn't promise that the property is gone, so the engine looks for it once more behind it.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn delete(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: Self::Found,
        context: &mut Context,
    ) -> JsResult<bool>;

    /// The names of all properties, each of them once. A script gets the array indices among them first, in ascending order, and
    /// then the others in this order. A type that can't list all its properties, like a scope, may leave out those that are
    /// configurable.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn names(object: &JsObject<Self>, context: &mut Context) -> JsResult<Vec<JsString>>;

    /// The attributes of a property.
    ///
    /// A script may rely on a property that isn't configurable. Such a property must stay, and may at most become read-only; once
    /// it is read-only it must keep its value.
    fn attributes(_object: &JsObject<Self>, _key: &PropertyKey, _found: &Self::Found) -> Attribute {
        Attribute::all()
    }

    /// Gives a property the value, if there is one, and the attributes. `false` refuses both, which is a `TypeError` for
    /// `Object.defineProperty`.
    ///
    /// The engine has checked that the present attributes allow the change. An accessor never gets here, it is refused, and neither
    /// does a definition that changes nothing: one that asks for the present attributes, and for no value or, if the property is
    /// read-only, for the one that [`get`][Self::get] has just returned. By default the value of a writable property is written,
    /// and any other change is refused.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn define(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: Self::Found,
        value: Option<JsValue>,
        attributes: Attribute,
        context: &mut Context,
    ) -> JsResult<bool> {
        if Self::attributes(object, key, &found) != attributes {
            return Ok(false);
        }
        match value {
            None => Ok(true),
            // The conversion of the value can have run a script that changes the property.
            Some(value) if attributes.contains(Attribute::WRITABLE) => {
                Ok(Self::set(object, key, found, value, context)?
                    && Self::find(object, key, context)?
                        .is_some_and(|found| Self::attributes(object, key, &found) == attributes))
            }
            Some(_) => Ok(false),
        }
    }
}

/// What objects with [`DynamicProperties`] of one type have in common.
#[derive(Trace, Finalize)]
pub struct DynamicObjectTemplate<T: DynamicProperties> {
    shape: SharedShape,

    #[unsafe_ignore_trace]
    methods: &'static InternalObjectMethods,

    #[unsafe_ignore_trace]
    data: PhantomData<fn() -> T>,
}

// Derived, these two would ask the same of the data type.
impl<T: DynamicProperties> Clone for DynamicObjectTemplate<T> {
    fn clone(&self) -> Self {
        Self {
            shape: self.shape.clone(),
            methods: self.methods,
            data: PhantomData,
        }
    }
}

impl<T: DynamicProperties> fmt::Debug for DynamicObjectTemplate<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DynamicObjectTemplate")
            .field("shape", &self.shape)
            .finish_non_exhaustive()
    }
}

impl<T: DynamicProperties> DynamicObjectTemplate<T> {
    const INTERNAL_METHODS: &'static InternalObjectMethods = &InternalObjectMethods {
        __prevent_extensions__: |_, _| Ok(false),
        __get_own_property__: dynamic_get_own_property::<T>,
        __define_own_property__: dynamic_define_own_property::<T>,
        __has_property__: dynamic_has_property::<T>,
        __get__: dynamic_get::<T>,
        __try_get__: dynamic_try_get::<T>,
        __set__: dynamic_set::<T>,
        __delete__: dynamic_delete::<T>,
        __own_property_keys__: dynamic_own_property_keys::<T>,
        __get_name__: Some(get_name::<T>),
        __set_name__: Some(set_name::<T>),
        // Two objects with the same shape can have different names.
        ordinary_named_get: false,
        ordinary_named_set: false,
        answers_for_itself: true,
        ..ORDINARY_INTERNAL_METHODS
    };

    const INTERNAL_METHODS_WITH_IMMUTABLE_PROTOTYPE: &'static InternalObjectMethods =
        &InternalObjectMethods {
            __set_prototype_of__: immutable_prototype_exotic_set_prototype_of,
            ..*Self::INTERNAL_METHODS
        };

    /// Creates a template for objects with the given prototype, which a script can replace.
    #[must_use]
    pub fn new(prototype: JsPrototype) -> Self {
        Self::with_methods(prototype, Self::INTERNAL_METHODS)
    }

    /// Creates a template for objects that keep the given prototype for good.
    #[must_use]
    pub fn with_immutable_prototype(prototype: JsPrototype) -> Self {
        Self::with_methods(prototype, Self::INTERNAL_METHODS_WITH_IMMUTABLE_PROTOTYPE)
    }

    fn with_methods(prototype: JsPrototype, methods: &'static InternalObjectMethods) -> Self {
        Self {
            shape: SharedShape::root().change_prototype_transition(prototype),
            methods,
            data: PhantomData,
        }
    }

    /// Creates an object with the given data.
    #[must_use]
    pub fn create(&self, data: T) -> JsObject {
        JsObject::from_object_and_vtable(
            Object {
                data: ObjectData::new(data),
                properties: PropertyMap::new(
                    self.shape.clone().into(),
                    IndexedProperties::default(),
                ),
                extensible: true,
                private_elements: ThinVec::new(),
            },
            self.methods,
        )
    }
}

/// Keeps what a search has found behind this object out of the inline caches.
///
/// The search can have begun at an object that inherits from this one, whose shape says nothing of the names here. Said last, as
/// the search changes the slot. The properties of the type itself never get into a slot.
fn unremembered<R>(result: R, context: &mut InternalMethodPropertyContext<'_>) -> R {
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;
    result
}

/// `[[GetOwnProperty]]`
fn dynamic_get_own_property<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<Option<PropertyDescriptor>> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_get_own_property(obj, key, context);
    }
    let object = typed::<T>(obj);
    let Some(found) = T::find(object, key, context)? else {
        return Ok(None);
    };
    let attributes = T::attributes(object, key, &found);
    let value = T::get(object, key, found, context)?;
    Ok(Some(describe(value, attributes)))
}

/// `[[DefineOwnProperty]]`
fn dynamic_define_own_property<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    desc: PropertyDescriptor,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_define_own_property(obj, key, desc, context);
    }
    let object = typed::<T>(obj);
    let Some(mut found) = T::find(object, key, context)? else {
        // A field that is absent stands for `false` in a new property.
        if desc.is_accessor_descriptor()
            || asked_attributes(&desc, Attribute::empty()) != Attribute::all()
        {
            return Ok(false);
        }
        let value = desc.value().cloned().unwrap_or_default();
        return T::add(object, key, value, context);
    };
    if desc.is_accessor_descriptor() {
        return Ok(false);
    }
    if desc.is_empty() {
        return Ok(true);
    }
    let mut attributes = T::attributes(object, key, &found);
    let mut present = JsValue::undefined();
    // The value that is there matters only for a read-only property. Reading it can run a script that takes the property away or
    // gives it other attributes, so it is found again.
    if !attributes.contains(Attribute::WRITABLE) && desc.value().is_some() {
        present = T::get(object, key, found, context)?;
        let Some(again) = T::find(object, key, context)? else {
            return Ok(false);
        };
        found = again;
        attributes = T::attributes(object, key, &found);
    }
    let current = describe(present.clone(), attributes);
    if !is_compatible_property_descriptor(true, desc.clone(), Some(current)) {
        return Ok(false);
    }
    let asked = asked_attributes(&desc, attributes);
    let value = desc.value();
    if asked == attributes
        && value.is_none_or(|value| {
            !attributes.contains(Attribute::WRITABLE) && JsValue::same_value(value, &present)
        })
    {
        return Ok(true);
    }
    T::define(object, key, found, value.cloned(), asked, context)
}

/// `[[HasProperty]]`
fn dynamic_has_property<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_has_property(obj, key, context);
    }
    let result = if T::find(typed(obj), key, context)?.is_some() {
        Ok(true)
    } else {
        // The object stores nothing under that name, so there is no need to ask it once more.
        obj.prototype()
            .map_or(Ok(false), |parent| parent.__has_property__(key, context))
    };
    unremembered(result, context)
}

/// `[[Get]]`
fn dynamic_get<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<JsValue> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_get(obj, key, receiver, context);
    }
    let object = typed::<T>(obj);
    let result = if let Some(found) = T::find(object, key, context)? {
        match context.change() {
            None => T::get(object, key, found, context),
            Some(change) => T::get_for_change(object, key, found, change, context),
        }
    } else {
        obj.prototype().map_or(Ok(JsValue::undefined()), |parent| {
            parent.__get__(key, receiver, context)
        })
    };
    unremembered(result, context)
}

/// `[[HasProperty]]` and `[[Get]]` in one.
fn dynamic_try_get<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<Option<JsValue>> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_try_get(obj, key, receiver, context);
    }
    let object = typed::<T>(obj);
    let result = if let Some(found) = T::find(object, key, context)? {
        T::get(object, key, found, context).map(Some)
    } else {
        obj.prototype().map_or(Ok(None), |parent| {
            parent.__try_get__(key, receiver, context)
        })
    };
    unremembered(result, context)
}

/// `[[Set]]`
fn dynamic_set<T: DynamicProperties>(
    obj: &JsObject,
    key: PropertyKey,
    value: JsValue,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_set(obj, key, value, receiver, context);
    }
    let object = typed::<T>(obj);
    let result = if let Some(found) = T::find(object, &key, context)? {
        if T::attributes(object, &key, &found).contains(Attribute::WRITABLE) {
            T::set(object, &key, found, value, context)
        } else {
            Ok(false)
        }
    } else {
        ordinary_set_with_own_descriptor(obj, key, value, receiver, None, context)
    };
    unremembered(result, context)
}

/// `[[Delete]]`
fn dynamic_delete<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return ordinary_delete(obj, key, context);
    }
    let object = typed::<T>(obj);
    let Some(found) = T::find(object, key, context)? else {
        return Ok(true);
    };
    if !T::attributes(object, key, &found).contains(Attribute::CONFIGURABLE) {
        return Ok(false);
    }
    if !T::delete(object, key, found, context)? {
        return Ok(false);
    }
    // The property may stay, but if it is fixed now, a `true` would hide that.
    let left = T::find(object, key, context)?;
    Ok(left.is_none_or(|left| T::attributes(object, key, &left).contains(Attribute::CONFIGURABLE)))
}

/// `[[OwnPropertyKeys]]`
fn dynamic_own_property_keys<T: DynamicProperties>(
    obj: &JsObject,
    context: &mut Context,
) -> JsResult<Vec<PropertyKey>> {
    let mut keys: Vec<_> = T::names(typed(obj), context)?
        .into_iter()
        .map(PropertyKey::from)
        .collect();
    // An array index comes before all others, which stay in their order.
    keys.sort_by_key(|key| match key {
        PropertyKey::Index(index) => index.get(),
        _ => u32::MAX,
    });
    debug_assert_eq!(
        keys.iter().collect::<FxHashSet<_>>().len(),
        keys.len(),
        "a name is there twice"
    );
    let stored = ordinary_own_property_keys(obj, context)?;
    debug_assert!(
        stored
            .iter()
            .all(|key| matches!(key, PropertyKey::Symbol(_))),
        "the object stores a property with a name"
    );
    keys.extend(stored);
    Ok(keys)
}

/// Whether nobody but the type can answer for a name, and nothing (`@@unscopables`) can block one.
fn stands_alone(obj: &JsObject) -> bool {
    let object = obj.borrow();
    object.prototype().is_none() && object.properties().storage.is_empty()
}

/// `HasBinding` and `GetBindingValue` of an Object Environment Record in one.
///
/// The specification asks the object three times for the name. No script runs between these questions, so none can tell.
fn get_name<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut Context,
) -> JsResult<NameInScope> {
    if !stands_alone(obj) {
        return Ok(NameInScope::Unknown);
    }
    let object = typed::<T>(obj);
    let found = T::find(object, key, context)?;
    // The search can have run a script.
    if !stands_alone(obj) {
        return Ok(NameInScope::Unknown);
    }
    let Some(found) = found else {
        return Ok(NameInScope::Absent);
    };
    T::get(object, key, found, context).map(NameInScope::Value)
}

/// `SetMutableBinding` of an Object Environment Record, for a name that the object has itself. The answer is that of `[[Set]]`.
fn set_name<T: DynamicProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    value: &JsValue,
    context: &mut Context,
) -> JsResult<Option<bool>> {
    let object = typed::<T>(obj);
    let Some(found) = T::find(object, key, context)? else {
        return Ok(None);
    };
    // Not converted for a property that doesn't take it.
    if !T::attributes(object, key, &found).contains(Attribute::WRITABLE) {
        return Ok(Some(false));
    }
    T::set(object, key, found, value.clone(), context).map(Some)
}
