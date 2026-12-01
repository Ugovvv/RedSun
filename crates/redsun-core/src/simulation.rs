//! Fixed-step, deterministic scheduling primitives.

use std::collections::BTreeMap;
use std::fmt;

/// A fixed simulation tick delivered to every scheduled system.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tick {
    /// Zero-based tick number.
    pub index: u64,
    /// Fixed elapsed time for this simulation step, in microseconds.
    pub delta_micros: u32,
    /// Deterministic seed derived from the scheduler seed and tick number.
    pub seed: u64,
}

/// A system participating in a fixed deterministic simulation schedule.
///
/// Implementors must not read wall-clock time, system randomness, or
/// unordered collection iteration if they require replayable behavior.
pub trait ScheduledSystem<State> {
    /// Performs exactly one fixed simulation step.
    fn run(&mut self, state: &mut State, tick: Tick);
}

/// An ordered, fixed-step scheduler.
pub struct FixedScheduler<State> {
    delta_micros: u32,
    root_seed: u64,
    next_tick: u64,
    systems: BTreeMap<(u32, String), Box<dyn ScheduledSystem<State>>>,
}

impl<State> FixedScheduler<State> {
    /// Creates an empty scheduler.
    ///
    /// `delta_micros` is part of the simulation contract and should remain
    /// unchanged for the lifetime of a replay or network session.
    ///
    /// # Errors
    ///
    /// Returns an error if the fixed timestep is zero.
    pub fn new(delta_micros: u32, root_seed: u64) -> Result<Self, SchedulerError> {
        if delta_micros == 0 {
            return Err(SchedulerError::ZeroDelta);
        }
        Ok(Self {
            delta_micros,
            root_seed,
            next_tick: 0,
            systems: BTreeMap::new(),
        })
    }

    /// Registers a system at an explicit phase and stable name.
    ///
    /// Systems run by ascending phase, then lexicographic name. Both fields
    /// form a stable schedule key and a duplicate key is rejected.
    ///
    /// # Errors
    ///
    /// Returns an error for an empty name or duplicate schedule key.
    pub fn add_system(
        &mut self,
        phase: u32,
        name: impl Into<String>,
        system: impl ScheduledSystem<State> + 'static,
    ) -> Result<(), SchedulerError> {
        let name = name.into();
        if name.is_empty() {
            return Err(SchedulerError::EmptySystemName);
        }
        let key = (phase, name);
        if self.systems.contains_key(&key) {
            return Err(SchedulerError::DuplicateSystem { phase, name: key.1 });
        }
        self.systems.insert(key, Box::new(system));
        Ok(())
    }

    /// Runs one tick and returns its immutable description.
    pub fn tick(&mut self, state: &mut State) -> Tick {
        let tick = Tick {
            index: self.next_tick,
            delta_micros: self.delta_micros,
            seed: mix64(self.root_seed ^ self.next_tick),
        };
        for system in self.systems.values_mut() {
            system.run(state, tick);
        }
        self.next_tick = self.next_tick.saturating_add(1);
        tick
    }

    /// Returns the tick number that will be emitted next.
    #[must_use]
    pub const fn next_tick_index(&self) -> u64 {
        self.next_tick
    }

    /// Returns schedule entries in execution order.
    pub fn system_keys(&self) -> impl Iterator<Item = (u32, &str)> {
        self.systems
            .keys()
            .map(|(phase, name)| (*phase, name.as_str()))
    }
}

/// A scheduler configuration or registration failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SchedulerError {
    /// A fixed step cannot be zero microseconds.
    ZeroDelta,
    /// System names must be non-empty stable identifiers.
    EmptySystemName,
    /// Another system uses this exact execution key.
    DuplicateSystem {
        /// Explicit execution phase.
        phase: u32,
        /// Stable system name.
        name: String,
    },
}

impl fmt::Display for SchedulerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroDelta => formatter.write_str("fixed simulation delta must not be zero"),
            Self::EmptySystemName => formatter.write_str("system name must not be empty"),
            Self::DuplicateSystem { phase, name } => {
                write!(formatter, "duplicate system `{name}` in phase {phase}")
            }
        }
    }
}

impl std::error::Error for SchedulerError {}

fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Record(&'static str);

    impl ScheduledSystem<Vec<&'static str>> for Record {
        fn run(&mut self, state: &mut Vec<&'static str>, _: Tick) {
            state.push(self.0);
        }
    }

    #[test]
    fn systems_run_in_explicit_stable_order() {
        let mut scheduler = FixedScheduler::new(16_666, 7).unwrap();
        scheduler
            .add_system(10, "physics", Record("physics"))
            .unwrap();
        scheduler.add_system(5, "input", Record("input")).unwrap();
        scheduler
            .add_system(10, "animation", Record("animation"))
            .unwrap();
        let mut state = Vec::new();
        scheduler.tick(&mut state);
        assert_eq!(state, ["input", "animation", "physics"]);
    }

    #[test]
    fn ticks_have_reproducible_seeds() {
        let mut first = FixedScheduler::<()>::new(16_666, 99).unwrap();
        let mut second = FixedScheduler::<()>::new(16_666, 99).unwrap();
        assert_eq!(first.tick(&mut ()), second.tick(&mut ()));
        assert_eq!(first.tick(&mut ()), second.tick(&mut ()));
    }

    #[test]
    fn duplicate_schedule_key_is_rejected() {
        let mut scheduler = FixedScheduler::new(16_666, 0).unwrap();
        scheduler.add_system(1, "update", Record("a")).unwrap();
        assert!(matches!(
            scheduler.add_system(1, "update", Record("b")),
            Err(SchedulerError::DuplicateSystem { .. })
        ));
    }
}
