//! Functions of a library of the OS that are looked up by name while running, so that nothing extra has to be there when linking or starting

/// Functions that are looked up by name, and those of which only the place is used (`static`)
macro_rules! borrowed {
    ($all:ident: $(fn $name:ident($($arg:ty),*) $(-> $r:ty)?;)* $(static $place:ident;)*) => {
        #[allow(non_snake_case)] // the names are the same as in the library
        #[derive(Clone, Copy)]
        pub(crate) struct $all {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $r)?,)*
            $(pub $place: *const ::std::ffi::c_void,)*
        }

        impl $all {
            /// `find` looks up the place from a name. None if even one is not found
            ///
            /// # Safety
            /// What `find` returns is null, or the place of the function or value of that name
            pub(crate) unsafe fn new(find: impl Fn(&::std::ffi::CStr) -> *mut ::std::ffi::c_void) -> Option<Self> {
                let find = |name: &str| {
                    let at = find(::std::ffi::CStr::from_bytes_with_nul(name.as_bytes()).ok()?);
                    (!at.is_null()).then_some(at)
                };
                Some($all {
                    // SAFETY: as the caller promised, it is the function of that name. Its form is written as its library prescribes
                    $($name: unsafe { std::mem::transmute::<*mut ::std::ffi::c_void, unsafe extern "C" fn($($arg),*) $(-> $r)?>(find(concat!(stringify!($name), "\0"))?) },)*
                    $($place: find(concat!(stringify!($place), "\0"))?.cast_const(),)*
                })
            }
        }
    };
}
pub(crate) use borrowed;
