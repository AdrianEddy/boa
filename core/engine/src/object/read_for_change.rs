//! What a script is about to do with an object that it reads from a property.

use super::JsObject;
use crate::{Context, JsResult, JsValue, property::PropertyKey};

/// Why a script reads a property whose value it's going to change.
///
/// `list[0].x = 9` and `point = list[0]` read the same property. For an object that stores objects the two are one: both get the
/// object that is there. A host's object may store something else, a packed array of points for instance, and make an object for
/// each read. It wants to know then whether the script changes that object at once, which has to reach the array, or keeps it.
///
/// A property is read for a change if its value is the object that is written or called in the same expression, which goes for
/// each property on the way there: `rows[0]` and `.points` and `[1]` in `rows[0].points[1].x = 9`. Parentheses make no difference.
///
/// Nothing else is such a read. The value of a variable, the result of a call and that of `a || b` are written as they are, and
/// `new` doesn't call its constructor through the object. A property of `super` is read for its value too.
///
/// Asked are the [`get_for_change`][super::builtins::JsProxyBuilder::get_for_change] of a native proxy and
/// [`DynamicProperties::get_for_change`][super::DynamicProperties::get_for_change]. A script can't tell: the `get` of its own
/// `Proxy` is called as for any other read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadForChange {
    /// A member of the value is written: `object.name.member = value`, also with another assignment operator, `++` or `--`, in a
    /// pattern or as the variable of a loop. Or it is deleted, `delete object.name.member`.
    Write,

    /// A member of the value is called, `object.name.member()`, or is the tag of a template.
    Call,
}

/// Answers for a native proxy when a script reads a property [for a change][ReadForChange]: the target, the key, the receiver of
/// the read, and what the script is going to do.
///
/// It is asked in the place of the `get` trap, and its answer has to stand the same checks.
pub type GetForChange =
    fn(&JsObject, &PropertyKey, &JsValue, ReadForChange, &mut Context) -> JsResult<JsValue>;
