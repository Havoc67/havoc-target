//! Actions: the calls the fuzzer can make.

use crate::gen::{Arg, Gen};
use soroban_sdk::xdr::ScErrorType;
use soroban_sdk::InvokeError;

/// What happened when an action ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The call succeeded.
    Ok,
    /// The contract rejected the call with an error (optionally a contract error code).
    /// Rejections are normal behaviour, not findings.
    Rejected(Option<u32>),
    /// The call trapped or aborted in the host (not a clean contract error). A finding.
    Trap(String),
}

/// Converts an action body's value into an [`Outcome`].
///
/// Implemented for `()` and for the nested result returned by generated clients'
/// `try_*` methods. Prefer `try_*` calls so contract errors are rejections and
/// traps are findings.
pub trait IntoOutcome {
    /// Classifies the value.
    fn into_outcome(self) -> Outcome;
}

impl IntoOutcome for () {
    fn into_outcome(self) -> Outcome {
        Outcome::Ok
    }
}

impl IntoOutcome for Outcome {
    fn into_outcome(self) -> Outcome {
        self
    }
}

impl<T> IntoOutcome for Result<T, soroban_sdk::Error> {
    fn into_outcome(self) -> Outcome {
        match self {
            Ok(_) => Outcome::Ok,
            Err(e) => classify(e),
        }
    }
}

impl<T, C, E> IntoOutcome for Result<Result<T, C>, Result<E, InvokeError>>
where
    E: Into<soroban_sdk::Error>,
{
    fn into_outcome(self) -> Outcome {
        match self {
            Ok(Ok(_)) => Outcome::Ok,
            Ok(Err(_)) => Outcome::Trap("return value could not be converted".into()),
            Err(Ok(e)) => classify(e.into()),
            Err(Err(InvokeError::Contract(code))) => Outcome::Rejected(Some(code)),
            Err(Err(InvokeError::Abort)) => Outcome::Trap("contract aborted (trap)".into()),
        }
    }
}

/// Contract errors and authorization failures are rejections; any other host error
/// (a Rust panic in the contract, a Wasm trap, a missing storage value, an arithmetic
/// error in a host function) is a trap and therefore a finding.
pub(crate) fn classify(error: soroban_sdk::Error) -> Outcome {
    if error.is_type(ScErrorType::Auth) {
        return Outcome::Rejected(None);
    }
    match InvokeError::from(error) {
        InvokeError::Contract(code) => Outcome::Rejected(Some(code)),
        InvokeError::Abort => Outcome::Trap(format!("host error {error:?}")),
    }
}

type RunFn<S> = Box<dyn Fn(&mut S, &[Arg]) -> Outcome>;

/// A fuzzable call. Build one with [`action!`](crate::action!).
pub struct Action<S> {
    pub(crate) name: &'static str,
    pub(crate) gens: Vec<fn(&mut Gen) -> Arg>,
    pub(crate) run: RunFn<S>,
    pub(crate) expected: Option<Vec<u32>>,
    pub(crate) tolerate_traps: bool,
}

impl<S> Action<S> {
    /// Low-level constructor used by the [`action!`](crate::action!) macro.
    pub fn new(
        name: &'static str,
        gens: Vec<fn(&mut Gen) -> Arg>,
        run: impl Fn(&mut S, &[Arg]) -> Outcome + 'static,
    ) -> Self {
        Action {
            name,
            gens,
            run: Box::new(run),
            expected: None,
            tolerate_traps: false,
        }
    }

    /// Only the listed contract error codes are acceptable rejections; any other
    /// rejection becomes a finding.
    pub fn expect_errors(mut self, codes: &[u32]) -> Self {
        self.expected = Some(codes.to_vec());
        self
    }

    /// Treat host traps and panics from this action as ordinary rejections.
    pub fn tolerate_traps(mut self) -> Self {
        self.tolerate_traps = true;
        self
    }

    /// The action name.
    pub fn name(&self) -> &'static str {
        self.name
    }
}

/// Builds an [`Action`]:
///
/// ```ignore
/// action!("deposit", |s: Self, who: Actor, amt: Amount<1, 1_000_000>| {
///     s.pool.try_deposit(&s.users[who.index()], &amt.0)
/// })
/// ```
///
/// The body must evaluate to `()` or to a `try_*` client result.
#[macro_export]
macro_rules! action {
    ($name:expr, |$s:ident : $state:ty $(, $p:ident : $t:ty)* $(,)?| $body:expr) => {
        $crate::action!(@make $name, $state, |$s $(, $p: $t)*| $body)
    };
    ($name:expr, |$s:ident $(, $p:ident : $t:ty)* $(,)?| $body:expr) => {
        $crate::action!(@make $name, _, |$s $(, $p: $t)*| $body)
    };
    (@make $name:expr, $state:ty, |$s:ident $(, $p:ident : $t:ty)*| $body:expr) => {
        $crate::Action::<$state>::new(
            $name,
            vec![$(<$t as $crate::Param>::generate as fn(&mut $crate::Gen) -> $crate::Arg),*],
            move |$s: &mut $state, __args: &[$crate::Arg]| {
                #[allow(unused_mut, unused_variables)]
                let mut __it = __args.iter();
                $( let $p: $t = <$t as $crate::Param>::from_arg(
                    __it.next().expect("action arity mismatch")); )*
                $crate::IntoOutcome::into_outcome($body)
            },
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::xdr::ScErrorCode;

    #[test]
    fn contract_errors_are_rejections() {
        assert_eq!(
            classify(soroban_sdk::Error::from_contract_error(7)),
            Outcome::Rejected(Some(7))
        );
    }

    #[test]
    fn auth_failures_are_rejections() {
        let e =
            soroban_sdk::Error::from_type_and_code(ScErrorType::Auth, ScErrorCode::InvalidAction);
        assert_eq!(classify(e), Outcome::Rejected(None));
    }

    #[test]
    fn other_host_errors_are_traps() {
        for t in [
            ScErrorType::WasmVm,
            ScErrorType::Context,
            ScErrorType::Storage,
        ] {
            let e = soroban_sdk::Error::from_type_and_code(t, ScErrorCode::InvalidAction);
            assert!(matches!(classify(e), Outcome::Trap(_)), "{t:?}");
        }
    }
}
