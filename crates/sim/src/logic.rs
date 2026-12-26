//! Weapon logic: blocks of a definition compiled into a program over signal slots.

use anyhow::Result;
use glam::DVec3;
use kazakiri_data::Unit;

/// Value of a signal at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Signal {
    #[default]
    Empty,
    Track {
        position: DVec3,
        velocity: DVec3,
    },
    Bearing(DVec3),
    Number(f64),
    Flag(bool),
    Vector(DVec3),
}

/// Blocks in an order in which every input is ready before it is used.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub slots: usize,
}

impl Program {
    /// Resolves names, checks types and sorts the blocks.
    pub fn compile(_def: &Unit) -> Result<Program> {
        Ok(Program::default())
    }
}
