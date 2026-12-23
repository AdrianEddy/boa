//! Objects whose properties are answered for by their native data.
//!
//! A property of an ordinary object is a slot in the object's storage. A native data type that is a value of its own (a
//! color, a point, a font) would have to be copied into such slots and back, and a script's write to one slot can't move
//! the others that depend on it. [`NativeProperties`] lets the data type answer for them instead: a read asks it, a write
//! goes to it at once, and the object stores nothing.

use std::marker::PhantomData;

use boa_gc::{Finalize, Trace};
use thin_vec::ThinVec;

use super::{
    IndexedProperties, JsObject, JsPrototype, NativeObject, Object, ObjectData, PropertyMap,
    internal_methods::{
        InternalMethodPropertyContext, InternalObjectMethods, ORDINARY_INTERNAL_METHODS,
        is_compatible_property_descriptor, ordinary_define_own_property, ordinary_delete,
        ordinary_get, ordinary_get_own_property, ordinary_has_property, ordinary_own_property_keys,
        ordinary_set, ordinary_try_get,
    },
    shape::{
        SharedShape,
        slot::{Slot, SlotAttributes},
    },
};
use crate::{
    Context, JsResult, JsString, JsValue,
    property::{Attribute, PropertyDescriptor, PropertyKey},
};

/// A native data type that answers for properties of its object, the *native properties*.
///
/// They are own data properties to a script: they are listed, described and copied like others. Their values are in no slot
/// of the object, so [`get`][Self::get] is asked at each read. An object that inherits from such an object writes through to
/// it, as through an inherited setter. All other properties of the object are ordinary ones.
///
/// Objects are made by a [`NativeObjectTemplate`].
///
/// # Examples
///
/// ```
/// use boa_engine::{
///     Context, Finalize, JsData, JsObject, JsResult, JsString, JsValue, Source, Trace, js_string,
///     object::{NativeObjectTemplate, NativeProperties}, property::Attribute,
/// };
///
/// /// A size in centimeters that can be read and written in inches too.
/// #[derive(Trace, Finalize, JsData)]
/// struct Length {
///     cm: f64,
/// }
///
/// impl NativeProperties for Length {
///     fn names(&self) -> &[JsString] {
///         const NAMES: &[JsString] = &[js_string!("cm"), js_string!("inches")];
///         NAMES
///     }
///
///     fn get(object: &JsObject<Self>, index: usize, _: &mut Context) -> JsResult<JsValue> {
///         let cm = object.borrow().data().cm;
///         Ok(if index == 0 { cm } else { cm / 2.54 }.into())
///     }
///
///     fn set(object: &JsObject<Self>, index: usize, value: JsValue, context: &mut Context) -> JsResult<bool> {
///         // The conversion can run a script, so nothing is borrowed meanwhile.
///         let value = value.to_number(context)?;
///         object.borrow_mut().data_mut().cm = if index == 0 { value } else { value * 2.54 };
///         Ok(true)
///     }
/// }
///
/// let context = &mut Context::default();
/// let prototype = context.intrinsics().constructors().object().prototype();
/// let template = NativeObjectTemplate::new(Some(prototype));
///
/// let length = template.create(Length { cm: 2.0 });
/// context.register_global_property(js_string!("length"), length, Attribute::all())?;
///
/// let cm = context.eval(Source::from_bytes("length.inches = 10; length.cm"))?;
/// assert_eq!(cm.as_number(), Some(25.4));
/// # Ok::<(), boa_engine::JsError>(())
/// ```
pub trait NativeProperties: NativeObject + Sized {
    /// Whether a write to a name that the object doesn't have (`object.name = value`) gives it a property, as it does for
    /// an ordinary object. If not, the write is refused, whatever the object inherits under that name.
    ///
    /// `Object.defineProperty`, symbols and array indices are not concerned.
    const TAKES_NEW_NAMES: bool = true;

    /// The names of the native properties, in the order in which a script lists them. The index of a name is its
    /// property's number in all other methods.
    ///
    /// They must be the same for all objects of one [`NativeObjectTemplate`], because the engine remembers a property's
    /// number where a script reads it. None may be an array index (`"0"`).
    fn names(&self) -> &[JsString];

    /// `[[Get]]`: the value of a native property.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn get(object: &JsObject<Self>, index: usize, context: &mut Context) -> JsResult<JsValue>;

    /// `[[Set]]`: writes a native property that is [writable][Self::attributes]. `false` refuses the write, which is a
    /// `TypeError` in strict code.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn set(
        object: &JsObject<Self>,
        index: usize,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool>;

    /// The attributes of a native property.
    ///
    /// A property that was once described as neither writable nor configurable must keep its value and its attributes.
    fn attributes(&self, _index: usize) -> Attribute {
        Attribute::all()
    }

