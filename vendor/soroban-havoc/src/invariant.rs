//! Invariants: properties of the whole system that must hold after every step.

/// A named property checked after every action.
pub struct Invariant<S> {
    pub(crate) name: String,
    pub(crate) check: Box<Check<S>>,
}

type Check<S> = dyn Fn(&S) -> Result<(), String>;

impl<S> Invariant<S> {
    /// Creates an invariant from a boolean predicate.
    pub fn new(name: impl Into<String>, f: impl Fn(&S) -> bool + 'static) -> Self {
        let name = name.into();
        let msg = format!("`{name}` evaluated to false");
        Invariant {
            name,
            check: Box::new(move |s| if f(s) { Ok(()) } else { Err(msg.clone()) }),
        }
    }

    /// Creates an invariant whose failure carries a custom message.
    pub fn with_message(
        name: impl Into<String>,
        f: impl Fn(&S) -> Result<(), String> + 'static,
    ) -> Self {
        Invariant {
            name: name.into(),
            check: Box::new(f),
        }
    }

    /// The invariant name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Builds an [`Invariant`] from a predicate over the harness state.
#[macro_export]
macro_rules! invariant {
    ($name:expr, |$s:ident : $state:ty| $body:expr) => {
        $crate::Invariant::<$state>::new($name, move |$s: &$state| $body)
    };
    ($name:expr, |$s:ident| $body:expr) => {
        $crate::invariant!($name, |$s: _| $body)
    };
}
