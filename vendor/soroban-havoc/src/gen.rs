//! Deterministic random generation and the argument model used by actions.

use rand_chacha::ChaCha8Rng;
use rand_core::{Rng, SeedableRng};

/// Deterministic random source handed to action argument generators.
pub struct Gen {
    rng: ChaCha8Rng,
    actors: usize,
}

impl Gen {
    /// Creates a generator for `seed` with `actors` distinct actors.
    pub fn new(seed: u64, actors: usize) -> Self {
        Gen {
            rng: ChaCha8Rng::seed_from_u64(seed),
            actors: actors.max(1),
        }
    }

    /// Number of actors configured for the run.
    pub fn actors(&self) -> usize {
        self.actors
    }

    /// A uniformly random `u64`.
    pub fn u64(&mut self) -> u64 {
        self.rng.next_u64()
    }

    /// A random `u64` in `0..n`. `n` must be non-zero.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0)");
        self.u64() % n
    }

    /// A random `bool`.
    pub fn bool(&mut self) -> bool {
        self.u64() & 1 == 1
    }

    /// Fills `buf` with random bytes.
    pub fn fill(&mut self, buf: &mut [u8]) {
        self.rng.fill_bytes(buf);
    }

    /// A random integer in `min..=max`, biased towards boundaries and small values
    /// because that is where arithmetic bugs live.
    pub fn int(&mut self, min: i128, max: i128) -> i128 {
        assert!(min <= max, "empty range");
        let span = (max as u128).wrapping_sub(min as u128);
        let pick = |offset: u128| -> i128 {
            let off = offset.min(span);
            (min as u128).wrapping_add(off) as i128
        };
        match self.below(10) {
            0 => min,
            1 => max,
            2 => pick(1),
            3 => pick(span.saturating_sub(1)),
            4 | 5 => {
                let small = span.min(16);
                let off = (self.u64() as u128) % (small + 1);
                pick(off)
            }
            _ => {
                let wide = ((self.u64() as u128) << 64) | self.u64() as u128;
                let off = if span == u128::MAX {
                    wide
                } else {
                    wide % (span + 1)
                };
                pick(off)
            }
        }
    }
}

/// An input generated for a local test action.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Arg {
    /// Index of an actor.
    Actor(usize),
    /// An integer value.
    Int(i128),
    /// A boolean.
    Bool(bool),
    /// A byte string.
    Bytes(Vec<u8>),
}

/// A type that can be used as an action parameter in [`action!`](crate::action!).
pub trait Param: Sized {
    /// Generates a fresh argument.
    fn generate(g: &mut Gen) -> Arg;
    /// Converts a generated argument into the parameter value.
    fn from_arg(arg: &Arg) -> Self;
}

/// Index of an actor in `0..Harness::ACTORS`. Use `.index()` to pick an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor(pub usize);

impl Actor {
    /// The actor index.
    pub fn index(self) -> usize {
        self.0
    }
}

impl From<Actor> for usize {
    fn from(a: Actor) -> usize {
        a.0
    }
}

impl Param for Actor {
    fn generate(g: &mut Gen) -> Arg {
        Arg::Actor(g.below(g.actors() as u64) as usize)
    }
    fn from_arg(arg: &Arg) -> Self {
        match arg {
            Arg::Actor(i) => Actor(*i),
            other => panic!("expected Actor argument, got {other:?}"),
        }
    }
}

/// An amount in `MIN..=MAX`, biased towards the boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Amount<const MIN: i128, const MAX: i128>(pub i128);

impl<const MIN: i128, const MAX: i128> Param for Amount<MIN, MAX> {
    fn generate(g: &mut Gen) -> Arg {
        Arg::Int(g.int(MIN, MAX))
    }
    fn from_arg(arg: &Arg) -> Self {
        match arg {
            Arg::Int(v) => Amount(*v),
            other => panic!("expected Int argument, got {other:?}"),
        }
    }
}

/// `N` random bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bytes<const N: usize>(pub [u8; N]);

impl<const N: usize> Param for Bytes<N> {
    fn generate(g: &mut Gen) -> Arg {
        let mut b = vec![0u8; N];
        g.fill(&mut b);
        Arg::Bytes(b)
    }
    fn from_arg(arg: &Arg) -> Self {
        match arg {
            Arg::Bytes(b) => {
                let mut out = [0u8; N];
                out.copy_from_slice(b);
                Bytes(out)
            }
            other => panic!("expected Bytes argument, got {other:?}"),
        }
    }
}

impl Param for bool {
    fn generate(g: &mut Gen) -> Arg {
        Arg::Bool(g.bool())
    }
    fn from_arg(arg: &Arg) -> Self {
        match arg {
            Arg::Bool(b) => *b,
            other => panic!("expected Bool argument, got {other:?}"),
        }
    }
}

macro_rules! int_param {
    ($($t:ty),*) => {$(
        impl Param for $t {
            fn generate(g: &mut Gen) -> Arg {
                Arg::Int(g.int(<$t>::MIN as i128, <$t>::MAX as i128))
            }
            fn from_arg(arg: &Arg) -> Self {
                match arg {
                    Arg::Int(v) => *v as $t,
                    other => panic!("expected Int argument, got {other:?}"),
                }
            }
        }
    )*};
}
int_param!(u32, u64, i128);