    /// `[[DefineOwnProperty]]`: gives a native property the value, if there is one, and the attributes. `false` refuses
    /// both, which is a `TypeError` for `Object.defineProperty`, `Object.freeze` and `Object.seal`.
    ///
    /// The engine has checked already that the present attributes allow the change. An accessor never gets here, it is
    /// refused. By default the value is written and a change of the attributes is refused.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn define(
        object: &JsObject<Self>,
        index: usize,
        value: Option<JsValue>,
        attributes: Attribute,
        context: &mut Context,
    ) -> JsResult<bool> {
        if object.borrow().data().attributes(index) != attributes {
            return Ok(false);
        }
        value.map_or(Ok(true), |value| Self::set(object, index, value, context))
    }

    /// `[[Delete]]`: what `delete` answers for a native property that is configurable. The object keeps the property
    /// whatever the answer is; `false`, the default, is a `TypeError` in strict code.
    ///
    /// # Errors
    ///
    /// An error is thrown on to the script.
    fn delete(_object: &JsObject<Self>, _index: usize, _context: &mut Context) -> JsResult<bool> {
        Ok(false)
    }

    /// `[[OwnPropertyKeys]]`: whether a script that lists the object's properties (`Object.keys`, `for` … `in`, a spread)
    /// finds the native ones. They are there in any case; an object whose value has gone can leave them out.
    ///
    /// A property that was once described as not configurable must stay listed.
    fn are_listed(_object: &JsObject<Self>, _context: &mut Context) -> bool {
        true
    }
}

/// What objects with the same [native properties][NativeProperties] have in common.
///
/// A host makes one for each set of names and prototype, and all objects from it.
#[derive(Debug, Clone, Trace, Finalize)]
pub struct NativeObjectTemplate<T: NativeProperties> {
    /// A shape with a root of its own. All shapes that come from it belong to objects of this template, so an inline cache
    /// that finds one knows whom to ask for the native property that it remembers.
    shape: SharedShape,

    #[unsafe_ignore_trace]
    data: PhantomData<fn() -> T>,
}

impl<T: NativeProperties> NativeObjectTemplate<T> {
    const INTERNAL_METHODS: &'static InternalObjectMethods = &InternalObjectMethods {
        __get_own_property__: native_get_own_property::<T>,
        __define_own_property__: native_define_own_property::<T>,
        __has_property__: native_has_property::<T>,
        __try_get__: native_try_get::<T>,
        __get__: native_get::<T>,
        __set__: native_set::<T>,
        __delete__: native_delete::<T>,
        __own_property_keys__: native_own_property_keys::<T>,
        __get_native_property__: get_native_property::<T>,
        __set_native_property__: set_native_property::<T>,
        // The inline caches may serve these objects: a native property has a slot of its own kind there, and any other one is
        // an ordinary property.
        ..ORDINARY_INTERNAL_METHODS
    };

    /// Creates a template for objects with the given prototype.
    #[must_use]
    pub fn new(prototype: JsPrototype) -> Self {
        Self {
            shape: SharedShape::root().change_prototype_transition(prototype),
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
            Self::INTERNAL_METHODS,
        )
    }
}

/// The object with the type of its data.
fn typed<T: NativeProperties>(obj: &JsObject) -> &JsObject<T> {
    debug_assert!(obj.is::<T>());
    // SAFETY: The callers are the internal methods of `NativeObjectTemplate<T>`, which only its objects have. Their data
    // is of type `T`, and the type of an object's data never changes.
    unsafe { obj.downcast_object_ref_unchecked::<T>() }
}

/// The number of the native property `key`.
fn index_of<T: NativeProperties>(obj: &JsObject, key: &PropertyKey) -> Option<usize> {
    let PropertyKey::String(key) = key else {
        return None;
    };
    let object = typed::<T>(obj).borrow();
    object.data().names().iter().position(|name| name == key)
}

/// Lets the inline cache remember the number of a native property.
fn remember(index: usize, slot: &mut Slot) {
    if slot.attributes.contains(SlotAttributes::PROTOTYPE) {
        // The read or write began at an object that inherits from this one, whose shape knows nothing of the property.
        slot.attributes |= SlotAttributes::NOT_CACHEABLE;
    } else {
        *slot = Slot {
            index: index as u32,
            attributes: SlotAttributes::FOUND | SlotAttributes::NATIVE,
        };
    }
}

/// The internal method `__get_native_property__`: reads the native property with this number.
fn get_native_property<T: NativeProperties>(
    obj: &JsObject,
    index: u32,
    context: &mut Context,
) -> JsResult<JsValue> {
    T::get(typed(obj), index as usize, context)
}

