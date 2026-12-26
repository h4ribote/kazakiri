//! The simulated world. It advances in fixed steps, takes orders only as commands and reports what happened as events, so that equal input gives equal results.

pub mod air;
pub mod aircraft;
pub mod assist;
pub mod damage;
pub mod evasion;
pub mod event;
pub mod flight;
pub mod gunnery;
pub mod kind;
pub mod logic;
pub mod missile;
pub mod mission;
pub mod picture;
pub mod pilot;
pub mod places;
pub mod random;
pub mod reach;
pub mod rounds;
pub mod sensors;
pub mod ship;
mod sight;
pub mod trial;
pub mod unit;
pub mod vehicle;
pub mod weapons;
pub mod world;

pub use aircraft::Aircraft;
pub use event::{Command, Defence, Drive, Event, Order, Struck};
pub use flight::{Controls, Crash, STEP, State};
pub use glam;
pub use gunnery::{Lay, Lead};
pub use kind::{Kind, Kinds, Mistakes};
pub use picture::{Contact, ContactId, Picture};
pub use rounds::Round;
pub use unit::{SideId, Unit, UnitId};
pub use world::World;
