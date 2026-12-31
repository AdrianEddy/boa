/// Represents the limits of different runtime operations.
///
/// Code that reaches the limit of loop iterations ends with an error that it can't catch. At the
/// limit of the stack size and of the recursion it gets a `RangeError`, which it can catch if
/// [`HostHooks::is_runtime_limit_catchable`] says so.
///
/// ECMAScript code can always call a native function. How deep native code may be nested in native
/// code has a limit of its own, and code that reaches it gets the error of the recursion limit.
///
/// [`HostHooks::is_runtime_limit_catchable`]: crate::context::HostHooks::is_runtime_limit_catchable
#[derive(Debug, Clone, Copy)]
pub struct RuntimeLimits {
    /// Max stack size before an error is thrown.
    stack_size: usize,

    /// Max loop iterations before an error is thrown.
    loop_iteration: u64,

    /// Max backtrace count in exception.
    backtrace_limit: usize,

    /// Max function recursion limit
    recursion: usize,

    /// Max depth of native code in native code.
    native_recursion: usize,
}

impl Default for RuntimeLimits {
    #[inline]
    fn default() -> Self {
        Self {
            loop_iteration: u64::MAX,
            recursion: 512,
            native_recursion: 512,
            backtrace_limit: 50,
            stack_size: 1024 * 10,
        }
    }
}

impl RuntimeLimits {
    /// Return the loop iteration limit.
    ///
    /// If the limit is exceeded in a loop it will throw an error.
    ///
    /// The limit value [`u64::MAX`] means that there is no limit.
    #[inline]
    #[must_use]
    pub const fn loop_iteration_limit(&self) -> u64 {
        self.loop_iteration
    }

    /// Set the loop iteration limit.
    ///
    /// If the limit is exceeded in a loop it will throw an error.
    ///
    /// Setting the limit to [`u64::MAX`] means that there is no limit.
    #[inline]
    pub fn set_loop_iteration_limit(&mut self, value: u64) {
        self.loop_iteration = value;
    }

    /// Disable loop iteration limit.
    #[inline]
    pub fn disable_loop_iteration_limit(&mut self) {
        self.loop_iteration = u64::MAX;
    }

    /// Get max backtrace limit for an exception.
    ///
    /// Default is 50.
    #[inline]
    #[must_use]
    pub const fn backtrace_limit(&self) -> usize {
        self.backtrace_limit
    }

    /// Set max backtrace limit for an exception.
    #[inline]
    pub fn set_backtrace_limit(&mut self, value: usize) {
        self.backtrace_limit = value;
    }

    /// Get max stack size.
    #[inline]
    #[must_use]
    pub const fn stack_size_limit(&self) -> usize {
        self.stack_size
    }

    /// Set max stack size before an error is thrown.
    #[inline]
    pub fn set_stack_size_limit(&mut self, value: usize) {
        self.stack_size = value;
    }

    /// Get recursion limit.
    #[inline]
    #[must_use]
    pub const fn recursion_limit(&self) -> usize {
        self.recursion
    }

    /// Set recursion limit before an error is thrown.
    #[inline]
    pub fn set_recursion_limit(&mut self, value: usize) {
        self.recursion = value;
    }

    /// Get the limit on how deep native code may be nested in native code.
    ///
    /// Default is 512.
    #[inline]
    #[must_use]
    pub const fn native_recursion_limit(&self) -> usize {
        self.native_recursion
    }

    /// Set the limit on how deep native code may be nested in native code before an error is thrown.
    ///
    /// Each call by native code counts, each question to a proxy, and each level of an object that
    /// is flattened or turned into JSON. The text of an array takes two calls for each array in it:
    /// its `toString`, and the `join` that this calls. The limit has to keep the native stack from
    /// overflowing, unless the host says how much of it is left
    /// ([`HostHooks::is_native_stack_low`][crate::context::HostHooks::is_native_stack_low]).
    #[inline]
    pub fn set_native_recursion_limit(&mut self, value: usize) {
        self.native_recursion = value;
    }
}