/// The internal method `__set_native_property__`: writes the native property with this number.
fn set_native_property<T: NativeProperties>(
    obj: &JsObject,
    index: u32,
    value: JsValue,
    context: &mut Context,
) -> JsResult<bool> {
    let object = typed::<T>(obj);
    let index = index as usize;
    let attributes = object.borrow().data().attributes(index);
    if !attributes.contains(Attribute::WRITABLE) {
        return Ok(false);
    }
    T::set(object, index, value, context)
}

fn native_get<T: NativeProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<JsValue> {
    let Some(index) = index_of::<T>(obj, key) else {
        return ordinary_get(obj, key, receiver, context);
    };
    remember(index, context.slot());
    T::get(typed(obj), index, context)
}

fn native_try_get<T: NativeProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<Option<JsValue>> {
    let Some(index) = index_of::<T>(obj, key) else {
        return ordinary_try_get(obj, key, receiver, context);
    };
    // Only a name of the global object is looked up like this, and its inline cache knows no native properties.
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;
    T::get(typed(obj), index, context).map(Some)
}

fn native_set<T: NativeProperties>(
    obj: &JsObject,
    key: PropertyKey,
    value: JsValue,
    receiver: JsValue,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    if let Some(index) = index_of::<T>(obj, &key) {
        remember(index, context.slot());
        return set_native_property::<T>(obj, index as u32, value, context);
    }
    if !T::TAKES_NEW_NAMES
        && matches!(key, PropertyKey::String(_))
        && receiver
            .as_object()
            .is_some_and(|receiver| JsObject::equals(obj, &receiver))
        && ordinary_get_own_property(obj, &key, context)?.is_none()
    {
        return Ok(false);
    }
    ordinary_set(obj, key, value, receiver, context)
}

fn native_has_property<T: NativeProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    if index_of::<T>(obj, key).is_some() {
        return Ok(true);
    }
    ordinary_has_property(obj, key, context)
}

fn native_get_own_property<T: NativeProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<Option<PropertyDescriptor>> {
    let Some(index) = index_of::<T>(obj, key) else {
        return ordinary_get_own_property(obj, key, context);
    };
    context.slot().attributes |= SlotAttributes::NOT_CACHEABLE;
    let object = typed::<T>(obj);
    let value = T::get(object, index, context)?;
    let attributes = object.borrow().data().attributes(index);
    Ok(Some(
        PropertyDescriptor::builder()
            .value(value)
            .writable(attributes.contains(Attribute::WRITABLE))
            .enumerable(attributes.contains(Attribute::ENUMERABLE))
            .configurable(attributes.contains(Attribute::CONFIGURABLE))
            .build(),
    ))
}

fn native_define_own_property<T: NativeProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    desc: PropertyDescriptor,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    let Some(index) = index_of::<T>(obj, key) else {
        return ordinary_define_own_property(obj, key, desc, context);
    };
    let current = native_get_own_property::<T>(obj, key, context)?;
    if desc.is_accessor_descriptor()
        || !is_compatible_property_descriptor(true, desc.clone(), current)
    {
        return Ok(false);
    }
    let object = typed::<T>(obj);
    let mut attributes = object.borrow().data().attributes(index);
    for (attribute, given) in [
        (Attribute::WRITABLE, desc.writable()),
        (Attribute::ENUMERABLE, desc.enumerable()),
        (Attribute::CONFIGURABLE, desc.configurable()),
    ] {
        if let Some(given) = given {
            attributes.set(attribute, given);
        }
    }
    T::define(object, index, desc.value().cloned(), attributes, context)
}

fn native_delete<T: NativeProperties>(
    obj: &JsObject,
    key: &PropertyKey,
    context: &mut InternalMethodPropertyContext<'_>,
) -> JsResult<bool> {
    let Some(index) = index_of::<T>(obj, key) else {
        return ordinary_delete(obj, key, context);
    };
    let object = typed::<T>(obj);
    let attributes = object.borrow().data().attributes(index);
    if !attributes.contains(Attribute::CONFIGURABLE) {
        return Ok(false);
    }
    T::delete(object, index, context)
}

fn native_own_property_keys<T: NativeProperties>(
    obj: &JsObject,
    context: &mut Context,
) -> JsResult<Vec<PropertyKey>> {
    let mut keys = ordinary_own_property_keys(obj, context)?;
    if !T::are_listed(typed(obj), context) {
        return Ok(keys);
    }
    // The native properties are there from the start, so they come first among the strings, behind the array indices.
    let indices = keys
        .iter()
        .take_while(|key| matches!(key, PropertyKey::Index(_)))
        .count();
    let object = typed::<T>(obj).borrow();
    let names = object.data().names().iter().cloned().map(PropertyKey::from);
    keys.splice(indices..indices, names);
    Ok(keys)
}
